//! The steps as the design's `assembly` block has them, and what is wrong with them: what has no
//! way in when it is its turn, what nothing holds yet, and what is left out. Where another order
//! works, it is said.

use super::*;
use crate::recipe::{Goes, Line, Recipe};

/// Something wrong with the steps, where it is written.
#[derive(Clone, Debug)]
pub struct Said {
    pub code: &'static str,
    pub text: String,
    pub fix: String,
    /// The step's line (none: it is of no one line).
    pub span: Option<Span>,
}

/// What is put together by itself before it goes in.
#[derive(Clone, Debug)]
pub struct Sub {
    /// In a sentence: "wings".
    pub name: String,
    /// "Wings".
    pub title: String,
    /// What it is made of. (Of the first, where several are made the same.)
    pub items: Vec<Item>,
    /// How many are made: those exactly alike are built in the same steps.
    pub count: usize,
    /// The step it is done in.
    pub built: usize,
}

/// One being put together, or done.
struct Build {
    name: String,
    title: Option<String>,
    parts: Vec<usize>,
    items: Vec<Item>,
    fills: Vec<Fill>,
    /// The one it is exactly like, that is built in its stead.
    like: Option<usize>,
    count: usize,
    used: bool,
}

/// What went in so far on one level, each with what a line calls it.
struct Had {
    name: String,
    parts: Vec<usize>,
}

/// How a thing comes in, or what is in its way from each side.
enum Way {
    In(Vec3),
    Blocked(Vec<(Vec3, Vec<usize>)>),
}

struct Follow<'a, 'b> {
    w: &'b mut Work<'a>,
    bought: Vec<Buy>,
    /// Parts drawn where something is bought, that go in when what they hold on to is there.
    drawn: Vec<(usize, Vec<usize>)>,
    builds: Vec<Build>,
    said: Vec<Said>,
    /// The parts some line names.
    named: HashSet<usize>,
    /// What the search for a way round corners may still take, ms.
    left_ms: f64,
}

pub(super) fn follow(w: &mut Work, recipe: &Recipe, bought: Vec<Buy>, stand: HashMap<usize, Vec<(Item, Vec<usize>)>>, base: Option<usize>) -> Guide {
    let index: HashMap<&str, usize> = w.model.parts.iter().enumerate().map(|(i, p)| (p.name.as_str(), i)).collect();
    let named: HashSet<usize> = recipe.parts().iter().filter_map(|n| index.get(n).copied()).collect();
    let drawn = stand.iter().filter(|(i, _)| !named.contains(i)).map(|(i, of)| (*i, of.iter().flat_map(|x| x.1.iter().copied()).filter(|j| j != i).collect())).collect();
    let mut f = Follow { w, bought, drawn, builds: vec![], said: vec![], named, left_ms: 2500.0 };
    let (mut fills, mut there, mut items, mut had) = (vec![], vec![], vec![], vec![]);
    f.level(&recipe.lines, None, (&mut fills, &mut there, &mut items, &mut had));
    f.rest((&mut fills, &mut there, &mut items, &mut had), base);
    let Follow { w, builds, said, .. } = f;
    finish(w, fills, &builds, said, &stand)
}

type Level<'l> = (&'l mut Vec<Fill>, &'l mut Vec<usize>, &'l mut Vec<Item>, &'l mut Vec<Had>);

impl Follow<'_, '_> {
    fn names(&self, of: &[usize]) -> String {
        list(&of.iter().map(|&i| format!("`{}`", self.w.model.parts[i].name)).collect::<Vec<_>>())
    }

    fn part(&self, name: &str) -> Option<usize> {
        self.w.model.parts.iter().position(|p| p.name == name).filter(|&i| self.w.solids[i].is_some())
    }

