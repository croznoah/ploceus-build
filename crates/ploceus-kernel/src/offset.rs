//! Offset a solid's faces, keeping its topology: every face moves along its outward normal by
//! its own distance, and edges and vertices are recomputed on the moved surfaces.
//!
//! This is exact for the analytic surfaces: a plane stays a plane, a cylinder, sphere or
//! torus changes radius, a cone keeps its angle. It holds while the topology does not change:
//! an inward offset larger than a convex rounding's radius (or a face narrower than the
//! offset) collapses a face, and is refused. `shell` uses it to make the inside of a part.

use ploceus_geom::math::Math;
use crate::boolean::{BoolOp, boolean_strict as boolean};
use crate::check::check;
use crate::intersect::{SectionExt, pcurve_for};
use crate::topo::{Body, EdgeId, FaceId, VertexId};
use crate::KernelError;
use ploceus_geom::{Curve, Frame, PCurve, Surface, Vec2, Vec3, v2};
use std::f64::consts::{PI, TAU};

fn show(p: Vec3) -> String {
    format!("({}, {}, {})", mm(p.x), mm(p.y), mm(p.z))
}

fn mm(x: f64) -> String {
    let s = format!("{:.3}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// `s` moved by `d` along its own (natural) normal.
pub fn offset_surface(s: &Surface, d: f64) -> Result<Surface, KernelError> {
    let small = |r: f64, what: &str| -> Result<f64, KernelError> {
        if r > 1e-6 {
            Ok(r)
        } else {
            Err(KernelError::new(format!("the offset closes up a {what} (its radius would be {:.3} mm)", r)))
        }
    };
    Ok(match *s {
        Surface::Spline(ref sp) => {
            return offset_spline(sp, d, [0.0; 4], OFFSET_TOL).map(|f| Surface::Spline(std::sync::Arc::new(f))).map_err(|e| match e {
                SplineOffsetError::Fold { at, radius } => KernelError::new(format!("the offset ({} mm) folds over itself near {}, where the face bends at radius {} mm", mm(d.abs()), show(at), mm(radius))).kind(crate::FaultKind::Folds).num("radius", radius).place(at),
                SplineOffsetError::Pinch { at } => KernelError::new(format!("the face pinches to a point near {}, where it has no offset", show(at))).place(at),
                _ => KernelError::new("the face is too finely curved to offset"),
            });
        }
        Surface::Plane { frame } => Surface::Plane { frame: Frame { origin: frame.origin + frame.z * d, ..frame } },
        Surface::Cylinder { frame, radius } => Surface::Cylinder { frame, radius: small(radius + d, "round face")? },
        Surface::Cone { frame, radius, half_angle } => Surface::Cone { frame, radius: radius + d / half_angle.dcos(), half_angle },
        Surface::Sphere { frame, radius } => Surface::Sphere { frame, radius: small(radius + d, "ball")? },
        Surface::Torus { frame, major, minor } => Surface::Torus { frame, major, minor: small(minor + d, "rounded edge")? },
    })
}

/// The point nearest `p0` lying on every surface in `ss` (Gauss–Newton, smallest steps: a
/// point on surfaces that are tangent to each other moves only across them).
fn settle(p0: Vec3, ss: &[Surface]) -> Option<Vec3> {
    let mut p = p0;
    for _ in 0..60 {
        let rows: Vec<(Vec3, f64)> = ss
            .iter()
            .map(|s| {
                let uv = s.project(p);
                let q = s.eval(uv.x, uv.y);
                let n = s.normal(uv.x, uv.y);
                (n, n.dot(p - q))
            })
            .collect();
        let worst = rows.iter().map(|r| r.1.abs()).fold(0.0, f64::max);
        if worst < 1e-11 {
            return Some(p);
        }
        // Minimal-norm step: delta = N^T (N N^T + eps I)^-1 (-r).
        let k = rows.len();
        let mut m = vec![vec![0.0; k + 1]; k];
        for i in 0..k {
            for j in 0..k {
                m[i][j] = rows[i].0.dot(rows[j].0) + if i == j { 1e-12 } else { 0.0 };
            }
            m[i][k] = -rows[i].1;
        }
        let y = solve(m)?;
        let step = rows.iter().zip(&y).fold(Vec3::ZERO, |acc, (r, yi)| acc + r.0 * *yi);
        p = p + step;
    }
    let ok = ss.iter().all(|s| {
        let uv = s.project(p);
        s.eval(uv.x, uv.y).distance(p) < 1e-7
    });
    ok.then_some(p)
}

/// Gaussian elimination with partial pivoting on an augmented k x (k+1) matrix.
fn solve(mut m: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let k = m.len();
    for c in 0..k {
        let piv = (c..k).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs()))?;
        if m[piv][c].abs() < 1e-300 {
            return None;
        }
        m.swap(c, piv);
        for r in 0..k {
            if r != c {
                let f = m[r][c] / m[c][c];
                for j in c..=k {
                    m[r][j] -= f * m[c][j];
                }
            }
        }
    }
    Some((0..k).map(|i| m[i][k] / m[i][i]).collect())
}

/// Offset every face of `b` by `dist(face)` along its outward normal (negative: into the
/// solid). The faces, edges and vertices keep their identities and names.
pub fn offset_faces(b: &Body, dist: impl Fn(FaceId) -> f64) -> Result<Body, KernelError> {
    offset_faces_inner(b, dist).map_err(|e| e.within(crate::FaultOp::Offset))
}

fn offset_faces_inner(b: &Body, dist: impl Fn(FaceId) -> f64) -> Result<Body, KernelError> {
    crate::budget::guard("offsetting faces")?;
    let ds: Vec<f64> = (0..b.faces.len() as u32).map(|f| dist(FaceId(f))).collect();
    let splines = b.surfaces.iter().any(|s| matches!(s, Surface::Spline(_))) || b.edges.iter().any(|e| matches!(e.curve, Curve::Spline(_)));
    if splines {
        return offset_general(b, &ds);
    }
    match offset_analytic(b, &ds) {
        Ok(nb) => Ok(nb),
        // Edges the closed forms do not cover (a torus's plane section, a circle that does
        // not stay one) are fitted.
        Err(e) => offset_general(b, &ds).map_err(|_| e),
    }
}

fn offset_analytic(b: &Body, ds: &[f64]) -> Result<Body, KernelError> {
    let dist = |f: FaceId| ds[f.ix()];
    // One moved surface per face (faces sharing a surface may move by different amounts).
    let mut moved: Vec<Surface> = Vec::with_capacity(b.faces.len());
    for (i, f) in b.faces.iter().enumerate() {
        let d = dist(FaceId(i as u32));
        let along = if f.sense { d } else { -d };
        let s = &b.surfaces[f.surface.ix()];
        moved.push(offset_surface(s, along).map_err(|e| {
            let r = match *s {
                Surface::Cylinder { radius, .. } | Surface::Sphere { radius, .. } => radius,
                Surface::Torus { minor, .. } => minor,
                _ => return e,
            };
            if d < 0.0 && f.sense {
                KernelError::new(format!(
                    "the walls ({} mm) are as thick as a rounded edge or more (radius {} mm, {}): the inside would need a sharp corner there, which shell does not make yet",
                    mm(-d),
                    mm(r),
                    f.tag
                ))
                .hint(format!("make the walls thinner than {} mm, or the rounding bigger than the walls", mm(r)))
            } else {
                e
            }
        })?);
    }
    offset_onto(b, moved)
}

/// `b` with each face moved onto its surface in `moved` (one per face, in face order): the
/// faces, edges and vertices keep their identities and names; vertices settle where the moved
/// surfaces meet, and edges are rebuilt between them (lines, coaxial circles, sections).
pub(crate) fn offset_onto(b: &Body, moved: Vec<Surface>) -> Result<Body, KernelError> {
    let refuse = |why: String| {
        KernelError::new(format!("could not offset the faces: {why}"))
            .hint("shell the main shape first and add ribs, bosses and other small outside details after the shell; the walls must also be thinner than half the narrowest part")
    };
    let mut nb = b.clone();
    nb.surfaces = moved.clone().into();
    for (i, f) in nb.faces.iter_mut().enumerate() {
        f.surface = crate::topo::SurfId(i as u32);
    }

    // Faces at each vertex and edge.
    let edge_faces: Vec<Vec<FaceId>> = (0..b.edges.len()).map(|e| b.edge_faces(EdgeId(e as u32))).collect();
    let mut vert_faces: Vec<Vec<FaceId>> = vec![Vec::new(); b.vertices.len()];
    for (e, ed) in b.edges.iter().enumerate() {
        for v in [ed.start, ed.end] {
            for &f in &edge_faces[e] {
                if !vert_faces[v.ix()].contains(&f) {
                    vert_faces[v.ix()].push(f);
                }
            }
        }
    }
    let surfs = |fs: &[FaceId]| -> Vec<Surface> { fs.iter().map(|f| moved[f.ix()].clone()).collect() };

    // Vertices.
    for (v, vx) in b.vertices.iter().enumerate() {
        let fs = &vert_faces[v];
        if fs.is_empty() {
            continue;
        }
        let p = settle(vx.point, &surfs(fs)).ok_or_else(|| refuse(format!("the faces at the corner {} no longer meet once moved by the wall thickness (a detail thinner than the walls, or four faces meeting at one corner)", show(vx.point))))?;
        nb.vertices[v].point = p;
    }

    // Edges.
    for (e, ed) in b.edges.iter().enumerate() {
        let fs = &edge_faces[e];
        if fs.len() != 2 {
            return Err(refuse(format!("edge {e} is not between two faces")));
        }
        let ss = surfs(fs);
        let (ps, pe) = (nb.vertices[ed.start.ix()].point, nb.vertices[ed.end.ix()].point);
        let (curve, t0, t1) = match ed.curve {
            Curve::Spline(_) => return Err(refuse(format!("edge {e} is a spline curve, which cannot be offset yet"))),
            Curve::Line { .. } => {
                let len = ps.distance(pe);
                if len < 1e-7 {
                    return Err(refuse(format!("edge {e} shrinks to nothing")));
                }
                (Curve::line_through(ps, pe), 0.0, len)
            }
            Curve::Circle { frame: cf, .. } => {
                // Coaxial: the moved circle keeps its axis and angle parameter. Settle three
                // of its points and read off the new centre height and radius.
                let mut pts = Vec::new();
                for k in 0..3 {
                    let t = ed.t0 + (ed.t1 - ed.t0) * (k as f64 + 0.5) / 3.0;
                    let q = settle(ed.curve.eval(t), &ss).ok_or_else(|| refuse(format!("edge {e} has no offset")))?;
                    pts.push(q);
                }
                let h = pts.iter().map(|q| (*q - cf.origin).dot(cf.z)).sum::<f64>() / 3.0;
                let c = cf.origin + cf.z * h;
                let r = pts.iter().map(|q| q.distance(c)).sum::<f64>() / 3.0;
                let off_axis = pts.iter().map(|q| ((*q - c).dot(cf.z).abs()).max((q.distance(c) - r).abs())).fold(0.0, f64::max);
                if off_axis > 1e-7 || r < 1e-7 {
                    return Err(refuse(format!("edge {e} does not stay a circle")));
                }
                // The ends move along the circle as the neighbouring faces move.
                let nc = Curve::Circle { frame: Frame { origin: c, ..cf }, radius: r };
                let near = |p: Vec3, t_old: f64| {
                    let t = nc.project(p);
                    t + ((t_old - t) / TAU).round() * TAU
                };
                let a = near(ps, ed.t0);
                let z = if ed.start == ed.end { a + (ed.t1 - ed.t0) } else { near(pe, ed.t1) };
                (nc, a, z)
            }
            Curve::Section(ref sec) => {
                // Rebuild on the moved base and other surface; the angle parameter carries over.
                let base = sec.base_surface();
                let old0 = &b.surfaces[b.faces[fs[0].ix()].surface.ix()];
                let (bi, oi) = if old0.same_domain(&base, 1e-6) { (0, 1) } else { (1, 0) };
                let (nbase, nother) = (ss[bi].clone(), ss[oi].clone());
                if sec.tube > 0.0 {
                    return Err(refuse(format!("edge {e}: a plane's section of a torus cannot be offset yet")));
                }
                let (radius, slope) = match nbase {
                    Surface::Cylinder { radius, .. } => (radius, 0.0),
                    Surface::Cone { radius, half_angle, .. } => (radius, half_angle.dtan()),
                    _ => return Err(refuse(format!("edge {e}: section without a round base"))),
                };
                let ns = ploceus_geom::Section::new(sec.base, radius, slope, nother, sec.branch, 0.0);
                let c = Curve::Section(ns);
                let near = |p: Vec3, t_old: f64| {
                    let t = c.project(p);
                    t + ((t_old - t) / TAU).round() * TAU
                };
                let (a, z) = if ed.start == ed.end { (ed.t0, ed.t1) } else { (near(ps, ed.t0), near(pe, ed.t1)) };
                (c, a, z)
            }
        };
        if t1 <= t0 {
            return Err(refuse(format!("edge {e} turns round")));
        }
        let ne = &mut nb.edges[e];
        ne.curve = curve;
        ne.t0 = t0;
        ne.t1 = t1;
    }

    // Pcurves on the moved surfaces.
    for (c, co) in b.coedges.iter().enumerate() {
        let face = b.loops[co.loop_.ix()].face;
        let s = moved[face.ix()].clone();
        let (old, new) = (&b.edges[co.edge.ix()], &nb.edges[co.edge.ix()]);
        let tm_old = (old.t0 + old.t1) / 2.0;
        let tm = (new.t0 + new.t1) / 2.0;
        let hint: Vec2 = co.pcurve.eval(tm_old);
        let pc = pcurve_for(&new.curve, &s, tm, hint).or_else(|| {
            let on = (0..=8).all(|k| {
                let q = new.curve.eval(new.t0 + (new.t1 - new.t0) * k as f64 / 8.0);
                let uv = s.project(q);
                s.eval(uv.x, uv.y).distance(q) <= 1e-6
            });
            if !on {
                return None;
            }
            let mut uv = s.project(new.curve.eval(tm));
            if s.u_period().is_some() {
                uv.x += ((hint.x - uv.x) / TAU).round() * TAU;
            }
            if s.v_period().is_some() {
                uv.y += ((hint.y - uv.y) / TAU).round() * TAU;
            }
            Some(PCurve::OnSurface { curve: new.curve.clone(), surf: s, t_c: tm, uv_c: uv, slope: 0.0, vslope: 0.0, track: None })
        });
        nb.coedges[c].pcurve = pc.ok_or_else(|| refuse(format!("edge {} leaves face {}", co.edge.0, b.faces[face.ix()].tag)))?;
    }
    let _ = v2;
    let _ = VertexId(0);

    let r = check(&nb);
    if !r.is_valid() {
        if std::env::var_os("PLOCEUS_BOOL_DEBUG").is_some() {
            eprintln!("offset check: {:?}", r.problems);
        }
        return Err(refuse("a face turns inside out or vanishes".into()));
    }
    Ok(nb)
}

/// Hollow `b` out, leaving walls `thickness` thick; the faces in `open` are removed (the
/// inside runs out through them). With no open faces the inside is a closed void.
///
/// The inside faces are tagged `<feature>.<role>` after the outside face they follow, with
/// `bottom` named `floor` and `top` named `ceiling`.
pub fn shell(b: &Body, thickness: f64, open: &[FaceId], feature: &str) -> Result<Body, KernelError> {
    shell_varied(b, thickness, open, &[], feature)
}

/// As `shell`, with some faces' walls a thickness of their own: each `(tag, t)` gives the
/// wall behind the faces carrying that name (directly or through a merge) the thickness `t`
/// (a thicker floor, a thinner window). Where faces of different thickness meet, their
/// inside faces meet where their offsets cross, as in any CAD tool's multi-thickness shell.
pub fn shell_varied(b: &Body, thickness: f64, open: &[FaceId], thick: &[(crate::topo::Tag, f64)], feature: &str) -> Result<Body, KernelError> {
    let call = || crate::capture::Call::Shell { thickness, open: open.to_vec(), thick: thick.to_vec(), feature: feature.to_string() };
    crate::capture::watch(&[b], call, || shell_varied_watched(b, b, thickness, open, thick, feature))
}

/// `b` hollowed by the inside of `plain`, which is `b` before some of its outside edges were
/// blended (`open` are faces of `plain`): behind a blend smaller than the walls the inside has
/// the corner the blend took off, whatever the faces beside it are.
pub fn shell_from(b: &Body, plain: &Body, thickness: f64, open: &[FaceId], thick: &[(crate::topo::Tag, f64)], feature: &str) -> Result<Body, KernelError> {
    shell_varied_watched(b, plain, thickness, open, thick, feature)
}

