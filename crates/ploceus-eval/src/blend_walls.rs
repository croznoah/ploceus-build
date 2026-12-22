//! A round that leaves a fin: the check run on every blend `fillet outside` / `chamfer
//! outside` keeps.
//!
//! The kernel can build a round that is closed and valid but wrong: where a round on an edge
//! beside a narrow notch runs out on a curved face, its end can leave a strip a fraction of a
//! millimetre thick, or a slit, standing beside the notch. Nothing in the blend itself says
//! so; only the wall check after the build (W0530) would. Here the new faces of the round are
//! measured against the faces across from them as soon as the blend is built, and a blend
//! that leaves a wall far thinner than anything that prints is not kept: those edges are
//! rounded smaller or left sharp, and listed (W0524).

use crate::checks::walls_from;
use ploceus_geom::Vec3;
use ploceus_kernel::Body;
use ploceus_lang::units::trim;

/// A wall thinner than this is a fin or a slit a round made, not a wall anyone meant.
pub(crate) fn fin_limit() -> f64 {
    (crate::printer::current().min_wall() * 0.5).max(0.3)
}

/// The thinnest new wall between a face of round `name` in `after` and the face across from
/// it, when under [`fin_limit`] and not already that thin in `before` (rounding the edges of
/// a fin that was there is not this): its thickness, where, and the two faces.
pub(crate) fn fin(before: &Body, after: &Body, name: &str) -> Option<Fin> {
    let under = fin_limit();
    let mine = |b: &Body, f: ploceus_kernel::FaceId| b.faces[f.ix()].tag.feature == name;
    if !after.faces.iter().any(|f| f.tag.feature == name) {
        return None;
    }
    let found: Vec<_> = walls_from(after, &[], under, &|f| mine(after, f)).into_iter().filter(|w| w.thick < under).collect();
    let w = found.first()?;
    // Already that thin before the round, near there: the round did not make it.
    // Only faces within `2.0 + under + pad` of `w.at` can produce a wall midpoint within `2.0 + under`.
    let before_boxes = before.all_face_bounds();
    let rad = 2.0 + under + 0.05;
    let rad2 = rad * rad;
    let near = |f: ploceus_kernel::FaceId| {
        before.faces[f.ix()].tag.feature != name
            && before_boxes[f.ix()].is_none_or(|(lo, hi)| crate::box_d2(w.at, &lo, &hi) <= rad2)
    };
    if walls_from(before, &[], under, &near).iter().any(|o| o.thick < under && o.at.distance(w.at) < 2.0 + under) {
        return None;
    }
    let tag = |f: ploceus_kernel::FaceId| after.faces[f.ix()].tag.to_string();
    Some(Fin { thick: w.thick, at: w.at, a: tag(w.faces.0), b: tag(w.faces.1), faces: w.faces })
}

/// A fin a round left: how thick, where, and the two faces (their tags, and their ids in the
/// body after the round).
pub(crate) struct Fin {
    pub thick: f64,
    pub at: Vec3,
    pub a: String,
    pub b: String,
    pub faces: (ploceus_kernel::FaceId, ploceus_kernel::FaceId),
}

/// The wall a fin leaves, in words: "a wall 0.12 mm thick between A and B near (x, y, z)".
pub(crate) fn fin_wall(f: &Fin) -> String {
    let r = |x: f64| trim((x * 10.0).round() / 10.0);
    format!("a wall {} mm thick between {} and {} near ({}, {}, {})", trim((f.thick * 100.0).round() / 100.0), f.a, f.b, r(f.at.x), r(f.at.y), r(f.at.z))
}

/// A round that left a fin, as the kernel's refusals are given: the sentence and its record
/// (kind `leaves-fin`, the two faces, the thickness and the place), so callers decide on the
/// record and find the edges by its faces and place.
pub(crate) fn fin_error(size: f64, k: ploceus_kernel::BlendKind, after: &Body, f: &Fin) -> ploceus_kernel::KernelError {
    ploceus_kernel::KernelError::new(fin_message(size, f))
        .at_stage(ploceus_kernel::FaultOp::of_blend(k), ploceus_kernel::Stage::JunctionCheck, ploceus_kernel::FaultKind::LeavesFin)
        .face(after, f.faces.0, "a")
        .face(after, f.faces.1, "b")
        .num("thick", f.thick)
        .num("size", size)
        .place(f.at)
        .consequence(fin_wall(f))
}

/// The reason a blend that left a fin is given (as a kernel error is), naming the point.
pub(crate) fn fin_message(size: f64, f: &Fin) -> String {
    format!("a round of {} leaves {}", trim(size), fin_wall(f))
}
