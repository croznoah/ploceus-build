//! How the design is put together, as a guide a person follows: the parts and what is bought,
//! step by step, each with the way it goes in, words, and the side to look from.
//!
//! The order is `check assembly_order()`'s (`order`): the assembly taken apart, backwards. What is
//! alike or touches comes out together, so that a step is one place of the design. Bought things
//! listed on `hardware` lines go in as soon as all they pass through is there.
//!
//! Where the design has an `assembly` block, the steps are that one's (`follow`).

use crate::order::{Screws, Step, order};
use crate::plan::Solid;
use crate::{Model, PartModel};
use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_lang::Span;
use std::collections::{HashMap, HashSet};

mod follow;
mod glued;

pub use follow::{Said, Sub};
pub use glued::Glued;

/// One thing that goes in: a part, or one of a hardware line's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    /// Index into `Model::parts`.
    Part(usize),
    /// Index into `Model::hardware`, and into its `placed`.
    Bought(usize, usize),
    /// A nut its screws need that no line buys: index into `Model::hardware`, and into its `nuts`.
    Nut(usize, usize),
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub item: Item,
    /// Toward where it comes from (unit).
    pub from: Vec3,
    /// Which of the step's moves it goes in by: those of one move go in together.
    pub turn: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Stage {
    /// "Legs".
    pub label: String,
    pub text: String,
    pub pieces: Vec<Piece>,
    /// What is already there: all of the steps before, or those of the same set of parts.
    pub before: Vec<Item>,
    /// For each move of the step, from where to see it: toward the eye (unit).
    pub views: Vec<Vec3>,
    /// No way in was found for something in this step: what is in the way.
    pub stuck: Option<String>,
    /// What is glued, taped or pasted in it.
    pub glued: Vec<Glued>,
    /// What to try, now that it is done.
    pub tries: Vec<String>,
    /// It is a step of something put together by itself: index into `Guide::subs`.
    pub within: Option<usize>,
    /// Those put together before that go in in it, one for each.
    pub brings: Vec<usize>,
    /// All that is in those.
    pub brought: Vec<Item>,
}

#[derive(Clone, Debug, Default)]
pub struct Guide {
    pub stages: Vec<Stage>,
    pub subs: Vec<Sub>,
    /// What is wrong with the design's own steps.
    pub said: Vec<Said>,
    /// Something hangs in the air in a step, with no recipe that says how it goes.
    pub loose: Vec<usize>,
}

/// Words in a part's name that say which of several like it is, not what it is.
const WHICH: &[&str] = &[
    "left", "right", "front", "rear", "back", "top", "bottom", "upper", "lower", "inner", "outer", "near", "far", "l", "r", "f", "b", "a", "c", "d", "fl", "fr", "rl", "rr", "bl", "br", "tl", "tr", "first", "second", "third", "fourth", "x", "y", "z",
    "north", "south", "east", "west", "mid", "middle", "centre", "center", "one", "two", "three", "four",
];

/// A part's name without what tells it from the others like it: `leg_front_left`, `leg_2` → `leg`.
pub fn stem(name: &str) -> String {
    let words: Vec<&str> = name.split(['_', '.', ' ', '[', ']']).filter(|w| !w.is_empty()).collect();
    let which = |w: &str| WHICH.contains(&w.to_ascii_lowercase().as_str()) || w.chars().all(|c| c.is_ascii_digit());
    let kept: Vec<&str> = words.iter().copied().filter(|w| !which(w)).collect();
    let kept = if kept.is_empty() { words } else { kept };
    let s = kept.join(" ");
    // `leg1` → `leg`.
    let t = s.trim_end_matches(|c: char| c.is_ascii_digit());
    if t.is_empty() || t.len() + 2 < s.len() || kept.len() > 1 && t.ends_with(' ') { s } else { t.to_string() }
}

/// For each part, the first one like it: the same name but for which one it is, the same material,
/// way of making and colour, and the same size and shape (or its mirror image).
pub fn alike(parts: &[PartModel]) -> Vec<usize> {
    let of: Vec<_> = parts
        .iter()
        .map(|p| {
            let m = p.mass_props();
            (stem(&p.name).to_ascii_lowercase(), m.map_or(0.0, |m| m.volume), m.map_or(0.0, |m| m.area), p.body.as_ref().map_or(0, |b| b.faces.len()))
        })
        .collect();
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-3 * a.abs().max(b.abs()) + 1e-6;
    (0..parts.len())
        .map(|i| {
            (0..i)
                .find(|&j| {
                    let (p, q, a, b) = (&parts[i], &parts[j], &of[i], &of[j]);
                    a.0 == b.0 && near(a.1, b.1) && near(a.2, b.2) && a.3 == b.3 && p.given == q.given && p.bought == q.bought && p.material == q.material && p.color == q.color && p.of.as_ref().map(|o| o.made) == q.of.as_ref().map(|o| o.made)
                })
                .unwrap_or(i)
        })
        .collect()
}

/// How a thing sits with one that is there already.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Rel {
    /// In a hole or a room of it.
    Into,
    /// Round it.
    Onto,
    /// Up against it.
    Against,
}

struct Work<'a> {
    model: &'a Model,
    solids: &'a [Option<Solid>],
    /// The first part like each.
    kind: Vec<usize>,
    touch: HashMap<(usize, usize), bool>,
}

/// One thing taken from the order, before the steps are cut.
struct Put {
    piece: Piece,
    /// What it touches of what is there (parts only).
    on: Vec<(usize, Rel)>,
    stuck: Option<String>,
    rides: Option<Rides>,
}

/// A nut or washer on a screw, not in a trap of its own.
#[derive(Clone, Copy, PartialEq)]
struct Rides {
    /// Index into `Model::hardware`.
    screw: usize,
    /// Under its head: on before it goes in.
    head: bool,
}

fn axis_box(s: &Solid, d: Vec3) -> (f64, f64) {
    let c = [s.lo, s.hi];
    (0..8).map(|k| v3(c[k & 1].x, c[k >> 1 & 1].y, c[k >> 2].z).dot(d)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)))
}

/// How far across `d` a part is, half of it.
fn across(s: &Solid, d: Vec3) -> (Vec3, Vec3, f64, f64) {
    let x = if d.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let u = d.cross(x).normalized();
    let w = d.cross(u);
    let (a, b) = (axis_box(s, u), axis_box(s, w));
    (u, w, (a.1 - a.0) / 2.0, (b.1 - b.0) / 2.0)
}

/// Whether `a` is inside `b`: rays from its middle, across `d`, meet `b` most ways round.
fn within(a: &Solid, b: &Solid, d: Vec3) -> bool {
    let (u, w, ru, rw) = across(a, d);
    let (lo, hi) = axis_box(a, d);
    let (blo, bhi) = axis_box(b, d);
    let (lo, hi) = (lo.max(blo), hi.min(bhi));
    if hi - lo < 0.5 {
        return false;
    }
    let c = a.centre - d * a.centre.dot(d);
    (1..8).any(|k| {
        let o = c + d * (lo + (hi - lo) * k as f64 / 8.0);
        let met = (0..8)
            .filter(|&q| {
                let t = std::f64::consts::FRAC_PI_4 * q as f64 + 0.1;
                let dir = u * t.dcos() + w * t.dsin();
                let reach = 1.45 * ru.max(rw) + 3.0;
                b.walled(o, dir, reach)
            })
            .count();
        met >= 7
    })
}

impl Work<'_> {
    fn touches(&mut self, a: usize, b: usize) -> bool {
        let k = (a.min(b), a.max(b));
        if let Some(&t) = self.touch.get(&k) {
            return t;
        }
        let t = match (&self.solids[a], &self.solids[b]) {
            (Some(x), Some(y)) => x.touches(y, 1.2) || y.touches(x, 1.2),
            _ => false,
        };
        self.touch.insert(k, t);
        t
    }

    fn geared(&self, i: usize) -> bool {
        self.model.parts[i].mechs.iter().any(|m| !m.cutting && matches!(*m.spec, crate::mech::MechSpec::Gear(_)))
    }

    fn rel(&self, a: usize, b: usize, d: Vec3) -> Rel {
        // (Teeth between teeth.)
        if self.geared(a) && self.geared(b) {
            return Rel::Against;
        }
        let (Some(x), Some(y)) = (&self.solids[a], &self.solids[b]) else { return Rel::Against };
        if within(x, y, d) {
            Rel::Into
        } else if within(y, x, d) {
            Rel::Onto
        } else {
            Rel::Against
        }
    }

    fn put(&mut self, i: usize, from: Vec3, there: &[usize], stuck: Option<String>) -> Put {
        let mut on: Vec<(usize, Rel)> = vec![];
        for &j in there {
            if j != i && self.touches(i, j) {
                on.push((j, self.rel(i, j, from)));
            }
        }
        Put { piece: Piece { item: Item::Part(i), from, turn: 0 }, on, stuck, rides: None }
    }
}

