//! Machined parts: what round cutters coming straight in from a few sides can and cannot leave.

use super::shape::{Of, Shape, Spot};
use super::{Report, mm, plural, rules, thin, up};
use crate::material::Material;
use ploceus_geom::Vec3;
use ploceus_kernel::FaceId;
use std::collections::BTreeMap;

/// Skin nothing reaches that is not worth a word, mm².
const SPECK: f64 = 1.0;

/// What of a round part a lathe makes: its axis, the faces that run right round it where a tool
/// gets at them, and whether it is held twice (it narrows toward both ends).
struct Lathe {
    axis: Vec3,
    spots: Vec<bool>,
    faces: Vec<bool>,
    twice: bool,
}

/// A bore narrower than this takes no boring tool, mm.
const BORING: f64 = 6.0;

fn lathe(s: &Shape) -> Option<Lathe> {
    let main = s.rounds.iter().filter(|r| !r.hollow && r.turn > 0.5 * std::f64::consts::TAU).max_by(|a, b| (a.r * a.length * a.turn).total_cmp(&(b.r * b.length * b.turn)))?;
    let (o, a) = (main.mid, main.axis);
    let out = |p: Vec3| { let v = p - o; v - a * v.dot(a) };
    // Faces that look nowhere but outward, inward and along.
    let mut faces = vec![true; s.b.faces.len()];
    for t in &s.spots {
        let v = out(t.p);
        if s.tooth(t.face) || v.length() > 1e-6 && a.cross(v.normalized()).dot(s.normal(t.face, t.p)).abs() > 1e-3 {
            faces[t.face.ix()] = false;
        }
    }
    let far = |on: bool| s.spots.iter().filter(|t| faces[t.face.ix()] == on).map(|t| out(t.p).length()).fold(0.0, f64::max);
    let share = |on: bool| s.spots.iter().filter(|t| faces[t.face.ix()] == on).map(|t| t.area).sum::<f64>();
    // The bar it is turned from is round: nothing sticks out past what is turned.
    if far(true) < far(false) + 1e-3 || share(true) < share(false) {
        return None;
    }
    let spots = s.each(|i| {
        let t = &s.spots[i];
        if !faces[t.face.ix()] {
            return false;
        }
        let (p, v) = (t.p + t.n * 0.02, out(t.p));
        let r = v.length();
        if r < 1e-6 {
            return s.clear(p, a) || s.clear(p, -a);
        }
        let u = v.normalized();
        // From outside, from an end, or on a bar down the middle of its bore.
        s.clear(p, u)
            || s.clear(p, a)
            || s.clear(p, -a)
            || r > 0.5 * BORING && s.far(p, -u).is_none_or(|d| d > r) && {
                let c = p - out(p) + u * (0.5 * BORING);
                s.clear(c, a) || s.clear(c, -a)
            }
    });
    // Whether it narrows toward both its ends.
    let along = s.spots.iter().map(|t| (t.p - o).dot(a)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), z| (l.min(z), h.max(z)));
    let wide = |z: f64| s.rounds.iter().filter(|r| !r.hollow && r.axis.cross(a).length() < 1e-6 && out(r.mid).length() < 1e-3 && ((r.mid - o).dot(a) - z).abs() < 0.5 * r.length + 1e-3).map(|r| r.r).fold(0.0, f64::max);
    let most = far(true);
    let step = |z: f64| { let w = wide(z); w > 0.0 && w < most - 0.05 };
    let e = 0.01 * (along.1 - along.0);
    Some(Lathe { axis: a, faces, spots, twice: step(along.0 + e) && step(along.1 - e) })
}

pub fn look(s: &Shape, m: &Material, r: &mut Report) {
    let on_lathe = lathe(s);
    let lost = reach(s, r, on_lathe.as_ref());
    sharp(s, r, &lost, on_lathe.as_ref());
    deep(s, r, &lost);
    holes(s, r);
    walls(s, m, r);
    let n = r.setups.len();
    let teeth = if s.kinds.iter().any(|k| matches!(k, Of::Tooth { .. })) { ", its teeth on a gear cutter" } else { "" };
    r.takes = if let Some(l) = &on_lathe {
        let turned = if l.twice { 2 } else { 1 };
        let rest = &r.setups[turned..];
        format!("turned on a lathe{}{}", if l.twice { ", an end at a time" } else { "" }, if rest.is_empty() { String::new() } else { format!(", then cut from {}", rest.iter().map(|d| way(*d)).collect::<Vec<_>>().join(", ")) })
    } else if n == 0 { "no side a cutter reaches it from".into() } else { format!("held {}, cut from {}", if n == 1 { "once".to_string() } else { format!("{n} ways up") }, r.setups.iter().map(|d| way(*d)).collect::<Vec<_>>().join(", ")) };
    r.takes += teeth;
}