    fn level(&mut self, lines: &[Line], sub: Option<usize>, (fills, there, items, had): Level) {
        let own = self.builds.len();
        for l in lines {
            match l {
                Line::Check(t) => {
                    if let Some(s) = fills.last_mut() {
                        s.tries.push(t.clone());
                    }
                }
                Line::Make { name, title, lines, .. } => {
                    let (mut f, mut t, mut i, mut h) = (vec![], vec![], vec![], vec![]);
                    let k = self.builds.len();
                    self.builds.push(Build { name: name.clone(), title: title.clone(), parts: vec![], items: vec![], fills: vec![], like: None, count: 0, used: false });
                    self.level(lines, Some(k), (&mut f, &mut t, &mut i, &mut h));
                    let like = (0..k).filter(|&j| self.builds[j].like.is_none()).find(|&j| self.same(&self.builds[j], title.as_deref(), &f, &t));
                    let b = &mut self.builds[k];
                    (b.fills, b.parts, b.items, b.like) = (f, t, i, like);
                }
                Line::Step { goes, notes, span } => {
                    let mut now: Vec<(String, Vec<usize>, Option<usize>)> = vec![];
                    for g in goes {
                        match g {
                            Goes::Part(p) => now.extend(self.part(p).map(|i| (p.clone(), vec![i], None))),
                            Goes::Made(m) => {
                                if let Some(k) = (own..self.builds.len()).find(|&k| self.builds[k].name == *m && !self.builds[k].used) {
                                    now.push((m.clone(), self.builds[k].parts.clone(), Some(k)));
                                }
                            }
                        }
                    }
                    now.retain(|n| !n.1.is_empty());
                    if now.is_empty() {
                        continue;
                    }
                    // What it takes is built first.
                    for k in now.iter().filter_map(|n| n.2) {
                        self.builds[k].used = true;
                        // (One like it is built in the same steps, once.)
                        let j = self.builds[k].like.unwrap_or(k);
                        self.builds[j].count += 1;
                        fills.append(&mut self.builds[j].fills);
                    }
                    let mut fill = Fill { before: items.clone(), start: there.is_empty(), within: sub, notes: notes.clone(), ..Default::default() };
                    for (name, parts, made) in now {
                        self.goes_in(&mut fill, name, &parts, made, *span, (there, items, had));
                    }
                    fills.push(fill);
                }
            }
        }
    }

    /// Put one thing in, in the step `fill`, and what is bought for it.
    fn goes_in(&mut self, fill: &mut Fill, name: String, parts: &[usize], made: Option<usize>, span: Span, (there, items, had): (&mut Vec<usize>, &mut Vec<Item>, &mut Vec<Had>)) {
        let first = there.is_empty();
        let (from, stuck) = if first { (Vec3::Z, None) } else {
            match self.way(parts, there) {
                Way::In(d) => (d, None),
                Way::Blocked(by) => {
                    let (d, text) = self.blocked(&name, parts, made, &by, span, had);
                    (d, Some(text))
                }
            }
        };
        if !first && stuck.is_none() && !parts.iter().any(|&p| there.iter().any(|&j| self.w.touches(p, j))) {
            self.said.push(Said { code: "W0692", text: format!("`{name}` touches nothing that is there when it goes in, so nothing holds it"), fix: String::new(), span: Some(span) });
        }
        for &i in parts {
            fill.puts.push(self.w.put(i, from, there, stuck.clone()));
        }
        if let Some(k) = made {
            let b = &self.builds[k];
            fill.brings.push((b.like.unwrap_or(k), b.parts.clone()));
            fill.brought.extend(b.items.iter().copied());
            fill.puts.extend(b.items.iter().filter(|m| !matches!(m, Item::Part(_))).map(|&item| Put { piece: Piece { item, from, turn: 0 }, on: vec![], stuck: None, rides: None }));
            items.extend(b.items.iter().copied());
        } else {
            items.extend(parts.iter().map(|&i| Item::Part(i)));
        }
        there.extend(parts.iter().copied());
        had.push(Had { name, parts: parts.to_vec() });
        self.buy(fill, there, items);
    }

    /// What is bought goes in as soon as all it holds is there.
    fn buy(&mut self, fill: &mut Fill, there: &mut Vec<usize>, items: &mut Vec<Item>) {
        while let Some(k) = self.drawn.iter().position(|(_, after)| !after.is_empty() && after.iter().all(|i| there.contains(i))) {
            let (i, _) = self.drawn.remove(k);
            let from = match self.way(&[i], there) {
                Way::In(d) => d,
                Way::Blocked(_) => Vec3::Z,
            };
            fill.puts.push(self.w.put(i, from, there, None));
            there.push(i);
            items.push(Item::Part(i));
        }
        let (mut now, rest): (Vec<Buy>, Vec<Buy>) = std::mem::take(&mut self.bought).into_iter().partition(|b| !b.after.is_empty() && b.after.iter().all(|i| there.contains(i)));
        self.bought = rest;
        now.sort_by_key(|b| b.rank);
        for b in now {
            items.push(b.item);
            fill.puts.push(Put { piece: Piece { item: b.item, from: b.from, turn: 0 }, on: b.into.iter().map(|&i| (i, Rel::Into)).collect(), stuck: None, rides: b.rides });
        }
    }