/// The parts a bought thing passes through, `l` mm down from its frame.
fn through(parts: &[PartModel], solids: &[Option<Solid>], fr: &Frame, d: f64, l: f64) -> Vec<usize> {
    let mut out: Vec<(f64, usize)> = vec![];
    for (i, p) in parts.iter().enumerate() {
        let Some(b) = p.body.as_ref().filter(|_| solids[i].is_some()) else { continue };
        let met = (0..4).filter_map(|k| {
            let a = std::f64::consts::FRAC_PI_2 * k as f64 + 0.3;
            let o = fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * (0.5 * d + 0.35) + fr.z * 0.05;
            ploceus_kernel::ray_hits(b, o, -fr.z).iter().map(|h| h.0).filter(|t| *t > 0.0 && *t < l).reduce(f64::min)
        });
        // (Or a hole with room round it.)
        let loose = || {
            let s = solids[i].as_ref()?;
            let step = (0.4 * d).max(l / 60.0);
            (0..(l / step) as usize).map(|k| (k as f64 + 0.5) * step).find(|t| round(s, fr.origin - fr.z * *t, fr, 0.8 * d) >= 6)
        };
        if let Some(t) = met.reduce(f64::min).or_else(loose) {
            out.push((t, i));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|x| x.1).collect()
}

/// The design as a guide. `budget_ms` is how long to look for an order (in the planner's work).
pub fn guide(model: &Model, budget_ms: f64) -> Guide {
    let parts = &model.parts;
    // (The table it clamps to is not put together: it has no solid here.)
    let solids: Vec<Option<Solid>> = ploceus_kernel::par::map(&(0..parts.len()).collect::<Vec<_>>(), |&i| if parts[i].outside() { None } else { Solid::new(&parts[i]) });
    let built: Vec<usize> = (0..parts.len()).filter(|&i| solids[i].is_some()).collect();
    if built.is_empty() {
        return Guide::default();
    }
    let mut w = Work { model, solids: &solids, kind: alike(parts), touch: HashMap::new() };
    for (k, &a) in built.iter().enumerate() {
        for &b in &built[k + 1..] {
            w.touches(a, b);
        }
    }
    let (kind, touch) = (w.kind.clone(), w.touch.clone());
    let near = |last: usize, i: usize| {
        if kind[last] == kind[i] {
            0
        } else if touch.get(&(last.min(i), last.max(i))) == Some(&true) {
            1
        } else {
            2
        }
    };
    // What does not move holds the rest.
    let still = |i: usize| !model.joints.iter().any(|j| j.part == parts[i].name || j.carries.contains(&parts[i].name));
    let on: Vec<usize> = built.iter().copied().filter(|&i| still(i) && !parts[i].given).collect();
    let on = if on.is_empty() { built.clone() } else { on };
    let first = |of: &[usize]| of.iter().copied().filter(|&i| !parts[i].given).max_by(|&a, &b| solids[a].as_ref().map_or(0.0, size).total_cmp(&solids[b].as_ref().map_or(0.0, size)));
    let base = if built.iter().any(|&i| parts[i].fixed) { None } else { middle(&w, &on).or_else(|| first(&built)) };
    if let Some(recipe) = &model.recipe {
        let (screws, own) = crate::order::screws(parts, &solids);
        let mut bought = bought(model, &solids, &screws, &own);
        let stand = stand_ins(model, &solids, &mut bought);
        let mut g = follow::follow(&mut w, recipe, bought, stand, base);
        glued::put(&w, &mut g);
        return g;
    }
    let found = order(parts, &solids, base, budget_ms, Some(&near));
    let (steps, mut start, stuck) = match found.done {
        Ok((steps, left)) => (steps, left, None),
        Err(s) => (s.steps, s.left, Some(s.why)),
    };
    let mut bought = bought(model, &solids, &found.screws, &found.own);
    let stand = stand_ins(model, &solids, &mut bought);
    let mut cut = Cut { stages: vec![], bought, done: vec![], stand };
    // What nothing got out: it is put on the base first, each on what it touches.
    let mut loose: Vec<Put> = vec![];
    if stuck.is_some() {
        let b = base.filter(|b| start.contains(b)).or_else(|| first(&start)).unwrap_or(start[0]);
        let mut there = vec![b];
        let mut rest: Vec<usize> = start.iter().copied().filter(|&i| i != b).collect();
        let mid = solids[b].as_ref().map_or(Vec3::ZERO, |s| s.centre);
        while !rest.is_empty() {
            let k = rest.iter().position(|&i| there.iter().any(|&j| w.touches(i, j))).unwrap_or(0);
            let i = rest.remove(k);
            let off = solids[i].as_ref().map_or(Vec3::Z, |s| s.centre) - mid;
            let blocker = there.iter().find(|&&j| w.touches(i, j)).map(|&j| parts[j].name.clone());
            let from = open_way(&solids, i, &there).unwrap_or_else(|| toward(off));
            let why = open_way(&solids, i, &there).is_none().then(|| match blocker {
                Some(b) => format!("No way in was found for the {}: the {} is in the way", stem(&parts[i].name), stem(&b)),
                None => format!("No way in was found for the {}", stem(&parts[i].name)),
            });
            loose.push(w.put(i, from, &there, why));
            there.push(i);
        }
        start = vec![b];
    }
    cut.begin(&w, &start, &[]);
    let mut puts = loose;
    let steps = sensible(&mut w, &start, &puts, forward(steps));
    cut.follow(&mut w, &steps, &mut puts, &mut start.clone(), &[]);
    let mut g = cut.finish(&w);
    g.loose = loose_in(&w, &g);
    glued::put(&w, &mut g);
    g
}

/// The fewest parts that an order of their own is asked for.
const MANY: usize = 10;
/// How long the order may be looked for only to see whether one is to be asked for, ms.
const GLANCE: f64 = 300.0;

/// What a build says of how the design goes together: what is wrong with its `assembly`, or, in one
/// of many parts without one, what hangs loose in the order worked out for it.
pub(crate) fn told(m: &mut Model) {
    if m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error) {
        return;
    }
    if m.recipe.is_some() {
        for s in guide(m, 0.0).said {
            match s.span {
                Some(at) => {
                    let d = ploceus_lang::Diag::warning(s.code, s.text, at);
                    m.diags.push(if s.fix.is_empty() { d } else { d.fix(s.fix) });
                }
                None => m.notes.push(crate::Note::new("N0691", format!("assembly: {}: {}", s.text, s.fix))),
            }
        }
        m.diags.sort_by_key(|d| d.span.start);
        return;
    }
    if m.parts.iter().filter(|p| p.body.is_some() && !p.outside()).count() < MANY {
        return;
    }
    let g = guide(m, GLANCE);
    let name = |i: &usize| format!("`{}`", m.parts[*i].name);
    let (Some(first), false) = (g.stages.first(), g.loose.is_empty()) else { return };
    // Those that hang on the first loose one and not on what the rest is built on: one to make first.
    let base: Vec<usize> = first.pieces.iter().filter_map(|p| if let Item::Part(i) = p.item { Some(i) } else { None }).collect();
    let near = |a: usize, b: usize| match (Solid::new(&m.parts[a]), Solid::new(&m.parts[b])) {
        (Some(x), Some(y)) => x.touches(&y, 1.2) || y.touches(&x, 1.2),
        _ => false,
    };
    let of = g.loose[0];
    let set: Vec<usize> = std::iter::once(of).chain((0..m.parts.len()).filter(|&i| i != of && !base.contains(&i) && !m.parts[i].outside() && near(of, i)).take(4)).collect();
    let most = g.loose.len().min(5);
    let more = if g.loose.len() > most { format!(" and {} more", g.loose.len() - most) } else { String::new() };
    let make = if set.len() > 1 { format!("; make {}_set {{ {} }}; {}_set", stem(&m.parts[of].name).replace(' ', "_"), set.iter().map(|i| m.parts[*i].name.clone()).collect::<Vec<_>>().join(", "), stem(&m.parts[of].name).replace(' ', "_")) } else { String::new() };
    let text = format!(
        "assembly: nothing says how this goes together, and in the order worked out for it {}{more} {} loose when {} in. Write the steps a person would take, with what is easier to put together first in a `make`: `assembly {{ {}{make}; … }}`",
        list(&g.loose[..most].iter().map(name).collect::<Vec<_>>()),
        if g.loose.len() == 1 { "is" } else { "are" },
        if g.loose.len() == 1 { "it goes" } else { "they go" },
        base.first().map_or("body".into(), |i| m.parts[*i].name.clone()),
    );
    m.notes.push(crate::Note::new("N0691", text));
}

/// The parts that touch nothing that is there when they go in, and nothing that goes in with them.
fn loose_in(w: &Work, g: &Guide) -> Vec<usize> {
    let part = |i: &Item| if let Item::Part(i) = i { Some(*i) } else { None };
    let mut out = vec![];
    for s in g.stages.iter().filter(|s| !s.before.is_empty()) {
        let there: Vec<usize> = s.before.iter().filter_map(part).chain(s.pieces.iter().filter_map(|p| part(&p.item))).collect();
        out.extend(s.pieces.iter().filter_map(|p| part(&p.item)).filter(|&i| !w.model.parts[i].outside() && !there.iter().any(|&j| j != i && w.touch.get(&(i.min(j), i.max(j))) == Some(&true))));
    }
    out
}

/// A step of putting together: a part and where it comes from, or parts made one first.
#[derive(Clone)]
enum In {
    Part(usize, Vec3),
    Set { set: Vec<usize>, start: Vec<usize>, steps: Vec<In>, out: Vec3 },
}

/// The steps of taking apart, the other way round. (Screws go by what is bought.)
fn forward(steps: Vec<Step>) -> Vec<In> {
    steps
        .into_iter()
        .rev()
        .filter_map(|s| match s {
            Step::Part { i, way, .. } => Some(In::Part(i, way.last().map_or(Vec3::Z, |s| s.0))),
            Step::Group { set, start, steps, out } => Some(In::Set { set, start, steps: forward(steps), out }),
            Step::Screws { .. } => None,
        })
        .collect()
}

/// The ways a thing can come in: straight, from one of these sides, or the way the order found.
const SIDES: [Vec3; 6] = [Vec3::Z, Vec3 { x: 0.0, y: -1.0, z: 0.0 }, Vec3::X, Vec3 { x: -1.0, y: 0.0, z: 0.0 }, Vec3::Y, Vec3 { x: 0.0, y: 0.0, z: -1.0 }];
const FOUND: usize = SIDES.len();

