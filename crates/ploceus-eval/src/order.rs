//! Assembly order: `check assembly_order()`. The order the parts and screws go in, each put
//! in past the parts already there, and a screwdriver's way in to every screw when it goes in.
//!
//! Worked out backwards, by taking the assembly apart: at each step a screw whose driver has a
//! clear straight way in comes out first; then a part that no screw left holds and that the
//! planner (`plan`) gets out past the rest. A screw holds the part its hole is in and the part
//! it bites into (the first part along the hole's axis beyond its own, or the one its nut lies against, and the
//! nut must get there). Parts fixed in the
//! world (`fixed` reference parts: a desk, a wall) stay to the end. The order to assemble is
//! the reverse; at a step where nothing can come out, what is stuck and why is the answer.
//!
//! Some parts only come out together: a shaft with the gears on it, between the walls of a box.
//! When no part comes straight out by itself, the smallest set that does as one piece is taken:
//! a part, whatever it runs into along a direction, whatever those run into, and so on, with all
//! that a screw holds to any of them ([`Pairs`]). Such a set is put together first, so it must
//! come apart by itself in turn.

use ploceus_geom::math::Math;
use crate::plan::{Solid, dir_word, plan, slides_out};
use crate::{Ev, PartModel};
use ploceus_geom::{Frame, Vec3};
use ploceus_lang::ast::{Arg, ExprKind};
use ploceus_lang::units::trim;
use std::collections::HashMap;

fn r1(x: f64) -> f64 {
    let v = (x * 10.0).round() / 10.0;
    if v == 0.0 { 0.0 } else { v }
}

/// A group of screws: those of one hole feature, the part they bite into.
pub(crate) struct Screws {
    pub size: String,
    pub part: usize,
    pub feature: String,
    pub into: Vec<usize>,
    pub frames: Vec<Frame>,
    pub d: f64,
}

/// How far a screwdriver gets straight in to a screw at `fr` (its head at the origin, the driver
/// coming down from +z), against the parts `present`: the first part in its way, and how far up.
const REACH: f64 = 80.0;

fn driver_blocked(fr: &Frame, d: f64, present: &[&Solid]) -> Option<(String, f64)> {
    // The axis, and round it at the head's radius and half of that (a socket or pan head's, 0.85 d). (With four places round it a rib over
    // nearly half of an M8 head stood between two of them.)
    const ROUND: [usize; 3] = [1, 6, 16];
    let mut best: Option<(String, f64)> = None;
    for (ring, k) in ROUND.iter().enumerate().flat_map(|(i, n)| (0..*n).map(move |k| (i, k))) {
        let (r, a) = (0.5 * ring as f64 * 0.85 * d, std::f64::consts::TAU * k as f64 / ROUND[ring] as f64);
        let off = fr.x * (r * a.dcos()) + fr.y * (r * a.dsin());
        let o = fr.origin + off + fr.z * 0.1;
        for s in present {
            if let Some((t, _)) = s.bvh.first_hit_before(o, fr.z, 1e-6, REACH)
                && best.as_ref().is_none_or(|b| t < b.1)
            {
                best = Some((s.name.clone(), t + 0.1));
            }
        }
    }
    best
}

