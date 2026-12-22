//! Screws as pins for `check moves`, so it agrees with the hold check made on every build.
//!
//! The build leaves parts that are screwed together where they are (`settle`): a screw holds
//! them. `check moves(shelf, load: …)` releases a part as a rigid body against the others, and
//! without the screws a part screwed under a desk fell off. Here each screw through a hole of
//! (or into) the moving part is added to what it pushes against: a shaft as thick as the thread's
//! core (0.78 d, inside a tapped hole and loose in a clearance hole) from the hole's face to where
//! it has bitten 2 d into the next material (or into a wall that is not modelled), and, when the
//! screw goes through the moving part, its head (2 d across, 0.6 d tall) on the hole's face.
//! A part screwed into something not modelled (a wall, the underside of a desk) is held by
//! those pins as it would be by the screws.

use ploceus_geom::math::Math;
use crate::{Ev, PartModel};
use ploceus_geom::{Frame, Vec3, v2};
use ploceus_kernel::{Body, ExtrudeNames, Profile, ProfileLoop, circle_loop};

/// How far a screw is followed past its hole, mm (as the screw notes).
const REACH: f64 = 40.0;

/// A screw as solid pins: its label (`shelf.holes`), the bodies (shaft, head), and whether it
/// bites into something modelled.
pub(crate) struct Pins {
    pub label: String,
    pub size: String,
    pub bodies: Vec<Body>,
}

fn cylinder(origin: Vec3, dir: Vec3, d: f64, h: f64) -> Option<Body> {
    let prof = Profile { outer: ProfileLoop { segs: circle_loop(v2(0.0, 0.0), d / 2.0, "side").segs }, holes: vec![] };
    ploceus_kernel::extrude(&Frame::from_normal(origin, dir), &prof, h, &ExtrudeNames::new("screw")).ok()
}

/// Where the screw through `fr` (running along −z) first bites (as the screw notes find it):
/// the distance and the part, or None when it goes into nothing modelled.
fn bite(ev: &Ev, fr: &Frame, d: f64) -> Option<(f64, String)> {
    let dir = -fr.z;
    let mut best: Option<(f64, String)> = None;
    for k in 0..4 {
        let a = std::f64::consts::FRAC_PI_2 * k as f64 + 0.3;
        let o = fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * (0.5 * d + 0.03);
        let mut first: Option<(f64, String)> = None;
        for q in ev.parts.iter() {
            let Some(b) = &q.body else { continue };
            for (t, _) in ploceus_kernel::ray_hits(b, o, dir) {
                if t > 0.05 && t <= REACH && first.as_ref().is_none_or(|(ft, _)| t < *ft) {
                    first = Some((t, q.name.clone()));
                }
            }
        }
        match (&best, first) {
            (_, None) => return None,
            (None, Some(f)) => best = Some(f),
            (Some((bt, _)), Some((t, n))) if t > *bt => best = Some((t, n)),
            _ => {}
        }
    }
    best
}

/// How thick the part is at its hole: from the face to where it ends, just beside the hole.
fn own(pm: &PartModel, fr: &Frame, d: f64) -> f64 {
    let Some(b) = pm.body.as_ref() else { return 0.0 };
    let dir = -fr.z;
    let mut best: f64 = 0.0;
    for k in 0..4 {
        let a = std::f64::consts::FRAC_PI_2 * k as f64;
        let o = fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * (1.6 * d) + dir * 1e-3;
        if let Some(t) = ploceus_kernel::ray_hits(b, o, dir).into_iter().map(|(t, _)| t + 1e-3).filter(|t| *t > 2e-3 && *t <= REACH).reduce(f64::min) {
            best = best.max(t);
        }
    }
    best
}

/// Along the hole's axis, the first solid of `pm` past `from` (a blind hole's bottom).
fn axis_end(pm: &PartModel, fr: &Frame, from: f64) -> Option<f64> {
    let b = pm.body.as_ref()?;
    ploceus_kernel::ray_hits(b, fr.origin, -fr.z).into_iter().map(|(t, _)| t).filter(|t| *t > from + 1e-3).reduce(f64::min)
}

/// How a hole takes the screw's head, read from its feature line: a counterbore (`counterbore
/// d8x4.4`, `cbore d8x4.4`: diameter and depth) or a 90 degree countersink (`countersunk, d9.4`,
/// `csk d9.4`: diameter at the face).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Seat {
    Face,
    Cbore { d: f64, depth: f64 },
    Csk { d: f64 },
}

pub(crate) fn seat_of(summary: &str) -> Seat {
    let num = |s: &str| -> Option<f64> {
        let end = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
        s[..end].parse().ok()
    };
    for key in ["counterbore d", "cbore d"] {
        if let Some(i) = summary.find(key) {
            let rest = &summary[i + key.len()..];
            if let (Some(d), Some(x)) = (num(rest), rest.find('x'))
                && let Some(depth) = num(&rest[x + 1..])
            {
                return Seat::Cbore { d, depth };
            }
        }
    }
    for key in ["countersunk, d", "csk d"] {
        if let Some(i) = summary.find(key)
            && let Some(d) = num(&summary[i + key.len()..])
        {
            return Seat::Csk { d };
        }
    }
    Seat::Face
}