/// A direction as a design writes it, or its numbers.
pub fn way(d: Vec3) -> String {
    for (n, v) in [("+x", Vec3::X), ("-x", -Vec3::X), ("+y", Vec3::Y), ("-y", -Vec3::Y), ("+z", Vec3::Z), ("-z", -Vec3::Z)] {
        if v.dot(d) > 0.9999 {
            return n.into();
        }
    }
    let r = |x: f64| ploceus_lang::units::trim((x * 100.0).round() / 100.0);
    format!("({}, {}, {})", r(d.x), r(d.y), r(d.z))
}

/// Whether a cutter coming from `d` gets to the spot: it looks that way (or stands along it), and
/// nothing is above it.
pub fn seen(s: &Shape, t: &Spot, d: Vec3) -> bool {
    t.n.dot(d) > -0.02 && s.clear(t.p + t.n * 0.02 + d * 0.001, d)
}

/// Whether the spot is on the wall of a slot so narrow for its depth that no cutter goes down it
/// from `d`.
fn down_a_slot(s: &Shape, t: &Spot, d: Vec3) -> bool {
    if t.n.dot(d) > 0.05 {
        return false;
    }
    let off = t.p + t.n * 0.02;
    let Some(gap) = s.far(off, t.n) else { return false };
    // That far up it is still between the same two walls.
    let up = off + d * (rules::SLOT * gap);
    s.far(up, -t.n).is_some_and(|x| x < 0.05 + 0.1 * gap) && s.far(up, t.n).is_some_and(|x| x < 1.2 * gap)
}

/// The fewest sides it is cut from, and the faces none of them reaches.
fn reach(s: &Shape, r: &mut Report, on_lathe: Option<&Lathe>) -> Vec<FaceId> {
    let ways = s.directions();
    let bores: std::collections::HashMap<FaceId, Vec3> = s.bores().map(|h| (h.face, h.axis)).collect();
    let see = |d: &Vec3, of: &[usize]| -> Vec<usize> {
        // (Down a hole goes a drill, judged on its own.)
        let sees = |i: usize| seen(s, &s.spots[i], *d) && (bores.get(&s.spots[i].face).is_some_and(|a| a.dot(*d).abs() > 0.999) || !down_a_slot(s, &s.spots[i], *d));
        of.iter().copied().zip(ploceus_kernel::par::each(64, of.len(), |k| sees(of[k]))).filter(|x| x.1).map(|x| x.0).collect()
    };
    // (A gear's teeth are cut on their own machine, from the outside or down the bore.)
    let mut left: Vec<usize> = (0..s.spots.len()).filter(|&i| !s.tooth(s.spots[i].face)).collect();
    if let Some(l) = on_lathe {
        left.retain(|&i| !l.spots[i]);
        r.setups.push(l.axis);
        if l.twice {
            r.setups.push(-l.axis);
        }
    }
    let total: f64 = left.iter().map(|&i| s.spots[i].area).sum();
    // The six square ways first; the slanted ones only for what those miss.
    for (slant, dirs) in [(false, &ways[..6]), (true, &ways[6..])] {
        // Slanted, only square onto a face or down a hole the others miss.
        let onto = |d: &Vec3| -> f64 { left.iter().map(|&i| &s.spots[i]).filter(|t| t.n.dot(*d) > 0.999 || bores.get(&t.face).is_some_and(|a| a.dot(*d).abs() > 0.999)).map(|t| t.area).sum() };
        let dirs: Vec<Vec3> = dirs.iter().copied().filter(|d| !slant || onto(d) > SPECK).collect();
        let dirs = &dirs[..];
        if dirs.is_empty() || left.is_empty() {
            continue;
        }
        let mut can: Vec<Vec<usize>> = ploceus_kernel::par::map(dirs, |d| see(d, &left));
        loop {
            // The most of it at once: what it lies square to counts whole, what it runs along half.
            let worth = |(k, v): (usize, &Vec<usize>)| -> (usize, f64, f64) {
                v.iter().map(|&i| &s.spots[i]).fold((k, 0.0, 0.0), |(k, a, w), t| (k, a + t.area, w + t.area * (0.5 + 0.5 * t.n.dot(dirs[k]).clamp(0.0, 1.0))))
            };
            let Some((k, area, _)) = can.iter().enumerate().map(worth).max_by(|a, b| a.2.total_cmp(&b.2).then(b.0.cmp(&a.0))) else { break };
            if area < SPECK.min(0.002 * total) || area <= 0.0 {
                break;
            }
            r.setups.push(dirs[k]);
            let mut has = vec![false; s.spots.len()];
            can[k].iter().for_each(|&i| has[i] = true);
            left.retain(|&i| !has[i]);
            can.iter_mut().for_each(|v| v.retain(|&i| !has[i]));
        }
    }
    let mut lost = by_face(s, &left);
    lost.retain(|x| !s.broached_face(x.0));
    // (The drill that makes most of a bore makes all of it: what is not seen of it is by the edge
    // where it breaks into another.)
    lost.retain(|x| !bores.contains_key(&x.0) || x.1 > 0.5 * s.on(x.0).map(|t| t.area).sum::<f64>());
    // The sides of an open vee go with the pointed cutter that leaves its bottom.
    if !lost.is_empty() {
        let vees: Vec<_> = s.sharp_inside().into_iter().filter(|c| s.vee(c)).collect();
        lost.retain(|x| !vees.iter().any(|c| c.faces.contains(&x.0) && s.on(x.0).all(|t| s.clear(t.p + t.n * 0.02, (c.n[0] + c.n[1]).normalized()))));
    }
    if lost.is_empty() {
        r.ok("a cutter reaches every face");
    } else {
        let area: f64 = lost.iter().map(|x| x.1).sum();
        let at: Vec<Vec3> = lost.iter().map(|x| x.2).collect();
        let names = names(s, lost.iter().map(|x| x.0));
        r.add("W0762", "Out of a cutter's reach", &at, format!("no straight cutter reaches {names} from any side: {} mm²", mm(area)), "open it to one side, split the part there, or leave it to a T-slot cutter where the slot is plain".into());
    }
    lost.iter().map(|x| x.0).collect()
}

