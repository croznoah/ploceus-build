//! The evaluator's side of shells beyond one thickness: `shell <faces> 2..4 along z` (a wall
//! following a straight law across the part, `panda_kernel::shell_law`), and the error for
//! walls too thick for the part (E0546), which names the two faces they meet between and
//! gives a thickness that was built and checked.

use crate::expr::R;
use crate::value::FaceSel;
use crate::{Ev, FeatInfo, Fail, Inst, PartModel};
use panda_geom::{Frame, Surface, Vec3};
use panda_kernel::{Body, FaceId, face_place, mass_props};
use panda_lang::Diag;
use panda_lang::ast::Expr;
use panda_lang::diag::Span;
use panda_lang::units::trim;

/// The open faces a shell names.
fn open_faces(ev: &mut Ev, pm: &PartModel, faces: &Expr, body: &Body) -> R<(Vec<FaceSel>, Vec<FaceId>)> {
    let fv = ev.eval(faces, Some(pm), false)?;
    let mut sels: Vec<FaceSel> = Vec::new();
    crate::part::face_sels(fv, faces.span, &mut sels)?;
    for fs in &sels {
        ev.check_roles(pm, fs, faces.span)?;
    }
    let open: Vec<FaceId> = (0..body.faces.len() as u32)
        .map(FaceId)
        .filter(|&f| {
            let face = &body.faces[f.ix()];
            std::iter::once(&face.tag).chain(face.merged.iter()).any(|tg| sels.iter().any(|s| s.has(tg)))
        })
        .collect();
    if !sels.is_empty() && open.is_empty() {
        return Err(Fail::D(Diag::error("E0541", "the faces to open are not on the part any more", faces.span)));
    }
    Ok((sels, open))
}

/// `shell <faces> lo..hi along <dir>`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shell(ev: &mut Ev, pm: &mut PartModel, name: &str, faces: &Expr, (t0, t1): (f64, f64), along: Option<(Vec3, String)>, walls: &[(FaceSel, f64, Span)], size_span: Span, span: Span) -> R<String> {
    let shown_faces = if matches!(faces.kind, panda_lang::ast::ExprKind::List(ref xs) if xs.is_empty()) { String::new() } else { format!("{} ", crate::expr::render(faces)) };
    let Some((dir, dir_name)) = along else {
        return Err(Fail::D(
            Diag::error("E0547", format!("a shell {}..{} thick needs the direction its wall grows in", trim(t0), trim(t1)), size_span)
                .fix(format!("`{name} = shell {shown_faces}{}..{} along z` (from {} at the lowest z to {} at the highest), or one thickness", trim(t0), trim(t1), trim(t0), trim(t1))),
        ));
    };
    if !(t0 > 0.0 && t1 > 0.0) {
        return Err(Fail::D(Diag::error("E0547", format!("a shell's walls must be thicker than 0 everywhere, got {}..{}", trim(t0), trim(t1)), size_span).fix("e.g. `2..4 along z`")));
    }
    if let Some((_, _, ws)) = walls.first() {
        return Err(Fail::D(Diag::error("E0547", "a shell whose wall follows position takes no `with`: every wall follows the law", *ws).fix(format!("leave out `with`, or give one thickness: `{name} = shell <faces> {} with …`", trim(t0.max(t1))))));
    }
    let body = pm.body.clone().ok_or_else(|| Fail::D(Diag::error("E0531", "there is no body to shell yet", span)))?;
    let (sels, open) = open_faces(ev, pm, faces, &body)?;
    let law = panda_kernel::shell_law::Law::across(&body, dir, t0, t1).map_err(|e| crate::part::kernel(e, span))?;
    let new_body = match panda_kernel::shell_law::shell_law(&body, &law, &open, name) {
        Ok(b) => b,
        Err(e) => {
            if let Some(d) = too_thick(&body, &open, t0.max(t1), name, |t| {
                let k = t / t0.max(t1);
                panda_kernel::shell_law::Law::across(&body, dir, t0 * k, t1 * k).and_then(|l| panda_kernel::shell_law::shell_law(&body, &l, &open, name)).is_ok()
            }, |t| {
                let k = t / t0.max(t1);
                format!("{}..{} along {dir_name}", trim(round_down(t0 * k)), trim(round_down(t1 * k)))
            }, faces, span)
            {
                return Err(Fail::D(d));
            }
            return Err(crate::part::kernel(e, span));
        }
    };
    let mut fs: Vec<(String, Option<panda_kernel::FacePlace>)> = Vec::new();
    for (i, f) in new_body.faces.iter().enumerate() {
        if f.tag.feature == name && !fs.iter().any(|(r, _)| *r == f.tag.role) {
            fs.push((f.tag.role.clone(), face_place(&new_body, FaceId(i as u32))));
        }
    }
    let mp = mass_props(&new_body);
    pm.last_volume = Some(mp.volume);
    pm.body = Some(new_body);
    pm.feats.push(FeatInfo { name: name.to_string(), instances: vec![Inst { frame: Frame::WORLD, faces: fs, centroid: mp.centroid, number: 0, entry: (Vec3::ZERO, Vec3::Z) }] });
    let what: Vec<String> = sels.iter().map(FaceSel::show).collect();
    let law_text = format!("{}..{} along {dir_name}", trim(t0), trim(t1));
    Ok(if what.is_empty() { format!("shell {law_text} closed") } else { format!("shell {law_text} open {}", what.join(", ")) })
}