    /// The parts no line names, each as soon as it can, after all the others.
    fn rest(&mut self, (fills, there, items, had): Level, base: Option<usize>) {
        let mut left: Vec<usize> = (0..self.w.solids.len()).filter(|i| self.w.solids[*i].is_some() && !self.named.contains(i) && !there.contains(i)).collect();
        if left.is_empty() {
            return;
        }
        // (What the design is only for, a phone in its stand, needs no step.)
        let ours: Vec<usize> = left.iter().copied().filter(|&i| !self.w.model.parts[i].outside() && !self.drawn.iter().any(|d| d.0 == i)).collect();
        if !ours.is_empty() && !there.is_empty() {
            let most = ours.len().min(8);
            let more = if ours.len() > most { format!(" and {} more", ours.len() - most) } else { String::new() };
            self.said.push(Said {
                code: "N0691",
                text: format!("no step has {}{more}, so {} in last", self.names(&ours[..most]), if ours.len() == 1 { "it goes" } else { "they go" }),
                fix: "name each in the step where it goes in".into(),
                span: None,
            });
        }
        let said = self.said.len();
        while !left.is_empty() {
            let holds = |f: &mut Self, i: usize| there.iter().any(|&j| f.w.touches(i, j));
            let k = if there.is_empty() { base.and_then(|b| left.iter().position(|&i| i == b)).unwrap_or(0) } else {
                let held: Vec<usize> = (0..left.len()).filter(|&k| holds(self, left[k])).collect();
                held.iter().copied().find(|&k| matches!(self.way(&[left[k]], there), Way::In(_))).or(held.first().copied()).unwrap_or(0)
            };
            let i = left.remove(k);
            self.drawn.retain(|d| d.0 != i);
            let mut fill = Fill { before: items.clone(), start: there.is_empty(), ..Default::default() };
            self.goes_in(&mut fill, self.w.model.parts[i].name.clone(), &[i], None, Span::default(), (there, items, had));
            fills.push(fill);
            left.retain(|i| !there.contains(i));
        }
        // (That they are left out is said: how they fare then is not the recipe's.)
        self.said.truncate(said);
    }

    // ---------------------------------------------------------------- ways in

    fn clear(&self, a: usize, b: usize, d: Vec3) -> bool {
        match (&self.w.solids[a], &self.w.solids[b]) {
            (Some(m), Some(o)) => {
                let apart = (0..3).any(|k| {
                    let (lo, hi) = (m.lo[k] - 0.1, m.hi[k] + 0.1);
                    (hi < o.lo[k] && d[k] < 1e-9) || (lo > o.hi[k] && d[k] > -1e-9)
                });
                apart || crate::plan::slides_out(m, o, d).0
            }
            _ => true,
        }
    }

    /// The way in for these as one: in or round what is there if it can, else straight at it.
    fn way(&mut self, of: &[usize], there: &[usize]) -> Way {
        let mut dirs: Vec<Vec3> = SIDES.to_vec();
        // (A pin that leans goes in along itself.)
        for &i in of {
            for (_, a) in self.w.solids[i].iter().flat_map(|s| &s.axes) {
                if !dirs.iter().any(|d| d.dot(*a).abs() > 0.999) && dirs.len() < 14 {
                    dirs.extend([*a, -*a]);
                }
            }
        }
        let mut best: Option<(i64, Vec3)> = None;
        let mut by: Vec<(Vec3, Vec<usize>)> = vec![];
        for (k, &d) in dirs.iter().enumerate() {
            let block: Vec<usize> = there.iter().copied().filter(|&j| !of.iter().all(|&i| self.clear(i, j, d))).collect();
            if !block.is_empty() {
                by.push((d, block));
                continue;
            }
            let mut n = 0;
            for &i in of {
                for &j in there {
                    if self.w.touches(i, j) {
                        n += if self.w.rel(i, j, d) != Rel::Against { 10 } else { 0 };
                        n += if let (Some(a), Some(b)) = (&self.w.solids[i], &self.w.solids[j]) && a.facing(b, 1.2).is_some_and(|f| -f.dot(d) > 0.9) { 3 } else { 0 };
                    }
                }
            }
            let n = n * 20 - k as i64;
            if best.is_none_or(|b| n > b.0) {
                best = Some((n, d));
            }
        }
        if let Some((_, d)) = best {
            return Way::In(d);
        }
        by.sort_by_key(|b| b.1.len());
        if let Some(d) = self.round_corners(of, there, &by) {
            return Way::In(d);
        }
        Way::Blocked(by)
    }