/// One thing still to put in, a part or a set made one first.
struct Unit {
    step: In,
    parts: Vec<usize>,
    /// For each way in, the other units it cannot get past, or that it has no such way.
    past: Vec<Option<Vec<usize>>>,
}

impl Unit {
    fn dir(&self, k: usize) -> Vec3 {
        match &self.step {
            _ if k < FOUND => SIDES[k],
            In::Part(_, d) => *d,
            In::Set { out, .. } => *out,
        }
    }
}

/// What a unit is to those that are there when it comes in from one side.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Hold {
    /// It touches nothing.
    None,
    /// It is up against something.
    Against,
    /// In or round something.
    Mates,
}

/// The same steps in the order a person would take them: each goes in when something holds it
/// (the pin before the legs that hang on it), what is alike goes in together, and what the most
/// others hang on comes first. None shuts out one that is still to come: that the rest can still
/// go in is checked by taking it all apart again.
fn sensible(w: &mut Work, start: &[usize], loose: &[Put], plan: Vec<In>) -> Vec<In> {
    let solids = w.solids;
    let mut there: Vec<usize> = start.to_vec();
    there.extend(loose.iter().filter_map(|p| if let Item::Part(i) = p.piece.item { Some(i) } else { None }));
    if plan.len() > 160 {
        return plan;
    }
    let mut units: Vec<Unit> = plan
        .into_iter()
        .map(|step| {
            let parts = match &step {
                In::Part(i, _) => vec![*i],
                In::Set { set, .. } => set.clone(),
            };
            Unit { step, parts, past: vec![] }
        })
        .collect();
    let clear = |a: &[usize], b: &[usize], d: Vec3| {
        a.iter().all(|&x| {
            b.iter().all(|&y| {
                let (Some(m), Some(o)) = (&solids[x], &solids[y]) else { return true };
                // (Boxes that never meet on the way.)
                let apart = (0..3).any(|k| {
                    let (lo, hi) = (m.lo[k] - 0.1, m.hi[k] + 0.1);
                    (hi < o.lo[k] && d[k] < 1e-9) || (lo > o.hi[k] && d[k] > -1e-9)
                });
                apart || crate::plan::slides_out(m, o, d).0
            })
        })
    };
    let ways = |units: &[Unit], x: usize| -> Vec<Option<Vec<usize>>> {
        let u = &units[x];
        (0..=FOUND)
            .map(|k| {
                let d = u.dir(k);
                let set = matches!(u.step, In::Set { .. });
                let straight = clear(&u.parts, &there, d);
                if k < FOUND {
                    // (A set goes in as it was found to.)
                    return (straight && !set).then(|| (0..units.len()).filter(|&y| y != x && !clear(&u.parts, &units[y].parts, d)).collect());
                }
                // Found with those before it there; past those only if it goes straight.
                if straight && (0..x).all(|y| clear(&u.parts, &units[y].parts, d)) {
                    Some((x + 1..units.len()).filter(|&y| !clear(&u.parts, &units[y].parts, d)).collect())
                } else {
                    Some((x + 1..units.len()).collect())
                }
            })
            .collect()
    };
    let all: Vec<usize> = (0..units.len()).collect();
    let found = ploceus_kernel::par::map(&all, |&x| ways(&units, x));
    for (u, f) in units.iter_mut().zip(found) {
        u.past = f;
    }
    // Whether all of `left` can still go in: taken out again one by one, till none are left.
    let can = |units: &[Unit], left: &[usize]| {
        let (mut left, mut gone) = (left.to_vec(), vec![false; units.len()]);
        loop {
            let Some(k) = (0..left.len()).find(|&k| units[left[k]].past.iter().flatten().any(|p| p.iter().all(|&y| gone[y]))) else { return left.is_empty() };
            gone[left.swap_remove(k)] = true;
        }
    };
    // What each could go round, from any side, and those that many go through.
    let holders: Vec<Vec<usize>> = ploceus_kernel::par::map(&all, |&x| {
        let on = |p: usize, q: usize| w.touch.get(&(p.min(q), p.max(q))) == Some(&true) && SIDES.iter().take(5).any(|&d| w.rel(p, q, d) == Rel::Onto && clear(&[p], &[q], d));
        all.iter().copied().filter(|&y| y != x && units[x].parts.iter().any(|&p| units[y].parts.iter().any(|&q| on(p, q)))).collect()
    });
    let is_plate: Vec<bool> = holders.iter().map(|h| h.len() >= 3).collect();
    let mut left = all;
    let mut out: Vec<In> = vec![];
    let mut last: Vec<usize> = vec![];
    let mut last_dir = Vec3::ZERO;
    let mut newest = usize::MAX;
    while !left.is_empty() {
        let in_now: Vec<usize> = there.clone();
        let mut could: Vec<([i64; 11], usize, usize)> = vec![];
        for &x in &left {
            let u = &units[x];
            let kind = w.kind[u.parts[0]];
            let touched: Vec<(usize, usize)> = u.parts.iter().flat_map(|&p| in_now.iter().map(move |&j| (p, j))).filter(|&(p, j)| w.touch.get(&(p.min(j), p.max(j))) == Some(&true)).collect();
            // What it would sit on or in, of what is still to come.
            let to_come: Vec<(usize, usize)> = left.iter().filter(|&&y| y != x).flat_map(|&y| units[y].parts.iter().map(move |&q| (y, q))).filter(|&(_, q)| u.parts.iter().any(|&p| w.touch.get(&(p.min(q), p.max(q))) == Some(&true))).collect();
            // Straight at what it is up against, not along it.
            let big = touched.iter().copied().max_by(|a, b| solids[a.1].as_ref().map_or(0.0, size).total_cmp(&solids[b.1].as_ref().map_or(0.0, size)));
            let at_it = big.and_then(|(p, j)| solids[p].as_ref()?.facing(solids[j].as_ref()?, 1.2)).map(|n| -n);
            for k in 0..=FOUND {
                if !u.past[k].as_ref().is_some_and(|p| !p.iter().any(|y| !left.contains(y))) {
                    continue;
                }
                let d = u.dir(k);
                let mates = touched.iter().filter(|&&(p, j)| w.rel(p, j, d) != Rel::Against).count();
                let hold = if mates > 0 {
                    Hold::Mates
                } else if !touched.is_empty() {
                    Hold::Against
                } else {
                    Hold::None
                };
                // What will hold it better can go in now: that first. (Not for a plate that many go
                // through: they hang on it, and wait for it.)
                let now = |y: usize| {
                    let rest: Vec<usize> = left.iter().copied().filter(|&z| z != y).collect();
                    let ready = units[y].past.iter().flatten().any(|p| p.iter().all(|z| left.contains(z)));
                    let held = units[y].parts.iter().any(|&q| in_now.iter().any(|&j| w.touch.get(&(q.min(j), q.max(j))) == Some(&true)));
                    ready && held && can(&units, &rest)
                };
                let wait = if hold == Hold::Mates || is_plate[x] {
                    !is_plate[x] && to_come.iter().any(|&(y, q)| is_plate[y] && u.parts.iter().any(|&p| w.rel(p, q, d) == Rel::Into) && now(y))
                } else {
                    holders[x].iter().any(|y| left.contains(y) && now(*y))
                };
                let same = last.iter().any(|&j| w.kind[j] == kind);
                let begun = in_now.iter().any(|&j| w.kind[j] == kind);
                let joins = touched.iter().any(|t| last.contains(&t.1));
                // Up against something: straight at it. Else the way most of it mates.
                let straight = if hold == Hold::Mates { mates as i64 } else { at_it.is_some_and(|f| f.dot(d) > 0.9) as i64 };
                could.push((
                    [
                        (hold != Hold::None) as i64,
                        !wait as i64,
                        same as i64,
                        begun as i64,
                        (joins && hold == Hold::Mates) as i64,
                        (hold == Hold::Mates && touched.iter().any(|t| w.kind[t.1] == newest)) as i64,
                        is_plate[x] as i64,
                        (to_come.len() as i64).min(12),
                        -(x as i64),
                        straight,
                        (same && last_dir.dot(d) > 0.99) as i64 * 10 - k as i64,
                    ],
                    x,
                    k,
                ));
            }
        }
        could.sort_by(|a, b| b.0.cmp(&a.0));
        let pick = could.iter().find(|c| {
            let rest: Vec<usize> = left.iter().copied().filter(|&z| z != c.1).collect();
            can(&units, &rest)
        });
        let Some(&(score, x, k)) = pick else {
            // (Never: the order it was found in is one.)
            out.extend(left.iter().map(|&x| units[x].step.clone()));
            break;
        };
        let d = units[x].dir(k);
        // It would hang in the air: on what it touches before that goes in, if both go one way.
        if score[0] == 0
            && let In::Part(p, _) = units[x].step
        {
            let host = left.iter().copied().filter(|&y| y != x).find_map(|y| {
                let In::Part(q, qd) = units[y].step else { return None };
                if w.touch.get(&(p.min(q), p.max(q))) != Some(&true) || !units[x].past.iter().enumerate().any(|(j, b)| b.is_some() && units[x].dir(j).dot(qd) > 0.99) {
                    return None;
                }
                let (a, b) = (solids[p].as_ref()?, solids[q].as_ref()?);
                let at_it = a.facing(b, 1.2).map(|n| toward(-n)).filter(|f| crate::plan::slides_out(a, b, *f).0);
                at_it.or_else(|| open_way(solids, p, &[q])).map(|f| (y, q, qd, f))
            });
            if let Some((y, q, qd, f)) = host {
                // Both as one: what either could not get past.
                let of = |u: &Unit| (0..=FOUND).find(|&j| u.past[j].is_some() && u.dir(j).dot(qd) > 0.99).and_then(|j| u.past[j].clone()).unwrap_or_default();
                let mut past = of(&units[x]);
                past.extend(units[y].past[FOUND].clone().unwrap_or_default());
                past.retain(|z| *z != x && *z != y);
                let was = (units[y].step.clone(), units[y].parts.clone(), units[y].past.clone());
                units[y].step = In::Set { set: vec![q, p], start: vec![q], steps: vec![In::Part(p, f)], out: qd };
                units[y].parts = vec![q, p];
                units[y].past = vec![None; FOUND].into_iter().chain([Some(past)]).collect();
                // (What went past the one goes past both.)
                let others: Vec<_> = units.iter().map(|u| u.past.clone()).collect();
                for p in units.iter_mut().flat_map(|u| u.past.iter_mut().flatten()) {
                    if p.contains(&x) {
                        p.push(y);
                        p.retain(|z| *z != x);
                    }
                }
                let rest: Vec<usize> = left.iter().copied().filter(|&z| z != x).collect();
                if can(&units, &rest) {
                    left = rest;
                    continue;
                }
                units.iter_mut().zip(others).for_each(|(u, p)| u.past = p);
                (units[y].step, units[y].parts, units[y].past) = was;
            }
        }
        left.retain(|&z| z != x);
        let u = &units[x];
        out.push(match &u.step {
            In::Part(p, _) => In::Part(*p, d),
            set => set.clone(),
        });
        // (What this step is about so far: it goes on while the next one is of it.)
        if score[2] == 0 && score[4] == 0 {
            last.clear();
        }
        last.extend(u.parts.iter().copied());
        newest = w.kind[u.parts[0]];
        last_dir = d;
        there.extend(u.parts.iter().copied());
    }
    out
}