/// (`onto`: what the inside of `b` is taken out of.)
fn shell_varied_watched(onto: &Body, b: &Body, thickness: f64, open: &[FaceId], thick: &[(crate::topo::Tag, f64)], feature: &str) -> Result<Body, KernelError> {
    if !(thickness > 1e-6) {
        return Err(KernelError::new(format!("shell thickness must be positive (got {thickness} mm)")));
    }
    if let Some((tag, t)) = thick.iter().find(|(_, t)| !(*t > 1e-6)) {
        return Err(KernelError::new(format!("the wall behind {tag} must be thicker than 0 (got {t} mm)")));
    }
    // The wall behind face `f` of body `x`.
    let wall = |x: &Body, f: FaceId| -> f64 {
        let face = &x.faces[f.ix()];
        thick.iter().find(|(tg, _)| *tg == face.tag || face.merged.contains(tg)).map_or(thickness, |(_, t)| *t)
    };
    // Roundings no bigger than the wall leave a sharp corner inside: offset the body with
    // those roundings filled back in.
    let open_tags: Vec<crate::topo::Tag> = open.iter().map(|&f| b.faces[f.ix()].tag.clone()).collect();
    let reopen = |sb: &Body| -> Vec<FaceId> {
        (0..sb.faces.len() as u32)
            .map(FaceId)
            .filter(|&f| {
                let face = &sb.faces[f.ix()];
                std::iter::once(&face.tag).chain(face.merged.iter()).any(|t| open_tags.contains(t))
            })
            .collect()
    };
    // Parts thinner than two walls (ribs, pins, the web between two pockets) have no inside:
    // they come out solid. Offset the body without them.
    let slim = without_thin_parts(b, thickness, open)?;
    let b0 = slim.as_ref().unwrap_or(b);
    let open0 = if slim.is_some() { reopen(b0) } else { open.to_vec() };
    if slim.is_some() && !open.is_empty() && open0.is_empty() {
        return Err(KernelError::new("the open face is part of a piece thinner than two walls, which comes out solid").hint(format!("open a face of the main body, or make the walls thinner than half that piece ({} mm walls)", mm(thickness))));
    }
    let sharp = sharpen(b0, thickness, &open0)?;
    let base = sharp.as_ref().unwrap_or(b0);
    let open_now: Vec<FaceId> = if sharp.is_some() { reopen(base) } else { open0.clone() };
    // Faces whose inside offset would vanish (a chamfer or a rib's top narrower than the
    // walls make room for): fill them back to the corner their neighbours make, so the
    // neighbours' offsets meet there instead.
    let mut filled: Option<Body> = None;
    let mut open_now = open_now;
    let mut rounds = 0;
    let mut first_gone: Option<(crate::topo::Tag, Vec3)> = None;
    let mut inner = loop {
        crate::budget::guard("hollowing (shell)")?;
        let cur = filled.as_ref().unwrap_or(base);
        let ds: Vec<f64> = (0..cur.faces.len() as u32).map(|f| if open_now.contains(&FaceId(f)) { 1.0 } else { -wall(cur, FaceId(f)) }).collect();
        match offset_faces(cur, |f| ds[f.ix()]) {
            Ok(inner) => break inner,
            Err(e) => {
                let gone = collapsing_faces(cur, &ds);
                if gone.is_empty() || filled.as_ref().is_some_and(|f| f.faces.len() > 4 * b.faces.len()) {
                    if let Some((tag, at)) = &first_gone {
                        return Err(KernelError::new(format!(
                            "the walls ({} mm) are too thick for {tag} near {}: its inside face would vanish, and the shape with it filled back to the corner its neighbours make could not be offset either",
                            mm(thickness),
                            show(*at)
                        ))
                        .at_stage(crate::FaultOp::Shell, crate::Stage::OffsetFace, crate::FaultKind::FaceTooNarrow)
                        .entity(crate::fault::tag_entity(tag, None, "vanishes"))
                        .num("thickness", thickness)
                        .place(*at)
                        .consequence("the inside face would vanish")
                        .hint("make the walls thinner than that face is wide, or shell first and add that detail after the shell"));
                    }
                    return Err(runs_into_opening(cur, &open_now, feature).unwrap_or(e));
                }
                if first_gone.is_none() {
                    first_gone = Some((cur.faces[gone[0].ix()].tag.clone(), point_on(cur, gone[0])));
                }
                rounds += 1;
                if rounds > 4 {
                    return Err(e);
                }
                let mut next = cur.clone();
                for &f in &gone {
                    let refuse = || {
                        let at = point_on(cur, f);
                        KernelError::new(format!(
                            "the walls ({} mm) are too thick for {} near {}: its inside face would vanish, and filling it back to the corner its neighbours make is not built for this shape",
                            mm(thickness),
                            cur.faces[f.ix()].tag,
                            show(at)
                        ))
                        .at_stage(crate::FaultOp::Shell, crate::Stage::OffsetFace, crate::FaultKind::NotBuilt)
                        .face(cur, f, "vanishes")
                        .num("thickness", thickness)
                        .place(at)
                        .consequence("the inside face would vanish")
                        .hint("make the walls thinner than that face is wide, or shell first and add that detail after the shell")
                    };
                    match fill_corner(cur, f, &gone).and_then(|r| boolean(&next, &r, BoolOp::Union).ok()) {
                        Some(x) => next = x,
                        None => return Err(refuse()),
                    }
                }
                open_now = reopen(&next);
                filled = Some(next);
            }
        }
    };
    let base = filled.as_ref().unwrap_or(base);
    for i in 0..inner.faces.len() {
        // Named after the outside face it follows; a face looking up into the hollow is
        // also its `floor`, one looking down its `ceiling` (the inside of a dome).
        let role = match inner.faces[i].tag.role.as_str() {
            "bottom" => "floor".to_string(),
            "top" => "ceiling".to_string(),
            r => r.to_string(),
        };
        // (Which way it looks, from the outside face it follows: the same way, and cheaper
        // to integrate than a fitted face.)
        let (_, c) = crate::mass::face_area_centroid(base, FaceId(i as u32));
        let uv = base.surface_of(FaceId(i as u32)).project(c);
        let n = base.face_normal(FaceId(i as u32), uv.x, uv.y);
        let by_look = if n.z < -0.7 { Some("floor") } else if n.z > 0.7 { Some("ceiling") } else { None };
        let tag = |r: &str| crate::topo::Tag { feature: feature.to_string(), role: r.to_string(), instance: inner.faces[i].tag.instance };
        let (main, also) = match by_look {
            Some(l) if l != role => (tag(l), vec![tag(&role)]),
            _ => (tag(&role), vec![]),
        };
        let f = &mut inner.faces[i];
        f.tag = main;
        f.merged = also;
    }
    match boolean(onto, &inner, BoolOp::Subtract) {
        Ok(out) => {
            sticks_out(b, &out, thickness).map_or(Ok(()), Err)?;
            Ok(out)
        }
        Err(bool_err) => {
            if std::ptr::eq(onto, b) && filled.is_none() && sharp.is_none() && slim.is_none() && !open_now.is_empty()
                && open_now.iter().all(|&f| matches!(base.surface_of(f), Surface::Plane { .. }) && base.faces[f.ix()].loops.len() == 1)
            {
                match offset_faces(base, |f| if open_now.contains(&f) { 0.0 } else { -wall(base, f) }) {
                    Ok(inner0) => {
                        if let Some(stitched) = stitch_hollow(base, &inner0, &open_now, feature) {
                            return sticks_out(b, &stitched, thickness).map_or(Ok(stitched), Err);
                        }
                        if std::env::var_os("PLOCEUS_OFFSET_DEBUG").is_some() {
                            eprintln!("stitch_hollow returned None");
                        }
                    }
                    Err(e) => {
                        if std::env::var_os("PLOCEUS_OFFSET_DEBUG").is_some() {
                            eprintln!("inner0 failed: {}", e.message);
                        }
                    }
                }
            }
            Err(bool_err)
        }
    }
}

/// Why `out`, `b` hollowed to walls of `thickness`, cannot be right: it is more than the part.
fn sticks_out(b: &Body, out: &Body, thickness: f64) -> Option<KernelError> {
    // Never more than the part: an inside that crossed itself (walls thicker than a
    // detail the shell did not see as thin) shows up as a result outside the part.
    if let (Some((lo, hi)), Some((olo, ohi))) = (b.bounds(), out.bounds()) {
        let past = (lo - olo).max(ohi - hi);
        // (A curved face's box is taken from samples inside its outline drawn with
        // chords, which can lie a hair outside it: then its edges tell.)
        let edges_past = || {
            let of = |f: fn(Vec3, Vec3) -> Vec3, k: fn(&crate::topo::Edge) -> Vec3, z: Vec3| out.edges.iter().map(k).fold(z, f);
            let (elo, ehi) = (of(Vec3::min, |e| crate::topo::edge_box(e).0, hi), of(Vec3::max, |e| crate::topo::edge_box(e).1, lo));
            (lo - elo).max(ehi - hi)
        };
        let most = |v: Vec3| v.x.max(v.y).max(v.z);
        if most(past) > 1e-4 && (most(past) > 5e-3 || most(edges_past()) > 1e-4) {
            let at = if (lo - olo).max(Vec3::ZERO).length() > (ohi - hi).max(Vec3::ZERO).length() { olo } else { ohi };
            return Some(KernelError::new(format!(
                "the walls ({} mm) are thicker than half of a wall of the part somewhere: its inside would cross itself (seen near {})",
                mm(thickness),
                show(at)
            ))
            .at_stage(crate::FaultOp::Shell, crate::Stage::Validate, crate::FaultKind::Folds)
            .num("thickness", thickness)
            .num("past", past.x.max(past.y).max(past.z))
            .place(at)
            .consequence("the inside crosses itself and reaches outside the part")
            .hint("make the walls thinner than half the thinnest wall, or shell first and cut the pockets and holes that come close to the outside after the shell"));
        }
    }
    None
}

/// Stitch an open-ended hollow body directly from `outer` and its flush inward offset `inner`
/// (where faces in `open` stayed at offset 0.0 and are planar single-loop mouths), avoiding a
/// fragile spline-spline boolean across extended cap seams.
fn stitch_hollow(outer: &Body, inner: &Body, open: &[FaceId], feature: &str) -> Option<Body> {
    if outer.faces.len() != inner.faces.len() || outer.shells.len() != 1 || inner.shells.len() != 1 {
        return None;
    }
    let mut out = outer.clone();
    let nv = out.vertices.len() as u32;
    let ne = out.edges.len() as u32;
    let ns = out.surfaces.len() as u32;

    out.vertices.extend(inner.vertices.iter().cloned());
    out.edges.extend(inner.edges.iter().map(|ed| crate::topo::Edge {
        curve: ed.curve.clone(),
        t0: ed.t0,
        t1: ed.t1,
        start: VertexId(ed.start.0 + nv),
        end: VertexId(ed.end.0 + nv),
        tol: ed.tol,
    }));
    out.surfaces.extend(inner.surfaces.iter().cloned());

    // Keep outer rim faces; punch inner loops as holes into them.
    let mut open_set = vec![false; outer.faces.len()];
    for &of in open {
        open_set[of.ix()] = true;
    }

    for (fi, inf) in inner.faces.iter().enumerate() {
        if open_set[fi] {
            // Re-orient the inner face's loop as a hole on the outer planar mouth face.
            let hole_lid = crate::topo::LoopId(out.loops.len() as u32);
            let outer_surf = out.surface_of(FaceId(fi as u32)).clone();
            let in_loop = &inner.loops[inf.loops[0].ix()];
            let mut co_ids = Vec::with_capacity(in_loop.coedges.len());
            for &cid in in_loop.coedges.iter().rev() {
                let co = &inner.coedges[cid.ix()];
                let new_eid = EdgeId(co.edge.0 + ne);
                let new_ed = &out.edges[new_eid.ix()];
                let tm = (new_ed.t0 + new_ed.t1) * 0.5;
                let hint = outer_surf.project(new_ed.curve.eval(tm));
                let pc = pcurve_for(&new_ed.curve, &outer_surf, tm, hint)
                    .or_else(|| crate::march::pcurve_projected(&new_ed.curve, &outer_surf, tm, hint))?;
                let ncid = crate::topo::CoedgeId(out.coedges.len() as u32);
                out.coedges.push(crate::topo::Coedge {
                    edge: new_eid,
                    forward: !co.forward,
                    pcurve: pc,
                    loop_: hole_lid,
                });
                co_ids.push(ncid);
            }
            out.loops.push(crate::topo::Loop { face: FaceId(fi as u32), coedges: co_ids });
            out.faces[fi].loops.push(hole_lid);
            continue;
        }
        // Non-open inner wall: flip sense and reverse each loop's coedges so normals point inward
        // into the hollow (away from the solid plastic).
        let new_fid = FaceId(out.faces.len() as u32);
        let role = match inf.tag.role.as_str() {
            "bottom" => "floor".to_string(),
            "top" => "ceiling".to_string(),
            r => r.to_string(),
        };
        let mut new_loops = Vec::with_capacity(inf.loops.len());
        for &lid in &inf.loops {
            let in_loop = &inner.loops[lid.ix()];
            let new_lid = crate::topo::LoopId(out.loops.len() as u32);
            let mut co_ids = Vec::with_capacity(in_loop.coedges.len());
            for &cid in in_loop.coedges.iter().rev() {
                let co = &inner.coedges[cid.ix()];
                let ncid = crate::topo::CoedgeId(out.coedges.len() as u32);
                out.coedges.push(crate::topo::Coedge {
                    edge: EdgeId(co.edge.0 + ne),
                    forward: !co.forward,
                    pcurve: co.pcurve.clone(),
                    loop_: new_lid,
                });
                co_ids.push(ncid);
            }
            out.loops.push(crate::topo::Loop { face: new_fid, coedges: co_ids });
            new_loops.push(new_lid);
        }
        out.faces.push(crate::topo::Face {
            surface: crate::topo::SurfId(inf.surface.0 + ns),
            sense: !inf.sense,
            loops: new_loops,
            shell: crate::topo::ShellId(0),
            tag: crate::topo::Tag { feature: feature.to_string(), role, instance: inf.tag.instance },
            merged: Vec::new(),
        });
        out.shells[0].faces.push(new_fid);
    }

    // Remove the open outer faces? No — they became the rim rings (outer loop - inner hole loop)!
    if !check(&out).is_valid() {
        if std::env::var_os("PLOCEUS_OFFSET_DEBUG").is_some() {
            eprintln!("stitch_hollow invalid: {:?}", check(&out).problems);
        }
        return None;
    }
    Some(out)
}

/// Where an open face runs smoothly into a round beside it (its own edges rounded, by more than
/// the walls): the inside turns in under that round and never comes out through the opening.
fn runs_into_opening(b: &Body, open: &[FaceId], feature: &str) -> Option<KernelError> {
    let (f, g, at) = open.iter().find_map(|&f| {
        b.faces[f.ix()].loops.iter().flat_map(|l| &b.loops[l.ix()].coedges).find_map(|c| {
            let e = b.coedges[c.ix()].edge;
            let g = b.edge_faces(e).into_iter().find(|g| !open.contains(g))?;
            let ed = &b.edges[e.ix()];
            crate::blend::edge_is_smooth(b, e).then(|| (f, g, ed.curve.eval(0.5 * (ed.t0 + ed.t1))))
        })
    })?;
    let round = &b.faces[g.ix()].tag;
    Some(
        KernelError::new(format!("the open face {} runs smoothly into {round} near {}, which is bigger than the walls are thick: the inside would turn in under it and never reach the opening", b.faces[f.ix()].tag, show(at)))
            .at_stage(crate::FaultOp::Shell, crate::Stage::OffsetFace, crate::FaultKind::NotBuilt)
            .face(b, f, "open")
            .face(b, g, "beside")
            .place(at)
            .hint(format!("leave the edges of {} out of `{}`; to have the opening rounded too, round them after `{feature}`, by less than half the walls", b.faces[f.ix()].tag, round.feature)),
    )
}

/// The outline of planar face `f` in `fr` (whose xy plane it lies in), from its outer loop
/// (lines and arcs only).
fn face_profile(b: &Body, f: FaceId, fr: &Frame) -> Option<crate::profile::Profile> {
    use crate::profile::{Profile, ProfileLoop, Seg};
    let l = b.faces[f.ix()].loops.first()?;
    let mut segs = Vec::new();
    for &c in &b.loops[l.ix()].coedges {
        let co = &b.coedges[c.ix()];
        let ed = &b.edges[co.edge.ix()];
        let (t0, t1) = if co.forward { (ed.t0, ed.t1) } else { (ed.t1, ed.t0) };
        let loc = |p: Vec3| {
            let q = fr.to_local(p);
            v2(q.x, q.y)
        };
        match ed.curve {
            Curve::Line { .. } => segs.push(Seg::Line { a: loc(ed.curve.eval(t0)), b: loc(ed.curve.eval(t1)), role: "s".into() }),
            Curve::Circle { frame: cf, radius } => {
                let up = cf.z.dot(fr.z);
                if (up.abs() - 1.0).abs() > 1e-9 {
                    return None;
                }
                let c = loc(cf.origin);
                let a = loc(ed.curve.eval(t0)) - c;
                segs.push(Seg::Arc { c, r: radius, a0: a.y.datan2(a.x), sweep: (t1 - t0) * up.signum(), role: "s".into() });
            }
            _ => return None,
        }
    }
    Some(Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized())
}

/// The volume of `r` lying outside `b` (0 when `r` is inside it).
fn outside(r: &Body, b: &Body) -> Option<f64> {
    match boolean(r, b, BoolOp::Subtract) {
        Ok(d) => Some(crate::mass::mass_props(&d).volume),
        Err(e) if e.is(crate::FaultKind::Empty) => Some(0.0),
        Err(_) => None,
    }
}

/// `r` without what lies in front of the plane through `o` with normal `n`. None if the
/// boolean fails.
fn cut_front(r: &Body, o: Vec3, n: Vec3) -> Option<Body> {
    if !r.vertices.iter().any(|v| (v.point - o).dot(n) > 1e-9) {
        return Some(r.clone());
    }
    let (lo, hi) = r.bounds()?;
    let big = 4.0 * (hi - lo).length() + 1.0;
    let mid = (lo + hi) * 0.5;
    let fr = Frame::from_normal(mid - n * (mid - o).dot(n), n);
    let block = crate::extrude::extrude(&fr, &crate::profile::Profile::rect(big, big), big, &crate::extrude::ExtrudeNames::new("thin")).ok()?;
    match boolean(r, &block, BoolOp::Subtract) {
        Ok(x) => Some(x),
        Err(e) if e.is(crate::FaultKind::Empty) => None,
        Err(_) => None,
    }
}

