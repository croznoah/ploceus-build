//! What happens to parts let go where they are modelled, worked out on every build with the
//! quasi-static engine in `rigid` (the `moves` and `lands` checks ask the same on demand):
//!
//! - A bought or reference part touching nothing, with something under it (a die modelled at the top of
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

use ploceus_geom::math::Math;
use crate::checks::{FRICTION, owner_name, part_spans, pt};
use crate::rigid::{End, Fixed, Motion, Outcome, release_mesh};
use crate::{Ev, Model};
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::{Mesh, ray_hits};
use ploceus_lang::Diag;
use ploceus_lang::ast::File;
use ploceus_lang::units::trim;
use std::cell::OnceCell;

/// What a part weighs (g; one of an unknown material 1 g) and where.
fn weight(pm: &crate::PartModel) -> Option<(f64, Vec3)> {
    let at = pm.mass_props()?.centroid;
    Some(crate::material::weight_of(pm).map_or((1.0, at), |w| (w.grams, w.at)))
}

/// Drops and held parts followed per build, at most.
const MAX_DROPS: usize = 3;
const MAX_HELD: usize = 4;
/// A held part that moves this far (mm) has come loose.
const LOOSE: f64 = 10.0;

/// Sloped snap hooks against what pulls a held part off, by virtual work over its first
/// millimetre of coming loose (N·mm): the work its weight and what it carries do, the work the
/// loads written on it do, and the work the hooks take before they pull off.
struct Tally {
    base: f64,
    user: f64,
    cap: f64,
    /// How far, all told, the hooks are pulled along their arms (mm).
    pulled: f64,
    /// The work its own weight alone does (part of `base`).
    own: f64,
}

impl Tally {
    fn drive(&self) -> f64 {
        self.base + self.user
    }
}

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
fn walled_in(body: &ploceus_kernel::Body, p: Vec3) -> bool {
    [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y].iter().all(|d| ray_hits(body, p, *d).iter().any(|(t, _)| *t > 1e-6))
}