    /// A way in that is not a straight one: screwed in, snapped on, made in its place, or round corners.
    fn round_corners(&mut self, of: &[usize], there: &[usize], by: &[(Vec3, Vec<usize>)]) -> Option<Vec3> {
        let model = self.w.model;
        let name = |i: usize| model.parts[i].name.as_str();
        let in_way = |j: &usize| by.iter().all(|b| b.1.contains(j));
        // Printed in its place, it was never put there.
        if of.iter().any(|&i| there.iter().filter(|j| in_way(j)).any(|&j| model.in_place.iter().any(|(a, b)| (a == name(i) && b == name(j)) || (b == name(i) && a == name(j))))) {
            return by.first().map(|b| b.0);
        }
        // It turns in on a thread of its own.
        for j in model.joints.iter().filter(|j| j.kind == crate::motion::JointKind::Screw && of.iter().any(|&i| name(i) == j.part)) {
            return Some(by.iter().filter(|b| b.0.dot(j.axis).abs() > 0.99).min_by_key(|b| b.1.len()).map_or(j.axis, |b| b.0));
        }
        let solids = self.w.solids;
        // (What is not by it is not in its way.)
        let [i] = of else { return None };
        if let Some(d) = crate::order::snaps_on(&model.parts, solids, *i, there) {
            return Some(d);
        }
        if self.left_ms <= 0.0 {
            return None;
        }
        let m = solids[*i].as_ref()?;
        let obs: Vec<&Solid> = there.iter().filter_map(|&j| solids[j].as_ref()).collect();
        let p = crate::plan::plan(m, &obs, 3, self.left_ms.min(600.0));
        self.left_ms -= p.rays as f64 / crate::plan::RAYS_PER_MS;
        p.path?.last().map(|m| match m {
            crate::plan::Move::Slide { d, .. } | crate::plan::Move::Out { d, .. } => *d,
            crate::plan::Move::Turn { k, .. } => *k,
        })
    }

    fn fits(&mut self, of: &[usize], there: &[usize]) -> bool {
        there.is_empty() || matches!(self.way(of, there), Way::In(_))
    }

    /// What to say of a thing with no way in, and the side it is shown to come from.
    fn blocked(&mut self, name: &str, parts: &[usize], made: Option<usize>, by: &[(Vec3, Vec<usize>)], span: Span, had: &[Had]) -> (Vec3, String) {
        let d = by.first().map_or(Vec3::Z, |b| b.0);
        // By what a line calls what is in the way.
        let who = |of: &[usize]| {
            let mut n: Vec<String> = vec![];
            for h in had.iter().filter(|h| h.parts.iter().any(|p| of.contains(p))) {
                // (Of several things made first, the part itself.)
                let hit: Vec<usize> = h.parts.iter().copied().filter(|p| of.contains(p)).collect();
                n.push(if h.parts.len() == 1 || hit.len() > 1 { format!("`{}`", h.name) } else { format!("{} of `{}`", self.names(&hit), h.name) });
            }
            n.truncate(3);
            list(&n)
        };
        let ways: Vec<String> = by.iter().take(2).map(|(d, b)| format!("{} {}", side(*d), who(b))).collect();
        let text = format!("`{name}` has no way in at this step: in its way is {}", ways.join(", "));
        let room = match by.first() {
            Some((d, b)) => format!("make room for it, or have it go in before what is in its way ({}): {} only {} in its way", side(*d), who(b), if b.len() == 1 { "is" } else { "are" }),
            None => "make room for it".into(),
        };
        let fix = self.other_order(name, parts, made, had).unwrap_or(room);
        let seen = {
            let first: Vec<String> = by.first().map_or(vec![], |b| b.1.iter().take(2).map(|&j| format!("the {}", stem(&self.w.model.parts[j].name))).collect());
            format!("No way in was found for the {}: {} {} in the way", stem(name), list(&first), if first.len() == 1 { "is" } else { "are" })
        };
        self.said.push(Said { code: "W0692", text, fix, span: (span != Span::default()).then_some(span) });
        (d, seen)
    }

