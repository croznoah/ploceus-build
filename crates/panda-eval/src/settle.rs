//! What happens to parts let go where they are modelled, worked out on every build with the
//! quasi-static engine in `rigid` (the `moves` and `lands` checks ask the same on demand):
//!
//! - A reference part touching nothing, with something under it (a die modelled at the top of
//!   a dice tower, a coin over a slot), is dropped against everything else. The ground and
//!   fixtures (nothing under them, or a made part sitting on them) and hardware held by
//!   something not modelled (a screw into a wall) are not. Where it comes to
//!   rest is a note; stopping inside the part it was dropped into is a warning (W0540).
//! - A made part held up by another (a hook on a pegboard, a shelf on pins, a caddy on a tub's
//!   rim) is let go with the reference parts resting on it as loads (their weight at their
//!   centre). Coming loose is a warning (W0541); holding is a fact on its part line.
//!
//! Parts screwed together, or moved by an `assembly` joint, stay where they are. The work is
//! capped: a few drops and a few held parts per build, each a few hundred steps at most.

use crate::checks::{FRICTION, owner_name, part_spans, pt};
use crate::rigid::{End, Fixed, Motion, Outcome, release_mesh};
use crate::{Ev, Model};
use panda_geom::{Vec3, v3};
use panda_kernel::{Mesh, ray_hits};
use panda_lang::Diag;
use panda_lang::ast::File;
use panda_lang::units::trim;

/// Drops and held parts followed per build, at most.
const MAX_DROPS: usize = 3;
const MAX_HELD: usize = 4;
/// A held part that moves this far (mm) has come loose.
const LOOSE: f64 = 10.0;

/// Distinct parts among the owners of some contacts, in order: "`tray`, `tower`".
fn parts_of(o: &Outcome, owners: impl Iterator<Item = usize>) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for w in owners {
        let n = format!("`{}`", o.owners[w].part);
        if !v.contains(&n) {
            v.push(n);
        }
    }
    v
}

/// Contacts' owners, as `part.feature`, distinct, in order.
fn owners_of(o: &Outcome, owners: impl Iterator<Item = usize>) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for w in owners {
        let n = owner_name(&o.owners[w]);
        if !v.contains(&n) {
            v.push(n);
        }
    }
    v
}

fn list(v: &[String], most: usize) -> String {
    if v.len() <= most { v.join(", ") } else { format!("{} and {} more", v[..most].join(", "), v.len() - most) }
}

/// Is `p` closed in by `body` on all four sides (rays along ±x and ±y all meet it)?
fn walled_in(body: &panda_kernel::Body, p: Vec3) -> bool {
    [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y].iter().all(|d| ray_hits(body, p, *d).iter().any(|(t, _)| *t > 1e-6))
}

