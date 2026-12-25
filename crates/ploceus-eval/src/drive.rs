//! What each input of a mechanism moves: from one joint that is moved by hand or by a motor,
//! through gears, belts, cams and closed loops, to every joint that moves with it.
//!
//! ```text
//! assembly {
//!   axle  hinge +y at {…} continuous            // an input: nothing else turns it
//!   hip   gear axle                             // moved by the axle
//!   leg   hinge +y at {…} on hip                // a closed loop, moved by the hip
//!   guide hinge +y at {…}
//!   leg   slide +z on guide range [-12, 12]
//! }
//! ```
//! A closed loop has no formula, so [`trace`] solves each once over what its driver does and
//! keeps the values ([`Cycle`]); [`Moves`] puts the joints' values together from those and the
//! couplings. The collision check, `--pose` and the app's Motion panel all ask it, so they
//! agree on what moves. [`inputs`] lists the joints nothing else moves, each with how far it
//! goes before something it drives reaches a stop.

use crate::Ev;
use crate::loops::Loop;
use crate::motion::{Joint, JointKind};
use ploceus_lang::Diag;
use ploceus_lang::units::trim;
use ploceus_sim::kinematics::{Sweep, SweepSettings};
use std::collections::{HashMap, HashSet};

/// A closed loop solved over its driver's motion: each joint of it at each driver value.
#[derive(Clone, Debug)]
pub struct Cycle {
    /// The joint that moves the loop.
    pub driver: String,
    /// The driver's values, rising (degrees or mm).
    pub at: Vec<f64>,
    /// Each joint's values at those (degrees or mm).
    pub values: Vec<(String, Vec<f64>)>,
    /// How fast each of those goes there, per unit of the driver (not a number: not known).
    pub rates: Vec<Vec<f64>>,
    /// It covers a full turn of the driver and comes back to where it started: turn after turn
    /// is the same but for what each joint gains a turn.
    pub endless: bool,
}

impl Cycle {
    /// The loop's joints with its driver at `v`.
    pub fn at(&self, v: f64) -> impl Iterator<Item = (&str, f64)> {
        let n = self.at.len();
        let (lo, hi) = (self.at.first().copied().unwrap_or(0.0), self.at.last().copied().unwrap_or(0.0));
        let turns = if self.endless && !(lo..=hi).contains(&v) { ((v - lo) / 360.0).floor() } else { 0.0 };
        let x = (v - 360.0 * turns).clamp(lo, hi);
        let k = self.at.partition_point(|a| *a <= x).clamp(1, n.max(2) - 1);
        let f = if n > 1 && self.at[k] > self.at[k - 1] { (x - self.at[k - 1]) / (self.at[k] - self.at[k - 1]) } else { 0.0 };
        self.values.iter().enumerate().map(move |(i, (name, vs))| {
            let at = if n > 1 {
                let (a, b, h) = (vs[k - 1], vs[k], self.at[k] - self.at[k - 1]);
                let (ra, rb) = self.rates.get(i).map_or((f64::NAN, f64::NAN), |r| (r[k - 1] * h, r[k] * h));
                // A cubic through both with their rates; straight across where it locks or turns
                // over (a rate there has no bound) or a rate is not known.
                let near = |r: f64| (r - (b - a)).abs() <= 0.5 * (b - a).abs().max(h.abs());
                if near(ra) && near(rb) {
                    let g = 1.0 - f;
                    a + (b - a) * f + f * g * (g * (ra - (b - a)) - f * (rb - (b - a)))
                } else {
                    a + (b - a) * f
                }
            } else {
                vs.first().copied().unwrap_or(0.0)
            };
            // (A ball's turn comes back to itself.)
            let turns = if crate::motion::is_turn(name) { 0.0 } else { turns };
            (name.as_str(), at + turns * (vs.last().copied().unwrap_or(0.0) - vs.first().copied().unwrap_or(0.0)))
        })
    }
}

/// The joints of a design (each part's first line) with its solved loops.
#[derive(Clone, Copy)]
pub struct Moves<'a> {
    pub joints: &'a [Joint],
    pub cycles: &'a [Cycle],
}