    /// An order in which it does go in, tried.
    fn other_order(&mut self, name: &str, parts: &[usize], made: Option<usize>, had: &[Had]) -> Option<String> {
        // Sooner: and the rest still goes in after it.
        for j in (1..had.len()).rev() {
            let mut there: Vec<usize> = had[..j].iter().flat_map(|h| h.parts.iter().copied()).collect();
            if !self.fits(parts, &there) {
                continue;
            }
            if !parts.iter().any(|&p| there.iter().any(|&t| self.w.touches(p, t))) {
                break;
            }
            there.extend(parts);
            let mut works = true;
            for h in &had[j..] {
                works = self.fits(&h.parts, &there);
                there.extend(&h.parts);
                if !works {
                    break;
                }
            }
            if works {
                return Some(format!("this order works: `{name}` in a step before `{}`", had[j].name));
            }
        }
        // All but one of what it is made of, and that one after.
        let k = made?;
        let there: Vec<usize> = had.iter().flat_map(|h| h.parts.iter().copied()).collect();
        for &q in parts.iter().skip(1).rev() {
            let others: Vec<usize> = parts.iter().copied().filter(|&p| p != q).collect();
            if self.fits(&others, &there) {
                let all: Vec<usize> = there.iter().chain(&others).copied().collect();
                if self.fits(&[q], &all) {
                    let q = &self.w.model.parts[q].name;
                    return Some(format!("this works: take `{q}` out of `make {}`, and have it go in in a step after `{name}`", self.builds[k].name));
                }
            }
        }
        None
    }

    // ---------------------------------------------------------------- two that are the same

    /// Whether parts `t`, put together in the steps `f`, are another of `b`: the same parts, in the
    /// same order, and called the same, or standing to each other in the same way. (By what they
    /// are called, a gear may be turned another way, or a leg swung: but no part of one is a mirror
    /// image of the other's.)
    fn same(&self, b: &Build, title: Option<&str>, f: &[Fill], t: &[usize]) -> bool {
        let w = &self.w;
        let items = b.items.len();
        if t.len() != b.parts.len() || t.iter().zip(&b.parts).any(|(x, y)| w.kind[*x] != w.kind[*y]) || items != f.last().map_or(0, |l| l.before.len() + l.puts.len()) {
            return false;
        }
        if title.is_some() && title == b.title.as_deref() {
            return b.parts.iter().zip(t).all(|(&i, &j)| match (&w.solids[i], &w.solids[j]) {
                (Some(x), Some(y)) => {
                    let (x, y) = (x.handed(), y.handed());
                    !(x * y < 0.0 && x.abs().min(y.abs()) > 1e-7 && (x + y).abs() < 0.2 * (x - y).abs())
                }
                _ => false,
            });
        }
        let of = |i: usize| w.solids[i].as_ref().map_or(Vec3::ZERO, |s| s.centre);
        let mid = |p: &[usize]| p.iter().fold(Vec3::ZERO, |a, &i| a + of(i)) / p.len() as f64;
        let (from, to) = (mid(&b.parts), mid(t));
        let axes = [Vec3::X, Vec3::Y, Vec3::Z, -Vec3::X, -Vec3::Y, -Vec3::Z];
        // (As x, y and z go to.)
        let mut turns: Vec<[Vec3; 3]> = vec![];
        for x in axes {
            turns.extend(axes.iter().filter(|y| y.dot(x).abs() < 0.5).map(|&y| [x, y, x.cross(y)]));
        }
        // (Round an axis, by as much as the part furthest from it went.)
        for k in 0..3 {
            let (a, u, v) = ([Vec3::X, Vec3::Y, Vec3::Z][k], [Vec3::Y, Vec3::Z, Vec3::X][k], [Vec3::Z, Vec3::X, Vec3::Y][k]);
            let off = |i: usize, m: Vec3| { let p = of(i) - m; (p.dot(u), p.dot(v)) };
            let far = b.parts.iter().zip(t).map(|(&i, &j)| (off(i, from), off(j, to))).max_by(|x, y| x.0.0.hypot(x.0.1).total_cmp(&y.0.0.hypot(y.0.1)));
            if let Some((p, q)) = far.filter(|(p, _)| p.0.hypot(p.1) > 0.5) {
                let r = q.1.atan2(q.0) - p.1.atan2(p.0);
                let (s, c) = (r.sin(), r.cos());
                let mut m = [Vec3::ZERO; 3];
                (m[k], m[(k + 1) % 3], m[(k + 2) % 3]) = (a, u * c + v * s, v * c - u * s);
                turns.push(m);
            }
        }
        turns.iter().any(|r| {
            let turn = |p: Vec3| r[0] * p.x + r[1] * p.y + r[2] * p.z;
            b.parts.iter().zip(t).all(|(&i, &j)| (turn(of(i) - from) + to - of(j)).length() < 0.2)
                && b.parts.iter().zip(t).all(|(&i, &j)| {
                    let (Some(x), Some(y)) = (&w.solids[i], &w.solids[j]) else { return false };
                    let pts = x.outside(60);
                    pts.iter().filter(|(p, n)| y.has_at(turn(*p - from) + to, turn(*n), 0.25)).count() * 20 >= pts.len() * 19
                })
        })
    }
}