/// Spots gathered by face, the most area first, with where: a face with a fair share of it there,
/// not the odd spot at its edge.
pub fn by_face(s: &Shape, spots: &[usize]) -> Vec<(FaceId, f64, Vec3)> {
    let mut by: BTreeMap<u32, (f64, Vec3)> = BTreeMap::new();
    for &i in spots {
        let t = &s.spots[i];
        by.entry(t.face.0).or_insert((0.0, t.p)).0 += t.area;
    }
    let mut whole: BTreeMap<u32, f64> = BTreeMap::new();
    s.spots.iter().for_each(|t| *whole.entry(t.face.0).or_default() += t.area);
    let mut v: Vec<_> = by.into_iter().filter(|(f, (a, _))| *a > SPECK && *a > 0.1 * whole[f]).map(|(f, (a, p))| (FaceId(f), a, p)).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v
}

/// Up to three faces by name, and how many more.
pub fn names(s: &Shape, faces: impl Iterator<Item = FaceId>) -> String {
    // (The copies of a feature are one: "`bosses.side` (4 of them)".)
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for f in faces {
        let whole = s.label(f);
        let one = whole.split('[').next().unwrap_or(&whole).to_string();
        match found.iter_mut().find(|x| x.0 == one) {
            Some((_, all)) if all.contains(&whole) => {}
            Some((_, all)) => all.push(whole),
            None => found.push((one, vec![whole])),
        }
    }
    let mut all: Vec<String> = found.into_iter().map(|(one, of)| if of.len() == 1 { format!("`{}`", of[0]) } else { format!("`{one}` ({} of them)", of.len()) }).collect();
    let more = all.len().saturating_sub(3);
    all.truncate(3);
    if more > 0 { format!("{} and {more} more", all.join(", ")) } else { all.join(" and ") }
}

/// Inside corners left sharp where only the round of a cutter would do.
fn sharp(s: &Shape, r: &mut Report, lost: &[FaceId], on_lathe: Option<&Lathe>) {
    let mut bad: Vec<_> = s
        .sharp_inside()
        .into_iter()
        // (Between two turned faces a pointed tool leaves it.)
        .filter(|c| !on_lathe.is_some_and(|l| c.faces.iter().all(|f| l.faces[f.ix()])))
        .filter(|c| c.length > 0.2 && !c.faces.iter().any(|f| lost.contains(f)))
        .filter(|c| {
            let from = c.p + (c.n[0] + c.n[1]).normalized() * 0.05;
            // A flat-ended cutter coming straight at one face leaves a sharp corner with a wall
            // that stands along it.
            !(0..2).any(|k| c.n[1 - k].dot(c.n[k]) > -0.02 && s.clear(from, c.n[k]))
        })
        // Nor does a corner need rounding that a pointed cutter or a broach leaves in one pass.
        .filter(|c| !s.vee(c) && !s.drill_point(c) && !s.straight(c.edge).is_some_and(|a| s.broached(c.p + (c.n[0] + c.n[1]).normalized() * 0.05, a)))
        .collect();
    if bad.is_empty() {
        r.ok("no sharp inside corners");
        return;
    }
    bad.sort_by(|a, b| b.length.total_cmp(&a.length));
    let depth = bad[0].length;
    let at: Vec<Vec3> = bad.iter().map(|c| c.p).collect();
    let good = up((depth * rules::EASY_CORNER).max(1.0));
    r.add(
        "W0760",
        "Sharp inside corners",
        &at,
        format!("{} no round cutter leaves, the deepest {} mm, between {}", plural(bad.len(), "sharp inside corner"), mm(depth), names(s, bad[0].faces.into_iter())),
        format!("round them: `fillet({} mm)` on those edges, or a relief hole in each corner", mm(good)),
    );
}

