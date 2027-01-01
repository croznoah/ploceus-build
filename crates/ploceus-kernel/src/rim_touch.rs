//! Faces that only touch along a rim of one of them: an oval bar's side and the round end put on
//! it, as wide as the bar. The two are tangent all along the bar's own rim, so there is no crossing
//! for a march to follow (it finds stretches of noise beside the rim). The flat end the rim also
//! bounds cuts the round one in the same line, which is all the boolean needs.
//!
//! Circles and balls are settled exactly (`intersect`); this is for free-form faces.

use crate::topo::{Body, Edge, EdgeId, FaceId};
use crate::{BoolOp, KernelError, boolean_touching};
use ploceus_geom::{Surface, Vec3, tol};

/// The boolean told which free-form faces of the two only touch along a rim, where there are any,
/// it comes out sound, and it holds as much as `r`, what the boolean gave untold, if that gave
/// anything. (Else `r`.)
pub(crate) fn told(a: &Body, b: &Body, op: BoolOp, r: Result<Body, KernelError>) -> Result<Body, KernelError> {
    // (Nothing in common is an answer.)
    if r.as_ref().is_err_and(|e| e.is(crate::FaultKind::Empty)) {
        return r;
    }
    let free = |x: &Body| (0..x.faces.len() as u32).any(|f| matches!(x.surface_of(FaceId(f)), Surface::Spline(_)));
    if !free(a) && !free(b) {
        return r;
    }
    let mut pairs = Vec::new();
    find(a, b, &mut pairs);
    find(b, a, &mut pairs);
    if pairs.is_empty() {
        return r;
    }
    let Ok(t) = boolean_touching(a, b, op, &pairs) else { return r };
    if !crate::check::check(&t).is_valid() || !crate::validate::validate(&t).problems.is_empty() {
        return r;
    }
    let volume = crate::mass::body_volume;
    match &r {
        Ok(had) if (volume(had) - volume(&t)).abs() > 1e-4 * volume(had).abs().max(1.0) => r,
        _ => Ok(t),
    }
}

/// Free-form faces of `y` that a face of `x` touches all along one of its edges.
fn find(x: &Body, y: &Body, out: &mut Vec<(Surface, Surface)>) {
    let apart = |p: (Vec3, Vec3), q: (Vec3, Vec3)| {
        let gap = (p.0 - q.1).max(q.0 - p.1);
        gap.x.max(gap.y).max(gap.z) > tol::LINEAR
    };
    let (Some(bx), Some(by)) = (x.bounds(), y.bounds()) else { return };
    if apart(bx, by) {
        return;
    }
    let round = |s: &Surface| matches!(s, Surface::Spline(_));
    let faces: Vec<(FaceId, (Vec3, Vec3))> = (0..y.faces.len() as u32).map(FaceId).filter(|&f| !matches!(y.surface_of(f), Surface::Plane { .. })).map(|f| (f, around(y, f))).collect();
    for i in 0..x.edges.len() {
        let e = &x.edges[i];
        let mut sides: Option<Vec<FaceId>> = None;
        for (g, gb) in &faces {
            if apart(crate::topo::edge_box(e), *gb) {
                continue;
            }
            let of = sides.get_or_insert_with(|| x.edge_faces(EdgeId(i as u32)).into_iter().filter(|&f| !matches!(x.surface_of(f), Surface::Plane { .. })).collect());
            for &f in of.iter() {
                let (sf, sg) = (x.surface_of(f), y.surface_of(*g));
                if (round(sf) || round(sg)) && along(sf, sg, e) && !out.iter().any(|(p, q)| p == sf && q == sg) {
                    out.push((sf.clone(), sg.clone()));
                }
            }
        }
    }
}

/// A box round a face: its edges, and how far it bulges past them.
fn around(b: &Body, f: FaceId) -> (Vec3, Vec3) {
    let e = crate::near::face_box(b, f);
    b.bulge_bounds(f).map_or(e, |(lo, hi)| (e.0.min(lo), e.1.max(hi)))
}

fn point(e: &Edge, k: f64) -> Vec3 {
    e.curve.eval(e.t0 + (e.t1 - e.t0) * k)
}

/// Whether the two surfaces are tangent along the edge: all of it, or one stretch where `g` goes no
/// farther (a ball's side is two halves).
fn along(f: &Surface, g: &Surface, e: &Edge) -> bool {
    const N: usize = 24;
    let on = |i: usize| -> Option<bool> {
        let p = point(e, (i as f64 + 0.5) / N as f64);
        let q = g.project(p);
        (g.eval(q.x, q.y).distance(p) <= tol::LINEAR).then(|| {
            let u = f.project(p);
            f.normal(u.x, u.y).cross(g.normal(q.x, q.y)).length() < 1e-5
        })
    };
    // (Most edges are nowhere on it: a few points tell.)
    if [2, 8, 14, 20].iter().all(|&i| on(i).is_none()) {
        return false;
    }
    let all: Vec<Option<bool>> = (0..N).map(on).collect();
    let starts = (0..N).filter(|&i| all[i].is_some() && all[(i + N - 1) % N].is_none()).count();
    !all.contains(&Some(false)) && all.iter().flatten().count() >= 6 && starts <= 1
}