impl<'a> Moves<'a> {
    /// Every joint's value when `input` is at `v`: `input` and what it moves.
    pub fn values(&self, input: &str, v: f64) -> HashMap<&'a str, f64> {
        let Some(j) = self.joints.iter().find(|j| j.part == input) else { return HashMap::new() };
        self.spread(HashMap::from([(j.part.as_str(), v)]))
    }

    /// How many turns of an endless `input` bring everything it moves back to where it was (a
    /// 4 to 1 gear pair: 4). None past a dozen, or with something that only ever travels on.
    pub fn repeats_after(&self, input: &str) -> Option<u32> {
        let was = self.values(input, 0.0);
        (1..=12).find(|n| {
            let now = self.values(input, 360.0 * f64::from(*n));
            self.joints.iter().filter(|j| j.part != input).all(|j| {
                let (Some(a), Some(b)) = (was.get(j.part.as_str()), now.get(j.part.as_str())) else { return true };
                let off = (b - a).abs();
                match j.kind {
                    JointKind::Hinge => (off - 360.0 * (off / 360.0).round()).abs() < 0.01,
                    _ => off < 1e-3,
                }
            })
        })
    }

    /// `known` joint values with those of everything they move.
    pub fn spread(&self, known: HashMap<&'a str, f64>) -> HashMap<&'a str, f64> {
        let mut out = known;
        loop {
            let before = out.len();
            for j in self.joints {
                if let Some((leader, _)) = &j.follows
                    && !out.contains_key(j.part.as_str())
                    && let Some(&v) = out.get(leader.as_str())
                {
                    out.insert(&j.part, j.follower_value(v));
                }
            }
            for c in self.cycles {
                let Some(&v) = out.get(c.driver.as_str()) else { continue };
                for (name, x) in c.at(v) {
                    out.entry(name).or_insert(x);
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }
}

/// The joints `input` moves, itself not counted: what follows it, the loops it drives, and
/// what follows those.
pub(crate) fn moved(joints: &[Joint], loops: &[Loop], input: &str) -> Vec<String> {
    let mut seen: HashSet<&str> = HashSet::from([input]);
    loop {
        let before = seen.len();
        for j in joints {
            if j.follows.as_ref().is_some_and(|f| seen.contains(f.0.as_str())) {
                seen.insert(&j.part);
            }
        }
        for l in loops {
            if !seen.contains(l.driver.as_str()) {
                continue;
            }
            // (Not what is only mounted on the loop with a joint of its own.)
            seen.extend(l.cycle.iter().map(|m| m.as_str()));
        }
        if seen.len() == before {
            break;
        }
    }
    joints.iter().filter(|j| j.part != input && seen.contains(j.part.as_str())).map(|j| j.part.clone()).collect()
}

/// The input that moves `part` (itself, when nothing else does).
pub(crate) fn input_of(joints: &[Joint], loops: &[Loop], part: &str) -> String {
    let mut at = part.to_string();
    for _ in 0..=joints.len() + loops.len() {
        if let Some((leader, _)) = joints.iter().find(|j| j.part == at).and_then(|j| j.follows.as_ref()) {
            at = leader.clone();
        } else if let Some(l) = loops.iter().find(|l| l.driver != at && l.cycle.contains(&at)) {
            at = l.driver.clone();
        } else {
            break;
        }
    }
    at
}

/// `names` with everything fixed to them or mounted on them: the parts that move as they do.
pub(crate) fn with_riders(joints: &[Joint], names: &[String]) -> HashSet<String> {
    let mut out: HashSet<String> = names.iter().cloned().collect();
    loop {
        let before = out.len();
        for j in joints {
            if j.parent.as_ref().is_some_and(|p| out.contains(p)) {
                out.insert(j.part.clone());
            }
            if out.contains(&j.part) {
                out.extend(j.carries.iter().cloned());
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

/// How far `part` goes for one unit of `input`, when only gears, belts and plain couplings are
/// between them.
pub(crate) fn ratio_to(joints: &[Joint], part: &str, input: &str) -> Option<f64> {
    let mut at = joints.iter().find(|j| j.part == part)?;
    let mut k = 1.0;
    for _ in 0..=joints.len() {
        if at.part == input {
            return (k != 0.0).then_some(k);
        }
        let (leader, r) = at.follows.as_ref().filter(|_| at.cam.is_none())?;
        k *= r;
        at = joints.iter().find(|j| j.part == *leader)?;
    }
    None
}

/// The least and most of `f` over `range`, and where it starts to go: +1 or −1.
fn spread_of(range: (f64, f64), f: impl Fn(f64) -> Option<f64>) -> Option<(f64, f64, f64)> {
    const N: usize = 72;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for k in 0..=N {
        let v = f(range.0 + (range.1 - range.0) * k as f64 / N as f64)?;
        lo = lo.min(v);
        hi = hi.max(v);
    }
    let way = f(range.1)? - f(range.0)?;
    (lo.is_finite() && hi.is_finite()).then_some((lo, hi, if way < 0.0 { -1.0 } else { 1.0 }))
}

/// Solve each loop over what its driver does, those driven by others after them. A loop that
/// cannot be put together has none.
pub(crate) fn trace(ev: &Ev, joints: &[Joint], loops: &mut [Loop]) -> Vec<Cycle> {
    let mut cycles: Vec<Cycle> = Vec::new();
    let mut done = vec![false; loops.len()];
    for _ in 0..loops.len() {
        let mut more = false;
        for i in 0..loops.len() {
            if done[i] {
                continue;
            }
            let Some(d) = joints.iter().find(|j| j.part == loops[i].driver) else { continue };
            // A driver that is itself moved goes as far as its input takes it.
            if d.follows.is_some() || loops.iter().any(|l| l.driver != d.part && l.cycle.contains(&d.part)) {
                let input = input_of(joints, loops, &d.part);
                let Some(ij) = joints.iter().find(|j| j.part == input) else { continue };
                let moves = Moves { joints, cycles: &cycles };
                let Some((lo, hi, way)) = spread_of(ij.range, |v| moves.values(&input, v).get(d.part.as_str()).copied()) else { continue };
                let turning = d.turns() && hi - lo > 1e-9 && (ij.endless && !d.cam.is_some() || hi - lo >= 360.0 - 1e-6);
                loops[i].range = if turning { if way < 0.0 { (0.0, -360.0) } else { (0.0, 360.0) } } else { (lo, hi) };
            } else {
                loops[i].range = d.range;
            }
            done[i] = true;
            more = true;
            if let Some((c, solved)) = solve(ev, joints, &loops[i], d) {
                cycles.push(c);
                loops[i].solved = Some(solved);
            }
        }
        if !more {
            break;
        }
    }
    cycles
}

/// One loop over its driver's range.
fn solve(ev: &Ev, joints: &[Joint], l: &Loop, d: &Joint) -> Option<(Cycle, std::sync::Arc<Sweep>)> {
    let b = crate::loops::build(&ev.parts, joints, l, None)?;
    let conv = |j: &Joint, v: f64| if j.turns() { v.to_radians() } else { v };
    let back = |j: &Joint, v: f64| if j.turns() { v.to_degrees() } else { v };
    let (from, to) = l.range;
    if (to - from).abs() < 1e-9 {
        return None;
    }
    let set = SweepSettings { steps: crate::loops::STEPS, mesh_every: usize::MAX, ..SweepSettings::default() };
    let sw = crate::kin::sweep(&b.mech, b.drive, conv(d, from), conv(d, to), &set);
    if sw.samples.len() < 2 {
        return None;
    }
    let mut at: Vec<f64> = sw.samples.iter().map(|s| back(d, s.drive)).collect();
    let mut values: Vec<(String, Vec<f64>)> = Vec::new();
    let mut rates: Vec<Vec<f64>> = Vec::new();
    for m in &l.members {
        let (Some(&k), Some(j)) = (b.joint_of.get(m), joints.iter().find(|j| &j.part == m)) else { continue };
        // (Not what is mounted on the loop with a joint of its own, held here where it is built.)
        if *m == l.driver || b.held.contains(&format!("`{m}`")) {
            continue;
        }
        if j.kind == JointKind::Ball {
            let mut was = ploceus_geom::Vec3::ZERO;
            let turns: Vec<ploceus_geom::Vec3> = sw.samples.iter().map(|s| {
                was = b.ball_turn(k, s, was);
                was
            }).collect();
            for (name, of) in crate::motion::turn_names(m).into_iter().zip([|v: &ploceus_geom::Vec3| v.x, |v: &ploceus_geom::Vec3| v.y, |v: &ploceus_geom::Vec3| v.z]) {
                values.push((name, turns.iter().map(of).collect()));
                rates.push(vec![f64::NAN; turns.len()]);
            }
            continue;
        }
        values.push((m.clone(), sw.samples.iter().map(|s| back(j, s.values.get(k).copied().flatten().unwrap_or(0.0))).collect()));
        rates.push(sw.samples.iter().map(|s| s.rates.get(k).copied().flatten().map_or(f64::NAN, |r| back(j, r) / back(d, 1.0))).collect());
    }
    if at[0] > at[at.len() - 1] {
        at.reverse();
        values.iter_mut().for_each(|v| v.1.reverse());
        rates.iter_mut().for_each(|v| v.reverse());
    }
    Some((Cycle { driver: l.driver.clone(), at, values, rates, endless: sw.full_turn && sw.closes }, sw))
}

/// A joint that nothing else moves: what a hand, a motor or the Motion panel moves.
#[derive(Clone, Debug)]
pub struct Input {
    pub part: String,
    /// How far it goes (degrees or mm) before it or something it moves reaches a stop.
    pub range: (f64, f64),
    /// It turns round and round: nothing stops it.
    pub endless: bool,
    /// The joints it moves, in the order written.
    pub moves: Vec<String>,
    /// What stops it short of its own range: the part whose stop it reaches first.
    pub stopped_by: Option<String>,
}

/// Limit each input to what the stops of the parts it drives allow, through gears, belts and
/// plain couplings (exact), and say when a written range asks for more (W0721). A joint with no
/// range of its own is quietly limited: the stop is its range.
pub(crate) fn limit(ev: &mut Ev, joints: &mut [Joint]) {
    for i in 0..joints.len() {
        if joints[i].follows.is_some() || joints[i].kind == JointKind::Ball {
            continue;
        }
        // Every joint it drives, with how far that goes for one unit of this one.
        let mut k: HashMap<String, f64> = HashMap::from([(joints[i].part.clone(), 1.0)]);
        loop {
            let more: Vec<(String, f64)> = joints.iter().filter(|j| !k.contains_key(&j.part) && j.cam.is_none()).filter_map(|j| j.follows.as_ref().and_then(|(l, r)| k.get(l).map(|x| (j.part.clone(), x * r)))).collect();
            if more.is_empty() {
                break;
            }
            k.extend(more);
        }
        // A rack or a slide it drives runs out: it cannot go round and round.
        if joints[i].endless && joints.iter().any(|j| j.kind != JointKind::Hinge && k.get(&j.part).is_some_and(|x| x.abs() > 1e-12) && j.part != joints[i].part) {
            joints[i].endless = false;
        }
        let ranged = joints[i].stops.is_some();
        let (mut lo, mut hi) = if ranged { joints[i].range } else { (f64::NEG_INFINITY, f64::INFINITY) };
        let mut by: Option<usize> = None;
        for (s, j) in joints.iter().enumerate() {
            let (Some((a, b)), Some(&r)) = (j.stops, k.get(&j.part)) else { continue };
            if s == i || r.abs() < 1e-12 {
                continue;
            }
            let (a, b) = if r > 0.0 { (a / r, b / r) } else { (b / r, a / r) };
            if a > lo + 1e-6 || b < hi - 1e-6 {
                by = Some(s);
            }
            (lo, hi) = (lo.max(a), hi.min(b));
        }
        let Some(s) = by else { continue };
        let was = joints[i].range;
        // (A stop on one side only leaves the other as it was.)
        let r3 = |x: f64| (x * 1000.0).round() / 1000.0;
        let to = (if lo.is_finite() { r3(lo) } else { was.0 }, if hi.is_finite() { r3(hi) } else { was.1 });
        if to.1 - to.0 < 1e-9 {
            continue;
        }
        if ranged {
            let (part, stop, u, su) = (joints[i].part.clone(), joints[s].part.clone(), joints[i].unit(), joints[s].unit());
            let (a, b) = joints[s].stops.unwrap_or_default();
            let r = k[&stop];
            let (da, db) = ((was.0 * r).min(was.1 * r), (was.0 * r).max(was.1 * r));
            ev.diags.push(
                Diag::warning(
                    "W0721",
                    format!(
                        "`{part}` going from {}{u} to {}{u} takes `{stop}` from {}{su} to {}{su}, past its range [{}, {}]: `{stop}` stops it there, so `{part}` only goes from {}{u} to {}{u}",
                        trim(r3(was.0)), trim(r3(was.1)), trim(r3(da)), trim(r3(db)), trim(a), trim(b), trim(to.0), trim(to.1)
                    ),
                    joints[i].span,
                )
                .path(part.clone())
                .fix(format!("limit `{part}` to what `{stop}` allows: `range [{}, {}]`, or widen `{stop}`'s to `range [{}, {}]`", trim(to.0), trim(to.1), trim(r3(da)), trim(r3(db)))),
            );
        }
        joints[i].range = to;
        joints[i].endless = false;
    }
}

/// The inputs of the design: the joints nothing else moves, those that drive the most first.
pub(crate) fn inputs(joints: &[Joint], loops: &[Loop], cycles: &[Cycle]) -> Vec<Input> {
    let moves = Moves { joints, cycles };
    let mut out: Vec<Input> = Vec::new();
    for j in joints {
        if input_of(joints, loops, &j.part) != j.part {
            continue;
        }
        let list = moved(joints, loops, &j.part);
        let mut range = j.range;
        let mut endless = j.endless;
        let mut stopped_by = None;
        // A loop that locks: as far as it was solved.
        for c in cycles.iter().filter(|c| c.driver == j.part && !c.endless) {
            let (lo, hi) = (c.at[0], c.at[c.at.len() - 1]);
            if lo > range.0 + 1e-6 || hi < range.1 - 1e-6 {
                range = (range.0.max(lo), range.1.min(hi));
                endless = false;
            }
        }
        // Stops reached through loops and cams, looked for outward from where it is built.
        let stops: Vec<&Joint> = joints.iter().filter(|x| x.stops.is_some() && x.part != j.part && list.contains(&x.part)).collect();
        // And the loops it drives through something else that lock before they are all the way round.
        let locks: Vec<&Cycle> = cycles.iter().filter(|c| !c.endless && c.driver != j.part && list.contains(&c.driver)).collect();
        if (!stops.is_empty() || !locks.is_empty()) && range.1 > range.0 {
            let turning = |part: &str| joints.iter().any(|x| x.part == part && x.turns());
            // Round and round: until the slowest of them has been all the way round.
            if endless {
                let one = moves.values(&j.part, range.1);
                let slow = stops.iter().map(|s| s.part.as_str()).chain(locks.iter().map(|c| c.driver.as_str())).filter(|p| turning(p)).filter_map(|p| one.get(p)).map(|v| v.abs()).filter(|v| *v > 1.0).fold(360.0, f64::min);
                range.1 *= (360.0 / slow - 0.05).ceil().clamp(1.0, 100.0);
            }
            let past = |v: f64| -> Option<&str> {
                let at = moves.values(&j.part, v);
                let locked = locks.iter().find(|c| at.get(c.driver.as_str()).is_some_and(|x| *x < c.at[0] - 1e-6 || *x > c.at[c.at.len() - 1] + 1e-6));
                if let Some(c) = locked {
                    return Some(c.driver.as_str());
                }
                stops.iter().find(|s| {
                    let (a, b) = s.stops.unwrap_or_default();
                    let tol = if s.turns() { 0.5 } else { 0.05 };
                    at.get(s.part.as_str()).is_some_and(|x| *x < a - tol || *x > b + tol)
                }).map(|s| s.part.as_str())
            };
            let home = 0f64.clamp(range.0, range.1);
            let mut stopped = false;
            for end in [range.0, range.1] {
                let n_ = if j.turns() { ((end - home).abs() / 2.0).ceil().clamp(180.0, 3600.0) } else { 180.0 };
                let step = (end - home) / n_;
                let Some(n) = (1..=n_ as usize).find(|&n| step != 0.0 && past(home + step * n as f64).is_some()) else { continue };
                let (mut free, mut hit) = (home + step * (n - 1) as f64, home + step * n as f64);
                for _ in 0..20 {
                    let m = 0.5 * (free + hit);
                    if past(m).is_some() { hit = m } else { free = m }
                }
                stopped_by = past(hit).map(str::to_string);
                stopped = true;
                let free = (free * 10.0).trunc() / 10.0;
                if end == range.0 { range.0 = free } else { range.1 = free }
            }
            if stopped {
                endless = false;
            } else if endless {
                range = j.range;
            }
        }
        out.push(Input { part: j.part.clone(), range, endless, moves: list, stopped_by });
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.moves.len()));
    out
}
