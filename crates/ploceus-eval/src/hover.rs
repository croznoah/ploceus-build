//! A made part modelled floating a little above what it should stand on (W0556): a lid 2 mm
//! over its box, a tray over the shelf it sits on. W0548 says this of reference parts; a made
//! part in the wrong place is worse, since every fit, gap and screw note is about where it is
//! modelled. Found with the same release as the drops (`settle`): let go, it falls straight
//! down 0.8 to 15 mm without turning and comes to rest on the part below.

use crate::rigid::{End, Outcome};
use crate::{Ev, PartModel};
use ploceus_geom::Vec3;
use ploceus_kernel::Mesh;
use ploceus_lang::Diag;
use ploceus_lang::units::trim;

/// A fall in this range (mm), straight down and level, is a slip in placing the part; more is
/// a part drawn apart on purpose (an exploded view) or meant to fall.
const LEAST: f64 = 0.8;
const MOST: f64 = 15.0;

/// Made parts touching nothing (closer than 0.05 mm: a skirt with 0.2 mm of play round it in a
/// box is not held by it), with another part under their footprint, neither screwed nor on a
/// joint (those stay where they are).
pub(crate) fn hovering(ev: &Ev, boxes: &[Option<(Vec3, Vec3)>], meshes: &[Option<Mesh>], floating: &[usize], fastened: &dyn Fn(&str) -> bool) -> Vec<usize> {
    let n = ev.parts.len();
    let touches = |i: usize, j: usize| -> bool {
        match (&boxes[i], &boxes[j], &meshes[i], &meshes[j]) {
            (Some(a), Some(b), Some(ma), Some(mb)) if !(0..3).any(|k| a.0[k] > b.1[k] + 0.1 || b.0[k] > a.1[k] + 0.1) => {
                let mut tmp = Vec::new();
                crate::nearest(ma, mb, 0.1, &mut tmp).0 <= 0.05 || crate::nearest(mb, ma, 0.1, &mut tmp).0 <= 0.05
            }
            _ => false,
        }
    };
    (0..n)
        .filter(|&j| {
            let Some(bj) = boxes[j] else { return false };
            let pm = &ev.parts[j];
            !pm.reference
                && !pm.fixed
                && !fastened(&pm.name)
                && (0..n).any(|k| k != j && !floating.contains(&k) && boxes[k].is_some_and(|bk| bk.0.x < bj.1.x && bk.1.x > bj.0.x && bk.0.y < bj.1.y && bk.1.y > bj.0.y && bk.0.z < bj.0.z))
                && !(0..n).any(|k| k != j && touches(j, k))
        })
        .collect()
}

/// W0556 when the release says it was modelled hovering: it fell `LEAST..MOST` straight down,
/// level, and came to rest on something.
pub(crate) fn warning(pm: &PartModel, o: &Outcome, start: Vec3, lowest: Option<f64>, on: &str, span: ploceus_lang::Span) -> Option<Diag> {
    if !matches!(o.end, End::Held | End::Wedged) {
        return None;
    }
    let fall = start.z - o.center.z;
    let aside = ((o.center.x - start.x).powi(2) + (o.center.y - start.y).powi(2)).sqrt();
    if !(fall > LEAST && fall < MOST && aside < fall.max(1.0) && o.turned.to_degrees() < 5.0) {
        return None;
    }
    let r1 = |x: f64| trim((x * 10.0).round() / 10.0);
    let name = &pm.name;
    let to = lowest.map_or(String::new(), |z| format!(" (its lowest point from z {} to z {})", r1(z), r1(z - fall)));
    let what = on.trim_matches('`').split(['`', ','].as_ref()).next().unwrap_or("it").split('.').next().unwrap_or("it").to_string();
    Some(
        Diag::warning(
            "W0556",
            format!("`{name}` is made, but modelled {} mm above where it comes to rest on {on}: nothing holds it there, so its fit, gaps and screws are all checked {} mm away from where it will be", r1(fall), r1(fall)),
            span,
        )
        .path(name.clone())
        .fix(format!("move `{name}` down {} mm so it rests on `{what}`{to}, or stand its first feature on the face it sits on (`on {what}.<face>`); if something holds it up there, model it (screw holes, pins, a ledge, or an `assembly` joint)", r1(fall))),
    )
}