fn size(s: &Solid) -> f64 {
    let d = s.hi - s.lo;
    d.x * d.y * d.z
}

/// The part the most others touch, if it is a big one: the body a machine is built on.
fn middle(w: &Work, of: &[usize]) -> Option<usize> {
    let made: Vec<usize> = of.iter().copied().filter(|&i| !w.model.parts[i].given).collect();
    let most = made.iter().map(|&i| w.solids[i].as_ref().map_or(0.0, size)).fold(0.0, f64::max);
    let held = |i: usize| of.iter().filter(|&&j| j != i && w.touch.get(&(i.min(j), i.max(j))) == Some(&true)).count();
    made.iter().copied().filter(|&i| w.solids[i].as_ref().map_or(0.0, size) > 0.2 * most).max_by_key(|&i| (held(i), (w.solids[i].as_ref().map_or(0.0, size) / most * 1000.0) as u64))
}

/// The nearest of the six directions.
fn toward(v: Vec3) -> Vec3 {
    let axes = [Vec3::Z, Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, -Vec3::Z];
    axes.into_iter().fold(Vec3::Z, |a, b| if b.dot(v) > a.dot(v) + 1e-9 { b } else { a })
}

/// A straight way out for `i` past `there`.
fn open_way(solids: &[Option<Solid>], i: usize, there: &[usize]) -> Option<Vec3> {
    let s = solids[i].as_ref()?;
    [Vec3::Z, -Vec3::Y, Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Z].into_iter().find(|&d| there.iter().filter_map(|&j| solids[j].as_ref()).all(|o| crate::plan::slides_out(s, o, d).0))
}

/// A bought thing of a `hardware` line, and what must be there before it goes in.
struct Buy {
    item: Item,
    from: Vec3,
    /// All of these parts first.
    after: Vec<usize>,
    /// What it goes in.
    into: Vec<usize>,
    /// Which goes first of what can go in at once: washers under heads, screws and the rest, washers
    /// at their ends, nuts.
    rank: u8,
    rides: Option<Rides>,
}

fn bought(model: &Model, solids: &[Option<Solid>], screws: &[Screws], own: &[bool]) -> Vec<Buy> {
    let parts = &model.parts;
    let mut out = vec![];
    for (li, l) in model.hardware.iter().enumerate().filter(|(_, l)| l.part.is_none()) {
        let dim = |n: &str| l.dims.iter().find(|d| d.0 == n).map(|d| d.1);
        let (d, long) = (dim("diameter").unwrap_or(3.0), dim("length").unwrap_or(0.0));
        let is_nut = l.kind == "nut";
        for (k, (part, fr)) in l.placed.iter().enumerate() {
            let host = parts.iter().position(|p| p.name == *part).filter(|&i| solids[i].is_some());
            let mut after: Vec<usize> = host.into_iter().collect();
            // A screw: all that it goes through and bites into.
            if l.kind == "screw" {
                let met = through(parts, solids, fr, d, long);
                let bitten = met.iter().any(|i| Some(*i) != host);
                after.extend(met.into_iter().filter(|i| Some(*i) != host));
                // (A hole it holds in without meeting its wall, as modelled.)
                for (s, _) in screws.iter().zip(own).filter(|(s, own)| !bitten && **own && Some(s.part) == host && s.frames.iter().any(|f| (f.origin - fr.origin).length() < 0.6 * long.max(5.0) && f.z.dot(fr.z) > 0.99)) {
                    after.extend(s.into.iter().copied());
                }
            }
            let mut seen = vec![];
            after.retain(|i| !seen.contains(i) && { seen.push(*i); true });
            out.push(Buy { item: Item::Bought(li, k), from: fr.z, into: after.clone(), after, rank: if is_nut { 3 } else { 1 }, rides: None });
        }
        for (k, (part, fr)) in l.nuts.iter().flat_map(|n| n.1.iter()).enumerate() {
            // (Bought on a line of its own, it is that one.)
            if model.hardware.iter().any(|h| h.kind == "nut" && h.placed.iter().any(|(p, f)| p == part && (f.origin - fr.origin).length() < 3.0)) {
                continue;
            }
            let host: Vec<usize> = parts.iter().position(|p| p.name == *part).filter(|&i| solids[i].is_some()).into_iter().collect();
            out.push(Buy { item: Item::Nut(li, k), from: fr.z, into: host.clone(), after: host, rank: 1, rides: None });
        }
    }
    // Nuts and washers on screws wait for all that the screw goes through.
    let screws: Vec<(usize, Frame, f64, f64, Vec<usize>)> = out
        .iter()
        .filter_map(|b| match b.item {
            Item::Bought(l, k) if model.hardware[l].kind == "screw" => {
                let h = &model.hardware[l];
                let dim = |n: &str| h.dims.iter().find(|d| d.0 == n).map(|d| d.1);
                Some((l, h.placed[k].1, dim("diameter")?, dim("length")?, b.after.clone()))
            }
            _ => None,
        })
        .collect();
    for b in &mut out {
        let Item::Bought(l, k) = b.item else { continue };
        let h = &model.hardware[l];
        if !matches!(h.kind.as_str(), "nut" | "washer") {
            continue;
        }
        let fr = &h.placed[k].1;
        let on = screws.iter().find(|(_, s, d, long, _)| {
            let off = fr.origin - s.origin;
            let along = -off.dot(s.z);
            fr.z.dot(s.z).abs() > 0.99 && (off + s.z * along).length() < 0.3 * d && along > -2.0 * d && along < long + 2.0 * d
        });
        let Some((l, s, d, _, after)) = on else { continue };
        // (In a trap or a pocket it goes in with the part that has it.)
        let o = fr.origin + fr.z * (0.4 * d);
        if h.kind == "nut" && b.into.iter().any(|&i| solids[i].as_ref().is_some_and(|p| round(p, o, fr, 1.25 * d) >= 5)) {
            continue;
        }
        let head = h.kind == "washer" && fr.z.dot(s.z) > 0.0;
        b.after.extend(after.iter().copied().filter(|i| !b.into.contains(i)));
        b.rank = if head { 0 } else if h.kind == "washer" { 2 } else { 3 };
        b.rides = Some(Rides { screw: *l, head });
    }
    out
}

/// Of eight ways across a frame's axis, how many meet the part within `reach`.
fn round(s: &Solid, o: Vec3, fr: &Frame, reach: f64) -> usize {
    (0..8)
        .filter(|&q| {
            let a = std::f64::consts::FRAC_PI_4 * q as f64 + 0.1;
            s.walled(o, fr.x * a.dcos() + fr.y * a.dsin(), reach)
        })
        .count()
}

/// Whether a part's name says it is a thing of this kind: `nuts_front` a nut.
pub(crate) fn named_for(part: &str, kind: &str) -> bool {
    let (name, kind) = (stem(part).to_ascii_lowercase(), kind.replace('_', " "));
    [plural(&kind), kind].iter().any(|k| name.strip_suffix(k.as_str()).is_some_and(|r| r.is_empty() || r.ends_with(' ')))
}

/// `bought` parts drawn in the place of what a line buys (`part nuts_front bought` where
/// `hardware M3 hex_nut` puts its nuts), with what is bought there: that goes in in its stead, the
/// way it does.
fn stand_ins(model: &Model, solids: &[Option<Solid>], bought: &mut Vec<Buy>) -> HashMap<usize, Vec<(Item, Vec<usize>)>> {
    let mut out: HashMap<usize, Vec<(Item, Vec<usize>)>> = HashMap::new();
    for (i, p) in model.parts.iter().enumerate().filter(|(_, p)| p.bought) {
        let Some(s) = &solids[i] else { continue };
        let name = &p.name;
        bought.retain(|b| {
            let (kind, at) = match b.item {
                Item::Bought(l, k) => (model.hardware[l].kind.as_str(), model.hardware[l].placed[k].1.origin),
                Item::Nut(l, k) => match &model.hardware[l].nuts {
                    Some(n) => ("nut", n.1[k].1.origin),
                    None => return true,
                },
                Item::Part(_) => return true,
            };
            let called = named_for(name, kind);
            let e = 1.0;
            let there = at.x > s.lo.x - e && at.x < s.hi.x + e && at.y > s.lo.y - e && at.y < s.hi.y + e && at.z > s.lo.z - e && at.z < s.hi.z + e;
            if called && there {
                out.entry(i).or_default().push((b.item, b.after.clone()));
            }
            !(called && there)
        });
    }
    out
}