/// The screw's head as a pin on the part it goes through: where its underside sits along the
/// hole's axis (from the frame's face, + outward), and its diameter. A plain hole's head sits
/// where the part's material ends round the hole, outward (a hole cut `through` a part whose
/// face is covered further out by more of it); a counterbore's on its floor; a countersunk
/// head down in its cone, where the cone is as wide as the head. The head is made narrower
/// where the part rises close round the hole (it is the screw's grip that counts, not its
/// width), so the pin never starts inside the part.
fn head(pm: &PartModel, fr: &Frame, d: f64, seat: Seat) -> (f64, f64) {
    let Some(b) = pm.body.as_ref() else { return (0.0, 2.0 * d) };
    let (z0, mut dh) = match seat {
        Seat::Cbore { d: cd, depth } => (-depth, (2.0 * d).min(cd - 0.3)),
        Seat::Csk { d: cd } => {
            let dh = (2.0 * d).min(cd - 0.1);
            (-(cd / 2.0 - dh / 2.0) + 0.01, dh)
        }
        Seat::Face => {
            let mut out: f64 = 0.0;
            for k in 0..4 {
                let a = std::f64::consts::FRAC_PI_2 * k as f64 + 0.4;
                let o = fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * (0.9 * d) - fr.z * 0.01;
                if crate::inside_body(b, o)
                    && let Some(t) = ploceus_kernel::ray_hits(b, o, fr.z).into_iter().map(|(t, _)| t).filter(|t| *t > 1e-6).reduce(f64::min)
                {
                    out = out.max(t - 0.01);
                }
            }
            (out, 2.0 * d)
        }
    };
    // Narrower where the part closes in round the head.
    while dh > 1.05 * d {
        let clear = (0..8).all(|k| {
            let a = std::f64::consts::FRAC_PI_4 * k as f64;
            let r = fr.x * a.dcos() + fr.y * a.dsin();
            [0.05, 0.3 * d, 0.6 * d - 0.05].iter().all(|h| !crate::inside_body(b, fr.origin + fr.z * (z0 + h) + r * (dh / 2.0 - 0.02)))
        });
        if clear {
            break;
        }
        dh -= 0.1 * d;
    }
    (z0, dh)
}

/// The screws that hold `moving`: through its own holes, or from another part's holes into it.
pub(crate) fn pins(ev: &Ev, moving: &str) -> Vec<Pins> {
    let mut out = Vec::new();
    for q in ev.parts.iter() {
        for (feat, size, d, frames) in &q.screws {
            let d = *d;
            let seat = q.features.iter().find(|f| f.name == *feat).map_or(Seat::Face, |f| seat_of(&f.summary));
            let mut bodies = Vec::new();
            let mut involved = false;
            for fr in frames {
                let bitten = bite(ev, fr, d);
                let through_moving = q.name == moving;
                let into_moving = bitten.as_ref().is_some_and(|(_, p)| p == moving);
                if !through_moving && !into_moving {
                    continue;
                }
                // A bought part's hole that no screw from the design reaches holds nothing.
                if q.reference && bitten.is_none() {
                    continue;
                }
                involved = true;
                let thick = own(q, fr, d);
                let mut len = match &bitten {
                    Some((t, _)) => t + 2.0 * d,
                    None => thick + 2.0 * d,
                };
                // Into the moving part: no further than its hole goes (a pin through solid
                // plastic would start inside it).
                if into_moving
                    && let Some(pm) = ev.parts.iter().find(|p| p.name == moving)
                {
                    let start = bitten.as_ref().map_or(0.0, |b| b.0);
                    match axis_end(pm, fr, start - 0.5) {
                        Some(e) if e <= start + 0.05 => len = len.min(start - 0.05),
                        Some(e) => len = len.min(e - 0.05),
                        None => {}
                    }
                }
                if len > 0.1
                    && let Some(b) = cylinder(fr.origin, -fr.z, 0.78 * d, len)
                {
                    bodies.push(b);
                }
                // The head holds the part it goes through against its face.
                if through_moving {
                    let (z0, dh) = head(q, fr, d, seat);
                    if let Some(b) = cylinder(fr.origin + fr.z * z0, fr.z, dh, 0.6 * d) {
                        bodies.push(b);
                    }
                }
            }
            if involved && !bodies.is_empty() {
                out.push(Pins { label: format!("{}.{feat}", q.name), size: size.clone(), bodies });
            }
        }
    }
    out
}

/// How the screws are said in a `moves` detail: "; screwed: 2 M3 through `shelf.holes`
/// (followed as pins with heads)".
pub(crate) fn said(p: &[Pins]) -> String {
    if p.is_empty() {
        return String::new();
    }
    let each: Vec<String> = p.iter().map(|x| format!("{} through `{}`", x.size, x.label)).collect();
    format!(" (its screws, {}, held as pins with heads, as the build holds screwed parts)", each.join(", "))
}
