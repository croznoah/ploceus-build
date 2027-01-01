//! Parts out of sheet: bent on a press, or only cut out flat.

use super::cutter::names;
use super::shape::{Corner, Of, Round, Shape};
use super::{Report, mm, plural, rules, thin, up};
use crate::material::Material;
use ploceus_geom::{Surface, Vec3};
use ploceus_kernel::{EdgeId, FaceId};

/// The thickness most of the part's skin has under it, and how much of the skin that is.
pub(super) fn sheet(s: &Shape) -> Option<(f64, f64)> {
    let mut far: Vec<(f64, f64)> = s.spots.iter().zip(s.through()).filter_map(|(t, d)| d.map(|d| (d + 1e-4, t.area))).collect();
    far.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = far.iter().map(|x| x.1).sum();
    // The narrow band of thicknesses with the most skin in it.
    let (mut lo, mut sum, mut best) = (0, 0.0, (0, 0, 0.0));
    for hi in 0..far.len() {
        sum += far[hi].1;
        while far[lo].0 < 0.96 * far[hi].0 {
            sum -= far[lo].1;
            lo += 1;
        }
        if sum > best.2 {
            best = (lo, hi, sum);
        }
    }
    // Its middle by area, to a hundredth of a millimetre.
    let mut half = 0.0;
    let mid = far.get(best.0..=best.1)?.iter().find(|x| { half += x.1; half >= 0.5 * best.2 })?.0;
    Some(((mid * 100.0).round() / 100.0, best.2 / total)).filter(|x| x.0 > 0.0)
}

/// A bend: its round inside face, and the flat legs either side with the line each begins at.
struct Bend<'a> {
    inside: &'a Round,
    legs: Vec<Leg>,
}

struct Leg {
    /// A point on the line where the bend ends and the leg begins, and which way the leg runs.
    from: Vec3,
    out: Vec3,
    normal: Vec3,
    length: f64,
    /// How far along the bend it goes, either side of `from`.
    half: f64,
}

fn bends<'a>(s: &'a Shape, t: f64) -> Vec<Bend<'a>> {
    s.rounds
        .iter()
        .filter(|r| r.hollow && r.turn < 0.95 * std::f64::consts::TAU)
        // The outside of the same bend, one thickness further out.
        .filter(|r| {
            s.rounds.iter().any(|o| {
                !o.hollow && (o.r - r.r - t).abs() < 0.1 * t && o.axis.cross(r.axis).length() < 1e-3 && {
                    let v = o.mid - r.mid;
                    (v - r.axis * v.dot(r.axis)).length() < 0.1 * t
                }
            })
        })
        .map(|r| Bend { inside: r, legs: s.b.edges_of_face(r.face).into_iter().filter_map(|e| leg(s, r, e)).collect() })
        .collect()
}

fn leg(s: &Shape, r: &Round, e: EdgeId) -> Option<Leg> {
    let ed = &s.b.edges[e.ix()];
    let (p, q) = (ed.curve.eval(ed.t0), ed.curve.eval(ed.t1));
    if (q - p).length() < 1e-6 || (q - p).normalized().cross(r.axis).length() > 1e-3 {
        return None;
    }
    let g = s.b.edge_faces(e).into_iter().find(|f| *f != r.face)?;
    if !matches!(s.b.surface_of(g), Surface::Plane { .. }) {
        return None;
    }
    let from = (p + q) * 0.5;
    let normal = s.normal(g, from);
    let mut out = normal.cross(r.axis).normalized();
    let run = |out: Vec3| -> f64 {
        s.b.edges_of_face(g)
            .into_iter()
            .flat_map(|e| {
                let ed = &s.b.edges[e.ix()];
                (0..=8).map(move |k| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 8.0))
            })
            .map(|x| (x - from).dot(out))
            .fold(0.0, f64::max)
    };
    if run(-out) > run(out) {
        out = -out;
    }
    Some(Leg { from, out, normal, length: run(out), half: 0.5 * (q - p).length() })
}