/// `b` without its parts thinner than two walls `t` thick, which have no inside: a rib or
/// web between two parallel flat faces facing away from each other under 2t apart (the
/// prism between them where they face each other), and a round pin or boss of radius under
/// t (its cylinder). None if there is none. Open faces are left alone.
fn without_thin_parts(b: &Body, t: f64, open: &[FaceId]) -> Result<Option<Body>, KernelError> {
    use crate::extrude::{ExtrudeNames, extrude};
    let mut parts: Vec<Body> = Vec::new();
    let plane = |f: FaceId| match *b.surface_of(f) {
        Surface::Plane { frame } => Some((frame.origin, b.face_normal(f, 0.0, 0.0))),
        _ => None,
    };
    let nf = b.faces.len() as u32;
    let names = ExtrudeNames::new("thin");
    for i in 0..nf {
        let fp = FaceId(i);
        let Some((op, np)) = plane(fp) else { continue };
        if open.contains(&fp) {
            continue;
        }
        for j in i + 1..nf {
            let fq = FaceId(j);
            let Some((oq, nq)) = plane(fq) else { continue };
            // Facing away from each other (parallel, or tapering by up to 20 degrees, as a
            // drafted rib), the material between them.
            if open.contains(&fq) || np.dot(nq) > -(20f64.to_radians().dcos()) {
                continue;
            }
            let corners = |f: FaceId| -> Vec<Vec3> {
                let mut ps = Vec::new();
                for &l in &b.faces[f.ix()].loops {
                    for &c in &b.loops[l.ix()].coedges {
                        let ed = &b.edges[b.coedges[c.ix()].edge.ix()];
                        for k in 0..4 {
                            ps.push(ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 4.0));
                        }
                    }
                }
                ps
            };
            let (cp, cq) = (corners(fp), corners(fq));
            // How far apart: each face's corners from the other's plane (behind it).
            let dp = cp.iter().map(|&x| (oq - x).dot(nq)).fold(f64::NEG_INFINITY, f64::max);
            let dq = cq.iter().map(|&x| (op - x).dot(np)).fold(f64::NEG_INFINITY, f64::max);
            let dmin = cp.iter().map(|&x| (oq - x).dot(nq)).chain(cq.iter().map(|&x| (op - x).dot(np))).fold(f64::INFINITY, f64::min);
            let w = dp.max(dq);
            if !(dmin > 1e-6 && w < 2.0 * t - 1e-9) {
                continue;
            }
            // Where they face each other, seen along the way between them, and between
            // their planes.
            let d = (nq - np).normalized();
            let fr = Frame::from_normal(op, d);
            let (Some(pp), Some(pq)) = (face_profile(b, fp, &fr), face_profile(b, fq, &fr)) else { continue };
            let Some((blo, bhi)) = b.bounds() else { continue };
            let big = 2.0 * (bhi - blo).length() + 1.0;
            let back = Frame { origin: fr.origin - fr.z * big, ..fr };
            let (a, c) = (extrude(&back, &pp, 2.0 * big, &names), extrude(&back, &pq, 2.0 * big, &names));
            let (Ok(a), Ok(c)) = (a, c) else { continue };
            let r = boolean(&a, &c, BoolOp::Intersect);
            let Ok(r) = r else { continue };
            let Some(mut r) = cut_front(&r, op, np).and_then(|r| cut_front(&r, oq, nq)) else { continue };
            // Where it stands on the body (an edge folding in, as at a rib's foot), keep
            // it on its side of that face.
            let mut clipped = true;
            for &f in &[fp, fq] {
                for &l in &b.faces[f.ix()].loops {
                    for &c in &b.loops[l.ix()].coedges {
                        let e = b.coedges[c.ix()].edge;
                        let Some(g) = b.edge_faces(e).into_iter().find(|&g| g != f) else { continue };
                        if g == fp || g == fq || crate::blend::edge_is_sharp_outside(b, e) || crate::blend::edge_is_smooth(b, e) {
                            continue;
                        }
                        let Surface::Plane { frame: gf } = *b.surface_of(g) else {
                            // A curved foot (a fin on a round side): keep it outside the
                            // solid that face bounds.
                            match clip_outside_face(&r, b, g) {
                                Some(x) => r = x,
                                None => clipped = false,
                            }
                            continue;
                        };
                        let ng = b.face_normal(g, 0.0, 0.0);
                        if !r.vertices.iter().any(|v| (v.point - gf.origin).dot(ng) < -1e-7) {
                            continue;
                        }
                        match cut_front(&r, gf.origin, -ng) {
                            Some(x) => r = x,
                            None => clipped = false,
                        }
                    }
                }
            }
            if !clipped {
                continue;
            }
            // Only the body's own material.
            let Ok(r) = boolean(&r, b, BoolOp::Intersect) else { continue };
            if crate::mass::mass_props(&r).volume < 1e-9 {
                continue;
            }
            parts.push(r);
        }
    }
    for i in 0..nf {
        let f = FaceId(i);
        let Surface::Cylinder { frame, radius } = *b.surface_of(f) else { continue };
        if !b.faces[f.ix()].sense || radius >= t || open.contains(&f) {
            continue;
        }
        let (mut z0, mut z1) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut angles: Vec<f64> = Vec::new();
        for &l in &b.faces[f.ix()].loops {
            for &c in &b.loops[l.ix()].coedges {
                let ed = &b.edges[b.coedges[c.ix()].edge.ix()];
                for k in 0..=16 {
                    let q = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 16.0) - frame.origin;
                    let h = q.dot(frame.z);
                    z0 = z0.min(h);
                    z1 = z1.max(h);
                    angles.push(q.dot(frame.y).datan2(q.dot(frame.x)));
                }
            }
        }
        // A pin goes all the way round (a rounded corner does not).
        angles.sort_by(f64::total_cmp);
        let gap = angles.windows(2).map(|w| w[1] - w[0]).fold(angles.first().zip(angles.last()).map_or(TAU, |(a, z)| a + TAU - z), f64::max);
        if !(z1 - z0 > 1e-6) || gap > 0.5 * PI {
            continue;
        }
        let fr = Frame { origin: frame.origin + frame.z * z0, ..frame };
        let Ok(r) = extrude(&fr, &crate::profile::Profile::circle(radius, "side"), z1 - z0, &names) else { continue };
        let v = crate::mass::mass_props(&r).volume;
        if outside(&r, b).is_none_or(|o| o > 1e-6 * v.max(1.0)) {
            continue;
        }
        parts.push(r);
    }
    parts.extend(thinround_webs(b, t, open));
    if parts.is_empty() {
        return Ok(None);
    }
    let mut out = b.clone();
    for mut r in parts {
        // Name its faces after the faces they lie on, so what is left keeps the names.
        for k in 0..r.faces.len() {
            let s = r.surface_of(FaceId(k as u32)).clone();
            if let Some(g) = (0..b.faces.len() as u32).map(FaceId).find(|&g| b.surface_of(g).same_domain(&s, 1e-7)) {
                r.faces[k].tag = b.faces[g.ix()].tag.clone();
            }
        }
        out = boolean(&out, &r, BoolOp::Subtract)?;
    }
    if out.faces.is_empty() {
        return Err(KernelError::new(format!("the part is thinner than two walls ({} mm) everywhere, so it has no inside to hollow", mm(2.0 * t))).hint("make the walls thinner than half the part's thickness"));
    }
    Ok(Some(out))
}

/// Webs thinner than two walls between round faces on parallel axes: between two holes or
/// pockets (the material between them, inside the outline that wraps both), and between a
/// hole and the round outside it is close to (the strip of material in front of the hole,
/// out to the outside). Each is the body's material there, over the height both faces share.
fn thinround_webs(b: &Body, t: f64, open: &[FaceId]) -> Vec<Body> {
    let cyls: Vec<(Frame, f64, bool, f64, f64)> = (0..b.faces.len() as u32)
        .map(FaceId)
        .filter(|f| !open.contains(f))
        .filter_map(|f| {
            let Surface::Cylinder { frame, radius } = *b.surface_of(f) else { return None };
            let (mut z0, mut z1) = (f64::INFINITY, f64::NEG_INFINITY);
            for &l in &b.faces[f.ix()].loops {
                for &c in &b.loops[l.ix()].coedges {
                    let ed = &b.edges[b.coedges[c.ix()].edge.ix()];
                    for k in 0..=8 {
                        let h = (ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 8.0) - frame.origin).dot(frame.z);
                        z0 = z0.min(h);
                        z1 = z1.max(h);
                    }
                }
            }
            Some((frame, radius, b.faces[f.ix()].sense, z0, z1))
        })
        .collect();
    let names = crate::extrude::ExtrudeNames::new("thin");
    let mut out = Vec::new();
    for i in 0..cyls.len() {
        for j in 0..cyls.len() {
            if i == j {
                continue;
            }
            let (fa, ra, conv_a, a0, a1) = cyls[i];
            let (fb, rb, conv_b, b0, b1) = cyls[j];
            if fa.z.cross(fb.z).length() > 1e-9 {
                continue;
            }
            // Heights along a's axis that both faces cover.
            let off = (fb.origin - fa.origin).dot(fa.z);
            let sgn = fa.z.dot(fb.z).signum();
            let (bl, bh) = ((b0 * sgn + off).min(b1 * sgn + off), (b0 * sgn + off).max(b1 * sgn + off));
            let (z0, z1) = (a0.max(bl), a1.min(bh));
            if z1 - z0 < 1e-6 {
                continue;
            }
            let q = fb.origin - fa.origin;
            let cb = fa.x * q.dot(fa.x) + fa.y * q.dot(fa.y);
            let dist = cb.length();
            // The outline wrapping two circles (centres in a's plane), counter-clockwise: its
            // sides touch both, so the hollow left beside it has no sharp horns.
            let hull = |c1: Vec2, r1: f64, c2: Vec2, r2: f64| -> Option<crate::profile::Profile> {
                use crate::profile::{Profile, ProfileLoop, Seg};
                let d = c2 - c1;
                let l = d.length();
                if l <= (r1 - r2).abs() + 1e-6 {
                    return None;
                }
                let e = d / l;
                let n = v2(-e.y, e.x);
                let k = (r1 - r2) / l;
                let s = (1.0 - k * k).max(0.0).sqrt();
                let (m, m2) = (e * k + n * s, e * k - n * s);
                let ang = |v: Vec2| v.y.datan2(v.x);
                let segs = vec![
                    Seg::Line { a: c1 + m2 * r1, b: c2 + m2 * r2, role: "web".into() },
                    Seg::Arc { c: c2, r: r2, a0: ang(m2), sweep: (ang(m) - ang(m2)).rem_euclid(TAU), role: "web".into() },
                    Seg::Line { a: c2 + m * r2, b: c1 + m * r1, role: "web".into() },
                    Seg::Arc { c: c1, r: r1, a0: ang(m), sweep: (ang(m2) - ang(m)).rem_euclid(TAU), role: "web".into() },
                ];
                Some(Profile { outer: ProfileLoop { segs }, holes: vec![] })
            };
            let c2 = v2(cb.dot(fa.x), cb.dot(fa.y));
            let prof = match (conv_a, conv_b) {
                // Two holes (each pair once): the material between them.
                (false, false) if i < j => {
                    let w = dist - ra - rb;
                    if !(w > 1e-6 && w < 2.0 * t - 1e-9) {
                        continue;
                    }
                    hull(v2(0.0, 0.0), ra, c2, rb)
                }
                // a the round outside, b a hole on the same axis: the whole ring between.
                (true, false) if dist <= 1e-6 => {
                    let w = ra - rb;
                    if !(w > 1e-6 && w < 2.0 * t - 1e-9) {
                        continue;
                    }
                    use crate::profile::{Profile, ProfileLoop, Seg};
                    let circle = |r: f64, sweep: f64| ProfileLoop { segs: vec![Seg::Arc { c: v2(0.0, 0.0), r, a0: 0.0, sweep, role: "web".into() }] };
                    Some(Profile { outer: circle(ra + 1.0, TAU), holes: vec![circle(rb, -TAU)] })
                }
                // a the round outside, b a hole inside it near its wall: the strip of
                // material in front of the hole, out past the outside.
                (true, false) => {
                    let w = ra - dist - rb;
                    if !(dist > 1e-6 && w > 1e-6 && w < 2.0 * t - 1e-9) {
                        continue;
                    }
                    let u = c2 / dist;
                    hull(c2, rb, c2 + u * (ra - dist + rb + 1.0), rb)
                }
                _ => continue,
            };
            let Some(prof) = prof else { continue };
            let fr = Frame { origin: fa.origin + fa.z * z0, ..fa };
            let region = crate::extrude::extrude(&fr, &prof, z1 - z0, &names).ok();
            let Some(region) = region else { continue };
            let Ok(r) = boolean(&region, b, BoolOp::Intersect) else { continue };
            if crate::mass::mass_props(&r).volume > 1e-9 {
                out.push(r);
            }
        }
    }
    out
}

/// `r` without what lies on the material side of curved face `g` of `b` (a cylinder, cone or
/// sphere, taken whole): the part of a fin standing out of that face. None where the face is
/// of another kind or the boolean fails.
fn clip_outside_face(r: &Body, b: &Body, g: FaceId) -> Option<Body> {
    use crate::profile::{Profile, ProfileLoop, Seg};
    let (lo, hi) = r.bounds()?;
    let (blo, bhi) = b.bounds()?;
    let big = 2.0 * ((hi - lo).length() + (bhi - blo).length()) + 10.0;
    let mid = (lo + hi) * 0.5;
    let names = crate::revolve::RevolveNames::new("thin");
    let line_profile = |pts: &[(f64, f64)]| {
        let n = pts.len();
        Profile { outer: ProfileLoop { segs: (0..n).map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % n].0, pts[(i + 1) % n].1), role: "s".into() }).collect() }, holes: vec![] }
    };
    let solid = match *b.surface_of(g) {
        Surface::Cylinder { frame, radius } => {
            let h = (mid - frame.origin).dot(frame.z);
            let fr = Frame { origin: frame.origin + frame.z * (h - big), ..frame };
            crate::extrude::extrude(&fr, &crate::profile::Profile::circle(radius, "side"), 2.0 * big, &crate::extrude::ExtrudeNames::new("thin")).ok()?
        }
        Surface::Sphere { frame, radius } => {
            let arc = Seg::Arc { c: v2(0.0, 0.0), r: radius, a0: -PI / 2.0, sweep: PI, role: "s".into() };
            let axis = Seg::Line { a: v2(0.0, radius), b: v2(0.0, -radius), role: "a".into() };
            crate::revolve::revolve(&frame, &Profile { outer: ProfileLoop { segs: vec![arc, axis] }, holes: vec![] }, TAU, &names).ok()?
        }
        Surface::Cone { frame, radius, half_angle } => {
            // From the apex (radius 0) to far past the fin, on the side the face is on.
            let t = half_angle.dtan();
            if t.abs() < 1e-9 {
                return None;
            }
            let h_apex = -radius / t;
            let h = (mid - frame.origin).dot(frame.z);
            let far = if h > h_apex { h + big } else { h - big };
            let r_far = (radius + far * t).abs();
            let prof = line_profile(&[(0.0, h_apex), (r_far, far), (0.0, far)]);
            crate::revolve::revolve(&frame, &prof, TAU, &names).ok()?
        }
        _ => return None,
    };
    // The face's material is inside the solid where its outward normal points out of it.
    let convex = b.faces[g.ix()].sense;
    let op = if convex { BoolOp::Subtract } else { BoolOp::Intersect };
    match boolean(r, &solid, op) {
        Ok(x) => Some(x),
        Err(e) if e.is(crate::FaultKind::Empty) => None,
        Err(_) => None,
    }
}

/// A point on face `f`'s boundary (the middle of its first edge): where to point at it.
fn point_on(b: &Body, f: FaceId) -> Vec3 {
    let l = b.faces[f.ix()].loops[0];
    let e = &b.edges[b.coedges[b.loops[l.ix()].coedges[0].ix()].edge.ix()];
    e.curve.eval((e.t0 + e.t1) / 2.0)
}

/// Faces whose offset by `ds` would turn inside out: their outline (corners and the middles
/// of their edges, moved with the faces) winds the other way round, or shrinks to nothing.
/// Only faces whose edges are all sharp and convex (a chamfer, the top of a rib).
fn collapsing_faces(b: &Body, ds: &[f64]) -> Vec<FaceId> {
    let mut moved: Vec<Option<Surface>> = Vec::with_capacity(b.faces.len());
    for (i, f) in b.faces.iter().enumerate() {
        let s = b.surface_of(FaceId(i as u32));
        moved.push(match s {
            Surface::Spline(_) => None,
            _ => offset_surface(s, if f.sense { ds[i] } else { -ds[i] }).ok(),
        });
    }
    let uses = b.edge_uses();
    let mut out = Vec::new();
    'faces: for (i, face) in b.faces.iter().enumerate() {
        let fid = FaceId(i as u32);
        let Some(fs) = moved[i].clone() else { continue };
        if !matches!(fs, Surface::Plane { .. } | Surface::Cone { .. } | Surface::Cylinder { .. }) {
            continue;
        }
        let old_s = b.surface_of(fid).clone();
        let (mut a_old, mut a_new) = (0.0, 0.0);
        let mut vs: Vec<(f64, f64)> = Vec::new();
        for &l in &face.loops {
            let mut old_pts: Vec<Vec2> = Vec::new();
            let mut new_pts: Vec<Vec2> = Vec::new();
            for &c in &b.loops[l.ix()].coedges {
                let co = &b.coedges[c.ix()];
                let e = co.edge;
                if uses[e.ix()].iter().all(|&x| b.face_of_coedge(x) == fid) {
                    continue; // a seam
                }
                if !crate::blend::edge_is_sharp_outside(b, e) {
                    continue 'faces;
                }
                let Some(&other) = uses[e.ix()].iter().find(|&&x| b.face_of_coedge(x) != fid) else { continue 'faces };
                let of = b.face_of_coedge(other);
                let Some(os) = moved[of.ix()].clone() else { continue 'faces };
                let (t0, t1) = b.coedge_range(c);
                let ed = &b.edges[e.ix()];
                for k in 0..4 {
                    let t = t0 + (t1 - t0) * k as f64 / 4.0;
                    let q = ed.curve.eval(t);
                    let uv = co.pcurve.eval(t);
                    // Moved: on both moved faces, in the edge's normal plane there.
                    let tan = ed.curve.deriv(t).normalized();
                    let mut ss = [(&fs, uv), (&os, other_uv(b, other, t))];
                    let Some((p, _)) = settle_near(q, &mut ss, &[(tan, q)]) else { continue 'faces };
                    old_pts.push(uv);
                    new_pts.push(foot(&old_s, p, uv, 0.5));
                }
            }
            let area = |ps: &[Vec2]| (0..ps.len()).map(|k| ps[k].cross(ps[(k + 1) % ps.len()])).sum::<f64>() / 2.0;
            a_old += area(&old_pts);
            a_new += area(&new_pts);
            let mean = |ps: &[Vec2]| ps.iter().map(|p| p.y).sum::<f64>() / ps.len().max(1) as f64;
            vs.push((mean(&old_pts), mean(&new_pts)));
        }
        // A band round an axis (two loops round it): the loops pass each other.
        if vs.len() == 2 && a_old.abs() < 1e-9 && (vs[1].0 - vs[0].0) * (vs[1].1 - vs[0].1) < 0.0 {
            out.push(fid);
            continue;
        }
        if a_old.abs() > 1e-12 && (a_new / a_old) < 1e-6 {
            out.push(fid);
        }
    }
    out
}

/// (u, v) at edge parameter t of coedge c's pcurve.
fn other_uv(b: &Body, c: crate::topo::CoedgeId, t: f64) -> Vec2 {
    b.coedges[c.ix()].pcurve.eval(t)
}

/// The region between face `f` and the corner its neighbours make when carried on past it
/// (all flat, or round and bulging out): what filling `f` in adds to `b`. Neighbours are
/// the faces meeting it at an edge or a corner, except those in `group` (filled too). None
/// if a neighbour is neither flat nor a round bulging out.
fn fill_corner(b: &Body, f: FaceId, group: &[FaceId]) -> Option<Body> {
    use crate::extrude::{ExtrudeNames, extrude};
    if let Surface::Cone { frame, .. } = *b.surface_of(f) {
        return fill_ring(b, f, &frame);
    }
    let names = ExtrudeNames::new("fill");
    // A box round the face, a little bigger than it.
    let (mut lo, mut hi) = (Vec3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY }, Vec3 { x: f64::NEG_INFINITY, y: f64::NEG_INFINITY, z: f64::NEG_INFINITY });
    let mut nbrs: Vec<FaceId> = Vec::new();
    for &l in &b.faces[f.ix()].loops {
        for &c in &b.loops[l.ix()].coedges {
            let e = b.coedges[c.ix()].edge;
            let ed = &b.edges[e.ix()];
            for k in 0..=8 {
                let p = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 8.0);
                lo = lo.min(p);
                hi = hi.max(p);
            }
            for v in [ed.start, ed.end] {
                let mut uses: Vec<crate::topo::CoedgeId> = b.edges_at(v).iter().flat_map(|&e2| b.coedges_on(e2)).copied().collect();
                uses.sort_unstable();
                for k in uses {
                    let g = b.face_of_coedge(k);
                    if g != f && !group.contains(&g) && !nbrs.contains(&g) {
                        nbrs.push(g);
                    }
                }
            }
        }
    }
    // Within the body's box, near the face.
    let m = (hi - lo).length() * 0.5 + 1e-3;
    let (blo, bhi) = b.bounds()?;
    let (lo, hi) = ((lo - Vec3 { x: m, y: m, z: m }).max(blo), (hi + Vec3 { x: m, y: m, z: m }).min(bhi));
    let size = hi - lo;
    let mut r = extrude(&Frame::WORLD.offset(Vec3 { x: (lo.x + hi.x) / 2.0, y: (lo.y + hi.y) / 2.0, z: lo.z }), &crate::profile::Profile::rect(size.x, size.y), size.z, &names).ok()?;
    let big = 4.0 * size.length();
    for g in nbrs {
        match *b.surface_of(g) {
            Surface::Plane { frame } => {
                // Cut away what is in front of the plane.
                let n = b.face_normal(g, 0.0, 0.0);
                let fr = Frame::from_normal(frame.origin, n);
                let cut = extrude(&fr, &crate::profile::Profile::rect(big, big), big, &names).ok()?;
                r = boolean(&r, &cut, BoolOp::Subtract).ok()?;
            }
            Surface::Cylinder { frame, radius } if b.faces[g.ix()].sense => {
                let fr = Frame { origin: frame.origin - frame.z * big, ..frame };
                let cyl = extrude(&fr, &crate::profile::Profile::circle(radius, "side"), 2.0 * big, &names).ok()?;
                r = boolean(&r, &cyl, BoolOp::Intersect).ok()?;
            }
            _ => return None,
        }
    }
    // Name its faces after the faces they lie on.
    for k in 0..r.faces.len() {
        let s = r.surface_of(FaceId(k as u32)).clone();
        if let Some(g) = (0..b.faces.len() as u32).map(FaceId).find(|&g| b.surface_of(g).same_domain(&s, 1e-7)) {
            r.faces[k].tag = b.faces[g.ix()].tag.clone();
        }
    }
    Some(r)
}