/// Reference parts held by something not modelled, so never dropped: hardware set where a
/// `hardware … at` line or a screw hole puts it, or a level rod (a screw, a dowel, a pin, three
/// times as long as it is wide) whose centre is out past every other part along its length:
/// a screw standing for one into a wall that is not modelled.
fn mounted_refs(ev: &Ev, file: &File, boxes: &[Option<(Vec3, Vec3)>]) -> Vec<bool> {
    use panda_lang::ast::{ExprKind, Item};
    let n = ev.parts.len();
    let extent_of = |part: &str, feat: &str| -> Option<(Vec3, Vec3)> {
        let pm = ev.parts.iter().find(|p| p.name == part)?;
        let base = crate::value::split_copy(feat).0;
        pm.features.iter().find(|f| f.name == base).and_then(|f| f.extent)
    };
    let mut sites: Vec<(Vec3, Vec3)> = Vec::new();
    fn walk(e: &panda_lang::ast::Expr, out: &mut Vec<(String, String)>) {
        match &e.kind {
            ExprKind::Field { base, field } => {
                if let ExprKind::Name(p) = &base.kind {
                    out.push((p.clone(), field.name.clone()));
                }
            }
            ExprKind::Index { base, .. } => walk(base, out),
            ExprKind::List(items) => items.iter().for_each(|i| walk(i, out)),
            _ => {}
        }
    }
    for item in &file.items {
        let Item::Hardware { clauses, .. } = item else { continue };
        let mut named = Vec::new();
        for c in clauses.iter().filter(|c| c.kw.name == "at") {
            if let Some(v) = c.value.as_ref() {
                walk(v, &mut named);
            }
        }
        sites.extend(named.iter().filter_map(|(p, f)| extent_of(p, f)));
    }
    for pm in ev.parts.iter().filter(|p| !p.reference) {
        sites.extend(pm.screws.iter().filter_map(|(f, ..)| extent_of(&pm.name, f)));
    }
    // In the hole, not beside it: the site's middle is inside the reference (a phone leaning
    // on the plate a screw hole goes through is not held by the screw).
    let meets = |a: (Vec3, Vec3), b: (Vec3, Vec3)| (0..3).all(|k| (b.0[k] + b.1[k]) * 0.5 > a.0[k] - 0.5 && (b.0[k] + b.1[k]) * 0.5 < a.1[k] + 0.5);
    (0..n)
        .map(|j| {
            let (Some(bj), true) = (boxes[j], ev.parts[j].reference) else { return false };
            if sites.iter().any(|s| meets(bj, *s)) {
                return true;
            }
            // Lying level: a rod hanging straight down past everything (a screwdriver through
            // a rack's hole, a pencil in a cup) rests on what it hangs from and is let go.
            let size = [bj.1.x - bj.0.x, bj.1.y - bj.0.y, bj.1.z - bj.0.z];
            let long = if size[0] >= size[1] { 0 } else { 1 };
            if size[long] < size[2] || size[long] < 3.0 * size[1 - long].max(size[2]) {
                return false;
            }
            let Some(rest) = (0..n).filter(|&k| k != j).filter_map(|k| boxes[k]).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else { return false };
            let c = ev.parts[j].mass_props().map_or((bj.0 + bj.1) * 0.5, |m| m.centroid);
            c[long] < rest.0[long] || c[long] > rest.1[long]
        })
        .collect()
}