/// The part a screw at `fr` bites into: the first other part along its axis below the head.
fn bites(parts: &[PartModel], solids: &[Option<Solid>], own: usize, fr: &Frame, d: f64) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for k in 0..4 {
        let a = std::f64::consts::FRAC_PI_2 * k as f64 + 0.3;
        let o = fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * (0.5 * d + 0.03);
        for (i, q) in parts.iter().enumerate() {
            if i == own || solids[i].is_none() {
                continue;
            }
            let Some(b) = &q.body else { continue };
            for (t, _) in ploceus_kernel::ray_hits(b, o, -fr.z) {
                if t > 0.05 && t <= 40.0 && best.is_none_or(|x| t < x.0) {
                    best = Some((t, i));
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// The part whose nut a screw of `own` at `fr` goes into.
fn nut_on(nuts: &[(usize, Frame, f64)], own: usize, fr: &Frame, d: f64) -> Option<usize> {
    nuts.iter().filter(|(j, _, size)| *j != own && (size - d).abs() < 0.01).find_map(|(j, f, _)| {
        let off = f.origin - fr.origin;
        let along = off.dot(-fr.z);
        (f.z.dot(fr.z).abs() > 0.99 && along > 0.5 && along < 150.0 && (off + fr.z * along).length() < 0.5).then_some(*j)
    })
}

/// Whether a nut for a screw of `d`, standing on `f`, gets away from there past the part it lies against: straight
/// any way, or off its face (or out sideways) first and then straight.
fn gets_out(p: &PartModel, f: &Frame, d: f64) -> bool {
    let (Some(b), Some((flats, high))) = (&p.body, crate::catalog::nut_for(d)) else { return true };
    let tau = std::f64::consts::TAU;
    let about: Vec<Vec3> = std::iter::once((0.0, 0.0)).chain((0..8).map(|k| (0.45 * flats, tau * k as f64 / 8.0))).flat_map(|(r, a)| [-0.4, 0.4].map(|h| f.x * (r * a.dcos()) + f.y * (r * a.dsin()) + f.z * (h * high))).collect();
    // How far it goes along `way` from `at` before it runs into the part.
    let free = |at: Vec3, way: Vec3| about.iter().flat_map(|o| ploceus_kernel::ray_hits(b, at + *o, way)).map(|h| h.0).filter(|t| *t > 1e-6).fold(f64::INFINITY, f64::min);
    let round: Vec<Vec3> = (0..16).map(|k| tau * k as f64 / 16.0).map(|a| f.x * a.dcos() + f.y * a.dsin()).collect();
    let slant = (0..240).map(|k| {
        let (z, a) = (1.0 - (2 * k + 1) as f64 / 240.0, k as f64 * 2.399_963_229_728_653);
        let r = (1.0 - z * z).sqrt();
        f.x * (r * a.dcos()) + f.y * (r * a.dsin()) + f.z * z
    });
    let ways: Vec<Vec3> = [f.z, -f.z].into_iter().chain(round.iter().copied()).chain(slant).collect();
    let out = |at: Vec3| ways.iter().any(|w| free(at, *w).is_infinite());
    // (A nut on a line of its own may be written from either side of its hole.)
    [f.z, -f.z].into_iter().any(|side| {
        let mid = f.origin + side * (0.5 * high);
        out(mid) || std::iter::once(side).chain(round.iter().copied()).any(|w| {
            let far = free(mid, w);
            (1..=8).map(|k| far * k as f64 / 8.5).filter(|t| *t > 0.2 * high).any(|t| out(mid + w * t))
        })
    })
}

pub(crate) enum Step {
    /// `way`: the slides that take it out, the last of them clear of everything.
    Part { i: usize, how: String, way: Vec<(Vec3, f64)> },
    Screws { g: usize, driver: String },
    /// Parts put together first: all of them, those it starts from, how the rest go on (as taken off), and
    /// the direction the whole comes out along.
    Group { set: Vec<usize>, start: Vec<usize>, steps: Vec<Step>, out: Vec3 },
}

/// Which part runs into which, slid straight along each direction, each asked once.
struct Pairs {
    dirs: Vec<Vec3>,
    known: HashMap<(usize, usize, usize), bool>,
    rays: u64,
}

impl Pairs {
    fn new(parts: &[usize], solids: &[Option<Solid>]) -> Pairs {
        let mut dirs = vec![Vec3::Z, -Vec3::Z, Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y];
        for (_, a) in parts.iter().filter_map(|&i| solids[i].as_ref()).flat_map(|s| s.axes.iter()) {
            if let Some(a) = a.try_normalized() {
                for d in [a, -a] {
                    if dirs.len() < 14 && !dirs.iter().any(|x| x.dot(d) > 1.0 - 1e-6) {
                        dirs.push(d);
                    }
                }
            }
        }
        Pairs { dirs, known: HashMap::new(), rays: 0 }
    }

    /// Ask which of `others` part `a` runs into along direction `k`, on all cores, in order.
    /// False: there is no budget left to ask.
    fn ask(&mut self, a: usize, k: usize, others: &[usize], solids: &[Option<Solid>], most: u64) -> bool {
        let ask: Vec<usize> = others.iter().copied().filter(|b| *b != a && !self.known.contains_key(&(a, *b, k))).collect();
        if ask.is_empty() {
            return true;
        }
        if self.rays > most {
            return false;
        }
        let d = self.dirs[k];
        let found = ploceus_kernel::par::map(&ask, |&b| match (&solids[a], &solids[b]) {
            (Some(x), Some(y)) => slides_out(x, y, d),
            _ => (true, 0),
        });
        for (&b, (free, rays)) in ask.iter().zip(found) {
            self.known.insert((a, b, k), !free);
            self.rays += rays;
        }
        true
    }

    /// The part the others of a set are put on: the one in their way the most (the shaft its
    /// wheels are on), then the largest.
    fn middle(&mut self, parts: &[PartModel], set: &[usize], solids: &[Option<Solid>], most: u64) -> Option<usize> {
        for &a in set {
            for k in 0..self.dirs.len() {
                if !self.ask(a, k, set, solids, most) {
                    return largest(parts, set);
                }
            }
        }
        let held = |a: usize| set.iter().filter(|&&b| b != a).map(|&b| (0..self.dirs.len()).filter(|&k| self.known[&(b, a, k)]).count()).sum::<usize>();
        let top = set.iter().map(|&a| held(a)).max()?;
        largest(parts, &set.iter().copied().filter(|&a| held(a) == top).collect::<Vec<_>>())
    }

    /// The least set of `left` with `i` in it that comes out along direction `k` as one piece:
    /// none when it takes a part that stays.
    fn set(&mut self, i: usize, k: usize, left: &[usize], stays: &dyn Fn(usize) -> bool, tied: &[Vec<usize>], solids: &[Option<Solid>], most: u64) -> Option<Vec<usize>> {
        let mut set = vec![i];
        let mut at = 0;
        while at < set.len() {
            let a = set[at];
            at += 1;
            let with: Vec<usize> = tied.iter().filter(|t| t.contains(&a)).flatten().copied().collect();
            if !self.ask(a, k, left, solids, most) {
                return None;
            }
            for b in left.iter().copied().filter(|&b| b != a && self.known[&(a, b, k)]).chain(with) {
                if stays(b) {
                    return None;
                }
                if !set.contains(&b) {
                    set.push(b);
                }
            }
        }
        set.sort_unstable();
        Some(set)
    }
}

/// What taking a set of parts apart needs to know, and what it has spent.
struct Work<'a> {
    parts: &'a [PartModel],
    solids: &'a [Option<Solid>],
    screws: &'a [Screws],
    fixed: &'a [usize],
    /// The part it starts from was asked for by name.
    named: bool,
    budget: f64,
    per_part: f64,
    /// The budget is counted in the planner's work (rays cast), not the clock, so the verdict
    /// does not change with how busy the machine is.
    spent_ms: f64,
    pairs: Pairs,
    /// Catches that would bend a part further than it takes.
    tight: Vec<String>,
    /// What asking for sets of parts may take (rays): as much again as for single parts.
    most: u64,
    /// How soon a part comes out after another, least first (none: by size alone).
    near: Option<&'a dyn Fn(usize, usize) -> u8>,
}

/// The steps apart, and the parts left at the end; or how far it got.
type Apart = Result<(Vec<Step>, Vec<usize>), Stuck>;

/// The steps apart that were found, the parts that are stuck after them, why, and whether the
/// budget ran out on them.
pub(crate) struct Stuck {
    pub steps: Vec<Step>,
    pub left: Vec<usize>,
    pub why: String,
    pub over: bool,
}

impl Work<'_> {
    /// Take `left` apart down to `first` (and what is fixed).
    fn apart(&mut self, mut left: Vec<usize>, mut screws_left: Vec<usize>, mut first: Option<usize>) -> Apart {
        let (parts, screws) = (self.parts, self.screws);
        let mut out: Vec<Step> = Vec::new();
        loop {
            let stays = |i: usize| self.fixed.contains(&i) || Some(i) == first;
            let movable: Vec<usize> = left.iter().copied().filter(|&i| !stays(i)).collect();
            let solids = self.solids;
            let present: Vec<&Solid> = left.iter().filter_map(|&i| solids[i].as_ref()).collect();
            // Screws out first: those the driver can reach.
            if let Some(k) = screws_left.iter().position(|&g| screws[g].frames.iter().all(|fr| driver_blocked(fr, screws[g].d, &present).is_none())) {
                let g = screws_left.remove(k);
                let fr = screws[g].frames[0];
                out.push(Step::Screws { g, driver: format!("driver from {}, clear for {} mm", dir_word(fr.z), trim(REACH)) });
                continue;
            }
            let base_only = movable.is_empty() || left.len() == 1;
            if base_only {
                break;
            }
            // A part no screw left holds, that comes out past the rest. Smaller parts first.
            // Try parts that come straight out (depth 0, slides only) before running multi-step
            // searches with turns on a part currently blocked by another part that lifts right off.
            let mut order = movable.clone();
            order.sort_by(|&a, &b| parts[a].mass_props().map_or(0.0, |m| m.volume).total_cmp(&parts[b].mass_props().map_or(0.0, |m| m.volume)));
            // For a guide: what is like the part just taken out, or was up against it, comes next.
            if let (Some(near), Some(last)) = (self.near, out.iter().rev().find_map(|s| if let Step::Part { i, .. } = s { Some(*i) } else { None })) {
                order.sort_by_key(|&i| near(last, i));
            }
            let mut removed = None;
            let mut reasons: Vec<String> = Vec::new();
            let mut unheld: Vec<usize> = Vec::new();
            // (A part whose search was cut short may well have a way out.)
            let mut cut_short = false;
            for &i in &order {
                if let Some(&g) = screws_left.iter().find(|&&g| screws[g].part == i || screws[g].into.contains(&i)) {
                    let s = &screws[g];
                    let blocker = s.frames.iter().find_map(|fr| driver_blocked(fr, s.d, &present));
                    reasons.push(format!(
                        "`{}` is held by the {} screws through `{}.{}`{}",
                        parts[i].name,
                        s.size,
                        parts[s.part].name,
                        s.feature,
                        blocker.map(|(b, t)| format!(", and `{b}` blocks the driver {} mm above them", trim(r1(t)))).unwrap_or_default()
                    ));
                    continue;
                }
                if self.solids[i].is_some() {
                    unheld.push(i);
                }
            }
            // Pass 1: fast straight-out check (depth 0, no turns).
            for &i in &unheld {
                if self.spent_ms > self.budget {
                    break;
                }
                let Some(m) = solids[i].as_ref() else { continue };
                let obs: Vec<&Solid> = left.iter().filter(|&&j| j != i).filter_map(|&j| solids[j].as_ref()).collect();
                let p = crate::plan::plan_straight(m, &obs, self.per_part * 0.2);
                self.spent_ms += p.rays as f64 / crate::plan::RAYS_PER_MS;
                if let Some(w) = p.way_in() {
                    removed = Some((i, w, way(&p)));
                    break;
                }
            }
            // Parts that come straight out only together, as one piece.
            if removed.is_none()
                && let Some((set, step)) = self.group(&left, &screws_left, &movable, &stays)
            {
                left.retain(|j| !set.contains(j));
                screws_left.retain(|&g| !set.contains(&screws[g].part));
                out.push(step);
                continue;
            }
            // Pass 2: full multi-step planner with turns only when no unheld part comes straight out.
            // (Those cut short are looked at again for longer, as long as there is time left.)
            let mut share = self.per_part;
            let mut again = unheld.clone();
            let mut snapped = false;
            let mut said: Vec<String> = Vec::new();
            while removed.is_none() && !again.is_empty() && self.spent_ms <= self.budget {
                cut_short = false;
                for i in std::mem::take(&mut again) {
                    if self.spent_ms > self.budget {
                        cut_short = true;
                        break;
                    }
                    let Some(m) = solids[i].as_ref() else { continue };
                    let obs: Vec<&Solid> = left.iter().filter(|&&j| j != i).filter_map(|&j| solids[j].as_ref()).collect();
                    let p = plan(m, &obs, 3, share.min(self.budget - self.spent_ms));
                    self.spent_ms += p.rays as f64 / crate::plan::RAYS_PER_MS;
                    match p.way_in() {
                        Some(w) => {
                            removed = Some((i, w, way(&p)));
                            break;
                        }
                        None => {
                            if p.out_of_time {
                                cut_short = true;
                                again.push(i);
                            }
                            let name = format!("`{}` finds no way out past the rest", parts[i].name);
                            said.retain(|s| !s.starts_with(&name));
                            said.push(format!("{name}{}", if p.out_of_time { " in its time" } else { "" }));
                        }
                    }
                }
                share *= 4.0;
                // Pass 3: off past a snap that bends.
                if removed.is_none() && !snapped && self.spent_ms <= self.budget {
                    snapped = true;
                    self.tight.clear();
                    removed = unheld.iter().find_map(|&i| self.snaps_off(i, &left));
                    said.extend(self.tight.iter().take(3).cloned());
                }
            }
            // The part it was to start from may be the one that goes on last: a bracket hooked over
            // what is put together first (a servo in its mount).
            if removed.is_none()
                && !self.named
                && let Some(f) = first.filter(|f| left.len() > 2 && !screws_left.iter().any(|&g| screws[g].part == *f || screws[g].into.contains(f)))
                && let Some(m) = solids[f].as_ref()
                && self.spent_ms <= self.budget
            {
                let rest: Vec<usize> = left.iter().copied().filter(|&j| j != f).collect();
                let obs: Vec<&Solid> = rest.iter().filter_map(|&j| solids[j].as_ref()).collect();
                let p = plan(m, &obs, 3, self.per_part.min(self.budget - self.spent_ms));
                self.spent_ms += p.rays as f64 / crate::plan::RAYS_PER_MS;
                if let Some(w) = p.way_in() {
                    removed = Some((f, w, way(&p)));
                    first = largest(parts, &rest);
                }
            }
            if removed.is_none() {
                reasons.append(&mut said);
            }
            match removed {
                Some((i, how, way)) => {
                    left.retain(|&j| j != i);
                    out.push(Step::Part { i, how, way });
                }
                None => {
                    let over = cut_short || self.spent_ms > self.budget || self.pairs.rays > self.most;
                    let why = reasons.join("; ");
                    return Err(Stuck { steps: out, left, why, over });
                }
            }
        }
        Ok((out, left))
    }

    /// Straight out, past nothing but snaps: hooks that bend out of the way, or a catch thin
    /// enough to be pushed over.
    fn snaps_off(&mut self, i: usize, left: &[usize]) -> Option<(usize, String, Vec<(Vec3, f64)>)> {
        let hooks = |p: &PartModel| p.features.iter().filter(|f| f.summary.starts_with("snap_hook")).map(|f| f.name.clone()).collect::<Vec<_>>();
        let (parts, solids) = (self.parts, self.solids);
        let mine = hooks(&parts[i]);
        let bare = |j: usize, h: &[String]| Solid::without(&parts[j], &h.iter().map(|s| s.as_str()).collect::<Vec<_>>());
        for k in 0..self.pairs.dirs.len() {
            if !self.pairs.ask(i, k, left, solids, self.most) {
                return None;
            }
            let d = self.pairs.dirs[k];
            let block: Vec<usize> = left.iter().copied().filter(|&j| j != i && self.pairs.known[&(i, j, k)]).collect();
            // (A lid snaps onto a box, and perhaps a board in it: not past everything.)
            if block.is_empty() || block.len() > 2 {
                continue;
            }
            let mut past: Vec<String> = Vec::new();
            let off = block.iter().all(|&j| {
                let theirs = hooks(&parts[j]);
                if !(mine.is_empty() && theirs.is_empty()) && let (Some(a), Some(b)) = (bare(i, &mine), bare(j, &theirs)) {
                    let (free, rays) = slides_out(&a, &b, d);
                    self.pairs.rays += rays;
                    if free {
                        past.extend([(i, &mine), (j, &theirs)].iter().flat_map(|(p, h)| h.iter().map(|h| format!("`{}.{h}`", parts[*p].name))));
                        return true;
                    }
                }
                let (Some(a), Some(b)) = (&parts[i].body, &parts[j].body) else { return false };
                match crate::motion::push_off(a, b) {
                    // (A circuit board does not bend past a ledge, nor a thick wall round it.)
                    Some((way, depth))
                        if way.dot(d) > 0.999
                            // (One shut in a sealed hollow comes out through no wall, however thin it is.)
                            && !solids[j].as_ref().zip(solids[i].as_ref()).is_some_and(|(o, m)| o.sealed_around(m.centre))
                            && let Some((k, strain)) = crate::motion::gives(a, b, [parts[i].given, parts[j].given]) =>
                    {
                        let takes = bends_once(&parts[[i, j][k]]);
                        if strain > takes {
                            let pc = |x: f64| trim((x * 1000.0).round() / 10.0);
                            self.tight.push(format!("to snap past the catch {} mm deep `{}` would bend about {}%, more than it takes ({}%): make the catch shallower, or what bends thinner or longer", trim((depth * 100.0).round() / 100.0), parts[[i, j][k]].name, pc(strain), pc(0.5 * takes)));
                            return false;
                        }
                        let much = if strain >= 0.01 { format!(", about {}%", trim((strain * 100.0).round())) } else { String::new() };
                        past.push(format!("a catch {} mm deep (`{}` bends for it{much})", trim((depth * 100.0).round() / 100.0), parts[[i, j][k]].name));
                        true
                    }
                    _ => false,
                }
            });
            if off {
                past.dedup();
                let more = past.len().saturating_sub(4);
                past.truncate(4);
                let more = if more > 0 { format!(" and {more} more") } else { String::new() };
                return Some((i, format!("in from {}, snapping on past {}{more}", dir_word(d), past.join(", ")), vec![(d, REACH)]));
            }
        }
        None
    }

    /// The smallest set of two or more parts that comes straight out as one piece and then comes
    /// apart by itself.
    fn group(&mut self, left: &[usize], screws_left: &[usize], movable: &[usize], stays: &dyn Fn(usize) -> bool) -> Option<(Vec<usize>, Step)> {
        let screws = self.screws;
        let tied: Vec<Vec<usize>> = screws_left.iter().map(|&g| std::iter::once(screws[g].part).chain(screws[g].into.iter().copied()).collect()).collect();
        let mut sets: Vec<(Vec<usize>, usize)> = Vec::new();
        for &i in movable {
            for k in 0..self.pairs.dirs.len() {
                if let Some(s) = self.pairs.set(i, k, left, stays, &tied, self.solids, self.most)
                    && s.len() > 1
                    && s.len() < left.len()
                    && !sets.iter().any(|x| x.0 == s)
                {
                    sets.push((s, k));
                }
            }
        }
        sets.sort_by_key(|s| s.0.len());
        for (set, k) in sets.into_iter().take(6) {
            let inside: Vec<usize> = screws_left.iter().copied().filter(|&g| set.contains(&screws[g].part)).collect();
            let start = self.pairs.middle(self.parts, &set, self.solids, self.most);
            if let Ok((steps, start)) = self.apart(set.clone(), inside, start) {
                let out = self.pairs.dirs[k];
                return Some((set.clone(), Step::Group { set, start, steps, out }));
            }
        }
        None
    }
}

/// The part a set of parts is put together from: its largest made part (the box, not the board
/// that goes in it).
fn largest(parts: &[PartModel], of: &[usize]) -> Option<usize> {
    let vol = |i: usize| parts[i].mass_props().map_or(0.0, |m| m.volume);
    let made: Vec<usize> = of.iter().copied().filter(|&i| !parts[i].given).collect();
    let pool = if made.is_empty() { of } else { &made };
    pool.iter().copied().max_by(|&a, &b| vol(a).total_cmp(&vol(b)))
}

/// The slides that take a part out (a turn on the way is left to the words).
fn way(p: &crate::plan::Plan) -> Vec<(Vec3, f64)> {
    use crate::plan::Move;
    p.path.iter().flatten().filter_map(|m| match m {
        Move::Slide { d, s } | Move::Out { d, s } => Some((*d, *s)),
        Move::Turn { .. } => None,
    }).collect()
}

/// Every screw hole of the design, which of them are screws of their own, and the assembly
/// taken apart.
pub(crate) struct Order {
    pub screws: Vec<Screws>,
    pub own: Vec<bool>,
    pub done: Apart,
}

/// Take the design apart, down to `first` (none: its largest made part, or what is fixed). A part
/// with no solid given is left out.
pub(crate) fn order(all: &[PartModel], solids: &[Option<Solid>], first: Option<usize>, budget: f64, near: Option<&dyn Fn(usize, usize) -> u8>, nuts: &[(usize, Frame, f64)]) -> Order {
    let parts: Vec<usize> = (0..all.len()).filter(|&i| solids[i].is_some()).collect();
    // The screws, grouped by the hole feature they go through.
    let mut screws: Vec<Screws> = Vec::new();
    for &i in &parts {
        for (feat, size, d, frames) in &all[i].screws {
            let mut into: Vec<usize> = Vec::new();
            for fr in frames {
                if let Some(j) = bites(all, solids, i, fr, *d).or_else(|| nut_on(nuts, i, fr, *d).filter(|j| solids[*j].is_some()))
                    && !into.contains(&j)
                {
                    into.push(j);
                }
            }
            screws.push(Screws { size: size.clone(), part: i, feature: feat.clone(), into, frames: frames.clone(), d: *d });
        }
    }
    // A clearance hole that carries on another part's screw (the lid's screw runs on through
    // the box to its nut) is not a screw of its own: its head is in the other part.
    let carried = |g: &Screws| {
        g.frames.iter().all(|f| {
            screws.iter().any(|h| {
                h.part != g.part
                    && h.frames.iter().any(|f2| {
                        let dv = f2.origin - f.origin;
                        f2.z.dot(f.z) > 0.999 && (dv - f.z * dv.dot(f.z)).length() < 0.3 && dv.dot(f.z) > 0.05
                    })
            })
        })
    };
    let own: Vec<bool> = screws.iter().map(|g| !carried(g)).collect();
    let fixed: Vec<usize> = parts.iter().copied().filter(|&i| all[i].fixed).collect();
    // The part it starts from: the one named, else the largest made part.
    let named = first.is_some();
    let first = first.or_else(|| if fixed.is_empty() { largest(all, &parts) } else { None });
    let screws_left: Vec<usize> = (0..screws.len()).filter(|&g| own[g] && !screws[g].into.is_empty()).collect();
    // (A longer budget asked for goes to the parts too.)
    let per_part = (budget / parts.len().max(1) as f64).clamp(150.0, if budget > 16000.0 { budget } else { 1200.0 });
    let mut work = Work { parts: all, solids, screws: &screws, fixed: &fixed, named, budget, per_part, spent_ms: 0.0, pairs: Pairs::new(&parts, solids), tight: Vec::new(), most: (budget * crate::plan::RAYS_PER_MS) as u64, near };
    let done = work.apart(parts, screws_left, first);
    Order { screws, own, done }
}

/// How far a part may be bent once, snapping on: a little past what its material is said to take
/// (the catch is measured roughly), and nothing where that is as good as nothing.
fn bends_once(p: &PartModel) -> f64 {
    crate::material::of(p).map_or(f64::INFINITY, |o| 2.0 * o.row.strain_single)
}

/// `check assembly_order()`: an order the parts and screws go in. `first: base` names the
/// part it starts from; `budget: 5 s` searches longer.
pub(crate) fn check_order(ev: &Ev, args: &[Arg]) -> Result<(Option<bool>, String), String> {
    let budget = crate::plan::budget_arg(ev, args, 16000.0)?;
    let first = match args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "first")) {
        Some(a) => match &a.value.kind {
            ExprKind::Name(n) => Some(*ev.part_index.get(n).filter(|&&i| i < ev.parts.len()).ok_or_else(|| format!("no part `{n}`"))?),
            _ => return Err("`first` names the part it starts from: `first: box`".into()),
        },
        None => None,
    };
    if let Some(a) = args.iter().find(|a| a.name.is_none()) {
        return Err(format!("`assembly_order()` looks at the whole design, not at one part; for one, `assembles({})`", crate::expr::render(&a.value)));
    }
    if let Some(p) = ev.parts.iter().find(|p| p.body.is_none() || !p.failed.is_empty()) {
        return Err(format!("`{}` did not build as written, so an order without it says nothing", p.name));
    }
    if ev.parts.iter().filter(|p| p.body.is_some()).count() < 2 {
        return Ok((Some(true), "one part: nothing to put together".into()));
    }
    let solids: Vec<Option<Solid>> = ev.parts.iter().map(Solid::new).collect();
    if let Some((i, size)) = ev.nuts.iter().find(|n| !crate::material::is_printed(&ev.parts[n.0]) && !gets_out(&ev.parts[n.0], &n.1, n.2)).map(|n| (n.0, n.2)) {
        return Ok((Some(false), format!("the M{} nut in `{}` cannot be got to where it goes: nothing that wide is open to it in that part, straight or off its face first. Tap the hole, or open a way in for the nut", trim(size), ev.parts[i].name)));
    }
    let Order { screws, own, done } = order(&ev.parts, &solids, first, budget, None, &ev.nuts);
    let name = |i: usize| ev.parts[i].name.clone();
    let (out, left) = match done {
        Ok(d) => d,
        Err(Stuck { left, why, over, .. }) => {
            let left_names: Vec<String> = left.iter().map(|&i| format!("`{}`", name(i))).collect();
            const AS_DRAWN: &str = "(Looked for with every part as drawn: one that goes in with its joint turned or slid elsewhere is not found; draw it there, or check the pair, `assembles(arm, shaft)`.)";
            if over {
                let so_far = if why.is_empty() { String::new() } else { format!(" So far: {why}.") };
                return Ok((None, format!("not finished: the search used up its budget ({} s of one core's work) before it found how {} go together, which does not mean they cannot.{so_far} {} {AS_DRAWN}", trim((budget / 100.0).round() / 10.0), left_names.join(", "), if budget < 59000.0 { format!("`assembly_order(budget: {} s)` looks longer.", (budget / 1000.0 * 3.0).clamp(8.0, 60.0).round()) } else { "That is as long as it looks: check the pairs that matter, `assembles(lid, box)`.".to_string() })));
            }
            let detail = format!("{} cannot be put together in any order found, by themselves or some of them first as one piece: {why}. Open a way in for one of them, or change which part holds which. {AS_DRAWN}", left_names.join(", "));
            return Ok((Some(false), detail));
        }
    };
    // Assembly is the reverse of taking it apart.
    let mut steps: Vec<String> = vec![format!("1. start with {}", names(ev, &left, " and "))];
    for (k, s) in out.iter().rev().enumerate() {
        steps.push(format!("{}. {}", k + 2, told(ev, &screws, s)));
    }
    let unheld = screws.iter().zip(&own).filter(|(s, o)| **o && s.into.is_empty()).count();
    let tail = if unheld > 0 { format!(" ({unheld} group{} of screw holes go{} into no part's thread, so not in the order: whether those screws, and the nuts they may have, can be got to was not looked at)", if unheld == 1 { "" } else { "s" }, if unheld == 1 { "es" } else { "" }) } else { String::new() };
    Ok((Some(true), format!("{}{tail}", steps.join("; "))))
}