/// For a cone band `f` between a flat face square to its axis and a round face about it (a
/// chamfered rim): the ring between it and the corner they make, revolved.
fn fill_ring(b: &Body, f: FaceId, ax: &Frame) -> Option<Body> {
    // In the half-plane: (distance from the axis, height).
    let mut ends: Vec<(Vec2, Option<f64>, Option<f64>)> = Vec::new(); // (point, plane z, cylinder r)
    for &l in &b.faces[f.ix()].loops {
        for &c in &b.loops[l.ix()].coedges {
            let e = b.coedges[c.ix()].edge;
            let Curve::Circle { frame: cf, radius } = b.edges[e.ix()].curve else { continue };
            if cf.z.cross(ax.z).length() > 1e-9 || (cf.origin - ax.origin).cross(ax.z).length() > 1e-7 {
                return None;
            }
            let z = (cf.origin - ax.origin).dot(ax.z);
            let g = b.edge_faces(e).into_iter().find(|&g| g != f)?;
            let (mut pz, mut cr) = (None, None);
            match *b.surface_of(g) {
                Surface::Plane { frame: pf } if pf.z.cross(ax.z).length() < 1e-9 => pz = Some(z),
                Surface::Cylinder { frame: yf, radius: r } if b.faces[g.ix()].sense && yf.z.cross(ax.z).length() < 1e-9 => cr = Some(r),
                _ => return None,
            }
            ends.push((v2(radius, z), pz, cr));
        }
    }
    if ends.len() != 2 {
        return None;
    }
    let corner = match (ends[0].1.or(ends[1].1), ends[0].2.or(ends[1].2)) {
        (Some(z), Some(r)) if ends[0].1.is_some() != ends[1].1.is_some() => v2(r, z),
        _ => return None,
    };
    let pts = [(ends[0].0, 0.0), (ends[1].0, 0.0), (corner, 0.0)];
    let prof = crate::profile::polygon(&pts).ok()?;
    let fr = Frame::new(ax.origin, ax.z, ax.x);
    let mut r = crate::revolve::revolve(&fr, &prof, std::f64::consts::TAU, &crate::revolve::RevolveNames::new("fill")).ok()?;
    for k in 0..r.faces.len() {
        let s = r.surface_of(FaceId(k as u32)).clone();
        if let Some(g) = (0..b.faces.len() as u32).map(FaceId).find(|&g| b.surface_of(g).same_domain(&s, 1e-7)) {
            r.faces[k].tag = b.faces[g.ix()].tag.clone();
        }
    }
    Some(r)
}

/// `b` with the rounds of radius at most `t` that run right round an outline of a flat face
/// (a box's bottom edges, a hole's mouth) filled back to the sharp edge between that face and the
/// sides, where those stand square on it; and bevels too narrow to have an inside behind walls of
/// `t`. Between the round's two outlines, the one it leaves the
/// face at and the one it meets the sides at, the filling is a ring as deep as the radius: its
/// outer side is the sides themselves carried on, whatever turns the outline makes. None if there
/// is none (rounds of another make are left as they are).
fn square_rims(b: &Body, t: f64) -> Result<Option<Body>, KernelError> {
    // One outline at a time: where three rounds meet in a ball at a corner, the first filling
    // leaves a round along the third edge only.
    let mut out: Option<Body> = None;
    while let Some(tool) = rim_filling(out.as_ref().unwrap_or(b), t)? {
        let mut whole = boolean(out.as_ref().unwrap_or(b), &tool, BoolOp::Union)?;
        for f in &mut whole.faces {
            if f.tag.feature == "fill"
                && let Some(k) = f.merged.iter().position(|m| m.feature != "fill")
            {
                f.tag = f.merged.swap_remove(k);
            }
            f.merged.retain(|m| m.feature != "fill");
        }
        out = Some(whole);
    }
    Ok(out)
}

/// The ring that fills the first such round of `b`.
fn rim_filling(b: &Body, t: f64) -> Result<Option<Body>, KernelError> {
    use crate::extrude::{ExtrudeNames, extrude};
    use crate::profile::{Profile, ProfileLoop, Seg};
    for i in 0..b.faces.len() as u32 {
        let flat = FaceId(i);
        if !matches!(b.surface_of(flat), Surface::Plane { .. }) {
            continue;
        }
        let n = b.face_normal(flat, 0.0, 0.0);
        for (k, &l) in b.faces[flat.ix()].loops.iter().enumerate() {
            let rim: Vec<crate::topo::EdgeId> = b.loops[l.ix()].coedges.iter().map(|c| b.coedges[c.ix()].edge).collect();
            let Some((r, mut across)) = blended_rim(b, flat, n, &rim, t) else { continue };
            // The ring stands the way the round sides do, for a boolean to know its sides for
            // theirs.
            let p = b.vertices[b.edges[rim[0].ix()].start.ix()].point;
            let way = across.iter().flat_map(|&e| b.edge_faces(e)).find_map(|g| match *b.surface_of(g) {
                Surface::Cylinder { frame, .. } if (frame.z.dot(n).abs() - 1.0).abs() < 1e-9 => Some(frame),
                _ => None,
            });
            let fr = match way {
                Some(f) => Frame { origin: f.origin + f.z * ((p - f.origin).dot(f.z) - if f.z.dot(n) > 0.0 { r } else { 0.0 }), ..f },
                None => Frame::from_normal(p - n * r, n),
            };
            let seg = |e: crate::topo::EdgeId| -> Option<Seg> {
                let ed = &b.edges[e.ix()];
                let flat2 = |p: Vec3| {
                    let q = fr.to_local(p);
                    v2(q.x, q.y)
                };
                match ed.curve {
                    Curve::Line { .. } => Some(Seg::Line { a: flat2(ed.curve.eval(ed.t0)), b: flat2(ed.curve.eval(ed.t1)), role: "side".into() }),
                    Curve::Circle { frame: cf, radius } if (cf.z.dot(fr.z).abs() - 1.0).abs() < 1e-9 => {
                        let c = flat2(cf.origin);
                        let a = flat2(ed.curve.eval(ed.t0)) - c;
                        Some(Seg::Arc { c, r: radius, a0: a.y.datan2(a.x), sweep: (ed.t1 - ed.t0) * cf.z.dot(fr.z).signum(), role: "side".into() })
                    }
                    _ => None,
                }
            };
            let outline = |es: &mut Vec<crate::topo::EdgeId>| -> Option<ProfileLoop> {
                // End to end, each turned to run on from the last.
                let mut segs: Vec<Seg> = Vec::new();
                while !es.is_empty() {
                    let next = match segs.last() {
                        None => seg(es.remove(0))?,
                        Some(s) => {
                            let at = s.end();
                            let k = es.iter().position(|&e| seg(e).is_some_and(|s| s.start().distance(at) < 1e-6 || s.end().distance(at) < 1e-6))?;
                            let s = seg(es.remove(k))?;
                            if s.start().distance(at) < 1e-6 { s } else { s.reversed() }
                        }
                    };
                    segs.push(next);
                }
                (segs.first()?.start().distance(segs.last()?.end()) < 1e-6).then_some(ProfileLoop { segs })
            };
            let (Some(on_flat), Some(on_sides)) = (outline(&mut rim.clone()), outline(&mut across)) else { continue };
            let (outer, hole) = if k == 0 { (on_sides, on_flat) } else { (on_flat, on_sides) };
            let mut tool = extrude(&fr, &Profile { outer, holes: vec![hole] }.normalized(), r, &ExtrudeNames::new("fill"))?;
            for k in 0..tool.faces.len() {
                let s = tool.surface_of(FaceId(k as u32)).clone();
                if let Some(g) = (0..b.faces.len() as u32).map(FaceId).find(|&g| b.surface_of(g).same_domain(&s, 1e-7)) {
                    // (A round side keeps a feature of its own: a boolean joins two pieces of one
                    // cylinder a turn apart only where they are of two features.)
                    if !matches!(s, Surface::Cylinder { .. }) {
                        tool.faces[k].tag = b.faces[g.ix()].tag.clone();
                    }
                }
            }
            return Ok(Some(tool));
        }
    }
    Ok(None)
}

/// Where every face beyond the outline `rim` of the flat face `flat` (looking along `n`) is a
/// round of one radius bulging out, or a bevel of one slope and size, running into sides that
/// stand square on that face, and walls of `t` leave it no inside: how deep it goes, and the
/// edges where it meets the sides.
fn blended_rim(b: &Body, flat: FaceId, n: Vec3, rim: &[crate::topo::EdgeId], t: f64) -> Option<(f64, Vec<crate::topo::EdgeId>)> {
    let at = b.vertices[b.edges[rim.first()?.ix()].start.ix()].point;
    let below = |p: Vec3| (at - p).dot(n);
    // A face's depth, and the turn from the flat face to it (none for a round).
    let blend = |g: FaceId| -> Option<(f64, f64)> {
        let deepest = || {
            let es = b.faces[g.ix()].loops.iter().flat_map(|l| &b.loops[l.ix()].coedges).map(|c| &b.edges[b.coedges[c.ix()].edge.ix()]);
            es.flat_map(|ed| [ed.t0, ed.t1].map(|x| below(ed.curve.eval(x)))).fold(0.0, f64::max)
        };
        match *b.surface_of(g) {
            Surface::Cylinder { frame, radius } if b.faces[g.ix()].sense && frame.z.dot(n).abs() < 1e-9 => Some((radius, 0.0)),
            Surface::Torus { frame, minor, .. } if b.faces[g.ix()].sense && (frame.z.dot(n).abs() - 1.0).abs() < 1e-9 => Some((minor, 0.0)),
            Surface::Sphere { radius, .. } if b.faces[g.ix()].sense => Some((radius, 0.0)),
            Surface::Plane { .. } => Some((deepest(), b.face_normal(g, 0.0, 0.0).dot(n).clamp(-1.0, 1.0).dacos())),
            Surface::Cone { frame, .. } if (frame.z.dot(n).abs() - 1.0).abs() < 1e-9 => {
                let uv = b.surface_of(g).project(point_on(b, g));
                Some((deepest(), b.face_normal(g, uv.x, uv.y).dot(n).clamp(-1.0, 1.0).dacos()))
            }
            _ => None,
        }
    };
    let mut todo: Vec<FaceId> = rim.iter().map(|&e| b.edge_faces(e).into_iter().find(|&g| g != flat)).collect::<Option<_>>()?;
    let (depth, turn) = blend(*todo.first()?)?;
    let vanishes = if turn == 0.0 {
        depth <= t + 1e-3
    } else {
        // (A bevel's inside is narrower by what the walls take at its two edges.)
        let quarter = std::f64::consts::FRAC_PI_2;
        turn > 0.05 && turn < quarter - 0.05 && depth / turn.dsin() <= t * ((0.5 * turn).dtan() + (0.5 * (quarter - turn)).dtan()) + 1e-3
    };
    if !vanishes {
        return None;
    }
    let mut seen: Vec<FaceId> = Vec::new();
    let mut across = Vec::new();
    // (A corner of the outline that is sharp on the flat face has a ball's piece at it, which
    // meets that face in a point: found from the pieces beside it.)
    while let Some(g) = todo.pop() {
        if seen.contains(&g) {
            continue;
        }
        let (d, a) = blend(g)?;
        if (d - depth).abs() > 1e-7 || (a - turn).abs() > 1e-9 {
            return None;
        }
        seen.push(g);
        for &l in &b.faces[g.ix()].loops {
            for &c in &b.loops[l.ix()].coedges {
                let e = b.coedges[c.ix()].edge;
                if rim.contains(&e) {
                    continue;
                }
                let ed = &b.edges[e.ix()];
                let mid = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
                let Some(other) = b.edge_faces(e).into_iter().find(|&x| x != g) else { continue };
                if [ed.curve.eval(ed.t0), mid, ed.curve.eval(ed.t1)].iter().all(|&p| (below(p) - depth).abs() < 1e-6) {
                    // Where it meets a side.
                    let square = match b.surface_of(other) {
                        Surface::Plane { .. } => true,
                        Surface::Cylinder { frame, .. } => (frame.z.dot(n).abs() - 1.0).abs() < 1e-9,
                        _ => false,
                    };
                    let uv = b.surface_of(other).project(mid);
                    if !square || b.face_normal(other, uv.x, uv.y).dot(n).abs() > 1e-9 {
                        return None;
                    }
                    across.push(e);
                } else {
                    // Between two pieces of it.
                    todo.push(other);
                }
            }
        }
    }
    Some((depth, across))
}

/// `b` with each convex round face of radius at most `t` (a rounded corner the walls of a
/// shell `t` thick would swallow) filled back to the sharp corner between its two flat
/// neighbours. None if there is none. Rounds ending anywhere but on flat caps square to them
/// are refused.
fn sharpen(b: &Body, t: f64, open: &[FaceId]) -> Result<Option<Body>, KernelError> {
    use crate::extrude::{ExtrudeNames, extrude};
    use crate::profile::{Profile, ProfileLoop, Seg};
    let squared = square_rims(b, t)?;
    let still: Vec<FaceId> = squared.as_ref().map_or_else(|| open.to_vec(), |s| (0..s.faces.len() as u32).map(FaceId).filter(|f| open.iter().any(|o| b.faces[o.ix()].tag == s.faces[f.ix()].tag)).collect());
    let (b, open) = (squared.as_ref().unwrap_or(b), &still);
    let mut tools: Vec<Body> = Vec::new();
    for (i, f) in b.faces.iter().enumerate() {
        let fid = FaceId(i as u32);
        if open.contains(&fid) {
            continue;
        }
        let Surface::Cylinder { frame, radius } = *b.surface_of(fid) else { continue };
        if !f.sense || radius > t + 1e-3 {
            continue;
        }
        let refuse = || {
            KernelError::new(format!(
                "the walls ({} mm) are as thick as a rounded edge or more (radius {} mm, {}), and that rounding does not run between two flat faces, so the sharp inside corner cannot be made yet",
                mm(t),
                mm(radius),
                f.tag
            ))
            .hint(format!("make the walls thinner than {} mm, or the rounding bigger than the walls", mm(radius)))
        };
        // Its two flat neighbours along its length, and its extent along the axis.
        let mut flats: Vec<(FaceId, Vec3)> = Vec::new();
        let (mut z0, mut z1) = (f64::INFINITY, f64::NEG_INFINITY);
        for &l in &f.loops {
            for &c in &b.loops[l.ix()].coedges {
                let e = b.coedges[c.ix()].edge;
                let ed = &b.edges[e.ix()];
                for p in [ed.curve.eval(ed.t0), ed.curve.eval(ed.t1)] {
                    let h = (p - frame.origin).dot(frame.z);
                    z0 = z0.min(h);
                    z1 = z1.max(h);
                }
                let other = b.edge_faces(e).into_iter().find(|&g| g != fid).ok_or_else(refuse)?;
                match (ed.curve.clone(), b.surface_of(other)) {
                    (Curve::Line { dir, .. }, Surface::Plane { .. }) if dir.cross(frame.z).length() < 1e-9 => {
                        let n = b.face_normal(other, 0.0, 0.0);
                        if n.dot(frame.z).abs() > 1e-9 {
                            return Err(refuse());
                        }
                        if !flats.iter().any(|(g, _)| *g == other) {
                            flats.push((other, n));
                        }
                    }
                    // (The round carried on, as a filled corner leaves it: each piece is filled.)
                    (Curve::Circle { .. }, s @ Surface::Cylinder { .. }) if s.same_domain(b.surface_of(fid), 1e-7) => {}
                    (Curve::Circle { .. }, Surface::Plane { .. }) => {
                        let n = b.face_normal(other, 0.0, 0.0);
                        if n.cross(frame.z).length() > 1e-9 {
                            return Err(refuse());
                        }
                    }
                    _ => return Err(refuse()),
                }
            }
        }
        if flats.len() != 2 {
            return Err(refuse());
        }
        let (na, nb) = (flats[0].1, flats[1].1);
        let cosab = na.dot(nb);
        if cosab < -1.0 + 1e-6 {
            return Err(refuse());
        }
        // Section frame: z along the axis, from the round's low end.
        let x = na;
        let y = frame.z.cross(x);
        let fr = Frame { origin: frame.origin + frame.z * z0, x, y, z: frame.z };
        let nb2 = v2(nb.dot(x), nb.dot(y));
        let (ta, tb) = (v2(radius, 0.0), nb2 * radius);
        let corner = (v2(1.0, 0.0) + nb2) * (radius / (1.0 + cosab));
        let a1 = nb2.y.datan2(nb2.x);
        let segs = vec![
            Seg::Line { a: corner, b: ta, role: "a".into() },
            Seg::Arc { c: v2(0.0, 0.0), r: radius, a0: 0.0, sweep: a1, role: "round".into() },
            Seg::Line { a: tb, b: corner, role: "b".into() },
        ];
        let mut prof = Profile { outer: ProfileLoop { segs }, holes: vec![] };
        if a1 < 0.0 {
            // Keep the loop counter-clockwise.
            prof = Profile {
                outer: ProfileLoop {
                    segs: vec![
                        Seg::Line { a: corner, b: tb, role: "b".into() },
                        Seg::Arc { c: v2(0.0, 0.0), r: radius, a0: a1, sweep: -a1, role: "round".into() },
                        Seg::Line { a: ta, b: corner, role: "a".into() },
                    ],
                },
                holes: vec![],
            };
        }
        let mut tool = extrude(&fr, &prof, z1 - z0, &ExtrudeNames::new("fill"))?;
        // Name the filler's faces after the faces they lie on, so merges keep the names.
        for k in 0..tool.faces.len() {
            let s = tool.surface_of(FaceId(k as u32)).clone();
            if let Some(g) = (0..b.faces.len() as u32).map(FaceId).find(|&g| b.surface_of(g).same_domain(&s, 1e-7)) {
                tool.faces[k].tag = b.faces[g.ix()].tag.clone();
            }
        }
        tools.push(tool);
    }
    if tools.is_empty() {
        return Ok(squared);
    }
    let mut out = b.clone();
    for tool in tools {
        out = boolean(&out, &tool, BoolOp::Union)?;
    }
    Ok(Some(out))
}