/// A step being filled.
#[derive(Default)]
struct Fill {
    puts: Vec<Put>,
    before: Vec<Item>,
    /// A set of parts put together first and now put in as one piece: what it goes in with.
    whole: Option<Vec<usize>>,
    start: bool,
    /// Built by itself: the part it starts from.
    sub: Vec<usize>,
    /// As the design's own steps have it: what it is a step of, what was made that goes in in it
    /// and the parts of that, what its line says, and what to try after it.
    within: Option<usize>,
    brings: Vec<(usize, Vec<usize>)>,
    brought: Vec<Item>,
    notes: Vec<String>,
    tries: Vec<String>,
}

struct Cut {
    stages: Vec<Fill>,
    bought: Vec<Buy>,
    /// Everything in so far, sets put together on the side included.
    done: Vec<Item>,
    /// What is bought where a reference part is drawn, and the parts it goes in.
    stand: HashMap<usize, Vec<(Item, Vec<usize>)>>,
}

/// The most kinds of parts, and of pieces, in one step.
const KINDS: usize = 3;
const PIECES: usize = 12;
/// And of sentences, before one more part goes to the next step.
const SAID: usize = 4;

impl Cut {
    /// Start with `parts`, beside what `aside` holds.
    fn begin(&mut self, w: &Work, parts: &[usize], _aside: &[Item]) {
        let puts: Vec<Put> = parts.iter().map(|&i| Put { piece: Piece { item: Item::Part(i), from: Vec3::Z, turn: 0 }, on: vec![], stuck: None, rides: None }).collect();
        self.done.extend(parts.iter().map(|&i| Item::Part(i)));
        self.stages.push(Fill { puts, start: true, ..Default::default() });
        self.buy(w, parts);
    }

    /// What is bought and can go in now, all it needs being in `there`.
    fn buy(&mut self, w: &Work, there: &[usize]) {
        let mut now: Vec<Buy> = vec![];
        let mut k = 0;
        while k < self.bought.len() {
            if self.bought[k].after.iter().all(|i| there.contains(i)) && !self.bought[k].after.is_empty() {
                now.push(self.bought.remove(k));
            } else {
                k += 1;
            }
        }
        now.sort_by_key(|b| b.rank);
        let _ = w;
        for b in now {
            let on = b.into.iter().map(|&i| (i, Rel::Into)).collect();
            self.done.push(b.item);
            if let Some(s) = self.stages.last_mut() {
                s.puts.push(Put { piece: Piece { item: b.item, from: b.from, turn: 0 }, on, stuck: None, rides: b.rides });
            }
        }
    }

    /// The steps of taking apart, backwards, on to what is `there`.
    fn follow(&mut self, w: &mut Work, steps: &[In], loose: &mut Vec<Put>, there: &mut Vec<usize>, aside: &[Item]) {
        for p in loose.drain(..) {
            let Item::Part(i) = p.piece.item else { continue };
            there.push(i);
            self.add(w, p, there, aside);
        }
        for s in steps {
            match s {
                In::Part(i, from) => {
                    let p = w.put(*i, *from, there, None);
                    there.push(*i);
                    self.add(w, p, there, aside);
                }
                In::Set { set, start, steps, out } => {
                    // Put together by itself, then in as one.
                    let mark = self.done.len();
                    let hidden: Vec<Item> = aside.iter().copied().chain(self.done.iter().copied()).collect();
                    let first = self.stages.len();
                    self.begin(w, start, &hidden);
                    let mut inner = start.clone();
                    self.follow(w, steps, &mut vec![], &mut inner, &hidden);
                    let made: Vec<Item> = self.done[mark..].to_vec();
                    // What it starts from is taken up in the step that puts the first thing on it.
                    if self.stages.len() > first + 1 {
                        let base = self.stages.remove(first);
                        let next = &mut self.stages[first];
                        next.puts.splice(0..0, base.puts);
                        next.before.clear();
                        next.sub = start.clone();
                    }
                    let mut puts: Vec<Put> = vec![];
                    for &i in set {
                        puts.push(w.put(i, *out, there, None));
                    }
                    puts.extend(made.iter().filter(|m| !matches!(m, Item::Part(_))).map(|&item| Put { piece: Piece { item, from: *out, turn: 0 }, on: vec![], stuck: None, rides: None }));
                    let before = self.done.iter().copied().filter(|d| !made.contains(d) && !aside.contains(d)).collect();
                    there.extend(set.iter().copied());
                    self.stages.push(Fill { puts, before, whole: Some(start.clone()), ..Default::default() });
                    let t = there.clone();
                    self.buy(w, &t);
                }
            }
        }
    }

    fn add(&mut self, w: &Work, p: Put, there: &[usize], aside: &[Item]) {
        let Item::Part(i) = p.piece.item else { return };
        let same = |q: &Put| matches!(q.piece.item, Item::Part(j) if w.kind[j] == w.kind[i]);
        // It goes on with this step: another of the same, or on what the step put there.
        let on = self.stages.last().is_some_and(|s| {
            if s.start || s.whole.is_some() {
                return false;
            }
            let mut kinds: Vec<usize> = s.puts.iter().filter_map(|q| if let Item::Part(j) = q.piece.item { Some(w.kind[j]) } else { None }).collect();
            kinds.sort_unstable();
            kinds.dedup();
            let mut lines: Vec<(bool, usize)> = s.puts.iter().filter_map(|q| match q.piece.item {
                Item::Part(_) => None,
                Item::Bought(l, _) => Some((false, l)),
                Item::Nut(l, _) => Some((true, l)),
            }).collect();
            lines.sort_unstable();
            lines.dedup();
            let joined = p.on.iter().any(|(j, _)| s.puts.iter().any(|q| q.piece.item == Item::Part(*j)));
            s.puts.iter().any(same) || (joined && kinds.len() < KINDS && kinds.len() + lines.len() < SAID && s.puts.len() < PIECES)
        });
        if !on {
            let before = self.done.iter().copied().filter(|d| !aside.contains(d)).collect();
            self.stages.push(Fill { before, ..Default::default() });
        }
        self.done.push(p.piece.item);
        if let Some(s) = self.stages.last_mut() {
            s.puts.push(p);
        }
        self.buy(w, there);
    }

    fn finish(mut self, w: &Work) -> Guide {
        // Small steps after each other, of one kind each and on the same part, are one.
        let mut k = 1;
        while k + 1 < self.stages.len() {
            let single = |s: &Fill| {
                let mut kinds: Vec<usize> = s.puts.iter().map(|q| if let Item::Part(j) = q.piece.item { w.kind[j] } else { usize::MAX }).collect();
                kinds.sort_unstable();
                kinds.dedup();
                (!s.start && s.whole.is_none() && !kinds.contains(&usize::MAX)).then_some(kinds.len())
            };
            let host = |s: &Fill| s.puts.first().and_then(|p| p.on.first().map(|o| o.0));
            let small = |a: usize| single(&self.stages[a]).is_some_and(|n| n == 1) && self.stages[a].puts.len() <= 2;
            let follows = self.stages[k].before.len() + self.stages[k].puts.len() == self.stages[k + 1].before.len();
            let same_way = self.stages[k].puts.iter().chain(&self.stages[k + 1].puts).all(|p| p.piece.from.dot(self.stages[k].puts[0].piece.from) > 0.99);
            if small(k) && small(k + 1) && follows && same_way && host(&self.stages[k]).is_some() && host(&self.stages[k]) == host(&self.stages[k + 1]) {
                let next = self.stages.remove(k + 1);
                self.stages[k].puts.extend(next.puts);
            }
            k += 1;
        }
        real(&mut self.stages, &self.stand);
        let mut stages: Vec<Stage> = vec![];
        let mut last_view = None;
        for s in self.stages {
            let mut s = words(w, &[], s);
            moves(w, &mut s, last_view);
            last_view = s.views.last().copied();
            stages.push(s);
        }
        Guide { stages, ..Default::default() }
    }
}

/// What is bought goes in, for what is drawn in its place.
fn real(stages: &mut [Fill], stand: &HashMap<usize, Vec<(Item, Vec<usize>)>>) {
    let real = |i: &Item| match i {
        Item::Part(p) => stand.get(p),
        _ => None,
    };
    for s in stages {
        s.puts = std::mem::take(&mut s.puts)
            .into_iter()
            .flat_map(|p| match real(&p.piece.item) {
                Some(items) => items.iter().map(|(item, into)| Put { piece: Piece { item: *item, ..p.piece.clone() }, on: into.iter().map(|&i| (i, Rel::Into)).collect(), stuck: p.stuck.clone(), rides: None }).collect(),
                None => vec![p],
            })
            .collect();
        s.before = s.before.iter().flat_map(|i| real(i).map_or_else(|| vec![*i], |of| of.iter().map(|x| x.0).collect())).collect();
    }
}

/// The corners to look from: the front right first, and each from above and from below.
fn corners() -> [Vec3; 8] {
    std::array::from_fn(|k| {
        let (a, e) = ([-55.0f64, -125.0, 125.0, 55.0][k / 2].to_radians(), [28.0f64, -28.0][k % 2].to_radians());
        v3(e.dcos() * a.dcos(), e.dcos() * a.dsin(), e.dsin())
    })
}