/// Reference parts held by something not modelled, so never dropped: hardware set where a
/// `hardware … at` line or a screw hole puts it, or a level rod (a screw, a dowel, a pin, three
/// times as long as it is wide) whose centre is out past every other part along its length:
/// a screw standing for one into a wall that is not modelled.
fn mounted_refs(ev: &Ev, file: &File, boxes: &[Option<(Vec3, Vec3)>]) -> Vec<bool> {
    use ploceus_lang::ast::{ExprKind, Item};
    let n = ev.parts.len();
    let extent_of = |part: &str, feat: &str| -> Option<(Vec3, Vec3)> {
        let pm = ev.parts.iter().find(|p| p.name == part)?;
        let base = crate::value::split_copy(feat).0;
        pm.features.iter().find(|f| f.name == base).and_then(|f| f.extent)
    };
    let mut sites: Vec<(Vec3, Vec3)> = Vec::new();
    fn walk(e: &ploceus_lang::ast::Expr, out: &mut Vec<(String, String)>) {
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
    for pm in ev.parts.iter().filter(|p| !p.given) {
        sites.extend(pm.screws.iter().filter_map(|(f, ..)| extent_of(&pm.name, f)));
    }
    // What is bought and screwed on through its own holes, however deep they are named
    // (`castor.plate.holes`): into wood, no screw path says so.
    fn root(e: &ploceus_lang::ast::Expr) -> Option<&str> {
        match &e.kind {
            ExprKind::Name(n) => Some(n),
            ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => root(base),
            _ => None,
        }
    }
    let through: Vec<&str> = file
        .items
        .iter()
        .filter_map(|i| if let Item::Hardware { words, custom, clauses, .. } = i { Some((words, *custom, clauses)) } else { None })
        .filter(|(words, custom, _)| words.iter().any(|w| w.contains("screw") || w.contains("bolt")) || crate::hardware::thing(words, *custom, &[]).screw.is_some())
        .flat_map(|(_, _, c)| c.iter().filter(|c| c.kw.name == "at").filter_map(|c| c.value.as_ref()))
        .flat_map(|v| if let ExprKind::List(l) = &v.kind { l.iter().filter_map(root).collect() } else { Vec::from_iter(root(v)) })
        .filter(|n| ev.part_index.get(*n).and_then(|&i| ev.parts.get(i)).is_some_and(|p| p.bought))
        .collect();
    // In the hole, not beside it: the site's middle is inside the reference (a phone leaning
    // on the plate a screw hole goes through is not held by the screw).
    let meets = |a: (Vec3, Vec3), b: (Vec3, Vec3)| (0..3).all(|k| (b.0[k] + b.1[k]) * 0.5 > a.0[k] - 0.5 && (b.0[k] + b.1[k]) * 0.5 < a.1[k] + 0.5);
    (0..n)
        .map(|j| {
            let (Some(bj), true) = (boxes[j], ev.parts[j].given) else { return false };
            if sites.iter().any(|s| meets(bj, *s)) {
                return true;
            }
            if through.contains(&ev.parts[j].name.as_str()) {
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

/// A part's mesh as `near` reads it: made once a build, for every pair the part is in.
struct Surface<'a> {
    mesh: &'a Mesh,
    tree: OnceCell<std::sync::Arc<crate::KeptTree>>,
    points: OnceCell<Vec<Vec3>>,
}

impl Surface<'_> {
    fn tree(&self) -> &crate::TriTree {
        self.tree.get_or_init(|| crate::tree_of(self.mesh))
    }
    /// The points `crate::nearest` measures from: the vertices, and every millimetre along the
    /// edges.
    fn points(&self) -> &[Vec3] {
        self.points.get_or_init(|| crate::edge_points(self.mesh))
    }
    /// `crate::nearest(self, other, 1.0) <= 0.8`: whether a point of this part is that near
    /// the other's surface (`bb`: its box). The first one found settles it.
    fn near(&self, other: &Surface, bb: (Vec3, Vec3)) -> bool {
        let mut best = 1.0;
        let mut hint = usize::MAX;
        for &p in self.points() {
            if (0..3).any(|k| p[k] < bb.0[k] - 1.0 || p[k] > bb.1[k] + 1.0) {
                continue;
            }
            if let Some((d, _, t)) = other.tree().nearest_tri_hint(p, best, hint) && d < best {
                hint = t;
                best = d;
                if best <= 0.8 {
                    return true;
                }
            }
        }
        false
    }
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
    let surfaces: Vec<Option<Surface>> = meshes.iter().map(|m| m.as_ref().map(|mesh| Surface { mesh, tree: OnceCell::new(), points: OnceCell::new() })).collect();
    let mut touch: Vec<Option<bool>> = vec![None; n * n];
    let mut touching = |i: usize, j: usize| -> bool {
        if i == j {
            return false;
        }
        let (lo_i, hi_i) = (i.min(j), i.max(j));
        let k = lo_i * n + hi_i;
        if let Some(t) = touch[k] {
            return t;
        }
        let t = match (&boxes[i], &boxes[j]) {
            (Some(a), Some(b)) if !(0..3).any(|k| a.0[k] > b.1[k] + 1.0 || b.0[k] > a.1[k] + 1.0) => {
                crate::cache::memo(
                    || crate::reads::Fp::new("settle touching").key(ev.parts.body(lo_i)).key(ev.parts.body(hi_i)).end(),
                    || {
                        // Both ways: a big wall's corners are far from a small clip on it, and the
                        // answer must not hang on which was asked first.
                        let (sa, sb) = (surfaces[i].as_ref().unwrap(), surfaces[j].as_ref().unwrap());
                        sa.near(sb, *b) || sb.near(sa, *a)
                    },
                )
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
    let mut mounted = mounted_refs(ev, file, &boxes);
    // Of what is bought as one thing, the lowest part carries the others.
    for t in &ev.one_thing {
        let of: Vec<usize> = t.iter().filter_map(|p| ev.part_index.get(p).copied()).filter(|&i| boxes.get(i).is_some_and(|b| b.is_some())).collect();
        let low = of.iter().copied().min_by(|&a, &b| boxes[a].unwrap().0.z.total_cmp(&boxes[b].unwrap().0.z));
        of.iter().filter(|&&i| Some(i) != low).for_each(|&i| mounted[i] = true);
    }

    // Reference parts touching nothing, over something: they fall.
    let floating: Vec<usize> = (0..n)
        .filter(|&j| {
            let Some(bj) = boxes[j] else { return false };
            ev.parts[j].given
                && !mounted[j]
                && (0..n).any(|k| k != j && boxes[k].is_some_and(|bk| bk.0.x < bj.1.x && bk.1.x > bj.0.x && bk.0.y < bj.1.y && bk.1.y > bj.0.y && bk.0.z < bj.0.z))
                && !(0..n).any(|k| touching(j, k))
        })
        .collect();
    // Each of these parts let go alone among the others (the ones floating left out): where it
    // ends, and where its centre of mass was. None: nothing to follow.
    let let_go = |parts: &[usize]| -> Vec<Option<(Outcome, Vec3)>> {
        crate::ahead::each(&parts[..parts.len().min(MAX_DROPS)], |&j| {
            let pm = &ev.parts[j];
            let fixed: Vec<Fixed> = (0..n).filter(|k| *k != j && !floating.contains(k)).filter_map(|k| Some(Fixed { name: &ev.parts[k].name, body: ev.parts[k].body.as_ref()?, mesh: meshes[k].as_ref() })).collect();
            let mesh = meshes[j].as_ref()?;
            if fixed.is_empty() {
                return None;
            }
            let (mass, com) = weight(pm)?;
            let motion = Motion { friction: crate::checks::friction_for(pm), loads: Vec::new(), limit: 4.0 * (scene.1 - scene.0).length() + 100.0, within: None };
            Some((release_mesh(mesh.clone(), mass, com, &fixed, &motion), com))
        })
    };
    let mut warns: Vec<Diag> = Vec::new();
    for (&j, o) in floating.iter().zip(let_go(&floating)) {
        let pm = &ev.parts[j];
        let Some((o, start)) = o else { continue };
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
                let inside = ev.parts.iter().enumerate().find(|(k, q)| {
                    *k != j
                        && !q.given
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
    // (Nor one the design says is `fixed`: to a wall, which is not modelled.)
    let held = |name: &str| fastened(name) || model.loads.iter().any(|c| c.supports.iter().any(|s| !s.pushes && s.part == name));
    let hovering = crate::hover::hovering(ev, &boxes, meshes, &floating, &held);
    for (&j, o) in hovering.iter().zip(let_go(&hovering)) {
        let pm = &ev.parts[j];
        let Some((o, start)) = o else { continue };
        count += usize::from(o.end != End::Overlaps);
        let on = owners_of(&o, o.rests.iter().flat_map(|p| p.owners.iter().copied()));
        if let Some(d) = crate::hover::warning(pm, &o, start, boxes[j].map(|b| b.0.z), &list(&on, 3), span_of(&pm.name)) {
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
        let mut rays: Vec<Option<ploceus_kernel::Rays>> = ev.parts.iter().map(|p| p.body.as_ref().map(ploceus_kernel::Rays::new)).collect();
        for &p in m.positions.iter().filter(|p| p.z <= b.0.z + 0.5) {
            // Parts whose box is well clear of the point (a mesh is within a hair of its part)
            // have nothing this close under it.
            for k in (0..n).filter(|&k| k != j && boxes[k].is_none_or(|(lo, hi)| p.x > lo.x - 1.0 && p.x < hi.x + 1.0 && p.y > lo.y - 1.0 && p.y < hi.y + 1.0 && p.z < hi.z + 2.0)) {
                let Some(ob) = ev.parts[k].body.as_ref() else { continue };
                let o = p + v3(0.0, 0.0, 0.01);
                for (t, f) in rays[k].as_mut().map_or_else(Vec::new, |r| r.hits(o, v3(0.0, 0.0, -1.0))) {
                    if t > 0.8 {
                        continue;
                    }
                    let q = o - v3(0.0, 0.0, t);
                    let uv = ob.surface_of(f).project(q);
                    if ob.face_normal(f, uv.x, uv.y).z < (2.0f64).to_radians().dcos() {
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
    // What the design is `mounted on`, where that is drawn as a part: it holds the rest.
    let wall = file.items.iter().find_map(|i| match i {
        ploceus_lang::ast::Item::Settings { kind, name: Some(on), .. } if kind.name == "mounted" => Some(on.name.as_str()),
        _ => None,
    });
    let propped: Vec<usize> = (0..n)
        .filter(|&j| {
            let pm = &ev.parts[j];
            if !pm.given || pm.fixed || wall == Some(pm.name.as_str()) || mounted[j] || floating.contains(&j) || fastened(&pm.name) {
                return false;
            }
            let Some(bj) = boxes[j] else { return false };
            let vol = |b: (Vec3, Vec3)| (b.1.x - b.0.x) * (b.1.y - b.0.y) * (b.1.z - b.0.z);
            let made: Vec<usize> = (0..n).filter(|&k| !ev.parts[k].given && touching(j, k)).collect();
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
                        || (0..n).any(|m| m != j && m != k && ev.parts[m].given && boxes[m].is_some_and(|bm| vol(bm) > vol(bj)) && touching(k, m))
                });
                if !anchored {
                    return false;
                }
            }
            (0..n).any(|k| touching(j, k)) && (!stands(j) || !rests(j))
        })
        .collect();
    let mut moved_notes: Vec<String> = Vec::new();
    for (&j, o) in propped.iter().zip(let_go(&propped)) {
        let pm = &ev.parts[j];
        let Some((o, start)) = o else { continue };
        count += usize::from(o.end != End::Overlaps);
        let gone = o.center.distance(start);
        // (A few mm, held at the end: the play of the seat it is in.)
        if gone < if matches!(o.end, End::Held | End::Wedged) { 4.0 } else { 2.0 } {
            continue;
        }
        let name = &pm.name;
        // (A bought foot under it all, stuck on from below: it is stood on, and goes nowhere.)
        if pm.bought && boxes[j].is_some_and(|b| b.0.z < scene.0.z + 0.05 && b.1.z < scene.0.z + 0.15 * (scene.1.z - scene.0.z).max(20.0)) {
            continue;
        }
        let resting: Vec<usize> = o.rests.iter().flat_map(|p| p.owners.iter().copied()).collect();
        let along = owners_of(&o, o.path.iter().copied().filter(|w| !resting.contains(w)));
        let via = if along.is_empty() { String::new() } else { format!(", after touching {}", list(&along, 4)) };
        let via = match (pm.given, pm.bought) {
            // (Part of the design, so the design holds it.)
            (_, true) => format!("{via} (say what holds it: screws or a joint, or a seat it rests in; glue or tape is not modelled, and needs no more than a word in your reply)"),
            (true, _) => format!("{via} (held by something that is not modelled, like a pole or a wall? Write `part {name} reference fixed`)"),
            _ => via,
        };
        let via = if ev.mounted && !pm.given { format!("{via} (if what the design is `mounted on` holds it, this is as it should be: that is not modelled)") } else { via };
        match o.end {
            End::Held | End::Wedged => moved_notes.push(format!("drops: `{name}`, let go where it is modelled, does not stay: it moves {} mm and comes to rest on {} with its centre at {}{via}", r1(gone), list(&owners_of(&o, resting.iter().copied()), 3), pt(o.center))),
            End::FellOut => moved_notes.push(format!("drops: `{name}`, let go where it is modelled, does not stay: it falls clear of everything near x {}, y {}{via}", r1(o.center.x), r1(o.center.y))),
            End::TooFar | End::Steps => moved_notes.push(format!("drops: `{name}`, let go where it is modelled, does not stay: it is still moving at {} after {} steps{via}", pt(o.center), o.steps)),
            End::Overlaps => {}
        }
    }
    // Parts on a wall or ceiling not modelled: held by a `fixed` face that does not face down,
    // or by level screws into nothing. A made part touching one hangs on it (a bin on a wall
    // plate's pegs), even where it reaches lower than the plate.
    let hung: Vec<bool> = (0..n)
        .map(|k| {
            let pk = &ev.parts[k];
            let fixed_side = model.loads.iter().any(|c| c.supports.iter().any(|s| s.part == pk.name && s.faces.normal.length() > 0.5 && s.faces.normal.z > -0.5));
            // Screws into nothing (`screwed` pairs a part with itself for those).
            let wall_screws = screwed.iter().any(|(a, b)| *a == pk.name && *b == pk.name) && pk.screws.iter().any(|(_, _, _, frames)| frames.iter().any(|f| f.z.z.abs() < 0.5));
            fixed_side || wall_screws
        })
        .collect();
    let held: Vec<usize> = (0..n)
        .filter(|&i| {
            let pm = &ev.parts[i];
            let Some(bi) = boxes[i] else { return false };
            // `fixed`, or on a wall itself: held where it is, not let go.
            let fixed_own = model.loads.iter().any(|c| c.supports.iter().any(|s| s.part == pm.name));
            if pm.given || fastened(&pm.name) || hung[i] || fixed_own {
                return false;
            }
            let others: Vec<usize> = (0..n).filter(|&k| !floating.contains(&k) && touching(i, k)).collect();
            // Hung on a part on a wall: held by it, unless both stand on the same floor.
            let on_wall = !hung[i] && others.iter().any(|&k| hung[k] && boxes[k].is_some_and(|bk| !(bi.0.z <= scene.0.z + 0.5 && bk.0.z <= scene.0.z + 0.5 && stands(i))));
            on_wall || others.iter().any(|&k| boxes[k].is_some_and(|bk| bk.0.z < bi.0.z - 0.1)) || (!others.is_empty() && !stands(i))
        })
        .collect();
    // Held parts past the cap: not let go, said in the build's "not checked".
    let unfollowed: Vec<String> = held.iter().skip(MAX_HELD).map(|&i| format!("`{}`", ev.parts[i].name)).collect();
    if !unfollowed.is_empty() {
        model.notes.push(crate::Note::new("N0640", format!("let go: only the first {MAX_HELD} parts held up by others are let go each build; not checked whether {} stay on (check one with `check moves(part, load: …)`)", list(&unfollowed, 4))));
    }
    let mut facts: Vec<(usize, String)> = Vec::new();
    // (part, load case) let go with that case's loads.
    let mut judged: Vec<(String, String)> = Vec::new();
    struct HeldJob {
        i: usize,
        bi: (Vec3, Vec3),
        carried: Vec<usize>,
        fixed_ix: Vec<usize>,
        holds: Vec<(crate::snaps::Holding, bool)>,
        stripped: Vec<Option<Mesh>>,
        mesh_i: Mesh,
        mass: f64,
        centroid: Vec3,
        loads: Vec<(Vec3, Vec3)>,
        load_mass: f64,
        cases: Vec<(String, Vec<(Vec3, Vec3)>, String)>,
    }
    let mut held_jobs: Vec<HeldJob> = Vec::new();
    for &i in held.iter().take(MAX_HELD) {
        let bi = boxes[i].unwrap();
        let overlap3 = |a: (Vec3, Vec3), b: (Vec3, Vec3)| (0..3).all(|k| a.1[k].min(b.1[k]) - a.0[k].max(b.0[k]) > 1.0);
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
                ev.parts[j].given
                    && !floating.contains(&j)
                    && bj.0.z > bi.0.z + 0.5
                    && touching(i, j)
                    && !(0..n).any(|k| k != i && k != j && boxes[k].is_some_and(|bk| bk.1.z <= bj.0.z + 1.0 || overlap3(bj, bk)) && touching(j, k))
                    && on_it(j, bj)
            })
            .collect();
        let pm = &ev.parts[i];
        let (Some(body_i), Some(w)) = (pm.body.as_ref(), crate::material::weight_of(pm)) else { continue };
        let near = |k: usize| boxes[k].is_some_and(|bk| (0..3).all(|a| bk.0[a] <= bi.1[a] + LOOSE + 1.0 && bk.1[a] >= bi.0[a] - LOOSE - 1.0));
        let mut sibling = |k: usize| held.contains(&k) && !hung[k] && (0..n).any(|w| hung[w] && touching(i, w) && touching(k, w));
        let fixed_ix: Vec<usize> = (0..n).filter(|&k| k != i && !carried.contains(&k) && !floating.contains(&k) && near(k) && ev.parts[k].body.is_some() && !sibling(k)).collect();
        let mut holds: Vec<(crate::snaps::Holding, bool)> = Vec::new();
        for &k in &fixed_ix {
            let kb = ev.parts[k].body.as_ref().unwrap();
            holds.extend(crate::snaps::sloped_holds(ev, model, k, body_i).into_iter().map(|h| (h, false)));
            for h in crate::snaps::sloped_holds(ev, model, i, kb) {
                if !holds.iter().any(|(g, _)| g.name == h.name) {
                    holds.push((h, true));
                }
            }
        }
        let strip = |k: usize, feats: &[&str]| -> Option<Mesh> {
            if feats.is_empty() {
                return None;
            }
            let b = ev.parts[k].body.as_ref()?;
            let m = meshes[k].clone().unwrap_or_else(|| crate::rigid::mesh_of(b));
            let keep: Vec<usize> = (0..m.triangles.len()).filter(|&t| !feats.contains(&b.faces[m.tri_face[t].ix()].tag.feature.as_str())).collect();
            Some(Mesh { positions: m.positions.clone(), triangles: keep.iter().map(|&t| m.triangles[t]).collect(), tri_face: keep.iter().map(|&t| m.tri_face[t]).collect() })
        };
        let stripped: Vec<Option<Mesh>> = fixed_ix
            .iter()
            .map(|&k| {
                let f: Vec<&str> = holds.iter().filter(|(h, own)| !own && h.part == k).map(|(h, _)| h.feature.as_str()).collect();
                strip(k, &f)
            })
            .collect();
        let own: Vec<&str> = holds.iter().filter(|(_, own)| *own).map(|(h, _)| h.feature.as_str()).collect();
        let mesh_i = strip(i, &own).unwrap_or_else(|| meshes[i].clone().unwrap());
        let mut loads = Vec::new();
        let mut load_mass = 0.0;
        for &j in &carried {
            let q = &ev.parts[j];
            if let Some(w) = crate::material::weight_of(q) {
                loads.push((v3(0.0, 0.0, -w.grams / 1000.0 * ploceus_lang::units::G), w.at));
                load_mass += w.grams;
            }
        }
        let cases: Vec<(String, Vec<(Vec3, Vec3)>, String)> = model
            .loads
            .iter()
            .filter_map(|c| {
                let ls: Vec<&crate::loads::Load> = c.loads.iter().filter(|l| l.part == pm.name && l.kind != crate::loads::LoadKind::Torque).collect();
                let text: Vec<String> = ls.iter().map(|l| format!("{} N {} on `{}`", r1(l.resultant().length()), crate::checks::heading(l.resultant()), l.what)).collect();
                (!ls.is_empty()).then(|| (c.name.clone(), ls.iter().map(|l| (l.resultant(), l.point + l.high)).collect(), list(&text, 2)))
            })
            .take(2)
            .collect();
        held_jobs.push(HeldJob { i, bi, carried, fixed_ix, holds, stripped, mesh_i, mass: w.grams, centroid: w.at, loads, load_mass, cases });
    }

    // Run independent held-part rigid-body simulations in parallel across cores.
    let held_runs: Vec<(usize, Vec<(Option<usize>, Outcome, Option<Tally>)>)> = crate::ahead::each(&held_jobs, |job| {
        let fixed: Vec<Fixed> = job
            .fixed_ix
            .iter()
            .zip(&job.stripped)
            .map(|(&k, s)| Fixed { name: &ev.parts[k].name, body: ev.parts[k].body.as_ref().unwrap(), mesh: s.as_ref().or(meshes[k].as_ref()) })
            .collect();
        let pad = v3(LOOSE + 2.0, LOOSE + 2.0, LOOSE + 2.0);
        let motion = |extra: &[(Vec3, Vec3)], limit: f64| Motion {
            friction: FRICTION,
            loads: job.loads.iter().chain(extra).copied().collect(),
            limit,
            within: Some((job.bi.0 - pad, job.bi.1 + pad)),
        };
        let mut local_count = 0usize;
        let mut runs: Vec<(Option<usize>, Outcome, Option<Tally>)> = Vec::new();
        // Alone, then with each load case; past one it comes loose in, nothing is asked.
        let all: Vec<Option<usize>> = std::iter::once(None).chain((0..job.cases.len()).map(Some)).collect();
        let followed = crate::ahead::each(&all, |case_ix| {
            let extra: &[(Vec3, Vec3)] = case_ix.map_or(&[], |ci| job.cases[ci].1.as_slice());
            let o = release_mesh(job.mesh_i.clone(), job.mass, job.centroid, &fixed, &motion(extra, LOOSE));
            let t = if job.holds.is_empty() || matches!(o.end, End::Held | End::Wedged | End::Overlaps) {
                None
            } else {
                let probe = release_mesh(job.mesh_i.clone(), job.mass, job.centroid, &fixed, &motion(extra, 1.0));
                let d = |p: Vec3| probe.placed.to_world(p) - p;
                let weight = v3(0.0, 0.0, -job.mass / 1000.0 * ploceus_lang::units::G);
                let own = weight.dot(d(job.centroid));
                let base = own + job.loads.iter().map(|(f, p)| f.dot(d(*p))).sum::<f64>();
                let user = extra.iter().map(|(f, p)| f.dot(d(*p))).sum::<f64>();
                let s: Vec<f64> = job.holds.iter().map(|(h, own)| if *own { -d(h.at).dot(h.pull) } else { d(h.at).dot(h.pull) }.max(0.0)).collect();
                let cap = job.holds.iter().zip(&s).map(|((h, _), s)| h.force * s).sum();
                Some(Tally { base, user, cap, pulled: s.iter().sum(), own })
            };
            (*case_ix, o, t)
        });
        for (case_ix, o, t) in followed {
            local_count += usize::from(o.end != End::Overlaps);
            let hooked = t.as_ref().is_some_and(|t| t.pulled > 1e-6 && t.cap >= t.drive());
            let loose = matches!(o.end, End::FellOut | End::TooFar | End::Steps) && !hooked;
            runs.push((case_ix, o, t));
            if loose {
                break;
            }
        }
        (local_count, runs)
    });

    for (job, (local_count, runs)) in held_jobs.iter().zip(&held_runs) {
        count += local_count;
        let i = job.i;
        let bi = job.bi;
        let pm = &ev.parts[i];
        let carried = &job.carried;
        let holds = &job.holds;
        let mass = job.mass;
        let load_mass = job.load_mass;
        let cases = &job.cases;
        for (case_ix, o, _) in runs {
            if let Some(ci) = case_ix
                && o.end != End::Overlaps
            {
                judged.push((pm.name.clone(), cases[*ci].0.clone()));
            }
        }
        let names: Vec<String> = carried.iter().map(|&j| format!("`{}`", ev.parts[j].name)).collect();
        let kg = |g: f64| if g >= 1000.0 { format!("{} kg", r1(g / 1000.0)) } else { format!("{} g", trim(g.round())) };
        let with = if names.is_empty() { String::new() } else { format!(" with {} ({}) on it", list(&names, 3), kg(load_mass)) };
        let hook_names: Vec<String> = holds.iter().map(|(h, _)| format!("`{}`", h.name)).collect();
        let hooks_say = |t: &Tally, extra: &[(Vec3, Vec3)]| -> String {
            let give = holds.iter().map(|(h, _)| h.force).fold(f64::INFINITY, f64::min);
            let release = holds.iter().map(|(h, _)| h.release).fold(0.0, f64::max);
            if t.pulled < 1e-6 {
                return format!("; its snap hooks {} ({} deg holding faces) do not stop this: it comes away without pulling on them", list(&hook_names, 3), trim(release));
            }
            let mut out = format!("; its snap hooks {} ({} deg holding faces) pull off at {} N each, and holding it takes {} N each", list(&hook_names, 3), trim(release), r1(give), r1(t.drive() / t.pulled));
            let total: Vec3 = extra.iter().fold(Vec3::ZERO, |a, (f, _)| a + *f);
            if t.user > 1e-9 && total.length() > 1e-9 {
                let k = ((t.cap - t.base) / t.user).max(0.0);
                let newtons = k * total.length();
                out += &format!(": the load it holds there is about {} N ({})", r1(newtons), kg(newtons / ploceus_lang::units::G * 1000.0));
            }
            out
        };
        let user_text = |c: &(String, Vec<(Vec3, Vec3)>, String)| format!(" and the loads of case `{}` ({})", c.0, c.2);
        let (case_ix, o, t) = runs.last().unwrap();
        let case = case_ix.map(|ci| &cases[ci]);
        let extra: &[(Vec3, Vec3)] = case.map_or(&[], |c| c.1.as_slice());
        let hooked = t.as_ref().is_some_and(|t| t.pulled > 1e-6 && t.cap >= t.drive());
        match o.end {
            _ if hooked || matches!(o.end, End::Held | End::Wedged) => {
                let mut holders = parts_of(o, o.rests.iter().flat_map(|p| p.owners.iter().copied()));
                // Said where it says something: mounted on something not made here, carrying
                // it, held by sloped hooks, or under loads written on it.
                let on_ref = o.rests.iter().flat_map(|p| p.owners.iter()).any(|&w| ev.parts.iter().any(|q| q.given && q.name == o.owners[w].part));
                let loaded = if cases.is_empty() { String::new() } else { format!(" and under the loads of case{} {}", if cases.len() == 1 { "" } else { "s" }, list(&cases.iter().map(|c| format!("`{}`", c.0)).collect::<Vec<_>>(), 2)) };
                let by_hooks = match t.as_ref().filter(|_| hooked) {
                    Some(t) => {
                        for (h, _) in holds {
                            let p = format!("`{}`", ev.parts[h.part].name);
                            if h.part != i && !holders.contains(&p) {
                                holders.push(p);
                            }
                        }
                        // What more it holds: weight added at its centre of mass (what it is
                        // filled with), by the same work.
                        let more = if t.own > 1e-9 { format!("; about {} more in it, at its centre of mass, pulls them off", kg(mass * (t.cap - t.drive()).max(0.0) / t.own)) } else { String::new() };
                        format!(", held by its snap hooks {} (it needs {} N of each, they pull off at {} N{more})", list(&hook_names, 3), r1(t.drive() / t.pulled), r1(holds.iter().map(|(h, _)| h.force).fold(f64::INFINITY, f64::min)))
                    }
                    None => String::new(),
                };
                if on_ref || !carried.is_empty() || hooked || !cases.is_empty() {
                    let settles = if o.moved < 0.05 || hooked { String::new() } else { format!(", settling {} mm", trim((o.moved * 100.0).round() / 100.0)) };
                    facts.push((i, format!("stays on {}{with} as modelled{loaded}{settles}{by_hooks}", list(&holders, 3))));
                }
            }
            // Standing on its own bottom, the lowest thing in the design, and it only drops
            // straight down, not turning: it stands on the table (a tray on the desk under a wall plate).
            End::FellOut | End::TooFar | End::Steps if bi.0.z <= scene.0.z + 0.5 && stands(i) && o.turned.to_degrees() < (if (0..n).any(|k| hung[k] && touching(i, k)) { 1.0 } else { 10.0 }) && o.shift.z < -0.9 * o.shift.length() => {
                let from: Vec<String> = (0..n).filter(|&k| hung[k] && touching(i, k)).map(|k| format!("`{}`", ev.parts[k].name)).collect();
                facts.push((i, format!("taken as standing on a table at z {} (its bottom is the lowest in the design): with nothing under it, it drops straight off {}", trim((bi.0.z * 10.0).round() / 10.0), list(&from, 3))));
            }
            End::Held | End::Wedged | End::FellOut | End::TooFar | End::Steps => {
                let from = parts_of(o, o.path.iter().copied());
                let from = if from.is_empty() { String::new() } else { format!(" from {}", list(&from, 3)) };
                let deg = o.turned.to_degrees();
                let what = match &o.pivot {
                    Some(p) if deg >= 3.0 => format!("it turns {} deg about {} near {}", r1(deg), list(&owners_of(o, p.owners.iter().copied()), 2), pt(p.at)),
                    _ => match o.path.first() {
                        Some(&w) => format!("it slides {} along {}", crate::checks::heading(o.shift), owner_name(&o.owners[w])),
                        None => "nothing holds it".into(),
                    },
                };
                let weight = format!("{}{}", if carried.is_empty() { "its own weight" } else { "its weight and theirs" }, case.map_or(String::new(), user_text));
                let hooks = t.as_ref().map_or(String::new(), |t| hooks_say(t, extra));
                // Straight down past what it touches (a comb on a vertical bundle, a ring on a
                // post): only something under it can hold it, as nothing grips.
                let down = !(o.pivot.is_some() && deg >= 3.0) && o.shift.z < -0.7 * o.shift.length();
                let grip = if down {
                    "nothing grips in the model: a press or crush fit gives no grip force, and friction counts only where its weight presses faces together, so on a vertical rod, post or bundle only shape holds it: a lip, hook or shoulder under it, or a face it sits on. Glued there, write `fixed` on the glued face. "
                } else {
                    ""
                };
                let sloped = if holds.is_empty() {
                    ""
                } else {
                    "a snap hook with a sloped holding face (`release:` under 90) only keeps a part from drifting off: for weight hanging on it, use `release: 90` (it comes off by pushing the hook back), a hook further from where it turns, or a ledge or lip that carries the weight while the hook only locks it. "
                };
                // A sleeve of rubber: held by its own stretch, which is not worked out.
                let rubbery = pm.soft || pm.of.is_some_and(|m| m.row.class == crate::material::Class::Rubber || m.row.e_xy < 500.0);
                let fix = if rubbery && down && holds.is_empty() {
                    format!("the grip of a part stretched or squeezed onto another is not worked out here. If that is what holds `{0}`, work out by hand what pulls it off and write it down: `accept W0541 {0} \"stretch fit\"`; if not, give it a lip or a shoulder that what it sits on carries", pm.name)
                } else {
                    format!("{grip}{sloped}hook it on: a peg needs a lip or a hook behind the board (a straight peg levers out), a shelf on pins needs holes as deep as the pins, a clip needs a lip past the edge it holds. If it is screwed on, model the screw holes (`cut hole(M3 clearance) …`) so the build knows; if something outside the model holds it, say where: `fixed {}.<feature>.<face>`; `check moves(part, load: …)` gives how far it goes", pm.name)
                };
                warns.push(
                    Diag::warning("W0541", format!("`{}` comes loose{from}{with}: under {weight} {what}{hooks}", pm.name), span_of(&pm.name))
                        .fix(fix),
                );
            }
            End::Overlaps => {}
        }
    }
    for (i, f) in facts {
        ev.parts[i].settles = Some(f);
    }
    ev.held_loads = judged;
    ev.diags.extend(warns);
    model.notes.extend(crate::Note::all("N0303", moved_notes));
    count
}

/// `part phone reference dropped { … }`: let go where it is modelled, onto the parts written
/// before it, and moved to where it comes to rest; every check after sees it there.
pub(crate) fn drop_in_place(ev: &mut Ev, pm: &mut crate::PartModel, p: &ploceus_lang::ast::Part, model: &mut Model) {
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
    let Some((mass, com)) = weight(pm) else { return };
    let mesh = crate::rigid::mesh_of(body);
    let all = fixed.iter().filter_map(|f| f.body.bounds()).chain(body.bounds()).fold(None, |acc: Option<(Vec3, Vec3)>, (lo, hi)| Some(acc.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi)))));
    let Some(scene) = all else { return };
    let motion = Motion { friction: crate::checks::friction_for(pm), loads: Vec::new(), limit: 4.0 * (scene.1 - scene.0).length() + 100.0, within: None };
    let o = release_mesh(mesh, mass, com, &fixed, &motion);
    let on = |o: &Outcome| list(&owners_of(o, o.rests.iter().flat_map(|p| p.owners.iter().copied())), 3);
    match o.end {
        End::Overlaps => {
            let what = o.overlap.as_ref().and_then(|(k, _, _)| o.owners.get(*k)).map_or(String::new(), |w| w.part.clone());
            let r = |z: f64| trim((z * 10.0).round() / 10.0);
            let top = ev.parts.iter().find(|p| p.name == what).and_then(|p| p.body.as_ref()?.bounds()).map(|b| b.1.z);
            let heights = match (top, body.bounds()) {
                (Some(t), Some((lo, _))) if t > lo.z => format!(". Its lowest point is at z {} and `{what}` reaches up to z {}: {} mm higher clears all of it", r(lo.z), r(t), r(t - lo.z + 1.0)),
                _ => String::new(),
            };
            ev.diags.push(
                Diag::error("E0541", format!("`{name}` is dropped, but where it is modelled it is already inside `{what}`"), span)
                    .fix(format!("model it a little above where it lands, touching nothing: the build lets it fall and moves it there{heights}")),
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
