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
use panda_geom::Vec3;
use panda_kernel::Body;
use panda_lang::units::trim;

/// A wall thinner than this is a fin or a slit a round made, not a wall anyone meant.
pub(crate) fn fin_limit() -> f64 {
    (crate::printer::current().min_wall() * 0.5).max(0.3)
}

/// The thinnest new wall between a face of round `name` in `after` and the face across from
/// it, when under [`fin_limit`] and not already that thin in `before` (rounding the edges of
/// a fin that was there is not this): its thickness, where, and the two faces.
pub(crate) fn fin(before: &Body, after: &Body, name: &str) -> Option<(f64, Vec3, String, String)> {
    let under = fin_limit();
    let mine = |b: &Body, f: panda_kernel::FaceId| b.faces[f.ix()].tag.feature == name;
    if !after.faces.iter().any(|f| f.tag.feature == name) {
        return None;
    }
    let found: Vec<_> = walls_from(after, &[], under, &|f| mine(after, f)).into_iter().filter(|w| w.thick < under).collect();
    let w = found.first()?;
    // Already that thin before the round, near there: the round did not make it.
    let near = |f: panda_kernel::FaceId| before.faces[f.ix()].tag.feature != name;
    if walls_from(before, &[], under, &near).iter().any(|o| o.thick < under && o.at.distance(w.at) < 2.0 + under) {
        return None;
    }
    let tag = |f: panda_kernel::FaceId| after.faces[f.ix()].tag.to_string();
    Some((w.thick, w.at, tag(w.faces.0), tag(w.faces.1)))
}

/// The reason a blend that left a fin is given (as a kernel error is), naming the point.
pub(crate) fn fin_message(size: f64, (t, at, a, b): &(f64, Vec3, String, String)) -> String {
    let r = |x: f64| trim((x * 10.0).round() / 10.0);
    format!(
        "a round of {} leaves a wall {} mm thick between {a} and {b} near ({}, {}, {})",
        trim(size),
        trim((t * 100.0).round() / 100.0),
        r(at.x),
        r(at.y),
        r(at.z)
    )
}