// ---------------------------------------------------------------------------------------
// Offsets of spline surfaces

/// How far a fitted offset surface may stray from the true offset (mm).
pub const OFFSET_TOL: f64 = 1e-6;

/// Why the offset of a spline surface could not be made.
#[derive(Clone, Debug, PartialEq)]
pub enum SplineOffsetError {
    /// The offset folds over itself near `at`: the distance is as large as the surface's
    /// radius of curvature there (`radius`).
    Fold { at: Vec3, radius: f64 },
    /// The surface pinches to a point near `at` (its normal is undefined there).
    Pinch { at: Vec3 },
    /// Too finely curved to fit within the tolerance.
    TooFine,
    /// The surface carried on past its edges (to meet its neighbours) folds or pinches.
    Past([bool; 4]),
}

/// The true offset S + d N at (u, v), its first derivatives, and how much it stretches
/// area relative to S (the product of 1 - d k over the principal curvatures k: 0 or less
/// where the offset folds).
fn true_offset(sp: &ploceus_geom::SplineSurface, u: f64, v: f64, d: f64) -> Option<(Vec3, Vec3, Vec3, f64)> {
    true_offset_at(sp, u, v, d).or_else(|| {
        // A pole (a side shrunk to a point, as at the top of a sphere): its limit, from a
        // hair inside.
        let ((ua, ub), (va, vb)) = (sp.domain_u(), sp.domain_v());
        let (hu, hv) = (1e-6 * (ub - ua), 1e-6 * (vb - va));
        let u2 = if u - ua < ub - u { u + hu } else { u - hu };
        let v2 = if v - va < vb - v { v + hv } else { v - hv };
        let (u2, v2) = if true_offset_at(sp, u, v2, d).is_some() { (u, v2) } else { (u2, v) };
        let (q, ou, ov, jac) = true_offset_at(sp, u2, v2, d)?;
        // (The pole moves as the points round it do.)
        Some((sp.eval(u, v) + (q - sp.eval(u2, v2)), ou, ov, jac))
    })
}

fn true_offset_at(sp: &ploceus_geom::SplineSurface, u: f64, v: f64, d: f64) -> Option<(Vec3, Vec3, Vec3, f64)> {
    let dd = sp.derivs(u, v);
    let (su, sv) = (dd[1][0], dd[0][1]);
    let n = su.cross(sv);
    let ln = n.length();
    let (lu, lv) = (su.length(), sv.length());
    if !(ln > 1e-12 * (lu * lv).max(1e-300)) || lu < 1e-9 * lv || lv < 1e-9 * lu {
        return None;
    }
    let nn = n * (1.0 / ln);
    let nu = dd[2][0].cross(sv) + su.cross(dd[1][1]);
    let nv = dd[1][1].cross(sv) + su.cross(dd[0][2]);
    let dnu = (nu - nn * nn.dot(nu)) * (1.0 / ln);
    let dnv = (nv - nn * nn.dot(nv)) * (1.0 / ln);
    let (ou, ov) = (su + dnu * d, sv + dnv * d);
    let jac = ou.cross(ov).dot(nn) / ln;
    Some((dd[0][0] + nn * d, ou, ov, jac))
}

/// The smallest radius of curvature of `sp` at (u, v), on the side its normal points away
/// from (`convex`: bending away from the natural normal, like a ball's outside) or toward.
fn bend_radius(sp: &ploceus_geom::SplineSurface, u: f64, v: f64, convex: bool) -> f64 {
    let dd = sp.derivs(u, v);
    let (su, sv) = (dd[1][0], dd[0][1]);
    let Some(n) = su.cross(sv).try_normalized() else { return 0.0 };
    let (e, f, g) = (su.dot(su), su.dot(sv), sv.dot(sv));
    let (l, m, nn) = (dd[2][0].dot(n), dd[1][1].dot(n), dd[0][2].dot(n));
    let den = e * g - f * f;
    if den <= 0.0 {
        return 0.0;
    }
    let k = (l * nn - m * m) / den;
    let h = (e * nn - 2.0 * f * m + g * l) / (2.0 * den);
    let s = (h * h - k).max(0.0).sqrt();
    let kk = if convex { -(h - s) } else { h + s };
    if kk > 1e-12 { 1.0 / kk } else { f64::INFINITY }
}

/// Interpolation along one parameter: nodes `xs` (increasing), `brk[k]` where the data may
/// turn a corner (an interior node where the source's curvature or speed jumps). Each run
/// between corners gets its own clamped B-spline of degree `p` through its nodes (knots by
/// averaging, The NURBS Book 9.8); runs join at the corners with the knot repeated p times.
struct Interp {
    p: usize,
    knots: Vec<f64>,
    /// Per run: first node, last node, LU of its collocation matrix.
    runs: Vec<(usize, usize, Lu)>,
    nctrl: usize,
}

/// LU factors (partial pivoting) of a square matrix whose rows are zero but for a few entries
/// in a row: each row holds only from its first entry to its last. (An edge fitted at thousands
/// of points has as many rows: all of them whole would be gigabytes.)
struct Lu {
    a: Vec<Row>,
    piv: Vec<usize>,
}

/// The entries of a row from column `lo` on; zero before and after them.
struct Row {
    lo: usize,
    v: Vec<f64>,
}

impl Row {
    fn at(&self, c: usize) -> f64 {
        if c < self.lo { 0.0 } else { self.v.get(c - self.lo).copied().unwrap_or(0.0) }
    }
}

impl Lu {
    fn new(mut a: Vec<Row>) -> Option<Lu> {
        let n = a.len();
        let mut piv: Vec<usize> = (0..n).collect();
        // How far under the diagonal a row can begin.
        let under = a.iter().enumerate().map(|(k, r)| k.saturating_sub(r.lo)).max().unwrap_or(0);
        for c in 0..n {
            let end = (c + under + 1).min(n);
            let r = (c..end).max_by(|&x, &y| a[x].at(c).abs().total_cmp(&a[y].at(c).abs()))?;
            if a[r].at(c).abs() < 1e-14 {
                return None;
            }
            a.swap(c, r);
            piv.swap(c, r);
            let (top, rest) = a.split_at_mut(c + 1);
            let by = &top[c];
            let (lead, tail) = (by.at(c), &by.v[c + 1 - by.lo..]);
            for row in &mut rest[..end - c - 1] {
                let f = row.at(c) / lead;
                if f == 0.0 {
                    continue;
                }
                let k = c - row.lo;
                if row.v.len() < k + 1 + tail.len() {
                    row.v.resize(k + 1 + tail.len(), 0.0);
                }
                row.v[k] = f;
                for (x, y) in row.v[k + 1..].iter_mut().zip(tail) {
                    *x -= f * y;
                }
            }
        }
        Some(Lu { a, piv })
    }
    fn solve(&self, b: &[Vec3]) -> Vec<Vec3> {
        let mut y: Vec<Vec3> = self.piv.iter().map(|&i| b[i]).collect();
        for (i, r) in self.a.iter().enumerate() {
            for j in r.lo..i.min(r.lo + r.v.len()) {
                y[i] = y[i] - y[j] * r.v[j - r.lo];
            }
        }
        for (i, r) in self.a.iter().enumerate().rev() {
            for j in i + 1..r.lo + r.v.len() {
                y[i] = y[i] - y[j] * r.v[j - r.lo];
            }
            y[i] = y[i] * (1.0 / r.at(i));
        }
        y
    }
}

impl Interp {
    fn new(xs: &[f64], brk: &[bool], pmax: usize) -> Option<Interp> {
        let mut cuts = vec![0];
        for k in 1..xs.len() - 1 {
            if brk[k] {
                cuts.push(k);
            }
        }
        cuts.push(xs.len() - 1);
        let p = cuts.windows(2).map(|w| w[1] - w[0]).min()?.min(pmax).max(1);
        let mut knots = vec![xs[0]; p + 1];
        let mut runs = Vec::new();
        let mut nctrl = 1;
        for (g, w) in cuts.windows(2).enumerate() {
            let (s, e) = (w[0], w[1]);
            let n = e - s;
            let mut local = vec![xs[s]; p + 1];
            let mut interior = Vec::new();
            for j in 1..=n - p {
                interior.push((j..j + p).map(|i| xs[s + i]).sum::<f64>() / p as f64);
            }
            local.extend(&interior);
            local.extend(std::iter::repeat_n(xs[e], p + 1));
            let a = (0..=n)
                .map(|k| {
                    let t = xs[s + k];
                    let span = ploceus_geom::nurbs::find_span(p, &local, n + 1, t);
                    let bs = ploceus_geom::nurbs::ders_basis(span, t, p, 0, &local);
                    Row { lo: span - p, v: bs[0][..=p].to_vec() }
                })
                .collect();
            runs.push((s, e, Lu::new(a)?));
            knots.extend(interior);
            knots.extend(std::iter::repeat_n(xs[e], if g + 2 < cuts.len() { p } else { p + 1 }));
            nctrl += n;
        }
        Some(Interp { p, knots, runs, nctrl })
    }

    /// Control points of the spline through `vals` (one per node).
    fn ctrl(&self, vals: &[Vec3]) -> Vec<Vec3> {
        let mut out = Vec::with_capacity(self.nctrl);
        for (g, (s, e, lu)) in self.runs.iter().enumerate() {
            let c = lu.solve(&vals[*s..=*e]);
            out.extend(if g == 0 { &c[..] } else { &c[1..] });
        }
        out
    }
}

/// The runs of a fit meet at their nodes, each with its own direction and speed there, a hair off
/// the others' (the fit's error). Where one for both moves a control point by no more than `tol`,
/// they get it, so that the join is as smooth as what it follows: a round rolls along such a face,
/// and cannot sit square on a line where it turns, however little. `q` is one line of the fit's
/// control points, `joins` the nodes where runs meet (their control points have the same numbers),
/// `closed` where its ends meet too. The intervals beside a join that all but agrees and is still
/// too far off for that are marked in `bad`: finer nodes there bring its sides together.
fn ease_joins(ip: &Interp, q: &mut dyn FnMut(usize, Option<Vec3>) -> Vec3, joins: &[usize], closed: bool, tol: f64, bad: &mut [bool]) {
    let (n, p, u) = (ip.nctrl, ip.p, &ip.knots);
    if p < 3 {
        return;
    }
    let ends = (closed && n > 2).then(|| (n - 2, 0, 1, u[n] - u[n - 1], u[p + 1] - u[p]));
    for (before, at, after, h0, h1) in joins.iter().filter(|&&k| k > 0 && k + 1 < n).map(|&k| (k - 1, k, k + 1, u[k + 1] - u[k], u[k + p + 1] - u[k + p])).chain(ends) {
        let (o, x0, x1) = (q(at, None), q(before, None), q(after, None));
        let (a, c) = (o - x0, x1 - o);
        let (la, lc) = (a.length(), c.length());
        if la < 1e-9 || lc < 1e-9 || h0 <= 0.0 || h1 <= 0.0 {
            continue;
        }
        // One speed too, where there is one; else (it jumps with the curvature) one direction.
        let v = (a / h0 + c / h1) * 0.5;
        let d = (a / la + c / lc).try_normalized().unwrap_or(a / la);
        let moved = [(o - v * h0, o + v * h1), (o - d * la, o + d * lc)];
        if let Some((y0, y1)) = moved.into_iter().find(|(y0, y1)| y0.distance(x0).max(y1.distance(x1)) <= tol) {
            q(before, Some(y0));
            q(after, Some(y1));
        } else if (a / la - c / lc).length() < 1e-3 {
            bad[before] = true;
            bad[at] = true;
        }
    }
}

/// How far a fitted face's slant may differ on the two sides of a join (rad) and count as one.
const KINK: f64 = 3e-9;

/// Rounds of finer nodes a fit is given for its joins' sake alone.
const JOIN_ROUNDS: usize = 6;