fn round_down(x: f64) -> f64 {
    (x * 10.0).floor() / 10.0
}

/// Two flat faces of `b` facing away from each other across the part, overlapping as seen
/// along their normal: their tags and the distance between them.
fn opposite_pairs(b: &Body) -> Vec<(FaceId, FaceId, f64)> {
    let mut out = Vec::new();
    let planes: Vec<(FaceId, Frame, Vec3)> = (0..b.faces.len() as u32)
        .map(FaceId)
        .filter_map(|f| match b.surface_of(f) {
            Surface::Plane { frame } => Some((f, *frame, frame.z * if b.faces[f.ix()].sense { 1.0 } else { -1.0 })),
            _ => None,
        })
        .collect();
    // A face's corners, in a frame on it.
    let corners = |f: FaceId| -> Vec<Vec3> {
        b.faces[f.ix()].loops.iter().flat_map(|&l| b.loops[l.ix()].coedges.iter()).flat_map(|&c| {
            let e = &b.edges[b.coedges[c.ix()].edge.ix()];
            [e.curve.eval(e.t0), e.curve.eval(0.5 * (e.t0 + e.t1)), e.curve.eval(e.t1)]
        }).collect()
    };
    for (i, (fa, pa, na)) in planes.iter().enumerate() {
        for (fb, pb, nb) in planes.iter().skip(i + 1) {
            if na.dot(*nb) > -1.0 + 1e-9 {
                continue;
            }
            // Facing away from each other: b lies behind a.
            let gap = (pa.origin - pb.origin).dot(*na);
            if gap <= 1e-9 {
                continue;
            }
            let (x, y) = (pa.x, pa.y);
            let bx = |pts: &[Vec3]| pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY), |(a, b2, c, d), p| (a.min(p.dot(x)), b2.max(p.dot(x)), c.min(p.dot(y)), d.max(p.dot(y))));
            let (ba, bb) = (bx(&corners(*fa)), bx(&corners(*fb)));
            let overlap = ba.0 < bb.1 - 1e-6 && bb.0 < ba.1 - 1e-6 && ba.2 < bb.3 - 1e-6 && bb.2 < ba.3 - 1e-6;
            if overlap {
                out.push((*fa, *fb, gap));
            }
        }
    }
    out
}

/// E0546 where walls `t` thick (at most) meet across the part: the two faces, how far apart
/// they are, and the thickest wall (by `builds`, tried from just under the limit down) that
/// does build, written by `show`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn too_thick(b: &Body, open: &[FaceId], t: f64, name: &str, builds: impl Fn(f64) -> bool, show: impl Fn(f64) -> String, faces: &Expr, span: Span) -> Option<Diag> {
    // The tightest pair: walls on both faces need twice the wall; an open face, one.
    let (fa, fb, gap, walls) = opposite_pairs(b)
        .into_iter()
        .filter(|(a, b2, _)| !(open.contains(a) && open.contains(b2)))
        .map(|(a, b2, g)| (a, b2, g, if open.contains(&a) || open.contains(&b2) { 1.0 } else { 2.0 }))
        .min_by(|x, y| (x.2 / x.3).total_cmp(&(y.2 / y.3)))?;
    let limit = gap / walls;
    if t < limit - 1e-9 {
        return None;
    }
    let (ta, tb) = (&b.faces[fa.ix()].tag, &b.faces[fb.ix()].tag);
    // The thickest wall that builds, from 90% of the limit down.
    let mut fix = None;
    for k in [0.9, 0.8, 0.7, 0.6, 0.5, 0.4, 0.3, 0.25] {
        let cand = round_down(limit * k);
        if cand > 0.0 && cand < t && builds(cand) {
            fix = Some(cand);
            break;
        }
    }
    let faces_text = crate::expr::render(faces);
    let line = |c: f64| if matches!(faces.kind, panda_lang::ast::ExprKind::List(ref xs) if xs.is_empty()) { format!("`{name} = shell {}`", show(c)) } else { format!("`{name} = shell {faces_text} {}`", show(c)) };
    let what = if walls == 2.0 { format!("its walls on both, {} mm each, would meet in the middle", trim(t)) } else { format!("one is open, and the wall on the other, {} mm, would reach it", trim(t)) };
    let d = Diag::error("E0546", format!("the walls are as thick as the part: `{ta}` and `{tb}` are {} mm apart, and {what} (walls under {} mm fit here)", trim((gap * 1000.0).round() / 1000.0), trim((limit * 100.0).floor() / 100.0)), span);
    Some(match fix {
        Some(c) => d.fix(format!("{} (built and checked), or make the part thicker there", line(c))),
        None => d.fix(format!("make the walls thinner than {} mm, or the part thicker there", trim((limit * 100.0).floor() / 100.0))),
    })
}