/// Rounded inside corners too deep for the cutter that fits them.
fn deep(s: &Shape, r: &mut Report, lost: &[FaceId]) {
    let ways = s.directions();
    let mut bad: Vec<(f64, f64, Vec3)> = s
        .rounds
        .iter()
        .filter(|c| c.hollow && c.turn < 0.75 * std::f64::consts::TAU && c.length > rules::REACH * 2.0 * c.r && !lost.contains(&c.face))
        .filter(|c| {
            // A round along the foot of a wall is left by the cutter's own rounded end, from above.
            let mine: Vec<&Spot> = s.on(c.face).collect();
            !ways.iter().filter(|d| d.dot(c.axis).abs() < 0.02).any(|d| mine.iter().filter(|t| seen(s, t, *d)).count() * 10 >= mine.len() * 9)
        })
        .filter(|c| !s.broached_face(c.face))
        .map(|c| (c.length / (2.0 * c.r), c.r, c.mid))
        .collect();
    if bad.is_empty() {
        return;
    }
    bad.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (x, rad, _) = bad[0];
    let depth = x * 2.0 * rad;
    r.add(
        "W0761",
        "Corners too deep for their radius",
        &bad.iter().map(|b| b.2).collect::<Vec<_>>(),
        format!("{} too tight for how deep {}: {} mm radius {} mm deep takes a cutter {} times as long as it is wide", plural(bad.len(), "inside corner"), if bad.len() == 1 { "it is" } else { "they are" }, mm(rad), mm(depth), mm(x)),
        format!("a radius of {} mm or more, or a pocket no deeper than {} mm", mm(up(depth * rules::EASY_CORNER)), mm(rules::REACH * 2.0 * rad)),
    );
}

fn holes(s: &Shape, r: &mut Report) {
    let all: Vec<_> = s.holes().collect();
    let mut long: Vec<_> = all.iter().filter(|h| h.length > rules::HOLE_DEPTH * 2.0 * h.r + 1e-6).collect();
    long.sort_by(|a, b| (b.length / b.r).total_cmp(&(a.length / a.r)));
    if let Some(h) = long.first() {
        r.add(
            "W0763",
            "Holes too deep to drill",
            &long.iter().map(|h| h.mid).collect::<Vec<_>>(),
            format!("{} deeper than {} times its width: `{}` is {} mm wide and {} mm deep", plural(long.len(), "hole"), mm(rules::HOLE_DEPTH), s.label(h.face), mm(2.0 * h.r), mm(h.length)),
            format!("{} mm wide or more, or drill it from both ends", mm(up(h.length / rules::HOLE_DEPTH))),
        );
    }
    let small: Vec<_> = all.iter().filter(|h| 2.0 * h.r < rules::HOLE_LEAST - 1e-6).collect();
    if let Some(h) = small.first() {
        r.add("W0763", "Holes too small to drill", &small.iter().map(|h| h.mid).collect::<Vec<_>>(), format!("{} under {} mm wide: `{}` is {} mm", plural(small.len(), "hole"), mm(rules::HOLE_LEAST), s.label(h.face), mm(2.0 * h.r)), format!("{} mm or more", mm(rules::HOLE_LEAST)));
    }
    if !all.is_empty() && long.is_empty() && small.is_empty() {
        r.ok(format!("{} a drill makes", plural(all.len(), "hole")));
    }
}

fn walls(s: &Shape, m: &Material, r: &mut Report) {
    let least = rules::milled_wall(m);
    let w = thin(s, least, &|_| false);
    let Some((t, at, face)) = w.first() else {
        r.ok(format!("walls {} mm or more", mm(least)));
        return;
    };
    let mut spots = vec![*at];
    spots.extend(w.iter().skip(1).map(|x| x.1));
    r.add("W0764", "Walls too thin to cut", &spots, format!("a wall {} mm thick at `{face}`: under {} mm it bends away from the cutter", mm(*t), mm(least)), format!("{} mm or more", mm(least)));
}