/// The sheet's own faults: not one thickness.
fn even(s: &Shape, t: f64, share: f64, r: &mut Report) -> bool {
    let total: f64 = s.spots.iter().map(|x| x.area).sum();
    let mut off: Vec<(f64, Vec3, f64, FaceId)> = Vec::new();
    for ((x, d), k) in s.spots.iter().zip(s.through()).zip(s.each(|i| s.thick(i))) {
        let Some(k) = k else { continue };
        // (A sharp fold is a little thicker in its corner; a ball near an edge is smaller.)
        let thinner = k < 0.85 * t && d.is_some_and(|d| d < 1.05 * k);
        if k > 1.3 * t || thinner {
            off.push((x.area, x.p, k, x.face));
        }
    }
    let area: f64 = off.iter().map(|x| x.0).sum();
    if share < 0.4 {
        let at = s.spots.first().map(|x| x.p).unwrap_or_default();
        r.add("W0765", "Not sheet", &[at], format!("it is not sheet: no one thickness runs through it (most of it is {} mm)", mm(t)), "give it one thickness everywhere (`shell`, or walls all of one `t:`), or say how it is made: `made: machined`".into());
        return false;
    }
    // (Thinner is sure, by the ball and straight through: a recess or a hollow. Thicker is often
    // only a corner.)
    let dug: f64 = off.iter().filter(|x| x.2 < t).map(|x| x.0).sum();
    if area > (0.02 * total).max(2.0) || dug > 20.0 {
        off.sort_by(|a, b| b.2.total_cmp(&a.2));
        r.add(
            "W0765",
            "More than one thickness",
            &off.iter().map(|x| x.1).step_by((off.len() / 12).max(1)).collect::<Vec<_>>(),
            format!("{} mm thick at {}, where the sheet is {} mm", mm(off[0].2), names(s, off.iter().map(|x| x.3).take(40)), mm(t)),
            "one thickness everywhere: make it a part of its own, welded or screwed on".into(),
        );
        return false;
    }
    r.ok("one thickness");
    true
}

/// Bends left with no radius: inside corners between flats, longer than the sheet is thick (or they
/// are only corners of its outline), the longest first.
pub(super) fn folds(s: &Shape, t: f64) -> Vec<Corner> {
    let mut folds: Vec<_> = s.sharp_inside().into_iter().filter(|c| c.length > 2.0 * t && c.faces.iter().all(|f| matches!(s.b.surface_of(*f), Surface::Plane { .. }))).collect();
    folds.sort_by(|a, b| b.length.total_cmp(&a.length));
    folds
}