/// How much of a thing in its place is seen from each corner, past what is `there`: 0 to 1.
fn seen(w: &Work, item: Item, there: &[usize]) -> [f64; 8] {
    let free = |p: Vec3, v: Vec3| there.iter().filter_map(|&j| w.solids[j].as_ref()).all(|o| o.bvh.first_hit_before(p, v, 1e-6, f64::INFINITY).is_none());
    let hard = &w.model.hardware;
    let at = match item {
        Item::Part(i) => {
            let Some(m) = &w.solids[i] else { return [0.0; 8] };
            let pts = m.outside(24);
            // (Half of what is outside faces away.)
            return corners().map(|v| (2.0 * pts.iter().filter(|(p, n)| n.dot(v) > 0.05 && free(*p + *n * 0.05, v)).count() as f64 / pts.len().max(1) as f64).min(1.0));
        }
        Item::Bought(l, k) => hard[l].placed.get(k),
        Item::Nut(l, k) => hard[l].nuts.as_ref().and_then(|n| n.1.get(k)),
    };
    at.map_or([0.0; 8], |x| corners().map(|v| free(x.1.origin + x.1.z * 0.5, v) as u8 as f64))
}

/// Cut a step into moves, each of what goes in together and is seen well from one side: the two
/// legs at the front, then the two at the back. Each is looked at from where the most of it is
/// seen and it comes from; on from the view before, and toward the front right, if much the same.
fn moves(w: &Work, s: &mut Stage, last: Option<Vec3>) {
    let all = corners();
    let mut turns: Vec<Vec<Piece>> = vec![];
    for p in std::mem::take(&mut s.pieces) {
        match turns.last_mut() {
            Some(t) if t[0].turn == p.turn => t.push(p),
            _ => turns.push(vec![p]),
        }
    }
    let mut there: Vec<usize> = s.before.iter().filter_map(|i| if let Item::Part(i) = i { Some(*i) } else { None }).collect();
    let mut last = last;
    for t in turns {
        there.extend(t.iter().filter_map(|p| if let Item::Part(i) = p.item { Some(i) } else { None }));
        let mut left: Vec<(Piece, [f64; 8])> = t.into_iter().map(|p| { let k = seen(w, p.item, &there); (p, k) }).collect();
        while !left.is_empty() {
            let best = |of: &[&(Piece, [f64; 8])]| {
                let score = |k: usize| {
                    let v = all[k];
                    let own = of.iter().map(|(p, seen)| seen[k] + 0.6 * p.from.dot(v)).sum::<f64>() / of.len() as f64;
                    own + if last.is_some_and(|l| l.dot(v) > 0.999) { 0.15 } else { 0.0 } + if k == 0 { 0.1 } else { 0.0 } - if k > 3 { 0.05 } else { 0.0 } - if k % 2 == 1 { 0.35 } else { 0.0 }
                };
                (1..8).fold((0, score(0)), |b, k| if score(k) > b.1 + 1e-9 { (k, score(k)) } else { b })
            };
            // The one that is best seen from about here goes first, with all that is seen with it.
            let lead = (0..left.len()).fold((0, best(&[&left[0]])), |a, i| { let b = best(&[&left[i]]); if b.1 > a.1.1 + 1e-6 { (i, b) } else { a } }).0;
            let from = left[lead].0.from;
            let mut with: Vec<usize> = (0..left.len()).filter(|&i| left[i].0.from.dot(from) > -0.5).collect();
            let k = loop {
                let k = best(&with.iter().map(|&i| &left[i]).collect::<Vec<_>>()).0;
                // The first part stands the way the finished design is looked at.
                let k = if last.is_none() { 0 } else { k };
                // What comes from behind waits, and what is hidden from there and is not from
                // elsewhere: but not the odd one of several that go in the same way.
                let n = with.len();
                let hidden = |i: usize| {
                    let own = best(&[&left[i]]).0;
                    own != k && left[i].1[k] < 0.12 && left[i].1[own] > 0.3
                };
                let alike = |i: usize| with.iter().copied().filter(|&j| left[j].0.from.dot(left[i].0.from) > 0.99).collect::<Vec<_>>();
                let waits: Vec<usize> = with
                    .iter()
                    .copied()
                    .filter(|&i| i != lead && (left[i].0.from.dot(all[k]) < -0.2 || hidden(i) && { let a = alike(i); a.iter().filter(|&&j| hidden(j)).count() * 2 >= a.len() }))
                    .collect();
                with.retain(|i| !waits.contains(i));
                if with.len() == n {
                    break k;
                }
            };
            let turn = s.views.len();
            let mut i = 0;
            left.retain(|x| {
                let goes = with.contains(&i);
                i += 1;
                if goes {
                    s.pieces.push(Piece { turn, ..x.0.clone() });
                }
                !goes
            });
            s.views.push(all[k]);
            last = Some(all[k]);
        }
    }
}

/// The side of the view cube something comes from.
fn side(d: Vec3) -> &'static str {
    match toward(d) {
        a if a.z > 0.5 => "from above",
        a if a.z < -0.5 => "from below",
        a if a.x > 0.5 => "from the right",
        a if a.x < -0.5 => "from the left",
        a if a.y > 0.5 => "from the back",
        _ => "from the front",
    }
}

fn number(n: usize) -> String {
    const N: [&str; 13] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    N.get(n).map_or_else(|| n.to_string(), |s| s.to_string())
}

/// More than one of a thing: `wheel` → `wheels`, `body` → `bodies`.
pub fn plural(s: &str) -> String {
    let l = s.to_ascii_lowercase();
    if l.ends_with("ss") || l.ends_with('x') || l.ends_with("ch") || l.ends_with("sh") {
        format!("{s}es")
    } else if l.ends_with('s') {
        s.to_string()
    } else if l.ends_with('y') && !l.ends_with("ay") && !l.ends_with("ey") && !l.ends_with("oy") {
        format!("{}ies", &s[..s.len() - 1])
    } else if l.ends_with("shelf") || l.ends_with("half") {
        format!("{}ves", &s[..s.len() - 1])
    } else {
        format!("{s}s")
    }
}