/// The steps in words, each seen from its side.
fn finish(w: &Work, mut fills: Vec<Fill>, builds: &[Build], said: Vec<Said>, stand: &HashMap<usize, Vec<(Item, Vec<usize>)>>) -> Guide {
    // (Those nothing uses have no steps.)
    let kept: Vec<usize> = (0..builds.len()).filter(|&k| builds[k].count > 0).collect();
    let at = |k: usize| kept.iter().position(|&x| x == k);
    for f in &mut fills {
        f.within = f.within.and_then(at);
        f.brings = std::mem::take(&mut f.brings).into_iter().filter_map(|(k, p)| Some((at(k)?, p))).collect();
    }
    let subs: Vec<Sub> = kept
        .iter()
        .enumerate()
        .map(|(n, &k)| {
            let b = &builds[k];
            let words = |s: &str| s.replace(['_', '.'], " ");
            let titles: Vec<String> = builds.iter().enumerate().filter(|(j, o)| *j == k || o.like == Some(k) && o.used).map(|(_, o)| o.title.clone().unwrap_or_else(|| capital(&words(&o.name)))).collect();
            // (Several are called what they have in common.)
            let title = if titles.iter().all(|t| *t == titles[0]) { titles[0].clone() } else { capital(&stem(&b.name)) };
            // ("LED strip" and "M3 stack" stay as they are.)
            let low = |t: &str| if t.chars().nth(1).is_some_and(|c| c.is_lowercase() || c == ' ') { t[..1].to_lowercase() + &t[1..] } else { t.to_string() };
            Sub { name: if title.is_ascii() { low(&title) } else { title.clone() }, title, items: b.items.clone(), count: b.count, built: fills.iter().rposition(|f| f.within == Some(n)).unwrap_or(0) }
        })
        .collect();
    real(&mut fills, stand);
    let mut stages: Vec<Stage> = vec![];
    let mut last = None;
    for f in fills {
        let (tries, notes, within, brings, brought) = (f.tries.clone(), f.notes.clone(), f.within, f.brings.iter().map(|b| b.0).collect::<Vec<_>>(), f.brought.clone());
        let mut s = words(w, &subs, f);
        for n in &notes {
            noted(&mut s.text, n);
        }
        moves(w, &mut s, last);
        last = s.views.last().copied();
        (s.tries, s.within, s.brings, s.brought) = (tries, within, brings, brought);
        stages.push(s);
    }
    Guide { stages, subs, said, ..Default::default() }
}

/// A note after what the step says: "…, until the slide drops over the rod."
fn noted(text: &mut String, note: &str) {
    let note = note.trim();
    let first = note.split_whitespace().next().unwrap_or("").to_lowercase();
    let on = matches!(first.trim_end_matches(','), "until" | "so" | "with" | "while" | "but" | "as" | "without" | "from");
    let end = if note.ends_with(['.', '!', '?']) { "" } else { "." };
    if on && text.ends_with('.') {
        text.pop();
        let low = note[..1].to_lowercase() + &note[1..];
        *text += &format!("{}{low}{end}", if first == "from" { " " } else { ", " });
    } else {
        *text += &format!(" {}{end}", capital(note));
    }
}