/// Returns how many parts it let go.
pub(crate) fn settle(ev: &mut Ev, file: &File, model: &mut Model, meshes: &[Option<Mesh>], screwed: &[(String, String)]) -> usize {
    let n = ev.parts.len();
    let mut count = 0;
    if n < 2 {
        return 0;
    }
    let boxes: Vec<Option<(Vec3, Vec3)>> = meshes.iter().map(|m| m.as_ref().and_then(crate::mesh_box)).collect();
    // Touching, or as close as a printed fit's play (as for the tipping note).
    let mut touch: Vec<Option<bool>> = vec![None; n * n];
    let mut touching = |i: usize, j: usize| -> bool {
        if i == j {
            return false;
        }
        let k = i.min(j) * n + i.max(j);
        if let Some(t) = touch[k] {
            return t;
        }
        let t = match (&boxes[i], &boxes[j]) {
            (Some(a), Some(b)) if !(0..3).any(|k| a.0[k] > b.1[k] + 1.0 || b.0[k] > a.1[k] + 1.0) => {
                // Both ways: a big wall's corners are far from a small clip on it, and the
                // answer must not hang on which was asked first.
                let mut tmp = Vec::new();
                let (a, b) = (meshes[i].as_ref().unwrap(), meshes[j].as_ref().unwrap());
                crate::nearest(a, b, 1.0, &mut tmp).0 <= 0.8 || crate::nearest(b, a, 1.0, &mut tmp).0 <= 0.8
            }
            _ => false,
        };
        touch[k] = Some(t);
        t
    };
    let spans = part_spans(file);
    let span_of = |name: &str| spans.iter().find(|(n, _)| n == name).map(|(_, s)| *s).unwrap_or_default();
    let scene = boxes.iter().flatten().fold(None, |acc: Option<(Vec3, Vec3)>, (lo, hi)| Some(acc.map_or((*lo, *hi), |(a, b)| (a.min(*lo), b.max(*hi)))));
    let Some(scene) = scene else { return 0 };
    let r1 = |x: f64| trim((x * 10.0).round() / 10.0);
    let mounted = mounted_refs(ev, file, &boxes);

    // Reference parts touching nothing, over something: they fall.
    let floating: Vec<usize> = (0..n)
        .filter(|&j| {
            let Some(bj) = boxes[j] else { return false };
            ev.parts[j].reference
                && !mounted[j]
                && (0..n).any(|k| k != j && boxes[k].is_some_and(|bk| bk.0.x < bj.1.x && bk.1.x > bj.0.x && bk.0.y < bj.1.y && bk.1.y > bj.0.y && bk.0.z < bj.0.z))
                && !(0..n).any(|k| touching(j, k))
        })
        .collect();
    let mut warns: Vec<Diag> = Vec::new();
    for &j in floating.iter().take(MAX_DROPS) {
        let pm = &ev.parts[j];
        let fixed: Vec<Fixed> = (0..n).filter(|k| *k != j && !floating.contains(k)).filter_map(|k| Some(Fixed { name: &ev.parts[k].name, body: ev.parts[k].body.as_ref()?, mesh: meshes[k].as_ref() })).collect();
        let (Some(mesh), Some(mp)) = (meshes[j].as_ref(), pm.mass_props()) else { continue };
        if fixed.is_empty() {
            continue;
        }
        let mass = crate::material::mass_of(pm).map_or(1.0, |m| m.0);
        let motion = Motion { friction: crate::checks::friction_for(pm), loads: Vec::new(), limit: 4.0 * (scene.1 - scene.0).length() + 100.0, within: None };
        let o = release_mesh(mesh.clone(), mass, mp.centroid, &fixed, &motion);
        count += usize::from(o.end != End::Overlaps);
        let name = &pm.name;
        let resting: Vec<usize> = o.rests.iter().flat_map(|p| p.owners.iter().copied()).collect();
        let along = owners_of(&o, o.path.iter().copied().filter(|w| !resting.contains(w)));
        let via = if along.is_empty() { String::new() } else { format!(", after touching {}", list(&along, 4)) };
        match o.end {
            End::Held | End::Wedged => {
                let on = list(&owners_of(&o, resting.iter().copied()), 3);
                // Let go inside a made part (closed in by it on all four sides where it starts:
                // a die in the top of a tower) and still closed in by it at rest, its walls
                // rising a size above its centre: it stopped inside and never came out. One
                // modelled above an opening (a coin over a bank's slot) is not dropped *from*
                // inside, so ending up inside is said as a note.
                let (lo, hi) = boxes[j].unwrap();
                let size = (hi - lo).x.max((hi - lo).y).max((hi - lo).z);
                let start = mp.centroid;
                let inside = ev.parts.iter().enumerate().find(|(k, q)| {
                    *k != j
                        && !q.reference
                        && q.body.as_ref().is_some_and(|b| walled_in(b, start) && walled_in(b, o.center + v3(0.0, 0.0, size)))
                });
                if let Some((_, c)) = inside {
                    warns.push(
                        Diag::warning("W0540", format!("`{name}`, let go where it is modelled, stops inside `{}` on {on} with its centre at {}{via}: it never comes out", c.name, pt(o.center)), span_of(name))
                            .fix(format!("a falling part stops on any flat stretch and wedges in a gap narrower than its diagonal: slope every floor it meets down to the way out, all the way, and widen tight gaps; then `check lands({name}, in: …)` where it should end up. If it is meant to stay inside (a coin bank), model it resting where it ends up")),
                    );
                } else {
                    // Modelled hovering a little above where it settles, straight below: a slip in
                    // placing it, not a part meant to fall (a die from the top of a tower falls far
                    // or rolls away). Everything checked from it (fits, plugs, tipping) is off by that.
                    let fall = start.z - o.center.z;
                    let aside = ((o.center.x - start.x).powi(2) + (o.center.y - start.y).powi(2)).sqrt();
                    if fall > 1.0 && fall < 15.0 && aside < fall.max(2.0) && o.turned.to_degrees() < 10.0 {
                        warns.push(
                            Diag::warning("W0548", format!("`{name}` is modelled {} mm above where it comes to rest on {on}: nothing holds it there, so everything checked with it there (its fit, a plug reaching it, tipping) is off by that much", r1(fall)), span_of(name))
                                .fix(format!("model `{name}` resting where it really sits (stand its first feature on the face it rests on: `on {}.<face>`), or, if something should hold it up there, add that ledge or support", on.trim_matches('`').split(['`', ','].as_ref()).next().unwrap_or("it").split('.').next().unwrap_or("it"))),
                        );
                    } else {
                        model.notes.push(crate::Note::new("N0303", format!("drops: `{name}`, let go where it is modelled, comes to rest on {on} with its centre at {}{via}", pt(o.center))));
                    }
                }
            }
            End::FellOut => model.notes.push(crate::Note::new("N0303", format!("drops: `{name}`, let go where it is modelled, falls clear of everything near x {}, y {}{via}", r1(o.center.x), r1(o.center.y)))),
            End::TooFar | End::Steps => model.notes.push(crate::Note::new("N0303", format!("drops: `{name}`, let go where it is modelled, is still moving at {} after {} steps{via}", pt(o.center), o.steps))),
            End::Overlaps => {}
        }
    }

    // Made parts held up by another part, with what rests on them: touching a part that
    // reaches lower, or touching anything and unable to stand on their own lowest points (a
    // caddy whose legs straddle a tub's rim, its tray out to one side).
    let fastened = |name: &str| screwed.iter().any(|(a, b)| a == name || b == name) || model.joints.iter().any(|jt| jt.part == name || jt.carries.iter().any(|c| c == name));
    let stands = |i: usize| -> bool {
        let (Some(m), Some(b), Some(mp)) = (meshes[i].as_ref(), boxes[i], ev.parts[i].mass_props()) else { return true };
        let mut foot: Vec<(f64, f64)> = m.positions.iter().filter(|p| p.z <= b.0.z + 0.5).map(|p| (p.x, p.y)).collect();
        let hull = crate::checks::convex_hull(&mut foot);
        let c = (mp.centroid.x, mp.centroid.y);
        hull.len() >= 3 && (0..hull.len()).all(|k| {
            let (a, q) = (hull[k], hull[(k + 1) % hull.len()]);
            (q.0 - a.0) * (c.1 - a.1) - (q.1 - a.1) * (c.0 - a.0) >= -1e-9
        })
    };
    // Made parts too: one touching nothing, over another part, not screwed or jointed, modelled
    // a little above where it would come to rest (a lid 2 mm over its box), is not where it
    // will be, so its fit, gaps and screws are all checked off by that much (W0556).
    for j in crate::hover::hovering(ev, &boxes, meshes, &floating, &fastened).into_iter().take(MAX_DROPS) {
        let pm = &ev.parts[j];
        let fixed: Vec<Fixed> = (0..n).filter(|k| *k != j && !floating.contains(k)).filter_map(|k| Some(Fixed { name: &ev.parts[k].name, body: ev.parts[k].body.as_ref()?, mesh: meshes[k].as_ref() })).collect();
        let (Some(mesh), Some(mp)) = (meshes[j].as_ref(), pm.mass_props()) else { continue };
        if fixed.is_empty() {
            continue;
        }
        let mass = crate::material::mass_of(pm).map_or(1.0, |m| m.0);
        let motion = Motion { friction: crate::checks::friction_for(pm), loads: Vec::new(), limit: 4.0 * (scene.1 - scene.0).length() + 100.0, within: None };
        let o = release_mesh(mesh.clone(), mass, mp.centroid, &fixed, &motion);
        count += usize::from(o.end != End::Overlaps);
        let on = owners_of(&o, o.rests.iter().flat_map(|p| p.owners.iter().copied()));
        if let Some(d) = crate::hover::warning(pm, &o, mp.centroid, boxes[j].map(|b| b.0.z), &list(&on, 3), span_of(&pm.name)) {
            warns.push(d);
        }
    }
    // Reference parts that touch something but cannot stand where they are (a marble against
    // a wall or on a ramp, a phone leaning in a stand): let go too. Said only when they move:
    // one that stays is held as modelled.
    // Level ground under its foot (its lowest points), within a printed fit's play: on a
    // slope, or with nothing under it, it may slide or roll.
    let rests = |j: usize| -> bool {
        let (Some(m), Some(b)) = (meshes[j].as_ref(), boxes[j]) else { return true };
        let mut under = false;
        for &p in m.positions.iter().filter(|p| p.z <= b.0.z + 0.5) {
            for k in (0..n).filter(|&k| k != j) {
                let Some(ob) = ev.parts[k].body.as_ref() else { continue };
                let o = p + v3(0.0, 0.0, 0.01);
                for (t, f) in ray_hits(ob, o, v3(0.0, 0.0, -1.0)) {
                    if t > 0.8 {
                        continue;
                    }
                    let q = o - v3(0.0, 0.0, t);
                    let uv = ob.surface_of(f).project(q);
                    if ob.face_normal(f, uv.x, uv.y).z < (2.0f64).to_radians().cos() {
                        return false;
                    }
                    under = true;
                }
            }
        }
        under
    };
    // A reference with nothing at all below it (a wall, a monitor a shelf clamps onto), or
    // with a made part sitting on it (on its upper half: a part touching its side low down, a
    // rail beside a marble, does not sit on it), is the ground or a fixture the design hangs
    // on, not something resting there: it is not let go. Unless a made part it touches is held
    // by something else (screwed, jointed, standing on the floor, against a bigger reference
    // such as a wall): then it hangs there (headphones on a wall hook) and is let go.
    let below = |j: usize| -> bool {
        let Some(bj) = boxes[j] else { return false };
        (0..n).any(|k| k != j && boxes[k].is_some_and(|bk| bk.0.x < bj.1.x && bk.1.x > bj.0.x && bk.0.y < bj.1.y && bk.1.y > bj.0.y && bk.0.z < bj.0.z - 0.5))
    };
    let propped: Vec<usize> = (0..n)
        .filter(|&j| {
            let pm = &ev.parts[j];
            if !pm.reference || mounted[j] || floating.contains(&j) || fastened(&pm.name) {
                return false;
            }
            let Some(bj) = boxes[j] else { return false };
            let vol = |b: (Vec3, Vec3)| (b.1.x - b.0.x) * (b.1.y - b.0.y) * (b.1.z - b.0.z);
            let made: Vec<usize> = (0..n).filter(|&k| !ev.parts[k].reference && touching(j, k)).collect();
            let carries_made = made.iter().any(|&k| boxes[k].is_some_and(|bk| bk.0.z > 0.5 * (bj.0.z + bj.1.z)));
            if !below(j) || carries_made {
                let anchored = made.iter().any(|&k| {
                    let pk = &ev.parts[k];
                    let Some(bk) = boxes[k] else { return false };
                    // Screwed or jointed to something, or with screw holes, that is not this
                    // reference: a shelf's holes going into the wall make the wall the anchor.
                    let into_j = |f: &str| {
                        let base = crate::value::split_copy(f).0;
                        pk.features.iter().find(|x| x.name == base).and_then(|x| x.extent).is_none_or(|e| (0..3).all(|a| e.0[a] < bj.1[a] + 0.5 && bj.0[a] < e.1[a] + 0.5))
                    };
                    let jn = &ev.parts[j].name;
                    screwed.iter().any(|(a, b)| a != b && ((a == &pk.name && b != jn) || (b == &pk.name && a != jn)))
                        || model.joints.iter().any(|jt| jt.part == pk.name && !jt.carries.iter().any(|c| c == jn))
                        || pk.screws.iter().any(|(f, ..)| !into_j(f))
                        || (bk.0.z <= scene.0.z + 0.5 && bj.0.z > scene.0.z + 0.5)
                        || (0..n).any(|m| m != j && m != k && ev.parts[m].reference && boxes[m].is_some_and(|bm| vol(bm) > vol(bj)) && touching(k, m))
                });
                if !anchored {
                    return false;
                }
            }
            (0..n).any(|k| touching(j, k)) && (!stands(j) || !rests(j))
        })
        .collect();
    let mut moved_notes: Vec<String> = Vec::new();
    for &j in propped.iter().take(MAX_DROPS) {
        let pm = &ev.parts[j];
        let fixed: Vec<Fixed> = (0..n).filter(|k| *k != j && !floating.contains(k)).filter_map(|k| Some(Fixed { name: &ev.parts[k].name, body: ev.parts[k].body.as_ref()?, mesh: meshes[k].as_ref() })).collect();
        let (Some(mesh), Some(mp)) = (meshes[j].as_ref(), pm.mass_props()) else { continue };
        if fixed.is_empty() {
            continue;
        }
        let mass = crate::material::mass_of(pm).map_or(1.0, |m| m.0);
        let motion = Motion { friction: crate::checks::friction_for(pm), loads: Vec::new(), limit: 4.0 * (scene.1 - scene.0).length() + 100.0, within: None };
        let o = release_mesh(mesh.clone(), mass, mp.centroid, &fixed, &motion);
        count += usize::from(o.end != End::Overlaps);
        let gone = o.center.distance(mp.centroid);
        if gone < 2.0 {
            continue;
        }
        let name = &pm.name;
        let resting: Vec<usize> = o.rests.iter().flat_map(|p| p.owners.iter().copied()).collect();
        let along = owners_of(&o, o.path.iter().copied().filter(|w| !resting.contains(w)));
        let via = if along.is_empty() { String::new() } else { format!(", after touching {}", list(&along, 4)) };
        match o.end {
            End::Held | End::Wedged => moved_notes.push(format!("drops: `{name}`, let go where it is modelled, does not stay: it moves {} mm and comes to rest on {} with its centre at {}{via}", r1(gone), list(&owners_of(&o, resting.iter().copied()), 3), pt(o.center))),
            End::FellOut => moved_notes.push(format!("drops: `{name}`, let go where it is modelled, does not stay: it falls clear of everything near x {}, y {}{via}", r1(o.center.x), r1(o.center.y))),
            End::TooFar | End::Steps => moved_notes.push(format!("drops: `{name}`, let go where it is modelled, does not stay: it is still moving at {} after {} steps{via}", pt(o.center), o.steps)),
            End::Overlaps => {}
        }
    }
    let held: Vec<usize> = (0..n)
        .filter(|&i| {
            let pm = &ev.parts[i];
            let Some(bi) = boxes[i] else { return false };
            if pm.reference || fastened(&pm.name) {
                return false;
            }
            let others: Vec<usize> = (0..n).filter(|&k| !floating.contains(&k) && touching(i, k)).collect();
            others.iter().any(|&k| boxes[k].is_some_and(|bk| bk.0.z < bi.0.z - 0.1)) || (!others.is_empty() && !stands(i))
        })
        .collect();
    let mut facts: Vec<(usize, String)> = Vec::new();
    for &i in held.iter().take(MAX_HELD) {
        let bi = boxes[i].unwrap();
        // Reference parts resting on it alone (touching it, on top of it, with nothing else
        // under them and not set into anything else: a book against the wall behind the shelf
        // is carried, a pin in the wall is not, nor the rim a caddy straddles): carried, as
        // loads.
        let overlap3 = |a: (Vec3, Vec3), b: (Vec3, Vec3)| (0..3).all(|k| a.1[k].min(b.1[k]) - a.0[k].max(b.0[k]) > 1.0);
        // Straight down from under it, the first thing met is this part (for most of five
        // points across its underside: a slot in a basket's floor lets one through).
        let on_it = |j: usize, bj: (Vec3, Vec3)| -> bool {
            let c = (bj.0 + bj.1) * 0.5;
            let (dx, dy) = ((bj.1.x - bj.0.x) * 0.25, (bj.1.y - bj.0.y) * 0.25);
            let hits = [(0.0, 0.0), (dx, dy), (-dx, dy), (dx, -dy), (-dx, -dy)]
                .iter()
                .filter(|(ox, oy)| {
                    let o = v3(c.x + ox, c.y + oy, bj.0.z + 0.01);
                    let first = (0..n).filter(|&k| k != j).filter_map(|k| Some((k, ray_hits(ev.parts[k].body.as_ref()?, o, -Vec3::Z).into_iter().map(|(t, _)| t).filter(|t| *t > 0.0).fold(f64::INFINITY, f64::min)))).min_by(|a, b| a.1.total_cmp(&b.1));
                    first.is_some_and(|(k, t)| k == i && t.is_finite())
                })
                .count();
            hits >= 3
        };
        let carried: Vec<usize> = (0..n)
            .filter(|&j| {
                let Some(bj) = boxes[j] else { return false };
                ev.parts[j].reference
                    && !floating.contains(&j)
                    && bj.0.z > bi.0.z + 0.5
                    && touching(i, j)
                    && !(0..n).any(|k| k != i && k != j && boxes[k].is_some_and(|bk| bk.1.z <= bj.0.z + 1.0 || overlap3(bj, bk)) && touching(j, k))
                    && on_it(j, bj)
            })
            .collect();
        let pm = &ev.parts[i];
        let (Some(_), Some(mp), Some((mass, _))) = (pm.body.as_ref(), pm.mass_props(), crate::material::mass_of(pm)) else { continue };
        let near = |k: usize| boxes[k].is_some_and(|bk| (0..3).all(|a| bk.0[a] <= bi.1[a] + LOOSE + 1.0 && bk.1[a] >= bi.0[a] - LOOSE - 1.0));
        let fixed: Vec<Fixed> = (0..n).filter(|&k| k != i && !carried.contains(&k) && !floating.contains(&k) && near(k)).filter_map(|k| Some(Fixed { name: &ev.parts[k].name, body: ev.parts[k].body.as_ref()?, mesh: meshes[k].as_ref() })).collect();
        let mut loads = Vec::new();
        let mut load_mass = 0.0;
        for &j in &carried {
            let q = &ev.parts[j];
            if let (Some(qm), Some((g, _))) = (q.mass_props(), crate::material::mass_of(q)) {
                loads.push((v3(0.0, 0.0, -g / 1000.0 * panda_lang::units::G), qm.centroid));
                load_mass += g;
            }
        }
        let pad = v3(LOOSE + 2.0, LOOSE + 2.0, LOOSE + 2.0);
        let o = release_mesh(meshes[i].clone().unwrap(), mass, mp.centroid, &fixed, &Motion { friction: FRICTION, loads, limit: LOOSE, within: Some((bi.0 - pad, bi.1 + pad)) });
        count += usize::from(o.end != End::Overlaps);
        let names: Vec<String> = carried.iter().map(|&j| format!("`{}`", ev.parts[j].name)).collect();
        let kg = |g: f64| if g >= 1000.0 { format!("{} kg", r1(g / 1000.0)) } else { format!("{} g", trim(g.round())) };
        let with = if names.is_empty() { String::new() } else { format!(" with {} ({}) on it", list(&names, 3), kg(load_mass)) };
        match o.end {
            End::Held | End::Wedged => {
                let holders = parts_of(&o, o.rests.iter().flat_map(|p| p.owners.iter().copied()));
                // Said where it says something: mounted on something not made here, or carrying it.
                let on_ref = o.rests.iter().flat_map(|p| p.owners.iter()).any(|&w| ev.parts.iter().any(|q| q.reference && q.name == o.owners[w].part));
                if on_ref || !carried.is_empty() {
                    let settles = if o.moved < 0.05 { String::new() } else { format!(", settling {} mm", trim((o.moved * 100.0).round() / 100.0)) };
                    facts.push((i, format!("stays on {}{with} as modelled{settles}", list(&holders, 3))));
                }
            }
            End::FellOut | End::TooFar | End::Steps => {
                let from = parts_of(&o, o.path.iter().copied());
                let from = if from.is_empty() { String::new() } else { format!(" from {}", list(&from, 3)) };
                let deg = o.turned.to_degrees();
                let what = match &o.pivot {
                    Some(p) if deg >= 3.0 => format!("it turns {} deg about {} near {}", r1(deg), list(&owners_of(&o, p.owners.iter().copied()), 2), pt(p.at)),
                    _ => match o.path.first() {
                        Some(&w) => format!("it slides {} along {}", crate::checks::heading(o.shift), owner_name(&o.owners[w])),
                        None => "nothing holds it".into(),
                    },
                };
                let weight = if carried.is_empty() { "its own weight" } else { "its weight and theirs" };
                // Straight down past what it touches (a comb on a vertical bundle, a ring on a
                // post): only something under it can hold it, as nothing grips.
                let down = !(o.pivot.is_some() && deg >= 3.0) && o.shift.z < -0.7 * o.shift.length();
                let grip = if down {
                    "nothing grips in the model: a press or crush fit gives no grip force, and friction counts only where its weight presses faces together, so on a vertical rod, post or bundle only shape holds it: a lip, hook or shoulder under it, or a face it sits on. "
                } else {
                    ""
                };
                warns.push(
                    Diag::warning("W0541", format!("`{}` comes loose{from}{with}: under {weight} {what}", pm.name), span_of(&pm.name))
                        .fix(format!("{grip}hook it on: a peg needs a lip or a hook behind the board (a straight peg levers out), a shelf on pins needs holes as deep as the pins, a clip needs a lip past the edge it holds. If it is screwed on, model the screw holes (`cut hole(M3 clearance) …`) so the build knows; `check moves(part, load: …)` gives how far it goes")),
                );
            }
            End::Overlaps => {}
        }
    }
    for (i, f) in facts {
        ev.parts[i].settles = Some(f);
    }
    ev.diags.extend(warns);
    model.notes.extend(crate::Note::all("N0303", moved_notes));
    count
}