pub(crate) fn list(of: &[String]) -> String {
    match of {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// What a hardware line's things are called in a sentence: `M3x12 screw`, `608 bearing`.
fn called(l: &crate::hardware::Line) -> String {
    let dim = |n: &str| l.dims.iter().find(|d| d.0 == n).map(|d| ploceus_lang::units::trim(d.1));
    match (l.kind.as_str(), dim("diameter"), dim("length")) {
        ("screw", Some(d), Some(n)) => format!("M{d} × {n} mm screw"),
        ("nut", Some(d), _) => format!("M{d} nut"),
        ("insert", Some(d), _) => format!("M{d} insert"),
        ("washer", Some(d), _) => format!("M{d} washer"),
        _ => {
            let t = l.words.trim();
            if t.chars().next().is_some_and(|c| c.is_uppercase()) && t.chars().nth(1).is_some_and(|c| c.is_lowercase()) { t[..1].to_lowercase() + &t[1..] } else { t.to_string() }
        }
    }
}

/// The nut that goes on a line's screws.
fn nut_called(l: &crate::hardware::Line) -> String {
    l.dims.iter().find(|d| d.0 == "diameter").map_or("nut".into(), |d| format!("M{} nut", ploceus_lang::units::trim(d.1)))
}

/// The first line that buys the same thing.
pub fn first_line(model: &Model, l: usize) -> usize {
    let of = |i: usize| model.hardware[i].title.as_ref().unwrap_or(&model.hardware[i].words);
    (0..l).find(|&i| of(i) == of(l)).unwrap_or(l)
}

/// A step's label and words. (How it is seen comes after, in `moves`.)
fn words(w: &Work, subs: &[Sub], s: Fill) -> Stage {
    let parts = &w.model.parts;
    // What is alike goes in one sentence, in the order it goes in.
    #[derive(PartialEq, Clone, Copy)]
    enum Kind {
        Part(usize),
        Line(usize),
        Nut(usize),
        /// One put together before.
        Sub(usize),
    }
    // (All of it goes in as that, its screws too.)
    let brought = |i: &Item| match i {
        Item::Part(p) => s.brings.iter().find(|b| b.1.contains(p)).map(|b| b.0),
        i => s.brings.iter().map(|b| b.0).find(|&k| subs[k].items.contains(i)),
    };
    let kind = |i: &Item| match i {
        i if brought(i).is_some() => Kind::Sub(brought(i).unwrap_or(0)),
        Item::Part(p) => Kind::Part(w.kind[*p]),
        Item::Bought(l, _) => Kind::Line((0..*l).find(|&k| called(&w.model.hardware[k]) == called(&w.model.hardware[*l])).unwrap_or(*l)),
        Item::Nut(l, _) => Kind::Nut((0..*l).find(|&k| w.model.hardware[k].nuts.is_some() && nut_called(&w.model.hardware[k]) == nut_called(&w.model.hardware[*l])).unwrap_or(*l)),
    };
    let mut sets: Vec<(Kind, Vec<Put>)> = vec![];
    for p in s.puts {
        let k = kind(&p.piece.item);
        // (Nothing of the same kind goes past what it has to wait for.)
        let waits = |after: &[(Kind, Vec<Put>)]| after.iter().any(|(_, v)| v.iter().any(|q| matches!(q.piece.item, Item::Part(j) if p.on.iter().any(|o| o.0 == j))));
        match sets.iter().rposition(|x| x.0 == k && x.1[0].rides == p.rides) {
            Some(at) if !waits(&sets[at + 1..]) => sets[at].1.push(p),
            _ => sets.push((k, vec![p])),
        }
    }
    // (By its whole name where others that are not like it have the same.)
    let whole = |p: usize| (0..parts.len()).any(|q| w.kind[q] != w.kind[p] && stem(&parts[q].name).eq_ignore_ascii_case(&stem(&parts[p].name)));
    // (One is said by its own name, not by that of the first like it.)
    let own = |k: Kind, v: &[Put]| match (k, v) {
        (Kind::Part(_), [Put { piece: Piece { item: Item::Part(i), .. }, .. }]) => Kind::Part(*i),
        _ => k,
    };
    let name = |k: Kind, n: usize| {
        let one = match k {
            Kind::Part(p) if n == 1 && whole(p) => parts[p].name.replace(['_', '.'], " ").to_lowercase(),
            Kind::Part(p) => stem(&parts[p].name).to_lowercase(),
            Kind::Line(l) => called(&w.model.hardware[l]),
            Kind::Nut(l) => nut_called(&w.model.hardware[l]),
            Kind::Sub(k) => subs[k].name.clone(),
        };
        if n > 1 { plural(&one) } else { one }
    };
    // (Of the ones made by themselves, those in each are all there are.)
    let total = |p: usize| match s.within {
        Some(k) => subs[k].items.iter().filter(|i| matches!(i, Item::Part(j) if w.kind[*j] == w.kind[p])).count(),
        None => w.kind.iter().filter(|&&k| k == w.kind[p]).count(),
    };
    let placed = |p: usize| s.before.iter().filter(|i| matches!(i, Item::Part(j) if w.kind[*j] == w.kind[p])).count();
    // `had`: how many like them this step has put in already.
    let the = |k: Kind, n: usize, had: usize| {
        let (all, had) = match k {
            Kind::Part(p) => (total(p), had + placed(p)),
            // (Its first is there, so this is another.)
            Kind::Sub(k) => (subs[k].count, had + if s.before.contains(&subs[k].items[0]) { 1 } else { 0 }),
            _ => (n, 0),
        };
        match (n, all > n, had) {
            (1, ..) if matches!(k, Kind::Part(p) if whole(p)) => format!("the {}", name(k, 1)),
            (1, false, _) => format!("the {}", name(k, 1)),
            (_, false, _) => format!("the {} {}", number(n), name(k, n)),
            (1, _, 0) => format!("one {}", name(k, 1)),
            (_, _, 0) => format!("{} of the {}", number(n), name(k, n)),
            (1, ..) if had + n == all => format!("the last {}", name(k, 1)),
            (1, ..) => format!("another {}", name(k, 1)),
            _ if had + n == all => format!("the other {} {}", number(n), name(k, n)),
            _ => format!("{} more {}", number(n), name(k, n)),
        }
    };
    let made = |x: &(Kind, Vec<Put>)| match x.0 {
        Kind::Part(p) => w.solids[p].as_ref().map_or(0.0, size),
        Kind::Sub(_) => x.1.iter().filter_map(|p| if let Item::Part(i) = p.piece.item { w.solids[i].as_ref().map(size) } else { None }).sum(),
        _ => 0.0,
    };
    let mut stuck: Vec<String> = vec![];
    for (_, v) in &sets {
        for p in v {
            if let Some(t) = &p.stuck
                && !stuck.contains(t)
            {
                stuck.push(t.clone());
            }
        }
    }
    let done = |label: String, text: String, sets: Vec<(Kind, Vec<Put>)>| Stage {
        label,
        text,
        pieces: sets.into_iter().enumerate().flat_map(|(turn, (_, v))| v.into_iter().map(move |p| Piece { turn, ..p.piece })).collect(),
        before: s.before.clone(),
        views: vec![],
        stuck: (!stuck.is_empty()).then(|| stuck.join(". ")),
        ..Default::default()
    };
    // (Where its line says which way, that is not said again, or otherwise.)
    let sides = ["left", "right", "above", "below", "front", "back", "behind", "rear", "top", "side", "underneath", "under"];
    let told = s.notes.iter().any(|n| n.to_lowercase().split(|c: char| !c.is_alphabetic()).any(|w| sides.contains(&w)));
    let from = |v: &[Put]| {
        if told {
            return String::new();
        }
        let mut d: Vec<&str> = vec![];
        for p in v {
            let x = side(p.piece.from);
            if !d.contains(&x) {
                d.push(x);
            }
        }
        match d[..] {
            [a] => format!(" {a}"),
            ["from the left", "from the right"] | ["from the right", "from the left"] => ", one side at a time".to_string(),
            ["from the front", "from the back"] | ["from the back", "from the front"] => " from the front and the back".to_string(),
            _ => String::new(),
        }
    };
    // One sentence: how these go in.
    let say = |k: Kind, v: &[Put], first: bool, sets_all: &[(Kind, Vec<Put>)]| -> String {
        let n = if let Kind::Sub(k) = k { s.brings.iter().filter(|b| b.0 == k).count() } else { v.len() };
        let hosts = |r: Rel| {
            let mut h: Vec<(usize, usize)> = vec![];
            for (j, x) in v.iter().flat_map(|p| p.on.iter()) {
                // (By the one it is in or on, where that is said, not by all it is near.)
                if *x == r && !h.iter().any(|a| w.kind[a.0] == w.kind[*j]) && !v.iter().any(|p| p.piece.item == Item::Part(*j)) {
                    let many = v.iter().flat_map(|p| p.on.iter()).filter(|(q, y)| *y == r && w.kind[*q] == w.kind[*j]).map(|(q, _)| *q).collect::<std::collections::BTreeSet<_>>().len();
                    h.push((*j, many));
                }
            }
            if matches!(k, Kind::Sub(_)) {
                h.sort_by(|a, b| w.solids[b.0].as_ref().map_or(0.0, size).total_cmp(&w.solids[a.0].as_ref().map_or(0.0, size)));
                h.truncate(if r == Rel::Against { 1 } else { 2 });
            }
            h
        };
        let say_hosts = |h: &[(usize, usize)]| list(&h.iter().take(3).map(|&(p, n)| format!("the {}", name(Kind::Part(p), n))).collect::<Vec<_>>());
        let had = sets_all.iter().take_while(|x| !std::ptr::eq(x.1.as_slice(), v)).filter(|x| x.0 == k).map(|x| x.1.len()).sum::<usize>();
        let what = the(own(k, v), n, had);
        let (into, onto, by) = (hosts(Rel::Into), hosts(Rel::Onto), hosts(Rel::Against));
        let way = from(v);
        match k {
            Kind::Line(l) if v[0].rides.is_some() => {
                let screw = v[0].rides.map_or(l, |r| r.screw);
                let many = sets_all.iter().filter(|x| x.0 == Kind::Line(screw)).map(|x| x.1.len()).sum::<usize>().max(1);
                let one = name(k, 1);
                let an = if one.starts_with(['M', 'a', 'e', 'i', 'o', 'u', '8']) { "an" } else { "a" };
                let head = v[0].rides.is_some_and(|r| r.head);
                let nut = w.model.hardware[l].kind == "nut";
                let what = if n == many { format!("{an} {one}") } else { what };
                let on = match (head, many) {
                    (true, 1) => format!("the {}", called(&w.model.hardware[screw])),
                    (true, _) => format!("each {}", called(&w.model.hardware[screw])),
                    (_, 1) => "its end".into(),
                    _ => "the end of each".into(),
                };
                format!("Put {what} on {on}{}.", if !nut { "" } else if n == 1 { " and tighten it" } else { " and tighten them" })
            }
            Kind::Line(l) => {
                let line = &w.model.hardware[l];
                match line.kind.as_str() {
                    "screw" => {
                        // What it holds: the parts of this step, or all it goes through.
                        let held = into.clone();
                        if held.len() > 1 { format!("Fasten {} to {} with {} {}{way}.", say_hosts(&held[..held.len() - 1]), say_hosts(&held[held.len() - 1..]), number(n), name(k, n)) } else { format!("Drive {what} into {}{way}.", say_hosts(&held)) }
                    }
                    "nut" => format!("Put {what} in {}{way}.", say_hosts(&into)),
                    "insert" | "bearing" | "bushing" | "magnet" | "pin" => format!("Press {what} into {}{way}.", say_hosts(&into)),
                    _ => format!("Fit {what} to {}{way}.", say_hosts(&into)),
                }
            }
            Kind::Nut(_) => format!("Put {what} in {}{way}.", say_hosts(&into)),
            Kind::Part(_) | Kind::Sub(_) => {
                let mesh = v.iter().any(|p| matches!(p.piece.item, Item::Part(i) if w.geared(i) && (0..parts.len()).any(|j| j != i && w.geared(j) && (s.before.contains(&Item::Part(j)) || p.on.iter().any(|o| o.0 == j)) && w.touch.get(&(i.min(j), i.max(j))) == Some(&true))));
                // Something later in the step goes through it.
                let held_by_next = sets_all.iter().skip_while(|x| !std::ptr::eq(x.1.as_slice(), v)).skip(1).flat_map(|x| x.1.iter()).any(|q| q.on.iter().any(|(j, r)| *r == Rel::Into && v.iter().any(|p| p.piece.item == Item::Part(*j))));
                let more = if first { "" } else { "Then " };
                let verb = |s: &str| if more.is_empty() { capital(s) } else { format!("{more}{s}") };
                // (Two alike, each in a part of its own, go through nothing.)
                let through = into.len() > 1 && (matches!(k, Kind::Sub(_)) || v.iter().any(|p| p.on.iter().filter(|o| o.1 == Rel::Into).count() > 1));
                let t = if through {
                    format!("{} {what} through {}{way}.", verb("slide"), say_hosts(&into))
                } else if !into.is_empty() && (!onto.is_empty()) {
                    format!("{} {what} into {}{way}, over {}.", verb("slide"), say_hosts(&into), say_hosts(&onto))
                } else if !into.is_empty() {
                    format!("{} {what} into {}{way}.", verb("slide"), say_hosts(&into))
                } else if !onto.is_empty() {
                    format!("{} {what} onto {}{way}.", verb("slide"), say_hosts(&onto))
                } else if !by.is_empty() {
                    if v.iter().all(|p| p.piece.from.z > 0.7) { format!("{} {what} on {}.", verb("set"), say_hosts(&by)) } else { format!("{} {what} against {}{way}.", verb(if held_by_next { "hold" } else { "set" }), say_hosts(&by)) }
                } else {
                    if held_by_next { format!("{} {what} in place.", verb("hold")) } else { format!("{} {what} in place{way}.", verb("put")) }
                };
                if mesh { format!("{t} Turn {} until the teeth mesh.", if n > 1 { "them" } else { "it" }) } else { t }
            }
        }
    };
    let text_of = |sets: &[(Kind, Vec<Put>)]| sets.iter().enumerate().map(|(i, (k, v))| say(*k, v, i % 2 == 0, sets)).collect::<Vec<_>>().join(" ");
    // The design's own steps: all that is named after the first goes on that.
    if s.start && (s.within.is_some() || w.model.recipe.is_some()) {
        let Some((k, v)) = sets.first() else { return done(String::new(), String::new(), sets) };
        let n = if matches!(k, Kind::Sub(_)) { 1 } else { v.len() };
        let base = if s.within.is_some() || !s.notes.is_empty() { format!("Start with {}.", the(own(*k, v), n, 0)) } else { format!("Stand {} the way it is shown.", the(own(*k, v), n, 0)) };
        let text = std::iter::once(base).chain(sets.iter().enumerate().skip(1).map(|(i, (k, v))| say(*k, v, i % 2 == 1, &sets))).collect::<Vec<_>>().join(" ");
        let label = match s.within {
            Some(k) if sets.len() > 1 => subs[k].title.clone(),
            _ => capital(&name(own(*k, v), n)),
        };
        return done(label, text, sets);
    }
    if s.start {
        let names: Vec<String> = sets.iter().filter(|x| matches!(x.0, Kind::Part(_))).map(|x| the(x.0, x.1.len(), 0)).collect();
        let label = sets.first().map_or(String::new(), |x| capital(&name(x.0, x.1.len())));
        let more: Vec<_> = sets.iter().filter(|x| !matches!(x.0, Kind::Part(_))).map(|x| say(x.0, &x.1, true, &sets)).collect();
        let base = format!("Stand {} the way it is shown.", list(&names));
        return done(label, std::iter::once(base).chain(more).collect::<Vec<_>>().join(" "), sets);
    }
    if let Some(start) = &s.whole {
        let k = Kind::Part(w.kind[start[0]]);
        let inside: Vec<usize> = sets.iter().flat_map(|x| x.1.iter()).filter_map(|p| if let Item::Part(i) = p.piece.item { Some(i) } else { None }).collect();
        let mut on: Vec<String> = vec![];
        for h in sets.iter().flat_map(|x| x.1.iter()).flat_map(|p| p.on.iter()).filter(|o| !inside.contains(&o.0)) {
            let t = format!("the {}", name(Kind::Part(w.kind[h.0]), 1));
            if !on.contains(&t) && on.len() < 2 {
                on.push(t);
            }
        }
        let way = sets.first().map_or(String::new(), |x| from(&x.1));
        let what = the(k, start.len(), 0);
        // All of it goes in at once.
        let mut st = done(capital(&name(k, start.len())), format!("Slide {what}, with all that is on it, into {}{way} as one piece.", if on.is_empty() { "place".into() } else { list(&on) }), sets);
        st.pieces.iter_mut().for_each(|p| p.turn = 0);
        return st;
    }
    // Named for the largest part that goes in, or for two kinds of about as much.
    let mut by_size: Vec<usize> = (usize::from(!s.sub.is_empty())..sets.len()).filter(|&i| matches!(sets[i].0, Kind::Part(_) | Kind::Sub(_)) && !sets[..i].iter().any(|x| x.0 == sets[i].0)).collect();
    by_size.sort_by(|&a, &b| made(&sets[b]).total_cmp(&made(&sets[a])));
    let mut top: Vec<usize> = by_size.iter().copied().take(2).collect();
    if by_size.len() != 2 || made(&sets[top[1]]) * 12.0 < made(&sets[top[0]]) {
        top.truncate(1);
    }
    top.sort_unstable();
    let label = if top.is_empty() {
        let x = &sets[usize::from(!s.sub.is_empty()).min(sets.len() - 1)];
        capital(&name(own(x.0, &x.1), x.1.len()))
    } else {
        let all = |i: usize| {
            let n = if let Kind::Sub(k) = sets[i].0 { s.brings.iter().filter(|b| b.0 == k).count() } else { sets.iter().filter(|x| x.0 == sets[i].0).map(|x| x.1.len()).sum::<usize>() };
            name(if n == 1 { own(sets[i].0, &sets[i].1) } else { sets[i].0 }, n)
        };
        let mut names: Vec<String> = top.iter().map(|&i| all(i)).collect();
        names.dedup();
        capital(&names.join(" & "))
    };
    if s.sub.is_empty() {
        let text = text_of(&sets);
        return done(label, text, sets);
    }
    let of = the(sets[0].0, sets[0].1.len(), 0);
    let text = format!("Take {of} by itself. {}", text_of(&sets[1..]));
    done(label, text, sets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems() {
        for (a, b) in [("leg_front_left", "leg"), ("leg_2", "leg"), ("leg3", "leg"), ("hip_pin", "hip pin"), ("left", "left"), ("side_gear_r", "side gear"), ("nema17", "nema")] {
            assert_eq!(stem(a), b, "{a}");
        }
        assert_eq!(plural("body"), "bodies");
        assert_eq!(plural("box"), "boxes");
    }

    /// Nuts drawn as reference parts, and bought by a line too, go in once: the bought ones, the
    /// way the drawn ones do.
    #[test]
    fn drawn_nuts_are_the_bought_ones() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pcb_enclosure.weave");
        let m = crate::evaluate_in(&std::fs::read_to_string(&path).unwrap(), path.parent());
        let g = guide(&m, 3000.0);
        let all: Vec<Item> = g.stages.iter().flat_map(|s| s.pieces.iter().map(|p| p.item)).collect();
        assert!(!all.iter().any(|i| matches!(i, Item::Part(p) if m.parts[*p].name.starts_with("nuts"))));
        let last = g.stages.last().unwrap();
        assert!(last.text.starts_with("Put the four M3 nuts in the box from the front and the back."), "{}", last.text);
        assert_eq!(all.iter().filter(|i| matches!(i, Item::Bought(l, _) if m.hardware[*l].kind == "nut")).count(), 4);
    }

    /// A bolt waits for all it goes through, loose holes too; its washers and nut go on it in turn.
    #[test]
    fn a_bolt_goes_in_after_what_it_holds() {
        let src = "part fork material al6061 made: machined {\n  base = box(40, 40, h: 8)\n  l = add box(6, 30, h: 30) on base.top at {x: -12, y: 0}\n  r = add box(6, 30, h: 30) on base.top at {x: 12, y: 0}\n  hole = cut hole(M8 clearance) at {x: -15, y: 0, z: 25} along +x through\n}\npart arm material al6061 {\n  eye = box(17, 24, h: 60) at {x: 0, y: 0, z: 13}\n  hole = cut hole(M8 clearance) at {x: -8.5, y: 0, z: 25} along +x through\n}\nhardware M8x50 hex bolt x1 at fork.hole nut: lock washer: both\n";
        let m = crate::evaluate_in(src, None);
        let g = guide(&m, 3000.0);
        assert_eq!(g.stages.len(), 2, "{g:?}");
        assert_eq!(g.stages[0].pieces.len(), 1, "{}", g.stages[0].text);
        let last = &g.stages[1];
        let order: Vec<&str> = last.pieces.iter().filter_map(|p| if let Item::Bought(l, _) = p.item { Some(m.hardware[l].kind.as_str()) } else { None }).collect();
        assert_eq!(order, ["washer", "screw", "washer", "nut"], "{}", last.text);
        assert!(last.pieces.windows(2).all(|w| w[0].turn < w[1].turn), "{:?}", last.pieces);
    }

    /// What goes in on both sides goes in as two moves, each seen from its own side; what goes in
    /// from one side stays one move.
    #[test]
    fn each_side_is_seen_from_its_own() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/assembly_unicorn.weave");
        let m = crate::evaluate_in(&std::fs::read_to_string(&path).unwrap(), path.parent());
        let g = guide(&m, 3000.0);
        for s in &g.stages {
            assert!(s.pieces.windows(2).all(|w| w[0].turn <= w[1].turn) && s.pieces.last().unwrap().turn + 1 == s.views.len(), "{}", s.label);
            for p in &s.pieces {
                assert!(p.from.dot(s.views[p.turn]) > -0.2, "{} goes in from behind: {p:?}", s.label);
            }
        }
        let caps = g.stages.iter().find(|s| s.label == "Hip caps").unwrap();
        assert_eq!((caps.pieces.len(), caps.views.len()), (4, 2));
        assert!(caps.views[0].y * caps.views[1].y < 0.0, "{:?}", caps.views);
        assert_eq!(g.stages.iter().find(|s| s.label == "Gear caps").unwrap().views.len(), 1);
    }
}