fn names(ev: &Ev, of: &[usize], between: &str) -> String {
    let mut n: Vec<String> = of.iter().map(|&i| format!("`{}`", ev.parts[i].name)).collect();
    n.sort();
    n.join(between)
}

/// One step, in words.
fn told(ev: &Ev, screws: &[Screws], s: &Step) -> String {
    let name = |i: usize| ev.parts[i].name.clone();
    match s {
        Step::Part { i, how, .. } => format!("`{}`: {how}", name(*i)),
        Step::Screws { g, driver } => {
            let s = &screws[*g];
            format!("{} x {} through `{}.{}` into `{}` ({driver})", s.frames.len(), s.size, name(s.part), s.feature, s.into.iter().map(|&j| name(j)).collect::<Vec<_>>().join("`, `"))
        }
        Step::Group { set, start, steps, out } => {
            let rest: Vec<usize> = set.iter().copied().filter(|i| !start.contains(i)).collect();
            let on: Vec<String> = std::iter::once(format!("start with {}", names(ev, start, " and "))).chain(steps.iter().rev().map(|s| told(ev, screws, s))).collect();
            format!("{} with {} on it, as one piece: in from {}; put together before that: ({})", names(ev, start, " and "), names(ev, &rest, ", "), dir_word(*out), on.join(", then "))
        }
    }
}