/// `part phone reference dropped { … }`: let go where it is modelled, onto the parts written
/// before it, and moved to where it comes to rest; every check after sees it there.
pub(crate) fn drop_in_place(ev: &mut Ev, pm: &mut crate::PartModel, p: &panda_lang::ast::Part, model: &mut Model) {
    let Some(body) = pm.body.as_ref() else { return };
    let span = p.name.span;
    let name = pm.name.clone();
    let fixed: Vec<Fixed> = ev.parts.iter().filter_map(|q| Some(Fixed { name: &q.name, body: q.body.as_ref()?, mesh: None })).collect();
    if fixed.is_empty() {
        ev.diags.push(
            Diag::error("E0541", format!("`{name}` is dropped, but nothing is written before it to land on"), span)
                .fix("write it after the parts it rests on (it falls onto those)"),
        );
        return;
    }
    let Some(mp) = pm.mass_props() else { return };
    let mesh = crate::rigid::mesh_of(body);
    let all = fixed.iter().filter_map(|f| f.body.bounds()).chain(body.bounds()).fold(None, |acc: Option<(Vec3, Vec3)>, (lo, hi)| Some(acc.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi)))));
    let Some(scene) = all else { return };
    let mass = crate::material::mass_of(pm).map_or(1.0, |m| m.0);
    let motion = Motion { friction: crate::checks::friction_for(pm), loads: Vec::new(), limit: 4.0 * (scene.1 - scene.0).length() + 100.0, within: None };
    let o = release_mesh(mesh, mass, mp.centroid, &fixed, &motion);
    let on = |o: &Outcome| list(&owners_of(o, o.rests.iter().flat_map(|p| p.owners.iter().copied())), 3);
    match o.end {
        End::Overlaps => {
            let what = o.overlap.as_ref().and_then(|(k, _, _)| o.owners.get(*k)).map_or(String::new(), |w| w.part.clone());
            ev.diags.push(
                Diag::error("E0541", format!("`{name}` is dropped, but where it is modelled it is already inside `{what}`"), span)
                    .fix("model it a little above where it lands, touching nothing: the build lets it fall and moves it there"),
            );
        }
        End::FellOut | End::TooFar => {
            ev.diags.push(
                Diag::warning("W0542", format!("`{name}` is dropped and lands on nothing written before it: it falls past everything"), span)
                    .fix("model it over what it should land on (or write that part before it)"),
            );
        }
        End::Held | End::Wedged | End::Steps => {
            pm.place(&o.placed);
            let still = if o.end == End::Steps { " (still settling when the build stopped following it)" } else { "" };
            let foot = pm.body.as_ref().and_then(|b| b.bounds()).map_or(String::new(), |(lo, _)| format!(", its lowest point at z {}", trim((lo.z * 10.0).round() / 10.0)));
            model.notes.push(crate::Note::new("N0304", format!(
                "dropped: `{name}` falls {} mm and turns {} degrees from where it is modelled, and rests on {} with its centre at {}{foot}{still}; it is checked there",
                trim((o.moved * 10.0).round() / 10.0),
                trim((o.turned.to_degrees() * 10.0).round() / 10.0),
                on(&o),
                pt(o.center)
            )));
        }
    }
}