/// Split each marked interval at its middle, and its neighbours too where they would
/// otherwise be more than twice as long (interpolation wants gently graded nodes).
fn refine(xs: &mut Vec<f64>, brk: &mut Vec<bool>, bad: &[bool]) {
    let mut bad = bad.to_vec();
    loop {
        let len = |k: usize, b: &[bool]| (xs[k + 1] - xs[k]) * if b[k] { 0.5 } else { 1.0 };
        let mut more = false;
        for k in 0..bad.len() {
            if bad[k] {
                continue;
            }
            let l = len(k, &bad);
            let near = [k.checked_sub(1), (k + 1 < bad.len()).then_some(k + 1)];
            if near.iter().flatten().any(|&j| l > 2.01 * len(j, &bad)) {
                bad[k] = true;
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    let mut nx = vec![xs[0]];
    let mut nb = vec![brk[0]];
    for k in 0..bad.len() {
        if bad[k] {
            nx.push((xs[k] + xs[k + 1]) / 2.0);
            nb.push(false);
        }
        nx.push(xs[k + 1]);
        nb.push(brk[k + 1]);
    }
    *xs = nx;
    *brk = nb;
}

/// Nodes from `lo` to `hi` through `a`, the corners `brk` and `b`, each run split into `per`.
fn nodes(lo: f64, hi: f64, a: f64, b: f64, brk: Vec<f64>, per: usize) -> (Vec<f64>, Vec<bool>) {
    let mut pts: Vec<(f64, bool)> = vec![(lo, false)];
    if a > lo + 1e-12 {
        pts.push((a, false));
    }
    pts.extend(brk.into_iter().map(|k| (k, true)));
    if b < hi - 1e-12 {
        pts.push((b, false));
    }
    pts.push((hi, false));
    let mut out = vec![pts[0]];
    for w in pts.windows(2) {
        for j in 1..per {
            out.push((w[0].0 + (w[1].0 - w[0].0) * j as f64 / per as f64, false));
        }
        out.push(w[1]);
    }
    (out.iter().map(|p| p.0).collect(), out.iter().map(|p| p.1).collect())
}

/// A non-rational B-spline (degree 5 each way) within `tol` of the offset of `sp` by `d`
/// along its natural normal, with the same parameterisation (the offset of the point at
/// (u, v) is at (u, v)), over the domain carried on past each open side by `ext` (u start,
/// u end, v start, v end). It interpolates the true offset on a grid of nodes that includes
/// the surface's own knots (where its curvature may jump, the fit may turn a corner), the
/// nodes refined until the fit holds at the middle of every cell and cell side.
pub fn offset_spline(sp: &ploceus_geom::SplineSurface, d: f64, ext: [f64; 4], tol: f64) -> Result<ploceus_geom::SplineSurface, SplineOffsetError> {
    use std::collections::HashMap;
    let (ua, ub) = sp.domain_u();
    let (va, vb) = sp.domain_v();
    let (u0, u1) = if sp.closed_u { (ua, ub) } else { (ua - ext[0], ub + ext[1]) };
    let (v0, v1) = if sp.closed_v { (va, vb) } else { (va - ext[2], vb + ext[3]) };
    let (mut us, mut ubrk) = nodes(u0, u1, ua, ub, sp.breaks(true, ua, ub), 5);
    let (mut vs, mut vbrk) = nodes(v0, v1, va, vb, sp.breaks(false, va, vb), 5);
    let inside = |u: f64, v: f64| u >= ua - 1e-12 && u <= ub + 1e-12 && v >= va - 1e-12 && v <= vb + 1e-12;
    let mut pts: HashMap<(u64, u64), Vec3> = HashMap::new();
    // The true offset at (u, v), refusing where it folds or pinches.
    let mut at = |u: f64, v: f64| -> Result<Vec3, SplineOffsetError> {
        let key = (u.to_bits(), v.to_bits());
        if let Some(p) = pts.get(&key) {
            return Ok(*p);
        }
        let p = match true_offset(sp, u, v, d) {
            Some((p, _, _, jac)) if jac >= 0.02 => p,
            Some(_) if inside(u, v) => return Err(SplineOffsetError::Fold { at: sp.eval(u, v), radius: bend_radius(sp, u, v, d < 0.0) }),
            None if inside(u, v) => return Err(SplineOffsetError::Pinch { at: sp.eval(u, v) }),
            _ => {
                // Which side it is carried on too far past: one side alone where it folds just as
                // much straight across from there, both at a corner that only folds past both.
                let past = [u < ua - 1e-12, u > ub + 1e-12, v < va - 1e-12, v > vb + 1e-12];
                let folds = |u: f64, v: f64| !matches!(true_offset(sp, u, v, d), Some((_, _, _, jac)) if jac >= 0.02);
                let (by_u, by_v) = (folds(u, v.clamp(va, vb)), folds(u.clamp(ua, ub), v));
                let both = by_u == by_v;
                return Err(SplineOffsetError::Past([past[0] && (by_u || both), past[1] && (by_u || both), past[2] && (by_v || both), past[3] && (by_v || both)]));
            }
        };
        pts.insert(key, p);
        Ok(p)
    };
    let mut prev_err = f64::INFINITY;
    for round in 0..14 {
        if us.len() * vs.len() > 250_000 {
            return Err(SplineOffsetError::TooFine);
        }
        let (Some(iu), Some(iv)) = (Interp::new(&us, &ubrk, 5), Interp::new(&vs, &vbrk, 5)) else { return Err(SplineOffsetError::TooFine) };
        // Through the rows (along u) at each v node, then down the columns.
        let mut rows: Vec<Vec<Vec3>> = Vec::with_capacity(vs.len());
        for &v in &vs {
            let vals: Vec<Vec3> = us.iter().map(|&u| at(u, v)).collect::<Result<_, _>>()?;
            rows.push(iu.ctrl(&vals));
        }
        let mut ctrl = vec![Vec3::ZERO; iu.nctrl * iv.nctrl];
        for i in 0..iu.nctrl {
            let col: Vec<Vec3> = rows.iter().map(|r| r[i]).collect();
            for (j, c) in iv.ctrl(&col).into_iter().enumerate() {
                ctrl[i * iv.nctrl + j] = c;
            }
        }
        let joins = |brk: &[bool]| -> Vec<usize> { (0..brk.len()).filter(|&k| brk[k]).collect() };
        let (ju, jv) = (joins(&ubrk), joins(&vbrk));
        let (mut rough_u, mut rough_v) = (vec![false; us.len() - 1], vec![false; vs.len() - 1]);
        for (long, ip, nj, closed, rough) in [(true, &iu, &ju, sp.closed_u, &mut rough_u), (false, &iv, &jv, sp.closed_v, &mut rough_v)] {
            for l in 0..if long { iv.nctrl } else { iu.nctrl } {
                let at = |k: usize| if long { k * iv.nctrl + l } else { l * iv.nctrl + k };
                let mut q = |k: usize, to: Option<Vec3>| {
                    if let Some(x) = to {
                        ctrl[at(k)] = x;
                    }
                    ctrl[at(k)]
                };
                ease_joins(ip, &mut q, nj, closed, tol, rough);
            }
        }
        let fit = ploceus_geom::SplineSurface::new(iu.p, iv.p, iu.knots.clone(), iv.knots.clone(), iu.nctrl, iv.nctrl, ctrl, Vec::new(), sp.closed_u, sp.closed_v, tol);
        let mut bad_u = vec![false; us.len() - 1];
        let mut bad_v = vec![false; vs.len() - 1];
        let mut any = false;
        let mut max_err = 0.0f64;
        let mut max_at = (0.0f64, 0.0f64);
        let mut off = |u: f64, v: f64| -> Result<bool, SplineOffsetError> {
            let e = fit.eval(u, v).distance(at(u, v)?);
            if e > max_err {
                max_err = e;
                max_at = (u, v);
            }
            Ok(e > tol)
        };
        for i in 0..us.len() - 1 {
            let um = (us[i] + us[i + 1]) / 2.0;
            for j in 0..vs.len() - 1 {
                let vm = (vs[j] + vs[j + 1]) / 2.0;
                let eu = off(um, vs[j])? || (j + 2 == vs.len() && off(um, vs[j + 1])?);
                let ev = off(us[i], vm)? || (i + 2 == us.len() && off(us[i + 1], vm)?);
                let ec = off(um, vm)?;
                bad_u[i] |= eu || (ec && !ev);
                bad_v[j] |= ev || (ec && !eu);
                any |= eu || ev || ec;
            }
        }
        if std::env::var_os("PLOCEUS_OFFSET_DEBUG").is_some() {
            eprintln!("offset fit round {round}: {} x {} nodes, bad {} u {} v, max_err {:.3e} at ({:.4}, {:.4})", us.len(), vs.len(), bad_u.iter().filter(|b| **b).count(), bad_v.iter().filter(|b| **b).count(), max_err, max_at.0, max_at.1);
        }
        // Lines across a join may turn there where the surface does not (a square run into a circle):
        // then its own slant on either side tells, and finer nodes bring those together.
        if round < JOIN_ROUNDS {
            let sf = Surface::Spline(std::sync::Arc::new(fit.clone()));
            let kinked = |a: Vec2, b: Vec2| (KINK..1e-3).contains(&(sf.normal(a.x, a.y) - sf.normal(b.x, b.y)).length());
            let (hu, hv) = (1e-9 * (ub - ua), 1e-9 * (vb - va));
            for k in (1..us.len() - 1).filter(|&k| ubrk[k]) {
                if vs.windows(2).map(|w| (w[0] + w[1]) / 2.0).any(|v| kinked(v2(us[k] - hu, v), v2(us[k] + hu, v))) {
                    (rough_u[k - 1], rough_u[k]) = (true, true);
                }
            }
            for k in (1..vs.len() - 1).filter(|&k| vbrk[k]) {
                if us.windows(2).map(|w| (w[0] + w[1]) / 2.0).any(|u| kinked(v2(u, vs[k] - hv), v2(u, vs[k] + hv))) {
                    (rough_v[k - 1], rough_v[k]) = (true, true);
                }
            }
        }
        let rough = round < JOIN_ROUNDS && (rough_u.contains(&true) || rough_v.contains(&true));
        if !any && !rough {
            return Ok(fit);
        }
        if rough {
            bad_u.iter_mut().zip(&rough_u).chain(bad_v.iter_mut().zip(&rough_v)).for_each(|(b, r)| *b |= r);
        }
        // If error stops shrinking across rounds (e.g., a tiny G1 normal jump at a loft knot),
        // stop refining instead of looping to 250k nodes.
        if any && round >= 3 && max_err > 0.95 * prev_err {
            // (Worst where it is carried on past its end, near where it turns back on itself: it
            // is only carried too far there.)
            let past = [max_at.0 < ua - 1e-12, max_at.0 > ub + 1e-12, max_at.1 < va - 1e-12, max_at.1 > vb + 1e-12];
            return Err(if past.contains(&true) && max_err > 1e-3 { SplineOffsetError::Past(past) } else { SplineOffsetError::TooFine });
        }
        prev_err = max_err;
        refine(&mut us, &mut ubrk, &bad_u);
        refine(&mut vs, &mut vbrk, &bad_v);
    }
    Err(SplineOffsetError::TooFine)
}

// ---------------------------------------------------------------------------------------
// Offsets of bodies with spline faces or edges

/// How far a fitted offset edge may stray from the meeting of its moved faces (mm).
const EDGE_TOL: f64 = 2e-7;

/// (u, v) of the point of `s` nearest `p`, from a nearby (u, v): Newton on a spline (carried
/// on past its edges by `past`, a fraction of its domain), the closed form otherwise
/// (periodic parameters taken next to the hint).
fn foot(s: &Surface, p: Vec3, hint: Vec2, past: f64) -> Vec2 {
    match s {
        Surface::Spline(sp) => {
            let (u, v) = sp.newton_project_past(p, hint.x, hint.y, past);
            v2(u, v)
        }
        _ => {
            let mut uv = s.project(p);
            if s.u_period().is_some() {
                uv.x += ((hint.x - uv.x) / TAU).round() * TAU;
            }
            if s.v_period().is_some() {
                uv.y += ((hint.y - uv.y) / TAU).round() * TAU;
            }
            uv
        }
    }
}

/// The point nearest `p0` lying on every surface in `ss` (each with a (u, v) hint, updated)
/// and every plane (normal, point) in `planes`: Gauss–Newton with minimal steps. Returns it
/// with its worst distance from them.
fn settle_near(p0: Vec3, ss: &mut [(&Surface, Vec2)], planes: &[(Vec3, Vec3)]) -> Option<(Vec3, f64)> {
    let mut p = p0;
    let mut worst = f64::INFINITY;
    for it in 0..50 {
        let mut rows: Vec<(Vec3, f64)> = Vec::with_capacity(ss.len() + planes.len());
        worst = 0.0f64;
        for (s, uv) in ss.iter_mut() {
            *uv = foot(s, p, *uv, 0.0);
            let q = s.eval(uv.x, uv.y);
            let n = s.normal(uv.x, uv.y);
            rows.push((n, n.dot(p - q)));
            worst = worst.max(q.distance(p));
        }
        for &(n, o) in planes {
            let r = n.dot(p - o);
            rows.push((n, r));
            worst = worst.max(r.abs());
        }
        if worst < 1e-12 || (it > 20 && worst < 1e-10) {
            break;
        }
        // Faces that all lie flat to each other here (the two halves of a round, where they meet
        // the wall it runs out on) cross nowhere: a point on them all is as good as can be had,
        // and a step after what they differ by goes far along them.
        if planes.is_empty() && worst < 1e-7 && rows.iter().all(|r| r.0.cross(rows[0].0).length() < 1e-5) {
            break;
        }
        let k = rows.len();
        let mut m = vec![vec![0.0; k + 1]; k];
        for i in 0..k {
            for j in 0..k {
                m[i][j] = rows[i].0.dot(rows[j].0) + if i == j { 1e-12 } else { 0.0 };
            }
            m[i][k] = -rows[i].1;
        }
        let y = solve(m)?;
        let step = rows.iter().zip(&y).fold(Vec3::ZERO, |acc, (r, yi)| acc + r.0 * *yi);
        p = p + step;
    }
    // The last step's residual (recomputed).
    let mut w: f64 = 0.0;
    for (s, uv) in ss.iter_mut() {
        *uv = foot(s, p, *uv, 0.0);
        w = w.max(s.eval(uv.x, uv.y).distance(p));
    }
    for &(n, o) in planes {
        w = w.max(n.dot(p - o).abs());
    }
    let _ = worst;
    (w < 1e-6).then_some((p, w))
}

/// The parameter near `t` where `c`'s normal plane passes through `p` (its foot on the
/// curve), moving at most `lim` a step.
fn foot_on_curve(c: &Curve, p: Vec3, mut t: f64, lim: f64) -> f64 {
    let f = |t: f64| (p - c.eval(t)).dot(c.deriv(t));
    let h = 1e-6 * lim.max(1e-9);
    for _ in 0..60 {
        let ft = f(t);
        let df = (f(t + h) - f(t - h)) / (2.0 * h);
        if df.abs() < 1e-300 {
            break;
        }
        let step = (-ft / df).clamp(-lim, lim);
        t += step;
        if step.abs() < 1e-14 * (1.0 + t.abs()) {
            break;
        }
    }
    t
}

/// The way `at` runs at its end `t`, from that and four points `h` apart into it (exact to the
/// fourth order). None where it stands still or cannot be had.
fn way_at_end(at: &mut dyn FnMut(f64) -> Option<Vec3>, t: f64, h: f64) -> Option<Vec3> {
    let p: Vec<Vec3> = (0..5).map(|i| at(t + h * i as f64)).collect::<Option<_>>()?;
    let d = p[1] * 48.0 - p[0] * 25.0 - p[2] * 36.0 + p[3] * 16.0 - p[4] * 3.0;
    (d.length() > 12.0 * 1e-6).then(|| d.normalized())
}

/// A spline within `tol` of g over [ta, tb]: degree 5 through g at nodes refined until the
/// quarter points hold, turning a corner at `breaks` (where g's speed or curvature may jump).
/// Closed: g is periodic over [ta, tb], and the curve runs over [0, 2pi].
fn fit_curve5(g: &dyn Fn(f64) -> Option<Vec3>, ta: f64, tb: f64, breaks: &[f64], closed: bool, tol: f64) -> Option<ploceus_geom::SplineCurve> {
    let inner: Vec<f64> = breaks.iter().copied().filter(|&x| x > ta + 1e-9 * (tb - ta) && x < tb - 1e-9 * (tb - ta)).collect();
    let per = (12 / (inner.len() + 1)).max(5);
    let (mut ts, mut brk) = nodes(ta, tb, ta, tb, inner, per);
    let mut cache: std::collections::HashMap<u64, Vec3> = std::collections::HashMap::new();
    let mut at = |t: f64| -> Option<Vec3> {
        if let Some(p) = cache.get(&t.to_bits()) {
            return Some(*p);
        }
        let p = g(t)?;
        cache.insert(t.to_bits(), p);
        Some(p)
    };
    let s_of = |t: f64| if closed { (t - ta) * TAU / (tb - ta) } else { t };
    for round in 0..16 {
        if ts.len() > 20_000 {
            return None;
        }
        let ss: Vec<f64> = ts.iter().map(|&t| s_of(t)).collect();
        let ip = Interp::new(&ss, &brk, 5)?;
        let mut vals: Vec<Vec3> = ts.iter().map(|&t| at(t)).collect::<Option<_>>()?;
        if closed {
            let n = vals.len() - 1;
            vals[n] = vals[0];
        }
        let mut knots = ip.knots.clone();
        if closed {
            // Exactly [0, 2pi].
            let n = knots.len();
            for k in 0..=ip.p {
                knots[k] = 0.0;
                knots[n - 1 - k] = TAU;
            }
        }
        let mut ctrl = ip.ctrl(&vals);
        let joins: Vec<usize> = (0..brk.len()).filter(|&k| brk[k]).collect();
        let mut q = |k: usize, to: Option<Vec3>| {
            if let Some(x) = to {
                ctrl[k] = x;
            }
            ctrl[k]
        };
        let mut bad = vec![false; ts.len() - 1];
        ease_joins(&ip, &mut q, &joins, closed, tol, &mut bad);
        if !closed {
            // Its ends run the way the edge does there: what is rounded along it and along the
            // next edge has one section where they meet.
            let n = ctrl.len();
            for (end, h, p0, p1, k) in [(ta, 1e-3 * (ts[1] - ts[0]), 0, 1, 0), (tb, -1e-3 * (ts[ts.len() - 1] - ts[ts.len() - 2]), n - 1, n - 2, ts.len() - 2)] {
                let Some(way) = way_at_end(&mut at, end, h) else { continue };
                let leg = ctrl[p1] - ctrl[p0];
                let to = way * leg.length();
                match (to - leg).length() {
                    d if d <= tol => ctrl[p1] = ctrl[p0] + to,
                    d if d <= 1e-3 * leg.length() => bad[k] = true,
                    _ => {}
                }
            }
        }
        let curve = ploceus_geom::SplineCurve::new(ip.p, knots, ctrl, Vec::new(), closed, tol);
        let mut any = round < JOIN_ROUNDS && bad.contains(&true);
        for k in 0..ts.len() - 1 {
            for f in [0.25, 0.5, 0.75] {
                let t = ts[k] + (ts[k + 1] - ts[k]) * f;
                if curve.eval(s_of(t)).distance(at(t)?) > tol {
                    bad[k] = true;
                    any = true;
                    break;
                }
            }
        }
        if !any {
            return Some(curve);
        }
        refine(&mut ts, &mut brk, &bad);
    }
    None
}

/// The fitted offset of a spline face, carried on past its open sides far enough for its
/// neighbours' offsets to meet it (`reach` mm).
fn offset_spline_face(sp: &ploceus_geom::SplineSurface, along: f64, reach: f64) -> Result<ploceus_geom::SplineSurface, SplineOffsetError> {
    let ((ua, ub), (va, vb)) = (sp.domain_u(), sp.domain_v());
    // Parameter needed to go `reach` mm across each side (from its slowest speed there).
    let need = |side: usize| -> f64 {
        let mut speed = f64::INFINITY;
        let mut fastest: f64 = 0.0;
        for k in 0..=8 {
            let f = k as f64 / 8.0;
            let (u, v, du) = match side {
                0 => (ua, va + (vb - va) * f, true),
                1 => (ub, va + (vb - va) * f, true),
                2 => (ua + (ub - ua) * f, va, false),
                _ => (ua + (ub - ua) * f, vb, false),
            };
            let d = sp.derivs(u, v);
            let sp_k = if du { d[1][0].length() } else { d[0][1].length() };
            speed = speed.min(sp_k);
            // (Along the side itself: none at all on a pole, which has no other side.)
            let along = if du { d[0][1].length() } else { d[1][0].length() };
            fastest = fastest.max(along);
        }
        if fastest < 1e-9 {
            return 0.0;
        }
        let span = if side < 2 { ub - ua } else { vb - va };
        (reach / speed.max(1e-9)).min(0.3 * span)
    };
    // Try exact OFFSET_TOL (1e-6 mm) first; if a lofted spline hits a tiny G1 normal jump
    // at an internal knot break (still well within manufacturing accuracy), retry at 0.05 mm.
    for tol in [OFFSET_TOL, 0.05] {
        let mut ext = [need(0), need(1), need(2), need(3)];
        for _ in 0..16 {
            match offset_spline(sp, along, ext, tol) {
                // (Only there: the other sides still have to reach their neighbours.)
                Err(SplineOffsetError::Past(sides)) => ext.iter_mut().zip(sides).filter(|x| x.1).for_each(|x| *x.0 *= 0.5),
                Err(SplineOffsetError::TooFine) => {
                    if tol < 0.05 {
                        break;
                    }
                    ext = ext.map(|e| e * 0.5);
                }
                r => return r,
            }
        }
        if let Ok(fit) = offset_spline(sp, along, [0.0; 4], tol) {
            return Ok(fit);
        }
    }
    offset_spline(sp, along, [0.0; 4], 0.05)
}

fn offset_general(b: &Body, ds: &[f64]) -> Result<Body, KernelError> {
    use std::sync::Arc;
    let refuse = |why: String| {
        KernelError::new(format!("could not offset the faces: {why}"))
            .hint("shell the main shape first and add ribs, bosses and other small outside details after the shell; the walls must also be thinner than half the narrowest part")
    };
    let nf = b.faces.len();
    let maxd = ds.iter().fold(0.0f64, |a, d| a.max(d.abs()));
    let reach = 4.0 * maxd + 2.0;
    // Moved surfaces, one per face (a spline shared by faces moving alike is fitted once).
    // Build a work list in face order, sharing one fit for every identical
    // (surface, signed distance). Publish in order so the first refusal is stable.
    let mut jobs = Vec::new();
    let mut fitted = std::collections::HashMap::new();
    let mut indices = Vec::with_capacity(nf);
    for (i, f) in b.faces.iter().enumerate() {
        let along = if f.sense { ds[i] } else { -ds[i] };
        let mut add = || {
            jobs.push(i);
            jobs.len() - 1
        };
        indices.push(if matches!(b.surfaces[f.surface.ix()], Surface::Spline(_)) {
            *fitted.entry((f.surface, along.to_bits())).or_insert_with(add)
        } else {
            add()
        });
    }
    let surfaces = crate::par::try_map(&jobs, |&i| {
        let f = &b.faces[i];
        let d = ds[i];
        let along = if f.sense { d } else { -d };
        let s = &b.surfaces[f.surface.ix()];
        let ns = match s {
            Surface::Spline(sp) => {
                let fit = offset_spline_face(sp, along, reach).map_err(|e| match e {
                    SplineOffsetError::Fold { at, radius } => {
                        if d < 0.0 {
                            KernelError::new(format!(
                                "the walls ({} mm) are thicker than {} curves near {}: it bends at radius {} mm there, so the inside would fold over itself",
                                mm(-d),
                                f.tag,
                                show(at),
                                mm(radius)
                            ))
                            .at_stage(crate::FaultOp::Shell, crate::Stage::OffsetFace, crate::FaultKind::Folds)
                            .face(b, crate::FaceId(i as u32), "face")
                            .num("thickness", -d)
                            .num("radius", radius)
                            .place(at)
                            .hint(format!("make the walls thinner than {} mm, or make that curve gentler", mm(radius)))
                        } else {
                            KernelError::new(format!(
                                "the offset ({} mm) is larger than the radius ({} mm) of the inward curve of {} near {}: it would fold over itself",
                                mm(d),
                                mm(radius),
                                f.tag,
                                show(at)
                            ))
                            .at_stage(crate::FaultOp::Offset, crate::Stage::OffsetFace, crate::FaultKind::Folds)
                            .face(b, crate::FaceId(i as u32), "face")
                            .num("offset", d)
                            .num("radius", radius)
                            .place(at)
                            .hint(format!("keep the offset under {} mm, or make that curve gentler", mm(radius)))
                        }
                    }
                    SplineOffsetError::Pinch { at } => refuse(format!("{} pinches to a point near {}, where it has no offset", f.tag, show(at))).kind(crate::FaultKind::Folds).face(b, crate::FaceId(i as u32), "face").place(at),
                    _ => refuse(format!("{} is too finely curved to offset", f.tag)),
                })?;
                Surface::Spline(Arc::new(fit))
            }
            _ => offset_surface(s, along).map_err(|e| {
                let r = match *s {
                    Surface::Cylinder { radius, .. } | Surface::Sphere { radius, .. } => radius,
                    Surface::Torus { minor, .. } => minor,
                    _ => return e,
                };
                if d < 0.0 && f.sense {
                    KernelError::new(format!(
                        "the walls ({} mm) are as thick as a rounded edge or more (radius {} mm, {}): the inside would need a sharp corner there, which shell does not make yet",
                        mm(-d),
                        mm(r),
                        f.tag
                    ))
                    .hint(format!("make the walls thinner than {} mm, or the rounding bigger than the walls", mm(r)))
                } else {
                    e
                }
            })?,
        };
        Ok(ns)
    })?;
    let moved: Vec<Surface> = indices.into_iter().map(|i| surfaces[i].clone()).collect();
    let mut nb = b.clone();
    nb.surfaces = moved.clone().into();
    for (i, f) in nb.faces.iter_mut().enumerate() {
        f.surface = crate::topo::SurfId(i as u32);
    }

    // Who meets whom.
    let uses = b.edge_uses();
    let face_of = |c: crate::topo::CoedgeId| b.face_of_coedge(c);
    let mut vert_edges: Vec<Vec<EdgeId>> = vec![Vec::new(); b.vertices.len()];
    for (e, ed) in b.edges.iter().enumerate() {
        vert_edges[ed.start.ix()].push(EdgeId(e as u32));
        if ed.end != ed.start {
            vert_edges[ed.end.ix()].push(EdgeId(e as u32));
        }
    }
    for (e, u) in uses.iter().enumerate() {
        if u.len() != 2 {
            return Err(refuse(format!("edge {e} is not between two faces")));
        }
    }
    // (u, v) of the edge at t on the old face of coedge c: the pcurve, carried on straight
    // past the edge's ends for a straight pcurve, else the curve's point projected.
    let uv_on = |c: crate::topo::CoedgeId, t: f64| -> Vec2 {
        let co = &b.coedges[c.ix()];
        let ed = &b.edges[co.edge.ix()];
        if (t >= ed.t0 && t <= ed.t1) || matches!(co.pcurve, PCurve::Line { .. }) || ed.curve.is_periodic() {
            return co.pcurve.eval(t);
        }
        let tc = t.clamp(ed.t0, ed.t1);
        // Start from the pcurve carried on straight past its end (exact along a line of
        // constant u or v): projecting from the end itself can run off to another part of
        // a strongly curved spline face. Keep whichever lies nearer the curve.
        let s = b.surface_of(face_of(c));
        let p = ed.curve.eval(t);
        let (e, d) = co.pcurve.eval_deriv(tc);
        let straight = e + d * (t - tc);
        let projected = foot(s, p, straight, 0.3);
        if s.eval(projected.x, projected.y).distance(p) <= s.eval(straight.x, straight.y).distance(p) { projected } else { straight }
    };
    // The outward normal of coedge c's old face at the edge's t.
    let normal_on = |c: crate::topo::CoedgeId, t: f64| -> Vec3 {
        let uv = uv_on(c, t);
        b.face_normal(face_of(c), uv.x, uv.y)
    };
    // Smooth edges: the faces either side share their normal all along (or it is a seam).
    let mut smooth: Vec<bool> = vec![false; b.edges.len()];
    for (e, ed) in b.edges.iter().enumerate() {
        let (ca, cb) = (uses[e][0], uses[e][1]);
        let (fa, fb) = (face_of(ca), face_of(cb));
        let s = fa == fb
            || (0..=8).all(|k| {
                let t = ed.t0 + (ed.t1 - ed.t0) * k as f64 / 8.0;
                normal_on(ca, t).dot(normal_on(cb, t)) > 1.0 - 1e-12
            });
        if s && (ds[fa.ix()] - ds[fb.ix()]).abs() > 1e-12 {
            return Err(KernelError::new(format!(
                "{} joins {} smoothly, so it cannot be opened (or offset apart) on its own",
                b.faces[fa.ix()].tag,
                b.faces[fb.ix()].tag
            ))
            .hint("open a face with a sharp edge all round it (a flat top or end), or open both faces"));
        }
        smooth[e] = s;
    }
    // Each smooth edge's offset: the old edge moved along the faces' normal, fitted over its
    // range carried on past its ends (to meet its neighbours however they moved).
    // (curve, its range, and the map s = a + k t from the old parameter to its own).
    let mut smooth_curve: Vec<Option<(Curve, f64, f64)>> = vec![None; b.edges.len()];
    let mut smap: Vec<(f64, f64)> = vec![(0.0, 1.0); b.edges.len()];
    let mut iso_seam: Vec<bool> = vec![false; b.edges.len()];
    for (e, ed) in b.edges.iter().enumerate() {
        if !smooth[e] {
            continue;
        }
        let ca = uses[e][0];
        let d = ds[face_of(ca).ix()];
        let fa = face_of(ca);
        // A spline face's seam (a line of constant u): the moved surface's own line there.
        if let (Surface::Spline(nsp), PCurve::Line { origin, dir }, PCurve::Line { dir: dir2, .. }) = (&moved[fa.ix()], &b.coedges[ca.ix()].pcurve, &b.coedges[uses[e][1].ix()].pcurve) {
            if face_of(uses[e][1]) == fa && dir.x == 0.0 && dir2.x == 0.0 && dir.y > 0.0 && dir2.y == dir.y {
                let c = nsp.iso(true, origin.x);
                let (s0, s1) = nsp.domain_v();
                smooth_curve[e] = Some((Curve::Spline(Arc::new(c)), s0, s1));
                smap[e] = (origin.y, dir.y);
                iso_seam[e] = true;
                continue;
            }
        }
        let g = |t: f64| -> Option<Vec3> {
            let uv = uv_on(ca, t);
            let s = b.surface_of(fa);
            Some(s.eval(uv.x, uv.y) + b.face_normal(fa, uv.x, uv.y) * d)
        };
        let closed = ed.start == ed.end;
        let speed = ed.curve.deriv((ed.t0 + ed.t1) / 2.0).length().max(1e-9);
        let ext = if closed { 0.0 } else { (reach / speed).min(0.5 * (ed.t1 - ed.t0)) };
        // (A spline carried on past its end soon runs wild: less far, where it cannot be fitted.)
        let tries = if closed { 1 } else { 12 };
        let (c, ta, tb) = (0..tries)
            .find_map(|k| {
                let ext = ext * 0.5f64.powi(k);
                let (ta, tb) = (ed.t0 - ext, ed.t1 + ext);
                Some((fit_curve5(&g, ta, tb, &ed.curve.breaks(ta, tb), closed, EDGE_TOL)?, ta, tb))
            })
            .ok_or_else(|| refuse(format!("the offset of edge {e} could not be fitted")))?;
        let (s0, s1) = (if closed { 0.0 } else { ta }, if closed { TAU } else { tb });
        smooth_curve[e] = Some((Curve::Spline(Arc::new(c)), s0, s1));
        if closed {
            smap[e] = (-ed.t0 * TAU / (ed.t1 - ed.t0), TAU / (ed.t1 - ed.t0));
        }
    }
    // The old edge's parameter at a vertex.
    let t_at = |e: EdgeId, v: usize| -> f64 {
        let ed = &b.edges[e.ix()];
        if ed.start.ix() == v { ed.t0 } else { ed.t1 }
    };
    // A smooth edge's new parameter for an old one (closed ones run over [0, 2pi]).
    let s_of = |e: usize, t: f64| -> f64 { smap[e].0 + smap[e].1 * t };

    // Vertices: where a smooth edge's offset meets the other faces there, else where all
    // the moved faces meet.
    let mut vparam: std::collections::HashMap<(usize, usize), f64> = std::collections::HashMap::new();
    let mut splits: Vec<CornerSplit> = Vec::new();
    for (v, vx) in b.vertices.iter().enumerate() {
        let es = &vert_edges[v];
        if es.is_empty() {
            continue;
        }
        let mut fs: Vec<(FaceId, Vec2)> = Vec::new();
        for &e in es {
            for &c in &uses[e.ix()] {
                let f = face_of(c);
                if !fs.iter().any(|x| x.0 == f) {
                    fs.push((f, b.coedges[c.ix()].pcurve.eval(t_at(e, v))));
                }
            }
        }
        // Two pairs of faces that are each tangent along an edge, meeting at a sharp corner
        // (an added shape standing on a face of the same outline): once moved, the two smooth
        // edges cross the other pair's faces at two points, not one, and a short new edge
        // joins them.
        if let Some(sp) = split_corner(b, &moved, &smooth, &smooth_curve, &smap, &uses, es, v) {
            splits.push(sp);
            continue;
        }
        let mut done = false;
        for &e in es {
            let Some((ref c, s0, s1)) = smooth_curve[e.ix()] else { continue };
            let (fa, fb) = (face_of(uses[e.ix()][0]), face_of(uses[e.ix()][1]));
            let others: Vec<(FaceId, Vec2)> = fs.iter().copied().filter(|x| x.0 != fa && x.0 != fb && !smooth_pair(&smooth, &uses, b, x.0, fa, fb)).collect();
            let s_old = s_of(e.ix(), t_at(e, v));
            if others.is_empty() {
                if fs.len() <= 2 {
                    nb.vertices[v].point = c.eval(s_old);
                    vparam.insert((e.ix(), v), s_old);
                    done = true;
                    break;
                }
                continue;
            }
            // Along the curve to where it crosses the first other face.
            let (of, ouv) = others[0];
            let os = &moved[of.ix()];
            let mut uv = ouv;
            let r = |s: f64, uv: &mut Vec2| -> f64 {
                let p = c.eval(s);
                *uv = foot(os, p, *uv, 0.0);
                os.normal(uv.x, uv.y).dot(p - os.eval(uv.x, uv.y))
            };
            let mut s = s_old;
            let h = 1e-7 * (s1 - s0).max(1e-9);
            let mut ok = false;
            for _ in 0..60 {
                let f0 = r(s, &mut uv);
                if f0.abs() < 1e-12 {
                    ok = true;
                    break;
                }
                let mut uv2 = uv;
                let df = (r(s + h, &mut uv2) - f0) / h;
                if df.abs() < 1e-300 {
                    break;
                }
                let step = (-f0 / df).clamp(-(s1 - s0) * 0.25, (s1 - s0) * 0.25);
                s = (s + step).clamp(s0, s1);
                if step.abs() < 1e-15 * (1.0 + s.abs()) {
                    ok = r(s, &mut uv).abs() < 1e-9;
                    break;
                }
            }
            let p = c.eval(s);
            let on_all = others.iter().all(|&(f, hint)| {
                let uv = foot(&moved[f.ix()], p, hint, 0.0);
                moved[f.ix()].eval(uv.x, uv.y).distance(p) < 1e-6
            });
            if !ok || !on_all {
                return Err(refuse(format!("the faces at the corner {} no longer meet once moved", show(vx.point))));
            }
            nb.vertices[v].point = p;
            vparam.insert((e.ix(), v), s);
            done = true;
            break;
        }
        if done {
            continue;
        }
        let mut ss: Vec<(&Surface, Vec2)> = fs.iter().map(|&(f, uv)| (&moved[f.ix()], uv)).collect();
        let p0 = vx.point + fs.iter().fold(Vec3::ZERO, |a, &(f, uv)| a + b.face_normal(f, uv.x, uv.y) * ds[f.ix()]) * (1.0 / fs.len() as f64);
        let (p, w) = settle_near(p0, &mut ss, &[]).ok_or_else(|| {
            refuse(format!("the faces at the corner {} no longer meet once moved by the wall thickness (a detail thinner than the walls, or four faces meeting at one corner)", show(vx.point)))
        })?;
        nb.vertices[v].point = p;
        nb.vertices[v].tol = nb.vertices[v].tol.max(4.0 * w);
    }

    // Split corners: the old vertex stays at the first point, a new one at the second, and the
    // edges that end at the second are moved onto it.
    for sp in &splits {
        nb.vertices[sp.v].point = sp.p1;
        let v2 = nb.add_vertex(sp.p2);
        for &(e, s_new) in &sp.at1 {
            if let Some(s_new) = s_new {
                vparam.insert((e, sp.v), s_new);
            }
        }
        for &(e, s_new) in &sp.at2 {
            let ne = &mut nb.edges[e];
            if ne.start.ix() == sp.v {
                ne.start = v2;
            }
            if ne.end.ix() == sp.v {
                ne.end = v2;
            }
            if let Some(s_new) = s_new {
                vparam.insert((e, sp.v), s_new);
            }
        }
    }
    // Edges.
    // Each edge needs the settled vertices and the moved surfaces, never the
    // fit of another edge. Keep the endpoints assigned by corner splitting.
    let ids: Vec<_> = (0..b.edges.len()).collect();
    let edges = crate::par::try_map(&ids, |&e| {
        let ed = &b.edges[e];
        let mut ne = nb.edges[e].clone();
        let (ps, pe) = (nb.vertices[nb.edges[e].start.ix()].point, nb.vertices[nb.edges[e].end.ix()].point);
        let closed = ed.start == ed.end;
        if let Some((ref c, _, _)) = smooth_curve[e] {
            let near = |v: usize, t: f64| -> f64 {
                match vparam.get(&(e, v)) {
                    Some(s) => *s,
                    None => {
                        let nv = if v == ed.start.ix() { nb.edges[e].start } else { nb.edges[e].end };
                        let p = nb.vertices[nv.ix()].point;
                        foot_on_curve(c, p, s_of(e, t), 0.25 * (ed.t1 - ed.t0))
                    }
                }
            };
            let (a, z) = if closed && !iso_seam[e] { (0.0, TAU) } else { (near(ed.start.ix(), ed.t0), near(ed.end.ix(), ed.t1)) };
            if z <= a {
                return Err(refuse(format!("edge {e} turns round")));
            }
            let tol = c.eval(a).distance(ps).max(c.eval(z).distance(pe));
            ne.curve = c.clone();
            ne.t0 = a;
            ne.t1 = z;
            ne.tol = ne.tol.max(2.0 * tol);
            return Ok(ne);
        }
        let (ca, cb) = (uses[e][0], uses[e][1]);
        let (fa, fb) = (face_of(ca), face_of(cb));
        let analytic = !matches!(ed.curve, Curve::Spline(_)) && !matches!(b.surface_of(fa), Surface::Spline(_)) && !matches!(b.surface_of(fb), Surface::Spline(_));
        if analytic {
            if let Some((curve, t0, t1)) = analytic_edge(b, &moved, e, &[fa, fb], ps, pe) {
                ne.curve = curve;
                ne.t0 = t0;
                ne.t1 = t1;
                return Ok(ne);
            }
        }
        // Where the two moved faces meet, in the old edge's normal plane at t.
        let (da, db) = (ds[fa.ix()], ds[fb.ix()]);
        let (sa, sb) = (&moved[fa.ix()], &moved[fb.ix()]);
        let both_spline = matches!(b.surface_of(fa), Surface::Spline(_)) && matches!(b.surface_of(fb), Surface::Spline(_));
        let same_d = (da - db).abs() <= 1e-12;
        let g = |t: f64| -> Option<Vec3> {
            let (ua, ub) = (uv_on(ca, t), uv_on(cb, t));
            let (na, nbv) = (b.face_normal(fa, ua.x, ua.y), b.face_normal(fb, ub.x, ub.y));
            let c = na.dot(nbv);
            let q = ed.curve.eval(t);
            let guess = if c > 1.0 - 1e-6 {
                q + (na + nbv) * ((da + db) / 2.0 / (1.0 + c))
            } else {
                let den = 1.0 - c * c;
                q + na * ((da - c * db) / den) + nbv * ((db - c * da) / den)
            };
            let tan = ed.curve.deriv(t).normalized();
            let mut ss = [(sa, ua), (sb, ub)];
            settle_near(guess, &mut ss, &[(tan, q)]).map(|x| x.0)
        };
        let g_miter = |t: f64| -> Option<Vec3> {
            let (ua, ub) = (uv_on(ca, t), uv_on(cb, t));
            let (na, nbv) = (b.face_normal(fa, ua.x, ua.y), b.face_normal(fb, ub.x, ub.y));
            let q = ed.curve.eval(t);
            let bis = (na + nbv).try_normalized().unwrap_or(na);
            let cos_half = bis.dot(na).clamp(0.5, 1.0);
            Some(q + bis * (da / cos_half))
        };
        let lim = 0.25 * (ed.t1 - ed.t0);
        let ta = foot_on_curve(&ed.curve, ps, ed.t0, lim);
        let tb = if closed && ed.curve.is_periodic() { ta + (ed.t1 - ed.t0) } else { foot_on_curve(&ed.curve, pe, ed.t1, lim) };
        // (Aside of the old edge, but running its way still: it is there, only small.)
        let aside = tb <= ta && !closed && (pe - ps).dot(ed.curve.eval(ed.t1) - ed.curve.eval(ed.t0)) > 0.9 * pe.distance(ps) * ed.curve.eval(ed.t1).distance(ed.curve.eval(ed.t0));
        let (ta, tb) = if aside { (ed.t0, ed.t1) } else { (ta, tb) };
        if tb <= ta {
            return Err(refuse(format!("the faces {} and {} no longer meet along their edge once moved (one of them vanishes)", b.faces[fa.ix()].tag, b.faces[fb.ix()].tag)));
        }
        let brks = ed.curve.breaks(ta, tb);
        let surf_tol = |s: &Surface| match s {
            Surface::Spline(sp) => sp.tol,
            _ => 0.0,
        };
        let edge_tol = EDGE_TOL.max(surf_tol(sa).max(surf_tol(sb)));
        let mut used_miter = false;
        let c = (!aside)
            .then(|| fit_curve5(&g, ta, tb, &brks, closed, edge_tol))
            .flatten()
            .or_else(|| {
                if both_spline && same_d && !aside {
                    used_miter = true;
                    fit_curve5(&g_miter, ta, tb, &brks, closed, edge_tol)
                } else {
                    None
                }
            })
            .or_else(|| {
                // A corner that the walls leave little of lies aside of the old edge's normal
                // planes: in planes square to the line between its own two ends, then.
                let along = (pe - ps).try_normalized().filter(|_| !closed && pe.distance(ps) > 1e-3)?;
                let (a0, a1) = (uv_on(ca, ed.t0), uv_on(ca, ed.t1));
                let (b0, b1) = (uv_on(cb, ed.t0), uv_on(cb, ed.t1));
                let across = |t: f64| -> Option<Vec3> {
                    let f = (t - ta) / (tb - ta);
                    let q = ps + (pe - ps) * f;
                    let mut ss = [(sa, a0 + (a1 - a0) * f), (sb, b0 + (b1 - b0) * f)];
                    settle_near(q, &mut ss, &[(along, q)]).map(|x| x.0)
                };
                // (Its ends must be the corners it was drawn between, not another meeting.)
                let ends = across(ta)?.distance(ps).max(across(tb)?.distance(pe));
                if ends > 1e-4 { None } else { fit_curve5(&across, ta, tb, &[], false, edge_tol) }
            })
            .ok_or_else(|| {
                refuse(format!("the moved faces {} and {} do not meet all along their edge near {}", b.faces[fa.ix()].tag, b.faces[fb.ix()].tag, show(ed.curve.eval((ed.t0 + ed.t1) / 2.0))))
            })?;
        let (a, z) = if closed { (0.0, TAU) } else { (ta, tb) };
        let tol = c.eval(a).distance(ps).max(c.eval(z).distance(pe));
        let mut c = c;
        ne.tol = ne.tol.max(2.0 * tol);
        if used_miter {
            ne.tol = ne.tol.max(0.05);
        } else if both_spline && same_d {
            // Measure actual distance from the fitted curve to the two spline faces so a
            // slightly loosened loft seam records its true geometric tolerance (capped at 0.05 mm).
            let mut max_s = 0.0f64;
            for k in 0..=16 {
                let t = a + (z - a) * k as f64 / 16.0;
                let p = c.eval(t);
                let (ua, ub) = (uv_on(ca, t.clamp(ed.t0, ed.t1)), uv_on(cb, t.clamp(ed.t0, ed.t1)));
                let fa_u = foot(sa, p, ua, 0.25);
                let fb_u = foot(sb, p, ub, 0.25);
                max_s = max_s.max(sa.eval(fa_u.x, fa_u.y).distance(p)).max(sb.eval(fb_u.x, fb_u.y).distance(p));
            }
            if max_s <= 0.05 {
                ne.tol = ne.tol.max(max_s * 1.25);
            }
        }
        c.tol = c.tol.max(ne.tol);
        ne.curve = Curve::Spline(Arc::new(c));
        ne.t0 = a;
        ne.t1 = z;
        Ok(ne)
    })?;
    nb.edges = edges.into();

    // Pcurves on the moved surfaces.
    let pcurves = crate::par::try_map(&b.coedges, |co| {
        let face = b.loops[co.loop_.ix()].face;
        let s = moved[face.ix()].clone();
        let (old, new) = (&b.edges[co.edge.ix()], &nb.edges[co.edge.ix()]);
        let tm = (new.t0 + new.t1) / 2.0;
        // The old parameter at the new middle.
        let remapped = old.start == old.end && new.t0 == 0.0 && (new.t1 - TAU).abs() < 1e-12;
        let tm_old = if remapped {
            old.t0 + (old.t1 - old.t0) * 0.5
        } else {
            tm.clamp(old.t0, old.t1)
        };
        if iso_seam[co.edge.ix()] {
            let PCurve::Line { origin, .. } = co.pcurve else { unreachable!() };
            return Ok(PCurve::Line { origin: v2(origin.x, 0.0), dir: v2(0.0, 1.0) });
        }
        let hint: Vec2 = co.pcurve.eval(tm_old);
        let pc = pcurve_for(&new.curve, &s, tm, hint).or_else(|| crate::march::pcurve_projected(&new.curve, &s, tm, hint));
        if pc.is_none() && std::env::var_os("PLOCEUS_OFFSET_DEBUG").is_some() {
            let p = new.curve.eval(tm);
            let uv = foot(&s, p, hint, 0.25);
            let d = s.eval(uv.x, uv.y).distance(p);
            eprintln!("pcurve fail edge {} face {} tm={tm:.4} hint=({:.4},{:.4}) d={d:.4e} new.tol={:.4e}", co.edge.0, b.faces[face.ix()].tag, hint.x, hint.y, new.tol);
        }
        pc.ok_or_else(|| refuse(format!("edge {} leaves face {}", co.edge.0, b.faces[face.ix()].tag)))
    })?;
    for (co, pc) in nb.coedges.iter_mut().zip(pcurves) {
        co.pcurve = pc;
    }

    // The short edges that join split corners, between the two faces that did not meet there.
    for sp in &splits {
        let v1 = crate::topo::VertexId(sp.v as u32);
        let v2 = crate::topo::VertexId(
            nb.vertices.iter().enumerate().rev().find(|(_, x)| x.point == sp.p2).map(|(i, _)| i as u32).expect("added above"),
        );
        let (fa, fb) = sp.joins;
        let (sa, sb) = (&moved[fa.ix()], &moved[fb.ix()]);
        let len = sp.p1.distance(sp.p2);
        let dir = (sp.p2 - sp.p1) * (1.0 / len);
        let hints = |f: FaceId| -> Vec2 {
            let c = b.loops.iter().flat_map(|l| l.coedges.iter()).find(|&&c| face_of(c) == f && {
                let ed = &b.edges[b.coedges[c.ix()].edge.ix()];
                ed.start.ix() == sp.v || ed.end.ix() == sp.v
            });
            match c {
                Some(&c) => {
                    let ed = &b.edges[b.coedges[c.ix()].edge.ix()];
                    b.coedges[c.ix()].pcurve.eval(if ed.start.ix() == sp.v { ed.t0 } else { ed.t1 })
                }
                None => Vec2::default(),
            }
        };
        let (ha, hb) = (hints(fa), hints(fb));
        let g = |t: f64| -> Option<Vec3> {
            let q = sp.p1 + dir * t;
            let mut ss = [(sa, foot(sa, q, ha, 0.3)), (sb, foot(sb, q, hb, 0.3))];
            settle_near(q, &mut ss, &[(dir, q)]).map(|x| x.0)
        };
        let curve = if len < 1e-3 {
            Curve::line_through(sp.p1, sp.p2)
        } else {
            let mut c = fit_curve5(&g, 0.0, len, &[], false, EDGE_TOL).ok_or_else(|| refuse(format!("the faces at the corner {} no longer meet once moved", show(sp.old))))?;
            c.tol = c.tol.max(EDGE_TOL);
            Curve::Spline(Arc::new(c))
        };
        let (t0, t1) = if matches!(curve, Curve::Line { .. }) { (0.0, len) } else { (0.0, len) };
        let e = nb.add_edge(curve.clone(), t0, t1, v1, v2);
        nb.edges[e.ix()].tol = nb.edges[e.ix()].tol.max(2.0 * curve.eval(t1).distance(sp.p2)).max(1e-6);
        // Into each face's loop, between the two edges that meet at the corner there.
        for (f, h) in [(fa, ha), (fb, hb)] {
            let li = nb.faces[f.ix()].loops.iter().copied().find(|&l| {
                nb.loops[l.ix()].coedges.iter().any(|&c| {
                    let ed = &nb.edges[nb.coedges[c.ix()].edge.ix()];
                    [ed.start, ed.end].contains(&v1) || [ed.start, ed.end].contains(&v2)
                })
            });
            let Some(li) = li else { return Err(refuse(format!("the faces at the corner {} no longer meet once moved", show(sp.old)))) };
            let cs = nb.loops[li.ix()].coedges.clone();
            let n = cs.len();
            let mut at = None;
            for k in 0..n {
                let end = nb.coedge_end(cs[k]);
                let start = nb.coedge_start(cs[(k + 1) % n]);
                if end != start && ((end == v1 && start == v2) || (end == v2 && start == v1)) {
                    at = Some((k, end == v1));
                }
            }
            let Some((k, fwd)) = at else { return Err(refuse(format!("the faces at the corner {} no longer meet once moved", show(sp.old)))) };
            let s = moved[f.ix()].clone();
            let tm = 0.5 * (t0 + t1);
            let hint = foot(&s, curve.eval(tm), h, 0.3);
            let pc = pcurve_for(&curve, &s, tm, hint)
                .or_else(|| crate::march::pcurve_projected(&curve, &s, tm, hint))
                .ok_or_else(|| refuse(format!("the faces at the corner {} no longer meet once moved", show(sp.old))))?;
            nb.coedges.push(crate::topo::Coedge { edge: e, forward: fwd, pcurve: pc, loop_: li });
            let id = crate::topo::CoedgeId(nb.coedges.len() as u32 - 1);
            nb.loops[li.ix()].coedges.insert(k + 1, id);
        }
    }

    let r = check(&nb);
    if !r.is_valid() {
        if std::env::var_os("PLOCEUS_BOOL_DEBUG").is_some() {
            eprintln!("offset check: {:?}", r.problems);
        }
        return Err(refuse("a face turns inside out or vanishes".into()));
    }
    Ok(nb)
}

/// A corner that splits in two once its faces move: see `split_corner`.
struct CornerSplit {
    /// The old vertex, kept at `p1`; a new one goes at `p2`.
    v: usize,
    old: Vec3,
    p1: Vec3,
    p2: Vec3,
    /// Edges staying at p1 and moved to p2, with their smooth offset curve's parameter there.
    at1: Vec<(usize, Option<f64>)>,
    at2: Vec<(usize, Option<f64>)>,
    /// The two faces the new edge runs between.
    joins: (FaceId, FaceId),
}

/// At a vertex with four edges, two smooth (faces F1|F2 and F3|F4 tangent) and two sharp (A:
/// F1|F4, B: F2|F3), the moved faces do not meet at one point: the moved smooth edge S1 meets
/// the moved F3 or F4, and S2 meets F1 or F2, at two different points. A short edge joins
/// them, between F1 and F3 (S1 then ends on F3 and S2 on F1) or between F2 and F4. The side
/// is the one the points themselves are on: going from S1's point to S2's point must lead
/// into F1 (away from F2) for the F1|F3 edge.
#[allow(clippy::too_many_arguments)]
fn split_corner(
    b: &Body,
    moved: &[Surface],
    smooth: &[bool],
    smooth_curve: &[Option<(Curve, f64, f64)>],
    smap: &[(f64, f64)],
    uses: &[Vec<crate::topo::CoedgeId>],
    es: &[EdgeId],
    v: usize,
) -> Option<CornerSplit> {
    if es.len() != 4 {
        return None;
    }
    let face_of = |c: crate::topo::CoedgeId| b.face_of_coedge(c);
    let faces = |e: EdgeId| (face_of(uses[e.ix()][0]), face_of(uses[e.ix()][1]));
    let sm: Vec<EdgeId> = es.iter().copied().filter(|e| smooth[e.ix()]).collect();
    let sh: Vec<EdgeId> = es.iter().copied().filter(|e| !smooth[e.ix()]).collect();
    if sm.len() != 2 || sh.len() != 2 || es.iter().any(|e| b.edges[e.ix()].start == b.edges[e.ix()].end) {
        return None;
    }
    let (s1, s2) = (sm[0], sm[1]);
    let (p, q) = (faces(s1), faces(s2));
    let all = [p.0, p.1, q.0, q.1];
    if (0..4).any(|i| (i + 1..4).any(|j| all[i] == all[j])) {
        return None;
    }
    // A joins F1 (of S1) and F4 (of S2); B joins F2 and F3.
    let pair_of = |e: EdgeId| -> Option<(FaceId, FaceId)> {
        let (x, y) = faces(e);
        if (x == p.0 || x == p.1) && (y == q.0 || y == q.1) {
            Some((x, y))
        } else if (y == p.0 || y == p.1) && (x == q.0 || x == q.1) {
            Some((y, x))
        } else {
            None
        }
    };
    let (a, bb) = (sh[0], sh[1]);
    let (f1, f4) = pair_of(a)?;
    let (f2, f3) = pair_of(bb)?;
    if f1 == f2 || f3 == f4 {
        return None;
    }
    let t_at = |e: EdgeId| {
        let ed = &b.edges[e.ix()];
        if ed.start.ix() == v { ed.t0 } else { ed.t1 }
    };
    let s_of = |e: EdgeId, t: f64| smap[e.ix()].0 + smap[e.ix()].1 * t;
    let uv_at = |f: FaceId, e: EdgeId| -> Option<Vec2> {
        uses[e.ix()].iter().find(|&&c| face_of(c) == f).map(|&c| b.coedges[c.ix()].pcurve.eval(t_at(e)))
    };
    // Where smooth edge e's moved curve crosses moved face f.
    let cross = |e: EdgeId, f: FaceId, hint_e: EdgeId| -> Option<(f64, Vec3)> {
        let (c, c0, c1) = smooth_curve[e.ix()].as_ref()?;
        let os = &moved[f.ix()];
        let mut uv = uv_at(f, hint_e)?;
        let r = |s: f64, uv: &mut Vec2| -> f64 {
            let p = c.eval(s);
            *uv = foot(os, p, *uv, 0.3);
            os.normal(uv.x, uv.y).dot(p - os.eval(uv.x, uv.y))
        };
        let mut s = s_of(e, t_at(e));
        let h = 1e-7 * (c1 - c0).max(1e-9);
        for _ in 0..60 {
            let f0 = r(s, &mut uv);
            if f0.abs() < 1e-12 {
                return Some((s, c.eval(s)));
            }
            let mut uv2 = uv;
            let df = (r(s + h, &mut uv2) - f0) / h;
            if df.abs() < 1e-300 {
                return None;
            }
            let step = (-f0 / df).clamp(-(c1 - c0) * 0.25, (c1 - c0) * 0.25);
            s = (s + step).clamp(*c0, *c1);
            if step.abs() < 1e-15 * (1.0 + s.abs()) {
                break;
            }
        }
        let mut uv3 = uv;
        (r(s, &mut uv3).abs() < 1e-9).then(|| (s, c.eval(s)))
    };
    // Into F1 from S1, at the old corner: along A, square to S1.
    let pt = b.vertices[v].point;
    let along = |e: EdgeId| -> Vec3 {
        let ed = &b.edges[e.ix()];
        let t = t_at(e);
        let d = ed.curve.deriv(t).normalized();
        if ed.start.ix() == v { d } else { -d }
    };
    let ts1 = along(s1);
    let da = along(a);
    let w1 = (da - ts1 * da.dot(ts1)).try_normalized()?;
    let _ = pt;
    // S1 on F3 and S2 on F1 (new edge F1|F3), or S1 on F4 and S2 on F2 (new edge F2|F4).
    let x = (|| {
        let (r1, p1) = cross(s1, f3, bb)?;
        let (r2, p2) = cross(s2, f1, a)?;
        ((p2 - p1).dot(w1) > 0.0).then_some((r1, p1, r2, p2))
    })();
    let y = (|| {
        let (r1, p1) = cross(s1, f4, a)?;
        let (r2, p2) = cross(s2, f2, bb)?;
        ((p2 - p1).dot(w1) < 0.0).then_some((r1, p1, r2, p2))
    })();
    let (r1, p1, r2, p2, joins, at1, at2) = match (x, y) {
        (Some((r1, p1, r2, p2)), None) => (r1, p1, r2, p2, (f1, f3), vec![(s1.ix(), Some(r1)), (bb.ix(), None)], vec![(s2.ix(), Some(r2)), (a.ix(), None)]),
        (None, Some((r1, p1, r2, p2))) => (r1, p1, r2, p2, (f2, f4), vec![(s1.ix(), Some(r1)), (a.ix(), None)], vec![(s2.ix(), Some(r2)), (bb.ix(), None)]),
        _ => return None,
    };
    let _ = (r1, r2);
    // Points that coincide need no edge between them.
    if p1.distance(p2) < 1e-7 {
        return None;
    }
    Some(CornerSplit { v, old: b.vertices[v].point, p1, p2, at1, at2, joins })
}

/// True if face `f` joins `fa` or `fb` smoothly (along a smooth edge between them).
fn smooth_pair(smooth: &[bool], uses: &[Vec<crate::topo::CoedgeId>], b: &Body, f: FaceId, fa: FaceId, fb: FaceId) -> bool {
    uses.iter().enumerate().any(|(e, u)| {
        if !smooth[e] || u.len() != 2 {
            return false;
        }
        let (x, y) = (b.face_of_coedge(u[0]), b.face_of_coedge(u[1]));
        (x == f && (y == fa || y == fb)) || (y == f && (x == fa || x == fb))
    })
}

/// The exact offset of an edge between two analytic faces (a line, a coaxial circle, a
/// section of a cylinder or cone), or None where the closed forms do not cover it.
fn analytic_edge(b: &Body, moved: &[Surface], e: usize, fs: &[FaceId], ps: Vec3, pe: Vec3) -> Option<(Curve, f64, f64)> {
    let ed = &b.edges[e];
    let ss: Vec<Surface> = fs.iter().map(|f| moved[f.ix()].clone()).collect();
    match ed.curve {
        Curve::Line { .. } => {
            let len = ps.distance(pe);
            if len < 1e-7 {
                return None;
            }
            let c = Curve::line_through(ps, pe);
            // Both moved faces must hold it.
            let on = ss.iter().all(|s| {
                (0..=4).all(|k| {
                    let q = c.eval(len * k as f64 / 4.0);
                    let uv = s.project(q);
                    s.eval(uv.x, uv.y).distance(q) < 1e-9
                })
            });
            on.then_some((c, 0.0, len))
        }
        Curve::Circle { frame: cf, .. } => {
            let mut pts = Vec::new();
            for k in 0..3 {
                let t = ed.t0 + (ed.t1 - ed.t0) * (k as f64 + 0.5) / 3.0;
                pts.push(settle(ed.curve.eval(t), &ss)?);
            }
            let h = pts.iter().map(|q| (*q - cf.origin).dot(cf.z)).sum::<f64>() / 3.0;
            let c = cf.origin + cf.z * h;
            let r = pts.iter().map(|q| q.distance(c)).sum::<f64>() / 3.0;
            let off_axis = pts.iter().map(|q| ((*q - c).dot(cf.z).abs()).max((q.distance(c) - r).abs())).fold(0.0, f64::max);
            if off_axis > 1e-7 || r < 1e-7 {
                return None;
            }
            let nc = Curve::Circle { frame: Frame { origin: c, ..cf }, radius: r };
            let near = |p: Vec3, t_old: f64| {
                let t = nc.project(p);
                t + ((t_old - t) / TAU).round() * TAU
            };
            let a = near(ps, ed.t0);
            let z = if ed.start == ed.end { a + (ed.t1 - ed.t0) } else { near(pe, ed.t1) };
            (z > a).then_some((nc, a, z))
        }
        _ => None,
    }
}

#[cfg(test)]
mod lu_tests {
    use super::*;

    /// Rows that hold only their few entries come to what whole rows do, whichever row is the
    /// pivot; and where the largest is on the diagonal, as in a fit, they stay short.
    #[test]
    fn a_banded_solve_is_the_full_one() {
        for strong in [0.0, 4.0] {
            let n = 60usize;
            let mut x = 7u64;
            let mut next = || {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (x >> 40) as f64 / 8388608.0 - 1.0
            };
            let rows: Vec<(usize, Vec<f64>)> = (0..n)
                .map(|i| {
                    let lo = i.saturating_sub(2).min(n - 4);
                    (lo, (lo..lo + 4).map(|c| next() + if c == i { strong } else { 0.0 }).collect())
                })
                .collect();
            let want: Vec<Vec3> = (0..n).map(|_| ploceus_geom::v3(next(), next(), next())).collect();
            let b: Vec<Vec3> = rows.iter().map(|(lo, v)| v.iter().enumerate().fold(Vec3::ZERO, |s, (k, a)| s + want[lo + k] * *a)).collect();
            let lu = Lu::new(rows.into_iter().map(|(lo, v)| Row { lo, v }).collect()).unwrap();
            assert!(strong == 0.0 || lu.a.iter().all(|r| r.v.len() <= 5));
            for (got, want) in lu.solve(&b).iter().zip(&want) {
                assert!((*got - *want).length() < 1e-7, "{got:?} {want:?}");
            }
        }
    }
}
