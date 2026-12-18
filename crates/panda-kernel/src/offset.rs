//! Offset a solid's faces, keeping its topology: every face moves along its outward normal by
//! its own distance, and edges and vertices are recomputed on the moved surfaces.
//!
//! This is exact for the analytic surfaces: a plane stays a plane, a cylinder, sphere or
//! torus changes radius, a cone keeps its angle. It holds while the topology does not change:
//! an inward offset larger than a convex rounding's radius (or a face narrower than the
//! offset) collapses a face, and is refused. `shell` uses it to make the inside of a part.

use crate::boolean::{BoolOp, boolean};
use crate::check::check;
use crate::intersect::{SectionExt, pcurve_for};
use crate::topo::{Body, EdgeId, FaceId, VertexId};
use crate::KernelError;
use panda_geom::{Curve, Frame, PCurve, Surface, Vec2, Vec3, v2};
use std::f64::consts::TAU;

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
        Surface::Spline(_) => return Err(KernelError::new("a spline face cannot be offset or shelled yet").hint("to hollow a loft, cut a smaller loft inside it (outlines inset by the wall, the same kind of outline at each height so the sides match); a tapered box or cylinder is better made with `draft`, which can be shelled")),
        Surface::Plane { frame } => Surface::Plane { frame: Frame { origin: frame.origin + frame.z * d, ..frame } },
        Surface::Cylinder { frame, radius } => Surface::Cylinder { frame, radius: small(radius + d, "round face")? },
        Surface::Cone { frame, radius, half_angle } => Surface::Cone { frame, radius: radius + d / half_angle.cos(), half_angle },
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
    let refuse = |why: String| {
        KernelError::new(format!("could not offset the faces: {why}"))
            .hint("shell the main shape first and add ribs, bosses and other small outside details after the shell; the walls must also be thinner than half the narrowest part")
    };
    let mut nb = b.clone();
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
    nb.surfaces = moved.clone();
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
                    Surface::Cone { radius, half_angle, .. } => (radius, half_angle.tan()),
                    _ => return Err(refuse(format!("edge {e}: section without a round base"))),
                };
                let ns = panda_geom::Section { base: sec.base, radius, slope, other: nother, branch: sec.branch, tube: 0.0 };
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
        if std::env::var_os("PANDA_BOOL_DEBUG").is_some() {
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
    if !(thickness > 1e-6) {
        return Err(KernelError::new(format!("shell thickness must be positive (got {thickness} mm)")));
    }
    // Roundings no bigger than the wall leave a sharp corner inside: offset the body with
    // those roundings filled back in.
    let open_tags: Vec<crate::topo::Tag> = open.iter().map(|&f| b.faces[f.ix()].tag.clone()).collect();
    let sharp = sharpen(b, thickness, open)?;
    let base = sharp.as_ref().unwrap_or(b);
    let open_now: Vec<FaceId> = match &sharp {
        None => open.to_vec(),
        Some(sb) => (0..sb.faces.len() as u32)
            .map(FaceId)
            .filter(|&f| {
                let face = &sb.faces[f.ix()];
                std::iter::once(&face.tag).chain(face.merged.iter()).any(|t| open_tags.contains(t))
            })
            .collect(),
    };
    let mut inner = offset_faces(base, |f| if open_now.contains(&f) { 1.0 } else { -thickness })?;
    for i in 0..inner.faces.len() {
        // Named after the outside face it follows; a face looking up into the hollow is
        // also its `floor`, one looking down its `ceiling` (the inside of a dome).
        let role = match inner.faces[i].tag.role.as_str() {
            "bottom" => "floor".to_string(),
            "top" => "ceiling".to_string(),
            r => r.to_string(),
        };
        let (_, c) = crate::mass::face_area_centroid(&inner, FaceId(i as u32));
        let uv = inner.surface_of(FaceId(i as u32)).project(c);
        let n = inner.face_normal(FaceId(i as u32), uv.x, uv.y);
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
    let out = boolean(b, &inner, BoolOp::Subtract)?;
    Ok(out)
}

/// `b` with each convex round face of radius at most `t` (a rounded corner the walls of a
/// shell `t` thick would swallow) filled back to the sharp corner between its two flat
/// neighbours. None if there is none. Rounds ending anywhere but on flat caps square to them
/// are refused.
fn sharpen(b: &Body, t: f64, open: &[FaceId]) -> Result<Option<Body>, KernelError> {
    use crate::extrude::{ExtrudeNames, extrude};
    use crate::profile::{Profile, ProfileLoop, Seg};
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
        let a1 = nb2.y.atan2(nb2.x);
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
        return Ok(None);
    }
    let mut out = b.clone();
    for tool in tools {
        out = boolean(&out, &tool, BoolOp::Union)?;
    }
    Ok(Some(out))
}