pub fn bent(s: &Shape, m: &Material, r: &mut Report) {
    let Some((t, share)) = sheet(s) else { return };
    r.takes = format!("{} mm sheet", mm(t));
    if !even(s, t, share, r) && share < 0.4 {
        return;
    }
    let bends = bends(s, t);
    r.takes = format!("{} mm sheet, {}", mm(t), if bends.is_empty() { "no bends".to_string() } else { plural(bends.len(), "bend") });
    // Folds left sharp: longer than the sheet is thick, or they are only corners of its outline.
    let folds = folds(s, t);
    use crate::material::{Class, Made};
    let brittle = m.bend.is_none() && (matches!(m.class, Class::Ceramic | Class::Wood | Class::Composite) || m.made == Made::Cast || m.name.starts_with("Tool steel") || m.name.starts_with("Spring steel"));
    if brittle && !(bends.is_empty() && folds.is_empty()) {
        let at: Vec<Vec3> = bends.iter().map(|b| b.inside.mid).chain(folds.iter().map(|c| c.p)).collect();
        r.add("W0766", "Not a material that bends", &at, format!("{} does not bend: it cracks", m.name), "a sheet that does (aluminium 5052, mild steel, stainless 304), or flat pieces joined at the corners".into());
        return;
    }
    if m.bend.is_none() && !bends.is_empty() {
        r.ok(format!("how tight {} bends not judged (no figure for it)", m.name));
    }
    let least = m.bend.map(|b| (b * t).max(0.1 * t));
    let want = least.unwrap_or(t).max(0.5 * t);
    if !folds.is_empty() {
        r.add("W0766", "Bends with no radius", &folds.iter().map(|c| c.p).collect::<Vec<_>>(), format!("{} folded sharp, between {}: sheet bends round a radius", plural(folds.len(), "corner"), names(s, folds[0].faces.into_iter())), format!("round it {} mm inside and {} mm outside", mm(want), mm(want + t)));
    }
    if let Some(least) = least {
        let mut tight: Vec<_> = bends.iter().filter(|b| b.inside.r < 0.99 * least).collect();
        tight.sort_by(|a, b| a.inside.r.total_cmp(&b.inside.r));
        if let Some(b) = tight.first() {
            r.add(
                "W0766",
                "Bends too tight",
                &tight.iter().map(|b| b.inside.mid).collect::<Vec<_>>(),
                format!("{} tighter than {} takes: {} mm inside, where {} mm sheet needs {} mm or it cracks", plural(tight.len(), "bend"), m.name, mm(b.inside.r), mm(t), mm(least)),
                format!("{} mm inside and {} mm outside{}", mm(least), mm(least + t), if m.name.starts_with("Aluminium") && !m.name.contains("5052") && !m.name.contains("3003") { ", or a softer grade (5052)" } else { "" }),
            );
        } else if !bends.is_empty() && folds.is_empty() {
            r.ok("bends it takes");
        }
    }
    // Legs too short for the die to hold.
    let mut short: Vec<(f64, Vec3)> = bends.iter().flat_map(|b| b.legs.iter().map(move |l| (l.length + b.inside.r + t, l.from + l.out * (0.5 * l.length)))).filter(|x| x.0 < 0.99 * rules::LEG * t).collect();
    short.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some(x) = short.first() {
        r.add("W0767", "Legs too short to bend", &short.iter().map(|x| x.1).collect::<Vec<_>>(), format!("a leg {} mm long, measured outside: the die needs {} mm to hold {} mm sheet", mm(x.0), mm(rules::LEG * t), mm(t)), format!("{} mm or longer, or bend it long and cut it back", mm(rules::LEG * t)));
    }
    // Holes a bend would pull out of round.
    let mut near: Vec<(f64, Vec3, FaceId)> = Vec::new();
    for h in s.holes() {
        for (b, l) in bends.iter().flat_map(|b| b.legs.iter().map(move |l| (b, l))) {
            let v = h.mid - l.from;
            if h.axis.dot(l.normal).abs() > 0.999 && v.dot(l.normal).abs() < 1.5 * t && v.dot(b.inside.axis).abs() < l.half + h.r && v.dot(l.out) > 0.0 && v.dot(l.out) < l.length + h.r {
                let gap = v.dot(l.out) - h.r;
                if gap < 0.99 * rules::HOLE_TO_BEND * t {
                    near.push((gap, h.mid, h.face));
                }
            }
        }
    }
    // The same of a cutout of any other shape, by its rim on the leg.
    for (b, l) in bends.iter().flat_map(|b| b.legs.iter().map(move |l| (b, l))) {
        for f in (0..s.b.faces.len()).map(|f| FaceId(f as u32)) {
            let Surface::Plane { .. } = s.b.surface_of(f) else { continue };
            for lp in s.b.faces[f.ix()].loops.iter().skip(1) {
                let edges: Vec<EdgeId> = s.b.loops[lp.ix()].coedges.iter().map(|c| s.b.coedges[c.ix()].edge).collect();
                let rim: Vec<Vec3> = edges.iter().flat_map(|e| { let c = &s.b.edges[e.ix()]; (0..8).map(move |k| c.curve.eval(c.t0 + (c.t1 - c.t0) * k as f64 / 8.0)) }).collect();
                let Some(p) = rim.first() else { continue };
                if s.normal(f, *p).dot(l.normal).abs() < 0.999 || rim.iter().any(|p| (*p - l.from).dot(l.normal).abs() > 1.5 * t) {
                    continue;
                }
                let of = edges.iter().flat_map(|e| s.b.edge_faces(*e)).find(|g| *g != f).unwrap_or(f);
                if s.holes().any(|h| h.face == of) {
                    continue;
                }
                let gap = rim.iter().filter(|p| (**p - l.from).dot(b.inside.axis).abs() < l.half).map(|p| (*p - l.from).dot(l.out)).fold(f64::INFINITY, f64::min);
                if gap > 0.0 && gap < 0.99 * rules::HOLE_TO_BEND * t && gap < l.length {
                    near.push((gap, *p, of));
                }
            }
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some(x) = near.first() {
        r.add("W0767", "Holes too near a bend", &near.iter().map(|x| x.1).collect::<Vec<_>>(), format!("`{}` is {} mm from a bend: nearer than {} mm it is pulled out of round", s.label(x.2), mm(x.0.max(0.0)), mm(rules::HOLE_TO_BEND * t)), format!("move it {} mm further out", mm(rules::HOLE_TO_BEND * t - x.0)));
    }
    small(s, m, t, rules::SHEET_HOLE, 0.95, r);
}

/// Whether a face is one of the sheet's two sides: a flat one with another a thickness behind it.
fn a_side(s: &Shape, f: FaceId, t: f64) -> bool {
    let ploceus_geom::Surface::Plane { frame } = s.b.surface_of(f) else { return false };
    (0..s.b.faces.len()).any(|j| matches!(s.b.surface_of(FaceId(j as u32)), ploceus_geom::Surface::Plane { frame: g } if g.z.dot(frame.z).abs() > 0.9999 && ((g.origin - frame.origin).dot(frame.z).abs() - t).abs() < 0.01 * t))
}

/// Holes and webs too small for the sheet they are in.
fn small(s: &Shape, m: &Material, t: f64, hole: f64, web: f64, r: &mut Report) {
    let mut tiny: Vec<_> = s.holes().filter(|h| 2.0 * h.r < hole * t - 1e-3).collect();
    tiny.sort_by(|a, b| a.r.total_cmp(&b.r));
    if let Some(h) = tiny.first() {
        r.add("W0769", "Holes too small for the sheet", &tiny.iter().map(|h| h.mid).collect::<Vec<_>>(), format!("{} narrower than {} mm sheet allows: `{}` is {} mm wide", plural(tiny.len(), "hole"), mm(t), s.label(h.face), mm(2.0 * h.r)), format!("{} mm or more, or drill it afterwards", mm(hole * t)));
    }
    // A slot too narrow to be cut: another face across it, nearer than the least hole. (The cut
    // itself takes a few tenths of a millimetre: a slit no wider than that is one pass of it, as at
    // the corners of a folded box.)
    let slot = if m.class.is_metal() { rules::CUT_HOLE.min(hole) * t } else { 0.2 };
    // (A line engraved in it has a floor: from half way across, one way along the sheet's thickness is not open.)
    let mut ways: Vec<Vec3> = Vec::new();
    for f in (0..s.b.faces.len()).map(|f| FaceId(f as u32)).filter(|f| a_side(s, *f, t)) {
        if let Surface::Plane { frame } = s.b.surface_of(f)
            && !ways.iter().any(|w| w.dot(frame.z).abs() > 0.999)
        {
            ways.push(frame.z);
        }
    }
    let floored = |p: Vec3, n: Vec3| ways.iter().filter(|w| w.dot(n).abs() < 0.3).any(|w| [*w, -*w].iter().any(|d| s.far(p, *d).is_some_and(|h| h < t)));
    let facing = s.each(|i| {
        let x = &s.spots[i];
        if s.skipped(x.face) || !s.body(x.face) || matches!(s.b.surface_of(x.face), Surface::Cylinder { .. }) || a_side(s, x.face, t) {
            return None;
        }
        let d = s.far(x.p + x.n * 1e-4, x.n).filter(|d| *d < slot - 2e-3 && !(m.class.is_metal() && (rules::SLIT.0.max(0.04 * t)..=rules::SLIT.1).contains(d)))?;
        let over = s.spots.iter().any(|y| y.face != x.face && y.n.dot(x.n) < -0.95 && (y.p - (x.p + x.n * d)).dot(x.n).abs() < 0.02 && y.p.distance(x.p + x.n * d) < 2.0 * t.max(1.0));
        (over && !floored(x.p + x.n * (0.5 * d), x.n)).then_some((d, x.p, x.area, x.face))
    });
    let mut narrow: Vec<_> = facing.into_iter().flatten().collect();
    narrow.sort_by(|a, b| a.0.total_cmp(&b.0));
    if narrow.iter().map(|x| x.2).sum::<f64>() > 2.0 {
        let (d, _, _, f) = narrow[0];
        r.add("W0769", "Slots too narrow for the sheet", &narrow.iter().map(|x| x.1).step_by((narrow.len() / 12).max(1)).collect::<Vec<_>>(), format!("`{}` leaves a slot {} mm wide in {} mm sheet: too narrow to be cut", s.label(f), mm(d), mm(t)), format!("{} mm or more", mm(slot)));
    }
    // Teeth taper: they are as thick as half-way up them.
    let fine: Vec<(f64, f64, Vec3)> = {
        let mut v: Vec<(f64, f64, Vec3)> = s.spots.iter().enumerate().filter(|x| s.kinds[x.1.face.ix()] == Of::Tooth { straight: true } && s.label(x.1.face).contains("flank")).filter_map(|(i, x)| s.through()[i].map(|d| (d, x.area, x.p))).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    };
    let half: f64 = 0.5 * fine.iter().map(|x| x.1).sum::<f64>();
    let mut sum = 0.0;
    let tooth = fine.iter().find(|x| { sum += x.1; sum >= half }).filter(|x| x.0 < 0.95 * web * t);
    if let Some((k, _, at)) = tooth {
        r.add("W0769", "Teeth too fine for the sheet", &[*at], format!("teeth {} mm thick, cut out of {} mm sheet: they burn away or come out ragged", mm(*k), mm(t)), format!("a module of {} mm or more, sheet of {} mm or less, or `made: machined`", mm(up(web * t * 2.0 / std::f64::consts::PI)), mm((k / web * 10.0).floor() / 10.0)));
    }
    // (Not what is left under a hole that stops in the sheet: that is drilled afterwards.)
    let w = thin(s, web * t, &|f| a_side(s, f, t));
    if let Some((k, at, face)) = w.first() {
        let mut spots = vec![*at];
        spots.extend(w.iter().skip(1).map(|x| x.1));
        r.add("W0769", "Strips too narrow", &spots, if *k < 0.05 { format!("two cuts meet at a point at `{face}`: what is left between them there has no width") } else { format!("a strip {} mm wide is left at `{face}` in {} mm sheet: it warps or burns away", mm(*k), mm(t)) }, if *k < 0.05 { format!("let the cuts run into each other clearly, or leave {} mm between them; at a corner where two bends meet, a square notch as wide as the bends reach leaves no such point", mm(web * t)) } else { format!("{} mm or more", mm(web * t)) });
    }
    if tiny.is_empty() && w.is_empty() && tooth.is_none() && narrow.is_empty() {
        r.ok("holes and strips wide enough");
    }
}

/// Whether face `f` of a board is a drill's work: a board is sawn and its holes drilled, narrow
/// ones, blind ones, countersunk ones and those in its edge, and no sheet has to be cut that fine.
fn drilled(s: &Shape, m: &Material, f: FaceId) -> bool {
    let tag = &s.b.faces[f.ix()].tag;
    m.class == crate::material::Class::Wood
        && (matches!(tag.role.as_str(), "bore" | "countersink" | "counterbore" | "seat" | "tip") || tag.role == "floor" && s.b.faces.iter().any(|g| *g.tag.feature == *tag.feature && g.tag.role == "bore"))
}

/// How far a spot's face looks along `a` (0: it stands along it, 1: square to it). A curved side's
/// facet can lean a degree or two where the side itself does not: asked of the side then.
fn leans(s: &Shape, x: &super::shape::Spot, a: Vec3) -> f64 {
    let c = x.n.dot(a).abs();
    let surf = s.b.surface_of(x.face);
    if !(0.02..0.2).contains(&c) || matches!(surf, Surface::Plane { .. }) {
        return c;
    }
    let uv = surf.project(x.p);
    surf.normal(uv.x, uv.y).dot(a).abs()
}

/// Which way flat stock lies, how thick it is, and how much of its skin is slanted to that: every
/// face of it looks along one way, or stands along it.
pub(super) fn lies(s: &Shape, m: &Material) -> Option<(Vec3, f64, f64)> {
    let total: f64 = s.spots.iter().map(|x| x.area).sum();
    let off = |a: Vec3| -> f64 { s.spots.iter().filter(|x| { let c = leans(s, x, a); c > 0.02 && c < 0.999 && !drilled(s, m, x.face) }).map(|x| x.area).sum() };
    let thick = |a: Vec3| { let z: Vec<f64> = s.spots.iter().map(|x| x.p.dot(a)).collect(); z.iter().copied().fold(f64::NEG_INFINITY, f64::max) - z.iter().copied().fold(f64::INFINITY, f64::min) };
    let ways: Vec<Vec3> = s.directions().into_iter().step_by(2).collect();
    let all: Vec<(Vec3, f64, f64)> = ways.iter().map(|a| (*a, off(*a), thick(*a))).collect();
    let thinnest = |most: f64| all.iter().filter(|x| x.1 <= most * total).min_by(|a, b| a.2.total_cmp(&b.2)).copied();
    // (A thin sheet with its edges rounded is slanted by those, and straight along its own length.)
    let clean = thinnest(0.02);
    let rounded = thinnest(0.3).filter(|r| clean.is_none_or(|c| r.2 < 0.5 * c.2));
    let Some((a, slant, _)) = rounded.or(clean).or_else(|| all.iter().min_by(|a, b| a.2.total_cmp(&b.2)).copied()) else { return None };
    Some((a, thick(a), slant))
}

pub fn cut(s: &Shape, m: &Material, r: &mut Report) {
    let Some((a, t, slant)) = lies(s, m) else { return };
    let wood = m.class == crate::material::Class::Wood;
    let total: f64 = s.spots.iter().map(|x| x.area).sum();
    r.takes = format!("{} mm sheet", mm(t));
    let (lo, hi) = s.spots.iter().map(|x| x.p.dot(a)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), z| (l.min(z), h.max(z)));
    // Faces between the two sides of the sheet, and slanted ones: not cut straight through.
    let slanted: Vec<_> = s
        .spots
        .iter()
        .filter(|x| {
            let c = leans(s, x, a);
            let z = x.p.dot(a);
            c > 0.02 && c < 0.999 || c >= 0.999 && z > lo + 0.02 * t && z < hi - 0.02 * t
        })
        .collect();
    let (bored, step): (Vec<&super::shape::Spot>, Vec<&super::shape::Spot>) = slanted.iter().copied().partition(|x| drilled(s, m, x.face));
    let area: f64 = step.iter().map(|x| x.area).sum();
    if slant > 0.3 * total || area > 0.3 * total {
        let at = step.first().map(|x| x.p).unwrap_or_default();
        r.add("W0768", "Not flat", &[at], "it is not flat sheet, so it cannot be cut out in one pass".into(), "one flat outline with holes through it; `made: sheet` if it is bent, `made: machined` if it is cut from a block".into());
        return;
    }
    if area > 1.0 {
        r.add("W0768", "Needs machining after", &step.iter().map(|x| x.p).step_by((step.len() / 12).max(1)).collect::<Vec<_>>(), format!("not straight through the {1} mm sheet, so machined after it is cut out: {0}", names(s, step.iter().map(|x| x.face)), mm(t)), "take it through; or keep it as a second step in the shop (an edge routed round, a pocket milled) and say so in the design's words: the drawing for the cutter (DXF) has the outline and the holes only. `made: machined` is for a part milled from a block".into());
    } else {
        r.ok("flat, cut straight through");
    }
    if !bored.is_empty() {
        let mut of: Vec<&str> = bored.iter().map(|x| s.b.faces[x.face.ix()].tag.feature.as_str()).collect();
        of.sort_unstable();
        of.dedup();
        r.ok(format!("then drilled: {}", of.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", ")));
    }
    small(s, m, t, if wood { 0.0 } else { rules::CUT_HOLE }, if wood { rules::CUT_WEB.min(5.0 / t) } else { rules::CUT_WEB }, r);
}
