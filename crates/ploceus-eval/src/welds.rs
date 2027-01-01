//! Welds: where two parts that touch are joined by a bead, and how hard that works.
//!
//! ```text
//! weld rib to base fillet 4 mm                       // in the corner all round it, leg 4 mm
//! weld rib to base fillet 4 mm on rib.r.side(+y)     // on that side only
//! weld a to b butt checked                           // end to end, right through, and looked through
//! check weld_safety(rib) >= 1.5
//! check weld_fatigue(rib, cycles: 1000000) >= 1
//! ```
//!
//! Where a bead goes is read off the shapes: the edge of where the two lie on each other, as far as
//! there is a corner with room for one. The parts are then solved as one piece
//! along their beads, and all through where those are near ([`seam`], [`crate::studies::hold`]). What
//! goes through each joint, and through each run of bead by itself, is shared out along it, and
//! judged by the standard's own formulas ([`ploceus_sim::welds`]).

use crate::Ev;
use crate::studies::{self, Asked, Glued, Shop, Together};
use crate::value::{PartRef, Value};
use ploceus_geom::math::Math;
use ploceus_geom::{Surface, Vec3};
use ploceus_kernel::{Body, FaceId};
use ploceus_lang::{Diag, Span};
use ploceus_lang::ast::{Expr, ExprKind, File, Item};
use ploceus_lang::units::{Dim, trim};
use ploceus_sim::welds::{self as rules, Bead, Rule, Tires};

type Res<T> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// In the corner; how long its legs are, mm.
    Fillet(f64),
    /// Right through the thinner part (`checked`: looked through for gaps, by X-ray or ultrasound).
    Butt { checked: bool },
}

/// One `weld` line, where its beads are.
#[derive(Clone, Debug)]
pub struct Weld {
    /// The parts, by index in the design, and by name.
    pub parts: (usize, usize),
    pub names: (String, String),
    pub kind: Kind,
    /// Stretches of bead (of a butt weld: the edge of what it fills), and which of the places the
    /// two touch each is at.
    pub beads: Vec<(Bead, usize)>,
    /// How long it is in all, mm.
    pub length: f64,
    /// How thick the two are where it is, mm: the one that stands and the one it stands on, or of
    /// a butt weld how thick that is.
    pub thick: (f64, f64),
    /// The places the two touch.
    pub places: Vec<Place>,
    pub rule: Rule,
    pub span: Span,
}

/// A place two welded parts touch.
#[derive(Clone, Debug)]
pub struct Place {
    /// Out of the first of them there (by their order in the design); of a round place, nothing.
    up: Option<Vec3>,
    /// Points all over it.
    at: Vec<Vec3>,
    /// Too wide for its beads to hold the two together all through: see [`wide`].
    open: bool,
    /// The wall of a tube, or one of two flanges, whose bead another across from it keeps from being bent open: see [`paired`].
    paired: bool,
    /// They do not quite touch there: how far they are apart, mm. (No bead goes there, and the solve would glue them.)
    gap: f64,
    /// Of a rod in a hole: a point of the axis, which way that goes, and whether the first of the two is the rod.
    round: Option<(Vec3, Vec3, bool)>,
    /// A tube cut to sit on a round one, or a rod in a groove: the first of the two is the one that is cut.
    coped: Option<bool>,
}

impl Weld {
    /// `arm to base`.
    pub fn title(&self) -> String {
        format!("{} to {}", self.names.0, self.names.1)
    }
    pub fn said(&self) -> String {
        match self.kind {
            Kind::Fillet(leg) => format!("fillet {} mm (throat {} mm), {} mm long", trim(leg), trim((leg * 7.071).round() / 10.0), trim(self.length.round())),
            Kind::Butt { checked } if self.deep().is_some() => format!("butt, right through{}, {} mm deep round a rod", if checked { " and checked" } else { "" }, trim((10.0 * self.deep().map_or(0.0, |d| d.0)).round() / 10.0)),
            Kind::Butt { checked } => format!("butt, right through{}, {} mm thick", if checked { " and checked" } else { "" }, trim((10.0 * self.thick.0).round() / 10.0)),
        }
    }
    /// How long the longest of its runs of bead is that are too short for the code to give them any strength, as it counts them:
    /// under 30 mm or six throats (EN 1993-1-8, 4.5.1 (2)); and that least length. It holds as said, where it is welded well:
    /// what it loses where it starts and stops is off already.
    pub fn short(&self) -> Option<(f64, f64)> {
        if self.rule.aluminium || !matches!(self.kind, Kind::Fillet(_)) {
            return None;
        }
        let beads: Vec<Bead> = self.beads.iter().map(|b| b.0).collect();
        let run = runs(&beads);
        let of = |r: usize| (0..beads.len()).filter(|&i| run[i] == r).collect::<Vec<_>>();
        let each = (0..beads.len()).map(of).filter(|of| !of.is_empty());
        let too = each.filter_map(|of| {
            let long = of.iter().map(|&i| beads[i].length() * beads[i].counts).sum::<f64>();
            let least = of.iter().map(|&i| 6.0 * beads[i].throat).fold(30.0, f64::max);
            (long < least - 0.05).then_some((long, least))
        });
        too.max_by(|a, b| a.0.total_cmp(&b.0))
    }
    /// Of a butt weld round a rod in a hole: how deep it goes along the rod, all of which counts, and how thick the rod is, mm. (The
    /// deepest, where there are more.)
    pub fn deep(&self) -> Option<(f64, f64)> {
        if !matches!(self.kind, Kind::Butt { .. }) {
            return None;
        }
        let of = |p: &Place| {
            let (o, z, _) = p.round?;
            let along = |q: &Vec3| (*q - o).dot(z);
            let (lo, hi) = p.at.iter().map(along).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
            let wide = p.at.iter().map(|q| 2.0 * (*q - o - z * along(q)).length()).fold(0.0, f64::max);
            (hi > lo).then_some((hi - lo, wide))
        };
        self.places.iter().filter_map(of).max_by(|a, b| a.0.total_cmp(&b.0))
    }
    /// All of its bead is along one straight line, which it bends about.
    pub fn one_line(&self) -> bool {
        let Some((first, _)) = self.beads.first() else { return false };
        let (a, d) = (vec(first.ends[0]), (vec(first.ends[1]) - vec(first.ends[0])).normalized());
        matches!(self.kind, Kind::Fillet(_)) && self.beads.iter().flat_map(|b| b.0.ends).all(|e| d.cross(vec(e) - a).length() < 0.5)
    }
    pub(crate) fn joins(&self, a: &str, b: &str) -> bool {
        (self.names.0 == a && self.names.1 == b) || (self.names.0 == b && self.names.1 == a)
    }
}

pub(crate) fn joined(welds: &[Weld], a: &str, b: &str) -> bool {
    welds.iter().any(|w| w.joins(a, b))
}

/// Two parts whose faces go on touching this many legs in from their beads are not one piece in between.
const THROUGH: f64 = 2.0;
/// The same where there is a bead on one side only, which what pulls on it bends open at its root: a rib as thick as two legs
/// rang as if it were welded on both sides. (Not a tube's wall, whose weld goes all round it: EN 1993-1-8, 4.12 (3).)
const THROUGH_FROM_ONE: f64 = 1.2;
/// There a bead holds them this far in from the corner, of its leg.
const HOLDS: f64 = 0.5;

/// How long a stretch of weld evens out what goes through it, of how thick the thinner part is, and at least this many mm.
const EVENS: (f64, f64) = (12.0, 40.0);
/// And no longer than this many times how high the part stands there, or how deep it goes back (half way to the bead across from this), and five legs: a load
/// spreads down a bar at about 45 degrees, and past that the bar bends and tears off its weld from the load outwards. (As a beam with
/// three plastic hinges it brings to the weld what the load is long and 2.2 times its height: `4 sqrt(M w) + w s`. A bar 15 high and
/// 30 thick was held by 540 mm, 6.6 times over for once at most.)
const STANDS: (f64, f64) = (2.5, 5.0);
/// What a stretch may take more than the whole would have it, before that counts: the codes share what a joint holds as if both
/// parts were stiff, and leave out what gathers at its ends.
const ENDS: f64 = 1.25;

/// How long a stretch is taken as one. What comes and goes tires the weld where it is stressed most, and nothing gives there
/// first to even that out: then no longer than a load at the top of what stands there spreads by itself (a rail 60 high under
/// 20 kN on 10 mm: 1.65 for some 0.85).
fn stretch(thick: f64, high: f64, leg: f64, tiring: bool) -> f64 {
    let long = (EVENS.0 * thick).max(EVENS.1).min((STANDS.0 * high).max(STANDS.1 * leg));
    if tiring { long.min((0.7 * high).max(STEP)) } else { long }
}

/// A bit of the foot of what stands at a weld: so much of a bead, or of the edge of what a butt weld fills.
struct Bit {
    /// Which bead it is of.
    of: usize,
    bead: Bead,
    mid: Vec3,
    /// How thick the wall is there, and how high it stands, or how deep it goes back.
    thick: f64,
    high: f64,
    /// How far it leans toward the bead, of how high it goes.
    leans: f64,
    /// Across the end of a wall, from its one side to its other: it adds nothing to how long that is.
    end: bool,
    /// The bits it goes on to, how far those are along the wall, and the one across the wall from it.
    next: Vec<(usize, f64)>,
    over: Option<usize>,
}

/// The foot of what stands at a place, bit by bit, by how the walls of it go on.
fn foot(here: &[Bead], bodies: [&Body; 2]) -> Vec<Bit> {
    let all: f64 = here.iter().map(|b| b.length()).sum();
    let step = STEP.max(all / 600.0);
    let mut bits: Vec<Bit> = Vec::new();
    for (of, b) in here.iter().enumerate() {
        let n = (b.length() / step - 1e-6).ceil().max(1.0) as usize;
        for k in 0..n {
            let bead = Bead { ends: [b.at(k as f64 / n as f64), b.at((k + 1) as f64 / n as f64)], ..*b };
            bits.push(Bit { of, bead, mid: vec(bead.at(0.5)), thick: f64::INFINITY, high: f64::INFINITY, leans: 0.0, end: false, next: Vec::new(), over: None });
        }
    }
    let n = bits.len();
    // What each goes on to: where they meet; and past a gap, the next one along the same wall.
    let mut met = vec![[false; 2]; n];
    for i in 0..n {
        for j in 0..i {
            for (x, e) in bits[i].bead.ends.into_iter().enumerate() {
                for (y, f) in bits[j].bead.ends.into_iter().enumerate() {
                    if (vec(e) - vec(f)).length() < 0.6 && !bits[i].next.iter().any(|k| k.0 == j) {
                        let far = 0.5 * (bits[i].bead.length() + bits[j].bead.length());
                        bits[i].next.push((j, far));
                        bits[j].next.push((i, far));
                        (met[i][x], met[j][y]) = (true, true);
                    }
                }
            }
        }
    }
    for i in 0..n {
        for (x, _) in [0, 1].into_iter().enumerate().filter(|x| !met[i][x.0]) {
            let (d, out, mid) = (vec(bits[i].bead.along()) * if x == 0 { -1.0 } else { 1.0 }, vec(bits[i].bead.out), bits[i].mid);
            let on = |j: usize| { let v = bits[j].mid - mid; v.dot(d) > 0.0 && (v - d * v.dot(d)).length() < 0.5 && vec(bits[j].bead.out).dot(out) > 0.99 };
            let Some(j) = (0..n).filter(|&j| j != i && on(j)).min_by(|&p, &q| (bits[p].mid - mid).dot(d).total_cmp(&(bits[q].mid - mid).dot(d))) else { continue };
            let far = (bits[j].mid - mid).dot(d);
            // (What stands there goes on all the way.)
            let up = vec(bits[i].bead.up);
            let goes = bodies.iter().any(|b| (1..8).all(|k| crate::inside_body(b, mid + d * (far * k as f64 / 8.0) + up * 0.3 - out * 0.3)));
            if goes && !bits[i].next.iter().any(|k| k.0 == j) {
                bits[i].next.push((j, far));
                bits[j].next.push((i, far));
            }
        }
    }
    for i in 0..n {
        let b = bits[i].bead;
        let (mid, up, out) = (bits[i].mid, vec(b.up), vec(b.out));
        let legs = 0.5 * leg_of(&b);
        let far = |j: usize| (mid - bits[j].mid).dot(out);
        let faces = |j: usize| j != i && vec(bits[j].bead.out).dot(out) < -0.9 && vec(bits[j].bead.up).dot(up) > 0.9 && far(j) > 0.05 && ((mid - bits[j].mid) - out * far(j)).length() < 0.55 * (b.length() + bits[j].bead.length());
        let over = (0..n).filter(|&j| faces(j)).min_by(|&p, &q| (bits[p].mid - mid).length().total_cmp(&(bits[q].mid - mid).length()));
        let over = over.map(|j| (j, far(j))).filter(|x| solid(bodies, mid - out * 0.3, &b, (x.1 - 0.6).max(0.0)));
        bits[i].over = over.map(|x| x.0);
        let Some((body, at)) = standing(bodies, &b) else { continue };
        let lean = leans(body, &b);
        bits[i].leans = lean;
        let thick = over.map(|x| x.1).or_else(|| thick_at(body, &b, at)).unwrap_or(f64::INFINITY);
        // (Up along the wall: straight up from its foot one that leans soon ends.)
        let mut high = if lean.abs() < 0.05 { deep(body, mid + up * legs - out * 0.5, up).unwrap_or(f64::INFINITY) + legs } else { deep(body, mid + up * 0.2 - out * 0.5, (up + out * lean).normalized()).unwrap_or(f64::INFINITY) };
        // (Of two plates end to end, the one that goes back less: what is on that spreads no further, whichever is named first.)
        let past = |p: Vec3| bodies.iter().any(|b| crate::inside_body(b, p - up * 0.3) || crate::inside_body(b, p + up * 0.3));
        if over.is_some() && !past(mid + out * 0.4) && !past(mid - out * (thick + 0.4)) {
            let other = if std::ptr::eq(body, bodies[0]) { bodies[1] } else { bodies[0] };
            high = high.min(deep(other, mid - out * 0.5, -up).unwrap_or(f64::INFINITY));
        }
        (bits[i].thick, bits[i].high) = (thick, high.max(0.5 * thick));
    }
    // The sides of what stands there, corner to corner. One that is not as long as the wall is thick is its end; and by a corner of a
    // box, what goes in square from one side runs down the next.
    let mut side: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for k in 0..bits[i].next.len() {
            let j = bits[i].next[k].0;
            let (x, y) = (side[i], side[j]);
            if x != y && vec(bits[i].bead.out).dot(vec(bits[j].bead.out)) > 0.8 {
                side.iter_mut().filter(|s| **s == x.max(y)).for_each(|s| *s = x.min(y));
            }
        }
    }
    for s in 0..n {
        let of: Vec<usize> = (0..n).filter(|&i| side[i] == s).collect();
        let long: f64 = of.iter().map(|&i| bits[i].bead.length()).sum();
        let Some(thick) = middle_by(of.iter().map(|&i| (bits[i].thick, bits[i].bead.length())).collect()) else { continue };
        for &i in &of {
            // (By a corner of a box what is across is down all of the next wall, and no other side of this one.)
            if bits[i].thick > 2.0 * thick {
                bits[i].over = None;
                (bits[i].thick, bits[i].high) = (thick, if bits[i].high <= 0.51 * bits[i].thick { 0.5 * thick } else { bits[i].high });
            }
            // (What is across from an end is the other end, all the length of the wall away.)
            if long < 0.99 * thick {
                (bits[i].end, bits[i].over) = (true, None);
            }
        }
    }
    bits
}

/// What the stretch of weld round each bead takes, and where that is: what goes through so much of the wall it is on, along that and
/// round its corners, over what holds there. (A load on 40 mm of a rail was held by all of its 1000 mm of weld: 15.8 for about 2; and
/// where stretches were cut straight across all of a joint, the wall of a box that is pushed out by itself had the other to help, a
/// ring held by where it stood in the design, and the low end of a rail as far as its high one.)
///
/// `spots`: all over the place, what goes through and of a butt weld its area. `base`: how thick what it stands on is. `pushed`:
/// whether something pushes on the wall there from the side.
#[allow(clippy::too_many_arguments)]
fn stretches(here: &[Bead], bodies: [&Body; 2], spots: &[(Vec3, Vec3, f64)], base: f64, butt: bool, paired: bool, rule: &Rule, tiring: bool, pushed: &dyn Fn(&Bead, f64, f64) -> bool) -> Vec<Option<(rules::Throat, Vec3)>> {
    let mut out: Vec<Option<(rules::Throat, Vec3)>> = vec![None; here.len()];
    let bits = foot(here, bodies);
    let n = bits.len();
    if n == 0 || spots.is_empty() {
        return out;
    }
    let leg = |b: &Bit| if butt { 0.5 * b.thick } else { leg_of(&b.bead) };
    let own: Vec<f64> = bits.iter().map(|b| stretch(if butt { b.thick } else { b.thick.min(base) }, b.high, leg(b), tiring)).collect();
    // What goes through each bit, how far that turns it about the middle of the wall there, and how much of the face is by it.
    let mut has: Vec<(Vec3, Vec3, f64)> = vec![(Vec3::ZERO, Vec3::ZERO, 0.0); n];
    let mut bends = vec![0.0; n];
    let mut middle = vec![Vec3::ZERO; n];
    for (at, push, area) in spots {
        let near = |sides: bool| (0..n).filter(|&i| !sides || !bits[i].end).map(|i| (off(p3(*at), &bits[i].bead), i)).min_by(|x, y| x.0.total_cmp(&y.0)).map(|x| x.1);
        let Some(i) = near(false) else { continue };
        has[i].0 += *push;
        has[i].1 += at.cross(*push);
        has[i].2 += area;
        middle[i] += *at * *area;
        if let Some(k) = near(true) {
            let b = &bits[k];
            bends[k] += ((*at - b.mid).dot(vec(b.bead.out)) + 0.5 * b.thick) * push.dot(vec(b.bead.up));
        }
    }
    let total = has.iter().fold(Vec3::ZERO, |f, h| f + h.0);
    for c in (0..n).filter(|&i| !bits[i].end) {
        // How far each is from here along the wall, which way, and on which side of the wall.
        let d = vec(bits[c].bead.along());
        let mut far: Vec<(f64, f64, f64)> = vec![(f64::INFINITY, 0.0, 1.0); n];
        let mut todo = std::collections::BTreeSet::from([(0u64, c)]);
        far[c].0 = 0.0;
        while let Some((_, i)) = todo.pop_first() {
            let (at, way, side) = far[i];
            let go = bits[i].next.iter().map(|&(j, l)| (j, if bits[j].end { 0.5 * if bits[i].end { 0.0 } else { bits[i].bead.length() } } else if bits[i].end { 0.5 * bits[j].bead.length() } else { l }, side));
            for (j, l, s) in go.chain(bits[i].over.map(|j| (j, 0.0, -side))) {
                if at + l < far[j].0 - 1e-9 {
                    let to = (bits[j].mid - bits[c].mid).dot(d);
                    let way = if way != 0.0 || bits[i].over == Some(j) { way } else if to >= 0.0 { 1.0 } else { -1.0 };
                    far[j] = (at + l, way, s);
                    todo.insert(((at + l).to_bits(), j));
                }
            }
        }
        let wall: Vec<usize> = (0..n).filter(|&i| far[i].0.is_finite()).collect();
        let half = |i: usize| if bits[i].end { 0.0 } else { 0.5 * bits[i].bead.length() };
        let reach = |way: f64| wall.iter().filter(|&&i| far[i].1 == way).map(|&i| far[i].0 + half(i)).fold(half(c), f64::max);
        let room = [reach(-1.0), reach(1.0)];
        // (It has no ends where each bit goes on both ways, and none is the end of a plate.)
        let round = wall.iter().all(|&i| bits[i].next.len() >= 2 && !bits[i].end);
        // (All round it with air inside: none of what is across a wall is met going on along that.)
        let mut met = vec![false; n];
        let mut todo = vec![c];
        while let Some(i) = todo.pop() {
            if !std::mem::replace(&mut met[i], true) {
                todo.extend(bits[i].next.iter().map(|k| k.0));
            }
        }
        let hollow = round && wall.iter().all(|&i| bits[i].over.is_none_or(|j| met[i] != met[j]));
        let plain = !hollow && wall.iter().filter(|&&i| !bits[i].end).all(|&i| vec(bits[i].bead.along()).cross(d).length() < 0.05);
        // A stretch goes no further into what is lower, or thinner, than that spreads a load itself. (A thin web behind a flange is not in its way.)
        let long = wall.iter().filter(|&&i| !bits[i].end && vec(bits[i].bead.along()).dot(d).abs() > 0.5).map(|&i| 2.0 * (far[i].0 - half(i)).max(0.0) + own[i]).fold(f64::INFINITY, f64::min);
        let all = room[0] + room[1];
        if wall.len() == n && all <= long {
            continue;
        }
        // (That one end tears off first comes in bit by bit: of a bar as long as one stretch, all of it holds together.)
        let apart = if wall.len() == n { (2.0 * (all / long - 1.0)).clamp(0.0, 1.0) } else { 1.0 };
        let r = if long >= all { all } else if 0.5 * long <= room[0].min(room[1]) { 0.5 * long } else { long - room[0].min(room[1]) };
        // (All of a wall that is hardly longer, its end with it: that has what bends it in its own plane on the longest arm.)
        let r = if !plain && wall.iter().any(|&i| bits[i].end && far[i].0 > r && far[i].0 <= r + bits[c].thick) { r + bits[c].thick } else { r };
        let share = |i: usize| if bits[i].end { (far[i].0 <= r + 1e-6) as u8 as f64 } else { ((r - far[i].0 + half(i)) / (2.0 * half(i)).max(1e-9)).clamp(0.0, 1.0) };
        let on: Vec<(usize, f64)> = wall.iter().map(|&i| (i, share(i))).filter(|x| x.1 > 1e-6).collect();
        let covers = r.min(room[0]) + r.min(room[1]);
        let some: Vec<Bead> = on.iter().map(|&(i, w)| Bead { counts: bits[i].bead.counts * w, ..bits[i].bead }).collect();
        let (much, area): (f64, f64) = (some.iter().map(|b| b.length() * b.counts).sum(), on.iter().map(|&(i, w)| has[i].2 * w).sum());
        let thick = middle_by(on.iter().filter(|x| !bits[x.0].end).map(|&(i, w)| (bits[i].thick, w * bits[i].bead.length())).collect()).unwrap_or(bits[c].thick);
        if much < 1e-6 || butt && area < 0.2 * covers * thick {
            continue;
        }
        let mid = if butt { on.iter().fold(Vec3::ZERO, |m, &(i, w)| m + middle[i] * w) / area } else { some.iter().fold(Vec3::ZERO, |m, b| m + vec(b.at(0.5)) * (b.length() * b.counts)) / much };
        let (f, m) = on.iter().fold((Vec3::ZERO, Vec3::ZERO), |(f, m), &(i, w)| (f + has[i].0 * w, m + has[i].1 * w));
        let m = m - mid.cross(f);
        let (up, side) = (vec(bits[c].bead.up), vec(bits[c].bead.out));
        let straight = on.iter().filter(|x| !bits[x.0].end).all(|x| vec(bits[x.0].bead.along()).cross(d).length() < 0.05);
        // Bent about the middle of the wall itself: all of it of a plate. Of a tube, a beam or a round rib only what a push on that very wall does, past what
        // comes of how it narrows as it is pulled (0.54 of that, a tube held at its foot): the rest its other walls take over.
        let turned = on.iter().map(|&(i, w)| bends[i] * far[i].2 * w).sum::<f64>().abs();
        let aside = f.dot(side).abs();
        // (What pushes the wall in or out is square to the wall: one that leans has some of its own pull along the face.)
        let square = (side - up * bits[c].leans) * slim(bits[c].leans);
        let bent = if butt && plain {
            turned
        } else if butt && !hollow {
            // (Of an angle or a channel each wall bends by itself, by a shelf on it as well, and gives all through first.)
            (turned - 0.09 * f.dot(up).abs() * thick).max(0.0) * if tiring { 1.0 } else { 4.0 / 6.0 }
        } else if (butt || hollow) && (pushed(&bits[c].bead, thick, 0.5 * covers) || f.dot(square).abs() > 0.4 * total.dot(square).abs() && total.dot(square).abs() > 0.2 * total.length()) {
            (turned - 0.09 * f.dot(up).abs() * thick).max(0.0)
        } else {
            0.0
        };
        // How much more the end of a bar has to hold than the stretch there does on average. Past the end there is no weld to help: a bar
        // 40 high loaded over its last 30 mm tears off from there. (With one plastic hinge it brings 47 mm of a weld as strong as itself,
        // and 40 come out here; half way along it is 110.)
        let (low, high) = (!round && r >= room[0] - 1e-6, !round && r >= room[1] - 1e-6);
        let tips = -m.dot(up.cross(d)) / f.dot(up);
        let tips = match (low, high) { (true, true) => tips.abs(), (true, false) => -tips, (false, true) => tips, _ => 0.0 };
        let more = if hollow || paired || !straight || butt && !plain || !tips.is_finite() { 1.0 } else { 1.0 + apart * 6.0 * (tips / covers).clamp(0.0, 0.5) };
        // What bends the wall there in its own plane: it pulls at one end of the stretch and pushes at the other, and the sum of the two
        // says nothing. (The flanges of a post that is twisted bend opposite ways: 6.1 with the pull alone, for 0.9 at most.) As much
        // more pull as a bar gives way by with both on it, `m + n² = 1`; by the highest of the two where it tires.
        let weighs: Vec<(f64, f64)> = on.iter().map(|&(i, w)| ((bits[i].mid - mid).dot(d), w * if butt { has[i].2 } else { bits[i].bead.length() * bits[i].bead.counts })).collect();
        let all_of: f64 = weighs.iter().map(|x| x.1).sum();
        let half_way = middle_by(weighs.clone()).unwrap_or(0.0);
        let (gives, stiff) = weighs.iter().fold((0.0, 0.0), |(g, s), (p, a)| (g + a * (p - half_way).abs(), s + a * p * p));
        let out_most = weighs.iter().map(|x| x.0.abs()).fold(0.0, f64::max) + 0.5 * STEP.min(covers);
        // (Only toward an end that is free: past any other the wall goes on, and holds it straight. A load a little to one side of the
        // middle of a stretch of a long rail tips none of it.)
        let free = |way: f64| -> bool {
            let on_line = |i: usize| { let v = bits[i].mid - bits[c].mid; !bits[i].end && vec(bits[i].bead.along()).dot(d).abs() > 0.99 && (v - d * v.dot(d)).length() < thick + 0.6 };
            let Some(last) = wall.iter().copied().filter(|&i| on_line(i)).max_by(|&i, &j| (way * (bits[i].mid - bits[c].mid).dot(d)).total_cmp(&(way * (bits[j].mid - bits[c].mid).dot(d)))) else { return false };
            way * (bits[last].mid - bits[c].mid).dot(d) + half(last) <= r + 1e-6 && bits[last].next.iter().all(|k| bits[k.0].end || vec(bits[k.0].bead.along()).dot(d).abs() > 0.99)
        };
        let tipped = -m.dot(up.cross(d)) * f.dot(up).signum();
        let swings = match (free(-1.0), free(1.0)) {
            (true, true) => tipped.abs(),
            _ if plain => 0.0,
            (true, false) => (-tipped).max(0.0),
            (false, true) => tipped.max(0.0),
            _ => 0.0,
        };
        let tilts = |let_off: f64| {
            let n = f.dot(up).abs() / all_of.max(1e-9);
            if tiring { n + swings * out_most / stiff.max(1e-9) } else { let m = swings / gives.max(1e-9) * let_off; 0.5 * (m + (m * m + 4.0 * n * n).sqrt()) }
        };
        // (Away from the ends nothing is let off of what tires it, nor of a butt weld, which holds as much as the bar itself: that with
        // three plastic hinges brings it twice its height and what the load is long.)
        let let_off = if (tiring || butt) && (round || (room[0] - r).min(room[1] - r) > if tiring { 0.1 } else { 0.5 } * long) { 1.0 } else { ENDS };
        let pulls = (more * f.dot(up).abs()).max(tilts(let_off) * all_of);
        let t = if butt {
            rules::Throat { pull: pulls / area + 6.0 * bent / (area * thick * slim(bits[c].leans).powi(2)), across: aside / area, along: 0.0 }
        } else {
            // (Two flanges: what bends one of them that has a bead down both its sides, past what narrowing does. With one each they keep
            // each other from tipping, and broke at 1.8 times what is told so.)
            let turns = if hollow || paired && !on.iter().any(|x| bits[x.0].over.is_some()) { Vec3::ZERO } else if paired { d * (m.dot(d).abs() - 0.09 * f.dot(up).abs() * thick).max(0.0).copysign(m.dot(d)) } else { d * m.dot(d) };
            let f = f + up * (pulls.copysign(f.dot(up)) - f.dot(up));
            let carry = rules::carry(&some, p3(f), p3(turns), p3(mid));
            // (A short one round the end of a long one makes that no weaker here either.)
            let line = best_line(&some, f, turns + mid.cross(f), rule);
            let k = on.iter().position(|x| x.0 == c).unwrap_or(0);
            let t = match &line {
                Some((_, on)) if !on[k] => continue,
                Some((l, _)) => l.throat(&bits[c].bead, 0.5),
                None => carry.throat(&bits[c].bead, 0.5),
            };
            let a = bits[c].bead.throat;
            rules::Throat { pull: t.pull + (6.0 * bent / much / (a * a)).copysign(t.pull), ..t }
        };
        if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
            eprintln!("  stretch at {}: hollow {hollow} round {round} paired {paired} turns {:.0} {:.0} long of {:.0} + {:.0}, {} thick, f {:.0} N, area {area:.0}, more {more:.2}, tilts {:.2}, bent {bent:.0}, let off {let_off}, {:.0} MPa", crate::checks::pt(bits[c].mid), m.dot(d), long, room[0], room[1], thick, f.dot(up), pulls / f.dot(up).abs().max(1e-9), t.whole());
        }
        let t = rules::Throat { pull: t.pull / let_off, across: t.across / let_off, along: t.along / let_off };
        let k = bits[c].of;
        if out[k].is_none_or(|o| t.whole() > o.0.whole()) {
            out[k] = Some((t, if butt { mid } else { bits[c].mid }));
        }
    }
    out
}

/// The longest straight run of these beads, and what it holds by itself, where that is less used than all of them together are.
fn best_line(beads: &[Bead], f: Vec3, m: Vec3, rule: &Rule) -> Option<(rules::Carry, Vec<bool>)> {
    let with = |b: &Bead| -> Vec<bool> { let d = vec(b.along()); beads.iter().map(|o| vec(o.along()).cross(d).length() < 0.01 && (vec(o.at(0.5)) - vec(b.at(0.5))).cross(d).length() < 0.05).collect() };
    let long = |on: &[bool]| beads.iter().zip(on).filter(|x| *x.1).map(|x| x.0.length()).sum::<f64>();
    let on = beads.iter().map(with).max_by(|x, y| long(x).total_cmp(&long(y)))?;
    if on.iter().all(|o| *o) || long(&on) < 0.6 * beads.iter().map(|b| b.length()).sum::<f64>() {
        return None;
    }
    let most = |c: &rules::Carry, on: &[bool]| beads.iter().zip(on).filter(|x| *x.1).flat_map(|(b, _)| [0.0, 0.5, 1.0].map(|k| c.throat(b, k).used(rule))).fold(0.0, f64::max);
    let some: Vec<Bead> = beads.iter().zip(&on).filter(|x| *x.1).map(|x| *x.0).collect();
    let (one, all) = (rules::carry(&some, p3(f), p3(m), [0.0; 3]), rules::carry(beads, p3(f), p3(m), [0.0; 3]));
    (most(&one, &on) < most(&all, &vec![true; beads.len()])).then_some((one, on))
}

/// Which of the places two parts touch are too wide for their beads to hold them together all through.
pub(crate) fn open(welds: &[&Weld]) -> Vec<bool> {
    welds.first().map_or(Vec::new(), |w| w.places.iter().map(|p| p.open).collect())
}

/// The bead across from this one, going in from it at `p`, and how far that is.
fn over(beads: &[Bead], p: Vec3, from: &Bead) -> Option<(f64, Bead)> {
    let far = |b: &Bead| (p - vec(b.at(0.5))).dot(vec(from.out));
    let faces = |b: &&Bead| vec(b.out).dot(vec(from.out)) < -0.99 && vec(b.up).dot(vec(from.up)) > 0.99;
    beads.iter().filter(faces).map(|b| (far(b), *b)).filter(|(t, b)| *t > 0.0 && off(p3(p - vec(from.out) * *t), b) < 1.0).min_by(|x, y| x.0.total_cmp(&y.0))
}
fn across(beads: &[Bead], p: Vec3, from: &Bead) -> Option<f64> {
    over(beads, p, from).map(|x| x.0)
}

/// How long the legs of a bead are.
fn leg_of(b: &Bead) -> f64 {
    std::f64::consts::SQRT_2 * b.throat
}

/// The one of two parts that stands where this bead is.
fn stands<'a>(bodies: [&'a Body; 2], b: &Bead) -> Option<&'a Body> {
    standing(bodies, b).map(|x| x.0)
}

/// And how far up from the bead it is met: half a leg, or close to the foot of one that leans away from there. (Looked for half a
/// leg up only, a plate at 60 degrees with a fillet down both its sides was taken for open at its root: 0.32 for 0.8 at least.)
fn standing<'a>(bodies: [&'a Body; 2], b: &Bead) -> Option<(&'a Body, f64)> {
    [0.5 * leg_of(b), 0.2].into_iter().find_map(|h| Some((bodies.into_iter().find(|body| crate::inside_body(body, vec(b.at(0.5)) + vec(b.up) * h - vec(b.out) * 0.3))?, h)))
}

/// How thick what stands at a bead is, straight in from there.
fn thick_at(body: &Body, b: &Bead, high: f64) -> Option<f64> {
    deep(body, vec(b.at(0.5)) + vec(b.up) * high - vec(b.out) * 0.3, -vec(b.out)).map(|t| t + 0.3)
}

/// How far the wall at a bead leans toward it, of how high it goes. (By the middle of it: a wedge that narrows from both sides
/// stands straight.)
fn leans(body: &Body, b: &Bead) -> f64 {
    let out = vec(b.out);
    let middle = |h: f64| {
        let p = vec(b.at(0.5)) + vec(b.up) * h - out * 0.3;
        crate::inside_body(body, p).then_some(())?;
        Some(0.5 * (deep(body, p, out).or_else(|| deep(body, p - out * 0.1, out).map(|t| t - 0.1))? - deep(body, p, -out)?))
    };
    middle(0.05).zip(middle(0.2)).map_or(0.0, |(a, b)| (b - a) / 0.15).clamp(-3.0, 3.0)
}

/// How thick a wall that leans so much is square to itself, of what it is along the face it stands on.
fn slim(leans: f64) -> f64 {
    1.0 / (1.0 + leans * leans).sqrt()
}

/// Whether a place two parts (`bodies`: of the design) touch is too wide for its beads to hold them together all through.
fn wide(place: &Place, beads: &[Bead], bodies: [&Body; 2]) -> bool {
    // (Each bead by its own legs: a large one on the far side does nothing for the small one.)
    let within = |p: &Vec3, legs: f64| beads.iter().any(|b| off(p3(*p), b) <= legs * leg_of(b));
    // No bead there at all: the foot of a frame that is welded by its other foot.
    if beads.is_empty() {
        return true;
    }
    // A rod in a hole, welded where it comes out: down the hole it is free.
    if place.up.is_none() {
        return !place.at.iter().all(|p| within(p, THROUGH));
    }
    if place.paired {
        return false;
    }
    let both = |p: Vec3| {
        let far = |b: &Bead| { let t = (vec(b.at(0.5)) - p).dot(vec(b.out)); (t > 0.0 && off(p3(p + vec(b.out) * t), b) < 1.0).then_some(t) };
        beads.iter().any(|b| far(b).zip(over(beads, p, b)).is_some_and(|(s, (t, o))| s + t <= THROUGH * (leg_of(b) + leg_of(&o)) && solid(bodies, p, b, t)))
    };
    place.at.iter().any(|p| !within(p, THROUGH_FROM_ONE) && !(within(p, THROUGH) && both(*p))) && !braced(place, beads, bodies)
}

/// Whether each bead of a place has one across from it that takes what would bend it open.
/// (`group`: with those of the other places the same two touch.)
fn paired(place: &Place, beads: &[Bead], group: &[Bead], bodies: [&Body; 2]) -> bool {
    // (The wall of a tube, with air inside it and a bead all round, or the flanges of a beam with one along the outside of each:
    // what would bend one open is taken by the other, however thick they are. EN 1993-1-8, 4.12 (3), and flanges of 2.4 legs held
    // 2.2 times what comes out so and seven times what comes out as open: Dawe and Kulak, 1972.)
    let thick = |b: &Bead| standing(bodies, b).and_then(|(s, h)| thick_at(s, b, h));
    let usual = middle_by(beads.iter().filter_map(|b| Some((thick(b)?, b.length()))).collect()).unwrap_or(f64::INFINITY);
    // (By the corner of a square tube what goes in from one side runs down the next one's wall: that is no thickness.)
    let corner = |b: &Bead| beads.iter().any(|c| vec(c.out).dot(vec(b.out)).abs() < 0.5 && c.ends.iter().any(|e| (vec(*e) - vec(b.at(0.5))).length() < usual + 0.5));
    let thick = |b: &Bead| thick(b).map(|t| if t > 2.0 * usual && corner(b) { usual } else { t });
    !beads.is_empty() && beads.iter().all(|b| {
        let mid = vec(b.at(0.5));
        let past = |p: &Vec3, b: &Bead, thick: f64| off(p3(*p), b) > thick + 0.5;
        across(group, mid, b).is_some_and(|far| thick(b).is_some_and(|thick| thick < 0.4 * far && !place.at.iter().any(|p| beads.iter().all(|c| past(p, c, thick)))))
    })
}

/// Whether what stands on `p` goes on from there to the bead `t` across from this one.
fn solid(bodies: [&Body; 2], p: Vec3, b: &Bead, t: f64) -> bool {
    standing(bodies, b).is_some_and(|(body, h)| (0..8).all(|k| crate::inside_body(body, p + vec(b.up) * h - vec(b.out) * (t * k as f64 / 8.0))))
}

/// A bead on a thin flange that something stands behind only here and there (the web of a beam, the sides of a box): each point
/// along it, which bead that is of, and whether it carries what pulls square to the flange. That is what is over such a web and
/// 3.5 times the flange's thickness to each side of it, less where the plate is the thicker (EN 1993-1-8, 4.10 and table 7.13,
/// without what a round in the corner adds). Beads that run beside a web and never cross one are left as they are.
fn over_webs(beads: &[&Bead], bodies: [&Body; 2], behind: &[&Body], leg: f64) -> Option<Vec<(Vec3, usize, bool)>> {
    let step = (beads.iter().map(|b| b.length()).sum::<f64>() / 1500.0).max(1.0);
    let (mut all, mut plate) = (Vec::new(), f64::INFINITY);
    // (Of a beam welded up of plates, the web is a part of its own.)
    let through = |base: &Body, p: Vec3, up: Vec3| -> Option<f64> {
        let d = deep(base, p, -up)?;
        let on = behind.iter().filter(|c| crate::inside_body(c, p - up * (d + 0.15))).filter_map(|c| deep(c, p - up * d, -up)).fold(0.0, f64::max);
        Some(d + on)
    };
    for (i, b) in beads.iter().enumerate() {
        let (up, out) = (vec(b.up), vec(b.out));
        let on = stands(bodies, b)?;
        let base = if std::ptr::eq(on, bodies[0]) { bodies[1] } else { bodies[0] };
        plate = plate.min(standing(bodies, b).and_then(|(on, h)| thick_at(on, b, h)).unwrap_or(f64::INFINITY));
        let n = (b.length() / step).ceil().max(1.0) as usize;
        for k in 0..n {
            let p = vec(b.at((k as f64 + 0.5) / n as f64));
            all.push((p, i, through(base, p - out * 0.3, up)?));
        }
    }
    let flange = all.iter().map(|a| a.2).fold(f64::INFINITY, f64::min);
    let web = |a: &(Vec3, usize, f64)| a.2 > 2.5 * flange;
    // (A web with the flange on one side of it only, as a box has, brings less: 2.5 times its thickness, which makes the same of a lug across a square tube as EN 1993-1-8, table 7.13.)
    let reach = |w: &(Vec3, usize, f64)| {
        let b = beads[w.1];
        let on = |way: f64| (1..=8).any(|k| {
            let p = w.0 + vec(b.along()) * (way * flange * k as f64) - vec(b.out) * 0.3;
            crate::inside_body(bodies[0], p - vec(b.up) * 0.1) ^ crate::inside_body(bodies[1], p - vec(b.up) * 0.1) && bodies.iter().find_map(|x| through(x, p, vec(b.up)).filter(|_| crate::inside_body(x, p - vec(b.up) * 0.1))).is_some_and(|d| d < 2.5 * flange)
        });
        (if on(1.0) && on(-1.0) { 3.5 } else { 2.5 }) * flange * (flange / plate).min(1.0)
    };
    let mut webs: Vec<(Vec3, usize, f64)> = all.iter().filter(|a| web(a)).copied().collect();
    if webs.len() == all.len() {
        return None;
    }
    // (And a web just past the end of a bead: a plate a little narrower than the box it stands on.)
    for (i, b) in beads.iter().enumerate() {
        let on = stands(bodies, b)?;
        let base = if std::ptr::eq(on, bodies[0]) { bodies[1] } else { bodies[0] };
        for (end, way) in [(vec(b.ends[0]), -vec(b.along())), (vec(b.ends[1]), vec(b.along()))] {
            if beads.iter().any(|c| c.ends.iter().any(|e| (vec(*e) - end - way * 0.0).length() < 0.05) && !std::ptr::eq(*c, *b) && vec(c.along()).cross(way).length() < 0.01) {
                continue;
            }
            let mut x = 0.5;
            while x <= 3.5 * flange * (flange / plate).min(1.0) {
                let p = end + way * x;
                let Some(d) = through(base, p - vec(b.out) * 0.3, vec(b.up)).filter(|_| crate::inside_body(base, p - vec(b.up) * 0.1)) else { break };
                if d > 2.5 * flange {
                    webs.push((p, i, d));
                    break;
                }
                x += 0.5;
            }
        }
    }
    if webs.is_empty() {
        return None;
    }
    let reaches: Vec<f64> = webs.iter().map(reach).collect();
    let line = |a: &(Vec3, usize, f64), w: &(Vec3, usize, f64)| { let d = vec(beads[a.1].along()); (w.0 - a.0).cross(d).length() < 0.1 && vec(beads[w.1].along()).cross(d).length() < 0.01 };
    let out: Vec<(Vec3, usize, bool)> = all.iter().map(|a| {
        let mut near = webs.iter().zip(&reaches).filter(|w| line(a, w.0)).map(|(w, r)| (w.0 - a.0).length() <= *r).peekable();
        if near.peek().is_some() {
            return (a.0, a.1, near.any(|on| on));
        }
        // (Round the end of a plate, it goes with that end.)
        let long = all.iter().filter(|o| line(a, o)).map(|o| (o.0 - a.0).length()).fold(0.0, f64::max);
        (a.0, a.1, long > 2.5 * plate || webs.iter().zip(&reaches).any(|(w, r)| (w.0 - a.0).length() <= r + leg))
    }).collect();
    out.iter().any(|o| !o.2).then_some(out)
}

/// How much of a plate across the face of a square tube, between its side walls, holds: `10 / (b / t)` of it, less where the plate is
/// the thicker, by what pulls square to that face (EN 1993-1-8, table 7.13: the face gives, and the plate's two ends have it all).
fn over_a_face(beads: &[&Bead], bodies: [&Body; 2]) -> Option<f64> {
    let share = |b: &Bead| -> Option<f64> {
        let (up, out, mid) = (vec(b.up), vec(b.out), vec(b.at(0.5)));
        let on = stands(bodies, b)?;
        let base = if std::ptr::eq(on, bodies[0]) { bodies[1] } else { bodies[0] };
        // (Not from the end of a fin that goes along the tube: its length is no thickness.)
        let long: f64 = beads.iter().filter(|o| vec(o.out).dot(out) > 0.99).map(|o| o.length()).sum();
        let (plate, face) = (standing(bodies, b).and_then(|(on, h)| thick_at(on, b, h))?, deep(base, mid - out * 0.3, -up)?);
        // How far the wall at its one side is.
        let wall = |way: f64| (1..=60).map(|k| k as f64 * 0.5 * face).find_map(|x| {
            let p = mid - out * 0.3 + vec(b.along()) * (way * x);
            if !crate::inside_body(base, p - up * 0.1) { return Some(None) }
            deep(base, p, -up).filter(|d| *d > 2.5 * face).map(|_| Some(x))
        }).flatten();
        if long < 0.99 * plate { return None }
        let wide = wall(1.0)? + wall(-1.0)? + 2.0 * face;
        (wide > 10.0 * face).then(|| (10.0 * face / wide * (face / plate)).min(1.0))
    };
    beads.iter().filter_map(|b| share(b)).min_by(f64::total_cmp).filter(|s| *s < 1.0)
}

/// This high over how far its beads are apart, what stands between them does not bend enough to open them: its ends turn as a
/// beam's do and the bead's throat with them, which adds 6% to its stress (at half as high 17%, as high as wide 3%).
const STOUT: f64 = 0.7;

/// Whether what stands on this place (`bodies`: of the design) is held on both its sides and too stout to bend or tip between:
/// a thick plate with a bead down each side. Its beads pull on each other's far side, and none is bent open at its own root,
/// as a tube's wall with its one bead is, or the edge of a cover (EN 1993-1-8, 4.12). Judged as open, plates 40 thick broke
/// at eleven times what came out here, for two to three times (Beaulieu and Picard, 1985).
fn braced(place: &Place, beads: &[Bead], bodies: [&Body; 2]) -> bool {
    // Solid behind each bead, for as far as the parts would have to be open to be so.
    let backed = beads.iter().all(|b| {
        let (mid, up, out) = (vec(b.at(0.5)), vec(b.up), vec(b.out));
        let far = across(beads, mid, b).unwrap_or(f64::INFINITY).min(2.0 * THROUGH * leg_of(b));
        stands(bodies, b).is_some_and(|body| (1..8).all(|k| crate::inside_body(body, mid + up * (0.5 * leg_of(b)) - out * (far * k as f64 / 8.0))))
    });
    let wide: Vec<Vec3> = place.at.iter().copied().filter(|p| beads.iter().all(|b| off(p3(*p), b) > THROUGH_FROM_ONE * leg_of(b))).collect();
    backed
        && wide.iter().step_by(wide.len() / 150 + 1).all(|&p| {
            // (Across the way its beads are nearest to each other.)
            let near = |b: &Bead| {
                let t = (vec(b.at(0.5)) - p).dot(vec(b.out));
                (t > 0.0 && off(p3(p + vec(b.out) * t), b) < 1.0).then_some(t)
            };
            let both = beads.iter().filter_map(|b| Some((near(b)? + across(beads, p, b)?, b)));
            let Some((wide, b)) = both.min_by(|x, y| x.0.total_cmp(&y.0)) else { return false };
            let Some(body) = stands(bodies, b) else { return false };
            (1..=4).all(|k| crate::inside_body(body, p + vec(b.up) * (STOUT * wide * k as f64 / 4.0)))
        })
}

/// Where their beads hold two parts, where that is not all over what touches (`a` before `b` in the design).
pub(crate) fn seam(welds: &[Weld], a: &str, b: &str) -> Option<ploceus_sim::assembly::Seam> {
    let welds: Vec<&Weld> = welds.iter().filter(|w| w.joins(a, b)).collect();
    let open = open(&welds);
    if !open.contains(&true) {
        return None;
    }
    // (All of a place they hold together all through, and a little: it is known by points of it.)
    let far = |k: usize| {
        let here: Vec<&Bead> = welds.iter().flat_map(|w| &w.beads).filter(|b| b.1 == k).map(|b| &b.0).collect();
        0.5 + 1.1 * welds[0].places[k].at.iter().map(|p| here.iter().map(|b| off(p3(*p), b)).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max)
    };
    let far: Vec<f64> = (0..open.len()).map(|k| if open[k] { 0.0 } else { far(k) }).collect();
    let beads = welds.iter().flat_map(|w| w.beads.iter().map(|(b, k)| {
        let place = &welds[0].places[*k];
        let reach = if open[*k] { HOLDS * std::f64::consts::SQRT_2 * b.throat } else { far[*k] };
        // (Round a rod the faces go in from the bead along it, and stand square to that.)
        let (out, up) = place.round.map_or((b.out, place.up.map_or(b.up, p3)), |(o, z, first)| {
            let r = vec(b.at(0.5)) - o;
            let r = (r - z * r.dot(z)).normalized();
            (b.up, p3(if first { r } else { -r }))
        });
        // (Out of the first part's face: into the one that is cut.)
        let up = if place.coped == Some(true) { p3(-vec(b.up)) } else { up };
        ploceus_sim::assembly::Held { ends: b.ends, out, up, reach, open: open[*k] }
    }));
    Some(ploceus_sim::assembly::Seam { beads: beads.collect() })
}

/// How deep the slit is between two parts where no bead holds them, of how thick the thinner one is. (Shut it would be right, and
/// takes the more elements the thinner it is.)
const SLIT: f64 = 0.1;

/// Which of two welded parts (0: `a`, before `b` in the design) gets a slit where the two only lie on each other, and what is left
/// of it: to shake them as one piece that is held along its beads alone. (As one all through, a cover of 120 welded round
/// its rim rang at 23.8 kHz for 2.5.) It is cut into the one that goes on deeper there, which bends the least less stiffly by it.
pub(crate) fn slit(welds: &[Weld], a: (&str, &Body), b: (&str, &Body)) -> Result<Option<(usize, Body)>, String> {
    use ploceus_geom::Frame;
    use ploceus_kernel::boolean::{BoolOp, boolean};
    let welds: Vec<&Weld> = welds.iter().filter(|w| w.joins(a.0, b.0)).collect();
    // (Two of a frame that only touch, each welded to others: nothing holds them together there.)
    let (all, touch) = if welds.is_empty() { edges(a.1, b.1) } else { Default::default() };
    let touch = if welds.is_empty() { &touch } else { &welds[0].places };
    let open = open(&welds);
    let places: Vec<usize> = (0..touch.len()).filter(|&k| if welds.is_empty() { touch[k].up.is_some() && !touch[k].at.is_empty() } else { open[k] }).filter(|&k| touch[k].up.is_some() && touch[k].gap <= 0.0).collect();
    if places.is_empty() {
        return Ok(None);
    }
    let two = [a.1, b.1];
    let thick = |i: usize, k: usize| { let p = &touch[k]; let up = p.up.unwrap_or(Vec3::Z); middle(p.at.iter().step_by(37).filter_map(|&q| deep(two[i], q, if i == 0 { -up } else { up })).collect()) };
    let deepest = |i: usize| places.iter().filter_map(|&k| thick(i, k)).fold(f64::INFINITY, f64::min);
    let cut = if deepest(1) > deepest(0) { 1 } else { 0 };
    let high = SLIT * if welds.is_empty() { deepest(0).min(deepest(1)) } else { welds.iter().map(|w| w.thick.0.min(w.thick.1)).fold(f64::INFINITY, f64::min) };
    let mut left = two[cut].clone();
    let all = if welds.is_empty() { all } else { edges(a.1, b.1).0 };
    let err = |e: ploceus_kernel::KernelError| e.message;
    let block = |f: &Frame, lo: [f64; 2], hi: [f64; 2], z: [f64; 2]| {
        let mid = f.to_world(Vec3 { x: 0.5 * (lo[0] + hi[0]), y: 0.5 * (lo[1] + hi[1]), z: z[0] });
        ploceus_kernel::extrude(&Frame { origin: mid, ..*f }, &ploceus_kernel::Profile::rect(hi[0] - lo[0], hi[1] - lo[1]), z[1] - z[0], &ploceus_kernel::ExtrudeNames::new("slit")).map_err(err)
    };
    for k in places {
        let place = &touch[k];
        let (Some(up), Some(&at)) = (place.up, place.at.first()) else { continue };
        // Into the part that is cut.
        let way = if cut == 0 { -up } else { up };
        let f = Frame::from_normal(at, way);
        let (lo, hi) = place.at.iter().map(|&p| f.to_local(p)).fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(l, h), p| ([l[0].min(p.x), l[1].min(p.y)], [h[0].max(p.x), h[1].max(p.y)]));
        let more = [0, 1].map(|c| 1.0 + 0.05 * (hi[c] - lo[c]));
        // What the other would fill of it, pushed in that deep: all that the two touch, as deep as that.
        let mut gone = boolean(two[cut], &two[1 - cut].placed(&Frame { origin: way * high, ..Frame::WORLD }), BoolOp::Intersect).map_err(err)?;
        gone = boolean(&gone, &block(&f, [lo[0] - more[0], lo[1] - more[1]], [hi[0] + more[0], hi[1] + more[1]], [-high, 2.0 * high])?, BoolOp::Intersect).map_err(err)?;
        // And a little past the other's edges, where no bead is: ending right under one, the two would touch along a line.
        let bare = |e: &&Edge| {
            let mid = p3((e.ends[0] + e.ends[1]) * 0.5);
            e.patch == k && e.first == (cut == 1) && !e.flush && !welds.iter().flat_map(|w| &w.beads).any(|b| b.1 == k && off(mid, &b.0) < 0.01)
        };
        for e in all.iter().filter(bare) {
            let f = Frame::new(e.ends[0], way, e.ends[1] - e.ends[0]);
            let (y, l) = (f.y.dot(e.out).signum() * high, (e.ends[1] - e.ends[0]).length());
            gone = boolean(&gone, &block(&f, [-high, y.min(0.0)], [l + high, y.max(0.0)], [0.0, high])?, BoolOp::Union).map_err(err)?;
        }
        // Not along the beads. (They come in short stretches: one after the other in a line they are one.)
        let mut runs: Vec<(Vec3, Vec3, Vec3, f64)> = Vec::new();
        for b in welds.iter().flat_map(|w| &w.beads).filter(|b| b.1 == k).map(|b| &b.0) {
            let (p, q, out, leg) = (vec(b.ends[0]), vec(b.ends[1]), vec(b.out), std::f64::consts::SQRT_2 * b.throat);
            match runs.last_mut() {
                Some(r) if (r.1 - p).length() < 1e-6 && r.2.dot(out) > 1.0 - 1e-9 && (r.3 - leg).abs() < 1e-9 && (r.1 - r.0).normalized().dot((q - p).normalized()) > 1.0 - 1e-9 => r.1 = q,
                _ => runs.push((p, q, out, leg)),
            }
        }
        for (p, q, out, leg) in runs {
            if gone.faces.is_empty() {
                break;
            }
            let along = (q - p).normalized();
            let f = Frame::new(p, way, along);
            let (y, l) = (f.y.dot(out).signum(), (q - p).length());
            let ends = [-y * HOLDS * leg, y * leg];
            gone = boolean(&gone, &block(&f, [-0.5 * high, ends[0].min(ends[1])], [l + 0.5 * high, ends[0].max(ends[1])], [-high, 2.0 * high])?, BoolOp::Subtract).map_err(err)?;
        }
        if gone.faces.is_empty() {
            continue;
        }
        gone.made.clear();
        for f in &mut gone.faces {
            f.tag.feature = "slit".into();
        }
        left = boolean(&left, &gone, BoolOp::Subtract).map_err(err)?;
    }
    Ok(Some((cut, left)))
}

// ---- Where a bead goes ---------------------------------------------------------------------

/// Two faces this near lie on each other.
const ON: f64 = 0.06;
/// What the solve glues where it is told that two parts are one, mm: no farther apart than this.
const NEARLY: f64 = 0.32;

fn v2(p: Vec3, o: Vec3, x: Vec3, y: Vec3) -> [f64; 2] {
    [(p - o).dot(x), (p - o).dot(y)]
}

/// The edges of a face, each round it the way that keeps the face on the left seen from outside.
fn loops(b: &Body, f: FaceId) -> Vec<Vec<Vec3>> {
    b.faces[f.ix()]
        .loops
        .iter()
        .map(|l| {
            let mut out: Vec<Vec3> = Vec::new();
            for &c in &b.loops[l.ix()].coedges {
                let ce = &b.coedges[c.ix()];
                let e = &b.edges[ce.edge.ix()];
                let mut ts = e.curve.sample_params(e.t0, e.t1, 0.05, 0.2);
                if !ce.forward {
                    ts.reverse();
                }
                out.extend(ts[..ts.len() - 1].iter().map(|&t| e.curve.eval(t)));
            }
            straight(out)
        })
        .collect()
}

/// Without the points that lie on the line between the ones beside them (a swept part's straight
/// edges come in many short steps).
fn straight(p: Vec<Vec3>) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = Vec::with_capacity(p.len());
    for (i, &q) in p.iter().enumerate() {
        let (a, b) = (*out.last().unwrap_or(&p[p.len() - 1]), p[(i + 1) % p.len()]);
        let along = (b - a).try_normalized();
        if along.is_none_or(|d| (q - a).cross(d).length() > 1e-7 || (q - a).dot(d) <= 0.0) {
            out.push(q);
        }
    }
    if out.len() < 3 { p } else { out }
}

/// A flat face: a point of it, a way along it and the way it looks. (A swept part's flat sides
/// are not planes by name.)
fn flat(b: &Body, f: FaceId) -> Option<(Vec3, Vec3, Vec3)> {
    match b.surface_of(f) {
        Surface::Plane { frame } => Some((frame.origin, frame.x, b.face_normal(f, 0.0, 0.0))),
        Surface::Spline(s) => {
            let (u, v) = (s.domain_u(), s.domain_v());
            let n = b.face_normal(f, 0.5 * (u.0 + u.1), 0.5 * (v.0 + v.1));
            let o = s.ctrl[0];
            if s.ctrl.iter().any(|c| (*c - o).dot(n).abs() > 1e-6) {
                return None;
            }
            let far = s.ctrl.iter().copied().max_by(|a, b| (*a - o).length().total_cmp(&(*b - o).length()))?;
            let x = far - o;
            Some((o, (x - n * x.dot(n)).try_normalized()?, n))
        }
        _ => None,
    }
}

/// Whether a point is in the area some rings go round, and how far it is from their edge.
fn within(rings: &[Vec<[f64; 2]>], p: [f64; 2]) -> (bool, f64) {
    let (mut inside, mut near) = (false, f64::INFINITY);
    for r in rings {
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                inside = !inside;
            }
            let d = [b[0] - a[0], b[1] - a[1]];
            let k = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-18)).clamp(0.0, 1.0);
            near = near.min(((a[0] + k * d[0] - p[0]).powi(2) + (a[1] + k * d[1] - p[1]).powi(2)).sqrt());
        }
    }
    (inside, near)
}

/// A stretch of the edge of where two parts lie on each other.
struct Edge {
    ends: [Vec3; 2],
    /// Out of the face that goes on past it, and away from the part that ends there.
    up: Vec3,
    out: Vec3,
    /// The part that ends there is the first one.
    first: bool,
    /// It goes round the inside of the part that ends there (a tube's bore).
    bore: bool,
    /// Neither goes on past it: they end flush.
    flush: bool,
    /// How the face that goes on past it curves away: by this much times how far out squared.
    curls: f64,
    patch: usize,
}

/// The stretches of the edge of `mine` (rings in a plane, the area on their left) that lie in
/// `other`: from, to, and whether they are on its edge too.
fn cut(mine: &[Vec<[f64; 2]>], other: &[Vec<[f64; 2]>]) -> Vec<([f64; 2], [f64; 2], usize, bool)> {
    let mut out = Vec::new();
    for (n, ring) in mine.iter().enumerate() {
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if len < 1e-6 {
                continue;
            }
            let mut at = vec![0.0, 1.0];
            for r in other {
                for j in 0..r.len() {
                    let (p, q) = (r[j], r[(j + 1) % r.len()]);
                    let e = [q[0] - p[0], q[1] - p[1]];
                    let cross = d[0] * e[1] - d[1] * e[0];
                    let w = [p[0] - a[0], p[1] - a[1]];
                    if cross.abs() > 1e-9 * len {
                        let (t, s) = ((w[0] * e[1] - w[1] * e[0]) / cross, (w[0] * d[1] - w[1] * d[0]) / cross);
                        if (-1e-9..=1.0 + 1e-9).contains(&s) && t > 0.0 && t < 1.0 {
                            at.push(t);
                        }
                    } else {
                        // (Along each other: where the other one's corners are.)
                        for c in [p, q] {
                            let t = ((c[0] - a[0]) * d[0] + (c[1] - a[1]) * d[1]) / (len * len);
                            if t > 0.0 && t < 1.0 {
                                at.push(t);
                            }
                        }
                    }
                }
            }
            at.sort_by(f64::total_cmp);
            for w in at.windows(2) {
                if (w[1] - w[0]) * len < 1e-3 {
                    continue;
                }
                let p = |t: f64| [a[0] + t * d[0], a[1] + t * d[1]];
                let (inside, near) = within(other, p(0.5 * (w[0] + w[1])));
                if inside || near < 0.02 {
                    out.push((p(w[0]), p(w[1]), n, near < 0.02));
                }
            }
        }
    }
    out
}

/// The edges of every place two parts lie on each other.
fn edges(a: &Body, b: &Body) -> (Vec<Edge>, Vec<Place>) {
    let (mut out, mut places): (Vec<Edge>, Vec<Place>) = Default::default();
    let mut patch = 0;
    let (ba, bb) = (a.all_face_bounds(), b.all_face_bounds());
    let of = |b: &Body| (0..b.faces.len()).map(|i| flat(b, FaceId(i as u32))).collect::<Vec<_>>();
    let flats = (of(a), of(b));
    let apart = |i: usize, j: usize| match (&ba[i], &bb[j]) {
        (Some((l, h)), Some((m, k))) => (0..3).any(|c| [l.x, l.y, l.z][c] > [k.x, k.y, k.z][c] + 0.5 || [m.x, m.y, m.z][c] > [h.x, h.y, h.z][c] + 0.5),
        _ => false,
    };
    for i in 0..a.faces.len() {
        for j in (0..b.faces.len()).filter(|&j| !apart(i, j)) {
            let (fa, fb) = (FaceId(i as u32), FaceId(j as u32));
            match (a.surface_of(fa), b.surface_of(fb)) {
                _ if let (Some((o, x, na)), Some((ob, _, nb))) = (&flats.0[i], &flats.1[j]) => {
                    let (o, x, na, nb) = (*o, *x, *na, *nb);
                    let gap = (*ob - o).dot(na).abs();
                    if na.dot(nb) > -0.99999 || gap > NEARLY {
                        continue;
                    }
                    let y = na.cross(x);
                    let flat = |ls: Vec<Vec<Vec3>>, turn: bool| -> Vec<Vec<[f64; 2]>> {
                        ls.into_iter().map(|l| { let mut r: Vec<[f64; 2]> = l.into_iter().map(|p| v2(p, o, x, y)).collect(); if turn { r.reverse(); } r }).collect()
                    };
                    let (ra, rb) = (flat(loops(a, fa), false), flat(loops(b, fb), true));
                    let from = out.len();
                    for (first, mine, other, up) in [(true, &ra, &rb, nb), (false, &rb, &ra, na)].into_iter().filter(|_| gap <= ON) {
                        for (p, q, ring, flush) in cut(mine, other) {
                            // (One that both share is counted once.)
                            if flush && !first {
                                continue;
                            }
                            let s = |p: [f64; 2]| o + x * p[0] + y * p[1];
                            let d = (s(q) - s(p)).normalized();
                            out.push(Edge { ends: [s(p), s(q)], up, out: d.cross(na), first, bore: ring > 0, flush, curls: 0.0, patch });
                        }
                    }
                    if out.len() > from || gap > ON {
                        let span = |r: &Vec<Vec<[f64; 2]>>| r.iter().flatten().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(l, h), p| ([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]));
                        // (Over what both cover: over all of the larger, a strap on a long beam fell between the points.)
                        let (u, v) = (span(&ra), span(&rb));
                        let (lo, hi) = ([u.0[0].max(v.0[0]), u.0[1].max(v.0[1])], [u.1[0].min(v.1[0]), u.1[1].min(v.1[1])]);
                        const N: usize = 60;
                        let at = (0..N * N).map(|i| [0, 1].map(|k| lo[k] + (hi[k] - lo[k]) * ([i / N, i % N][k] as f64 + 0.5) / N as f64));
                        let at: Vec<Vec3> = at.filter(|p| within(&ra, *p).0 && within(&rb, *p).0).map(|p| o + x * p[0] + y * p[1]).collect();
                        if gap <= ON || !at.is_empty() {
                            patch += 1;
                            places.push(Place { up: Some(na), at, open: false, paired: false, gap: if gap > ON { gap } else { 0.0 }, round: None, coped: None });
                        }
                    }
                }
                // A round part through a hole, or in one.
                (Surface::Cylinder { frame: ca, radius: r }, Surface::Cylinder { frame: cb, radius: s }) => {
                    let off = cb.origin - ca.origin;
                    let inner = |f: &ploceus_kernel::Body, i: usize| !f.faces[i].sense;
                    if ca.z.dot(cb.z).abs() < 0.9999 || (off - ca.z * off.dot(ca.z)).length() > 0.3 || (r - s).abs() > 0.3 || inner(a, i) == inner(b, j) {
                        continue;
                    }
                    let reach = |b: &Body, f: FaceId| loops(b, f).into_iter().flatten().map(|p| (p - ca.origin).dot(ca.z)).fold((f64::INFINITY, f64::NEG_INFINITY), |m, z| (m.0.min(z), m.1.max(z)));
                    let (za, zb) = (reach(a, fa), reach(b, fb));
                    let ends = (za.0.max(zb.0), za.1.min(zb.1));
                    if ends.1 - ends.0 < 0.5 {
                        continue;
                    }
                    let (rod, rad) = (inner(b, j), 0.5 * (r + s));
                    let from = out.len();
                    // One that does not go all round is no hole: its own edge, on the other, is where they meet.
                    let (hollow, face, other) = if rod { (b, fb, a) } else { (a, fa, b) };
                    let (cx, cy) = (ca.x, ca.y);
                    let turn = |p: Vec3| { let v = p - ca.origin; v.dot(cy).datan2(v.dot(cx)) };
                    let round = |p: Vec3| { let v = p - ca.origin; (v - ca.z * v.dot(ca.z)).normalized() };
                    let rings = loops(hollow, face);
                    // (By which way its edges are seen from the axis: a hole's two rims may be one loop.)
                    const WAYS: usize = 24;
                    let mut seen = [false; WAYS];
                    rings.iter().flatten().for_each(|p| seen[((turn(*p) / std::f64::consts::TAU + 0.5) * WAYS as f64) as usize % WAYS] = true);
                    if seen.contains(&false) {
                        let on = |p: Vec3, up: Vec3| crate::inside_body(hollow, p + up * 0.1) && crate::inside_body(other, p - up * 0.1);
                        for (n, l) in rings.iter().enumerate() {
                            for i in 0..l.len() {
                                let (p, q) = (l[i], l[(i + 1) % l.len()]);
                                if (q - p).length() < 1e-6 {
                                    continue;
                                }
                                let (mid, up) = ((p + q) * 0.5, round((p + q) * 0.5));
                                let side = (q - p).normalized().cross(up).normalized();
                                let mid = mid + up * (rad - (mid - ca.origin).dot(up));
                                let out_ = if on(mid - side * 0.15, up) { side } else if on(mid + side * 0.15, up) { -side } else { continue };
                                // (Where another face of the same goes on from this one, it is no edge.)
                                if crate::inside_body(hollow, mid + out_ * 0.15 + up * 0.1) {
                                    continue;
                                }
                                let flush = !crate::inside_body(other, mid + out_ * 0.15 - up * 0.1);
                                out.push(Edge { ends: [p, q], up, out: out_, first: !rod, bore: n > 0, flush, curls: 0.5 / rad, patch });
                            }
                        }
                        if out.len() > from {
                            let (lo, hi) = rings.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |m, p| { let z = (*p - ca.origin).dot(ca.z); (m.0.min(z), m.1.max(z)) });
                            const N: usize = 48;
                            let at = (0..N * N).map(|k| { let (t, z) = (std::f64::consts::TAU * (k % N) as f64 / N as f64, lo + (hi - lo) * ((k / N) as f64 + 0.5) / N as f64); (ca.origin + ca.z * z, cx * t.dcos() + cy * t.dsin()) });
                            let at: Vec<Vec3> = at.map(|(o, up)| (o + up * rad, up)).filter(|(p, up)| on(*p, *up)).map(|x| x.0).collect();
                            patch += 1;
                            places.push(Place { up: None, at, open: false, paired: false, gap: 0.0, round: None, coped: Some(!rod) });
                        }
                        continue;
                    }
                    for (z, way, hole_ends) in [(ends.0, -1.0, zb.0 >= za.0), (ends.1, 1.0, zb.1 <= za.1)] {
                        // Which of the two ends there: the hole's part (the rod goes on out of it), or
                        // the rod's (inside the hole).
                        let flush = if way < 0.0 { (za.0 - zb.0).abs() < ON } else { (za.1 - zb.1).abs() < ON };
                        let hole_ends = if rod { hole_ends } else { !hole_ends };
                        let n = ((std::f64::consts::TAU * rad / 4.0).ceil() as usize).clamp(24, 96);
                        for k in 0..n {
                            let at = |k: f64| { let t = std::f64::consts::TAU * k / n as f64; ca.x * t.dcos() + ca.y * t.dsin() };
                            let p = |k: f64| ca.origin + ca.z * z + at(k) * rad;
                            let round = at(k as f64 + 0.5);
                            // (Once: a rod with a slot down each side has two round faces, and the whole rim met each of them.)
                            let there = |e: &Edge| (e.ends[0] - p(k as f64)).length() < 1e-6 && (e.ends[1] - p(k as f64 + 1.0)).length() < 1e-6 && e.up.dot(ca.z * way) > 0.0;
                            if out[..from].iter().any(there) {
                                continue;
                            }
                            // The rod stands on the hole's part, or that stands on the rod's end.
                            out.push(Edge { ends: [p(k as f64), p(k as f64 + 1.0)], up: ca.z * way, out: if hole_ends { round } else { -round }, first: hole_ends == rod, bore: false, flush, curls: 0.0, patch });
                        }
                    }
                    if out.len() > from {
                        patch += 1;
                        places.push(Place { up: None, at: (0..24).flat_map(|k| { let t = std::f64::consts::TAU * k as f64 / 24.0; [ends.0, 0.5 * (ends.0 + ends.1), ends.1].map(|z| ca.origin + ca.z * z + (ca.x * t.dcos() + ca.y * t.dsin()) * rad) }).collect(), open: false, paired: false, gap: 0.0, round: Some((ca.origin, ca.z, rod)), coped: None });
                    }
                }
                _ => {}
            }
        }
    }
    (out, places)
}

/// Whether anybody gets to the corner of two parts with a torch: some way out of it goes past them both.
fn reached(a: &Body, b: &Body, at: Vec3, e: &Edge) -> bool {
    let along = e.up.cross(e.out);
    [0.0f64, 1.0, -1.0, 2.5, -2.5].iter().any(|k| {
        [1.0, 0.4, 2.5, 0.1, 10.0].iter().any(|s| {
            let way = (e.up * *s + e.out + along * *k).normalized();
            [a, b].iter().all(|b| !ploceus_kernel::ray_hits(b, at, way).iter().any(|h| h.0 > 1e-6))
        })
    })
}

/// How thick a body is from its surface at `p` going in along `d`.
fn deep(b: &Body, p: Vec3, d: Vec3) -> Option<f64> {
    ploceus_kernel::ray_hits(b, p + d * 0.02, d).into_iter().map(|h| h.0).filter(|t| *t > 0.05).min_by(f64::total_cmp).map(|t| t + 0.02)
}

fn p3(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}
fn vec(p: [f64; 3]) -> Vec3 {
    Vec3 { x: p[0], y: p[1], z: p[2] }
}

/// The middle of these, each as often as it is long. (Of a butt weld the two short ends of a rail are as many as its sides.)
fn middle_by(mut v: Vec<(f64, f64)>) -> Option<f64> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = 0.5 * v.iter().map(|x| x.1).sum::<f64>();
    let mut so_far = 0.0;
    v.iter().find(|x| { so_far += x.1; so_far >= half }).map(|x| x.0)
}

fn middle(mut v: Vec<f64>) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied()
}

/// A bead as long as this at most is judged as one.
const STEP: f64 = 6.0;

/// The beads of a fillet of this leg, with how much of the corner has less room than that, mm, how much nobody
/// gets to, and which of the `others` are in its way: those that are welded too, and those that can be taken off for it.
fn fillet(a: &Body, b: &Body, es: &[Edge], leg: f64, on: Option<&[crate::loads::FacePatch]>, others: &[(usize, bool, &Body, (Vec3, Vec3))]) -> (Vec<(Bead, usize)>, f64, f64, [Vec<usize>; 2]) {
    let inside = crate::inside_body;
    let (mut beads, mut tight, mut shut, mut full) = (Vec::new(), 0.0, 0.0, [Vec::new(), Vec::new()]);
    for e in es.iter().filter(|e| !e.flush) {
        let (stands, base) = if e.first { (a, b) } else { (b, a) };
        let (from, d) = (e.ends[0], e.ends[1] - e.ends[0]);
        let n = (d.length() / STEP).ceil().max(1.0);
        for k in 0..n as usize {
            let at = |k: f64| from + d * (k / n);
            let (p, q) = (at(k as f64), at(k as f64 + 1.0));
            let mid = (p + q) * 0.5;
            let named = on.map(|ps| ps.iter().any(|f| (f.nearest(mid) - mid).length() < ON + 0.3));
            // (Inside a tube nobody gets to weld, unless it is asked for.)
            if named == Some(false) || (named.is_none() && e.bore) {
                continue;
            }
            const IN: f64 = 0.35;
            // How far the wall leans there, of how high it is (more than 0: away from the bead). A fillet goes in a corner of 60 to
            // 120 degrees (EN 1993-1-8, 4.3.2.1).
            let lean = |l: f64| [0.0, 0.15, -0.15, 0.3, -0.3, 0.45, -0.45, 0.58, -0.58].into_iter().find(|k| inside(stands, mid + e.up * (0.97 * l) - e.out * (IN.min(0.45 * leg) + k * l)));
            let room = |l: f64| {
                inside(base, mid + e.out * (0.97 * l) - e.up * (0.05 + e.curls * l * l))
                    && lean(l).is_some()
                    && ![stands, base].iter().any(|b| inside(b, mid + (e.out + e.up) * (0.4 * l)))
            };
            // (Not where another part fills the corner that is welded in as well: that lies there before a bead does.
            // A board slid on a welded pin comes after it, and has to clear the bead.)
            let fills = |(_, _, o, (lo, hi)): &&(usize, bool, &Body, (Vec3, Vec3))| {
                [(0.5, 0.45), (0.9, 0.05), (0.05, 0.9)].iter().map(|(x, y)| mid + e.out * (x * leg) + e.up * (y * leg)).any(|p| {
                    p.x > lo.x && p.y > lo.y && p.z > lo.z && p.x < hi.x && p.y < hi.y && p.z < hi.z && inside(o, p)
                })
            };
            let mut filled = false;
            for (i, welded, ..) in others.iter().filter(fills) {
                filled |= *welded;
                let of = &mut full[!*welded as usize];
                if !of.contains(i) {
                    of.push(*i);
                }
            }
            if filled {
                tight += (q - p).length();
                continue;
            }
            let Some(l) = [1.0, 0.8, 0.6, 0.4].into_iter().map(|k| k * leg).find(|l| room(*l)) else {
                tight += (q - p).length();
                continue;
            };
            if !reached(a, b, mid + (e.out + e.up) * (0.55 * l), e) {
                shut += (q - p).length();
                continue;
            }
            if l < leg {
                tight += (q - p).length();
            }
            beads.push((Bead { ends: [p3(p), p3(q)], up: p3(e.up), out: p3(e.out), throat: l * open_by(lean(l).unwrap_or(0.0)), counts: 1.0 }, e.patch));
        }
    }
    stubs(&mut beads);
    count(&mut beads);
    (beads, tight, shut, full)
}

/// A fillet's throat over its leg, where the wall leans away from it by this much of its height: thinner in a wider corner. (In a
/// narrower one nobody gets to the root of it, and it counts as in a square one.)
fn open_by(lean: f64) -> f64 {
    use ploceus_geom::math::Math;
    let wider = lean.max(0.0).datan2(1.0);
    (std::f64::consts::FRAC_PI_4 + 0.5 * wider).dcos()
}

/// Which run each bead is of: those that go on from one another.
fn runs(beads: &[Bead]) -> Vec<usize> {
    let near = |a: [f64; 3], b: [f64; 3]| (vec(a) - vec(b)).length() < 0.05;
    let mut run: Vec<usize> = (0..beads.len()).collect();
    for i in 0..beads.len() {
        for j in 0..i {
            if run[i] != run[j] && beads[i].ends.iter().any(|&e| beads[j].ends.iter().any(|&f| near(e, f))) {
                let (x, y) = (run[i], run[j]);
                run.iter_mut().filter(|r| **r == x.max(y)).for_each(|r| *r = x.min(y));
            }
        }
    }
    run
}

/// What a run ends in that is smaller than the rest of it, no longer than a leg and a half, is no part of what holds: a bead counts
/// for as long as it is full size (EN 1993-1-8, 4.5.1 (1)). (At the sharp corner of a slanted lap the plate ends under the bead:
/// 4 mm of a small one there was asked for as much as the rest, for each mm, and the whole joint went by it.)
fn stubs(beads: &mut Vec<(Bead, usize)>) {
    let near = |a: [f64; 3], b: [f64; 3]| (vec(a) - vec(b)).length() < 0.05;
    let run = runs(&beads.iter().map(|b| b.0).collect::<Vec<_>>());
    let full: Vec<f64> = run.iter().map(|&r| (0..run.len()).filter(|&i| run[i] == r).map(|i| beads[i].0.throat).fold(0.0, f64::max)).collect();
    let (mut on, mut cut) = (vec![true; run.len()], vec![0.0; run.len()]);
    loop {
        let ends = |i: usize| beads[i].0.ends.iter().any(|&e| !(0..run.len()).any(|j| j != i && on[j] && beads[j].0.ends.iter().any(|&f| near(e, f))));
        let small = |i: usize| on[i] && beads[i].0.throat < 0.95 * full[i] && cut[run[i]] + beads[i].0.length() <= 1.5 * std::f64::consts::SQRT_2 * full[i] && ends(i);
        let Some(i) = (0..run.len()).find(|&i| small(i)) else { break };
        on[i] = false;
        cut[run[i]] += beads[i].0.length();
    }
    let mut k = on.into_iter();
    beads.retain(|_| k.next().unwrap_or(true));
}

/// A run of weld that starts and stops is not full size for a throat's length at each end (EN
/// 1993-1-8, 4.5.1).
fn count(beads: &mut [(Bead, usize)]) {
    let near = |a: [f64; 3], b: [f64; 3]| (vec(a) - vec(b)).length() < 0.05;
    let mut run: Vec<usize> = (0..beads.len()).collect();
    let mut open = vec![0usize; beads.len()];
    for i in 0..beads.len() {
        for e in beads[i].0.ends {
            let mut met = false;
            for j in (0..beads.len()).filter(|&j| j != i) {
                if beads[j].0.ends.iter().any(|&f| near(e, f)) {
                    met = true;
                    let (x, y) = (run[i], run[j]);
                    run.iter_mut().filter(|r| **r == x.max(y)).for_each(|r| *r = x.min(y));
                }
            }
            open[i] += !met as usize;
        }
    }
    for r in 0..beads.len() {
        let of: Vec<usize> = (0..beads.len()).filter(|&i| run[i] == r).collect();
        let long: f64 = of.iter().map(|&i| beads[i].0.length()).sum();
        let ends: usize = of.iter().map(|&i| open[i]).sum();
        for &i in &of {
            beads[i].0.counts = (1.0 - ends as f64 * beads[i].0.throat / long).max(0.1);
        }
    }
}

// ---- The lines -----------------------------------------------------------------------------

/// Every `weld` line against the built parts, and the problems with them.
pub(crate) fn read(ev: &Ev, file: &File) -> (Vec<Weld>, Vec<Diag>) {
    let (mut out, mut diags) = (Vec::new(), Vec::new());
    let of = |e: &Expr| if let Ok(Value::Part(i)) = ev.eval(e, None, false) { Some(i) } else { None };
    let welded: Vec<usize> = file.items.iter().filter_map(|it| if let Item::Weld { a, b, .. } = it { Some([of(a), of(b)]) } else { None }).flatten().flatten().collect();
    for it in &file.items {
        let Item::Weld { a, b, kind, size, checked, on, span } = it else { continue };
        if let Err(d) = line(ev, (a, b), &kind.name, size.as_ref(), *checked, on.as_ref(), *span, &welded, &mut diags).map(|w| out.push(w)) {
            diags.extend(d);
        }
    }
    once(&mut out, &mut diags);
    // (By all the lines that weld the same two.)
    for i in 0..out.len() {
        let (Some(a), Some(b)) = (&ev.parts[out[i].parts.0].body, &ev.parts[out[i].parts.1].body) else { continue };
        let butt = out.iter().any(|w| w.joins(&out[i].names.0, &out[i].names.1) && matches!(w.kind, Kind::Butt { .. }));
        let group: Vec<Bead> = out.iter().filter(|w| w.joins(&out[i].names.0, &out[i].names.1)).flat_map(|w| &w.beads).map(|b| b.0).collect();
        for k in 0..out[i].places.len() {
            let beads: Vec<Bead> = out.iter().filter(|w| w.joins(&out[i].names.0, &out[i].names.1)).flat_map(|w| &w.beads).filter(|b| b.1 == k).map(|b| b.0).collect();
            out[i].places[k].paired = out[i].places[k].up.is_some() && paired(&out[i].places[k], &beads, &group, [a, b]);
            out[i].places[k].open = !matches!(out[i].kind, Kind::Butt { .. }) && !butt && wide(&out[i].places[k], &beads, [a, b]);
        }
    }
    (out, diags)
}

#[allow(clippy::too_many_arguments)]
fn line(ev: &Ev, (a, b): (&Expr, &Expr), kind: &str, size: Option<&Expr>, checked: bool, on: Option<&Expr>, span: Span, welded: &[usize], warn: &mut Vec<Diag>) -> Result<Weld, Option<Diag>> {
    let bad = |m: String, fix: String| Some(Diag::error("E0645", m, span).fix(fix));
    let value = |e: &Expr| ev.eval(e, None, false).map_err(|f| if let crate::Fail::D(d) = f { Some(d) } else { None });
    let part = |e: &Expr| -> Result<usize, Option<Diag>> {
        match value(e)? {
            Value::Part(i) => Ok(i),
            Value::Feature(PartRef::Other(i), _) | Value::Faces(PartRef::Other(i), _, _) => Err(bad(format!("`{}` is not a part: a weld joins two parts", crate::expr::render(e)), format!("name the part, `{}`, and the faces it goes by after `on`", ev.parts[i].name))),
            o => Err(bad(format!("a weld joins two parts, got {}", o.describe()), "e.g. `weld arm to base fillet 4 mm`".into())),
        }
    };
    let (i, j) = (part(a)?, part(b)?);
    let (pa, pb) = (&ev.parts[i], &ev.parts[j]);
    if i == j {
        return Err(bad(format!("`{}` is one part: a weld joins two", pa.name), "make the piece that is welded on a `part` of its own, touching this one".into()));
    }
    let (Some(ba), Some(bb)) = (&pa.body, &pb.body) else { return Err(None) };
    let mat = |p: &crate::PartModel| crate::material::of(p).map(|o| o.row.clone()).ok_or(None);
    let rule = Rule::of(&mat(pa)?, &mat(pb)?).map_err(|why| bad(format!("`{}` and `{}` cannot be welded: {why}", pa.name, pb.name), "give both a steel (`material S235`), both stainless (`material ss304`) or both aluminium (`material al6061`, 6082, 6063, 5052 or 3003), or join them with screws".into()))?;
    let mut w = Weld { parts: (i, j), names: (pa.name.clone(), pb.name.clone()), kind: Kind::Butt { checked }, beads: Vec::new(), length: 0.0, thick: (0.0, 0.0), places: Vec::new(), rule, span };
    // (Whichever of them is named first, the places they touch are told the same way.)
    let (ba, bb) = if i < j { (ba, bb) } else { (bb, ba) };
    let (es, places) = edges(ba, bb);
    w.places = places;
    let apart = || bad(format!("`{}` and `{}` do not lie on each other, so there is nothing to weld", w.names.0, w.names.1), "move one until a face of it lies on a flat face of the other, or its round end goes through a hole that fits it".into());
    let title = w.title();
    let mut warned = |m: String, fix: String| warn.push(Diag::warning("W0645", format!("weld {title}: {m}"), span).path(pa.name.clone()).fix(fix));
    if kind == "butt" {
        if es.is_empty() {
            return Err(apart());
        }
        for e in &es {
            let up = p3(e.up);
            w.beads.push((Bead { ends: e.ends.map(p3), up, out: p3(e.out), throat: 1.0, counts: 1.0 }, e.patch));
        }
        w.length = w.beads.iter().map(|b| b.0.length()).sum();
        // Across the seam, at the middle of each stretch of its edge.
        let mut across: Vec<(f64, f64)> = es.iter().filter_map(|e| {
            let mid = (e.ends[0] + e.ends[1]) * 0.5;
            Some((deep(if e.first { ba } else { bb }, mid + e.up * 0.3, -e.out)?, (e.ends[1] - e.ends[0]).length()))
        }).collect();
        across.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = 0.5 * across.iter().map(|x| x.1).sum::<f64>();
        let mut so_far = 0.0;
        let t = across.iter().find(|x| { so_far += x.1; so_far >= half }).map_or(0.0, |x| x.0);
        w.thick = (t, t);
        // (A plate that lies flat on another: a torch gets in from its edges only, no deeper than it is thick. Each place they
        // touch by itself: an upright beside a flat foot had the foot pass for one that stands.)
        let mm = |x: f64| trim((10.0 * x).round() / 10.0);
        for k in 0..w.places.len() {
            let of: Vec<(f64, f64)> = es.iter().filter(|e| e.patch == k && w.places[k].up.is_some()).filter_map(|e| {
                let mid = (e.ends[0] + e.ends[1]) * 0.5;
                let body = if e.first { ba } else { bb };
                let wide = deep(body, mid + e.up * 0.3, -e.out)?;
                Some((wide, deep(body, mid - e.out * (0.25 * wide) + e.up * 0.01, e.up)?))
            }).collect();
            let (Some(t), Some(high)) = (of.iter().map(|x| x.0).min_by(f64::total_cmp), middle(of.iter().map(|x| x.1).collect())) else { continue };
            if t > 2.0 * high + 0.5 {
                return Err(bad(format!("no butt weld fills all of what `{}` and `{}` touch: that is {} mm across, and what lies on it is {} mm thick, so nobody gets to the middle", w.names.0, w.names.1, mm(t), mm(high)), format!("a bead along its edges: `weld {} to {} fillet {} mm`; `butt` is for plates end to end, or one that stands on the other", w.names.0, w.names.1, mm(high.max(1.0)))));
            }
        }
        return Ok(w);
    }
    let Some(size) = size else {
        return Err(bad("a fillet weld needs its size: how long its legs are".into(), "e.g. `fillet 4 mm`: about as long as the thinner part is thick".into()));
    };
    let leg = match value(size)? {
        Value::Num(x, d) if (d.is_none() || d == Some(Dim::LENGTH) || d.is_some_and(|d| d.is_none())) && x > 0.5 && x <= 50.0 => x,
        o => return Err(bad(format!("a fillet weld's size is how long its legs are, 1 to 50 mm, got {}", o.describe()), "e.g. `fillet 4 mm`".into())),
    };
    let on = on.map(|e| -> Result<Vec<_>, Option<Diag>> {
        let each: Vec<&Expr> = if let ExprKind::List(v) = &e.kind { v.iter().collect() } else { vec![e] };
        each.into_iter().map(|e| crate::loads::faces_named(ev, e).map(|x| x.1)).collect()
    }).transpose()?;
    w.kind = Kind::Fillet(leg);
    let others: Vec<(usize, bool, &Body, (Vec3, Vec3))> = ev.parts.iter().enumerate().filter(|(k, _)| *k != i && *k != j).filter_map(|(k, p)| Some((k, welded.contains(&k), p.body.as_ref()?, p.body.as_ref()?.bounds()?))).collect();
    let (beads, tight, shut, [full, bumps]) = fillet(ba, bb, &es, leg, on.as_deref(), &others);
    if beads.is_empty() {
        if es.is_empty() {
            return Err(apart());
        }
        return Err(bad(
            format!("there is no corner between `{}` and `{}` with room for a fillet{}", w.names.0, w.names.1, if on.is_some() { " by those faces" } else { "" }),
            if on.is_some() { "name faces that stand up from the other part, or leave out `on` for all round".into() } else { "where they end flush, or lie end to end, it is `butt`; a fillet needs one to stand on the other with a few mm to spare round it".into() },
        ));
    }
    w.length = beads.iter().map(|b| b.0.length()).sum();
    let thick = |up: bool| {
        middle(beads.iter().filter_map(|(b, _)| {
            let (mid, up_, out) = (vec(b.at(0.5)), vec(b.up), vec(b.out));
            // (Which of the two stands there, by where there is something.)
            let probe = mid + up_ * (0.5 * leg) - out * 0.35;
            let (stands, base) = if crate::inside_body(ba, probe) { (ba, bb) } else { (bb, ba) };
            if up { deep(stands, mid + up_ * (0.5 * leg), -out) } else { deep(base, mid + out * (0.5 * leg), -up_) }
        }).collect()).unwrap_or(leg)
    };
    w.thick = (thick(true), thick(false));
    w.beads = beads;
    let thinner = w.thick.0.min(w.thick.1);
    // (No more than the thinner part takes.)
    let least = rules::least_leg(thinner).min((12.0 * thinner).floor() / 10.0);
    let mm = |x: f64| trim((10.0 * x).round() / 10.0);
    if leg < least - 0.01 && leg < thinner - 0.01 {
        warned(format!("a {} mm bead is too small for parts {} mm thick: they take its heat away before it melts in", mm(leg), mm(thinner)), format!("`fillet {} mm` or more", mm(least)));
    } else if leg > 1.2 * thinner + 0.01 {
        warned(format!("a {} mm bead is large for a part {} mm thick: it melts through or warps it, and adds nothing to its strength", mm(leg), mm(thinner)), format!("`fillet {} mm`", mm(thinner.max(1.0))));
    }
    let flush: f64 = es.iter().filter(|e| e.flush && !e.bore).map(|e| (e.ends[1] - e.ends[0]).length()).sum();
    if on.is_none() && flush > 0.5 && w.one_line() {
        warned(format!("the two are flush for {} mm of where they touch, which leaves a corner on one side only: {} mm of bead in one line, which bends open about that line", mm(flush), mm(w.length)), "let the one it stands on go on past it by a few mm more than the bead, so that there is a corner on both sides, or weld it right through: `butt`".into());
    }
    // (One warning a line is shown: all of it in one.)
    let whole = w.length + tight + shut;
    let mut lost: Vec<String> = Vec::new();
    let mut fix: Vec<&str> = Vec::new();
    // (Where three plates meet, each bead ends a leg short of the third: nothing to tell.)
    if tight > if full.is_empty() { 0.02 } else { 0.1 } * whole {
        let by = if full.is_empty() { String::new() } else { format!(": {} {} in the corner", full.iter().map(|k| format!("`{}`", ev.parts[*k].name)).collect::<Vec<_>>().join(" and "), if full.len() == 1 { "is" } else { "are" }) };
        lost.push(format!("{} mm of its {} mm has no room for a {} mm bead{by}", mm(tight), mm(whole), mm(leg)));
        fix.push(if full.is_empty() { "make the bead smaller, or leave room for it: the part it lies on has to go on for a leg's length past the corner, and the other to stand as high. By a rounded corner (a tube's) there is a groove, not a corner, and its weld is not counted: put the edge on the flat of the wall" } else { "move what is in the way off by more than the bead is large, or weld on the sides that are free: `on <part>.<feature>.<face>`" });
    }
    if shut > 0.5 {
        lost.push(format!("{} mm of its {} mm is shut in between the two, where nobody gets to weld, and is not counted", mm(shut), mm(whole)));
        fix.push("open a side to get in by, or make the bead that is outside do");
    }
    if !bumps.is_empty() {
        let names = bumps.iter().map(|k| format!("`{}`", ev.parts[*k].name)).collect::<Vec<_>>().join(" and ");
        lost.push(format!("a {} mm bead runs into {names}, nearer to that corner than it is large", mm(leg)));
        fix.push("leave room for it there, or cut its edge back");
    }
    if !lost.is_empty() {
        warned(lost.join("; "), fix.join("; "));
    }
    Ok(w)
}

/// Where two lines weld the same corner, only the larger bead is there.
fn once(welds: &mut Vec<Weld>, diags: &mut Vec<Diag>) {
    for i in (0..welds.len()).rev() {
        let w = &welds[i];
        if matches!(w.kind, Kind::Butt { .. }) {
            continue;
        }
        let mid = |b: &Bead| vec(b.at(0.5));
        let twice = |b: &Bead| welds.iter().enumerate().filter(|(k, o)| *k != i && matches!(o.kind, Kind::Fillet(_)) && o.joins(&w.names.0, &w.names.1)).any(|(k, o)| {
            o.beads.iter().any(|(c, _)| off(p3(mid(b)), c) < 0.05 && (c.throat > b.throat + 1e-9 || c.throat > b.throat - 1e-9 && k < i))
        });
        let left: Vec<(Bead, usize)> = w.beads.iter().filter(|b| !twice(&b.0)).copied().collect();
        let long: f64 = left.iter().map(|b| b.0.length()).sum();
        if left.len() == w.beads.len() {
            continue;
        }
        let said = format!("weld {}: another line welds {} mm of that corner already, and one bead goes there, not two", w.title(), trim((w.length - long).round()));
        let fix = "leave one of the two out, or say after `on` which faces each goes by";
        if left.is_empty() {
            diags.push(Diag::error("E0645", said, w.span).path(w.names.0.clone()).fix(fix.to_string()));
            welds.remove(i);
            continue;
        }
        diags.push(Diag::warning("W0645", format!("{said}: the larger counts"), w.span).path(w.names.0.clone()).fix(fix.to_string()));
        (welds[i].beads, welds[i].length) = (left, long);
        // (Where one's bead stops and the other's goes on, that is no end of it.)
        let names = welds[i].names.clone();
        let same: Vec<usize> = (0..welds.len()).filter(|&k| matches!(welds[k].kind, Kind::Fillet(_)) && welds[k].joins(&names.0, &names.1)).collect();
        let mut all: Vec<(Bead, usize)> = same.iter().flat_map(|&k| welds[k].beads.iter().copied()).collect();
        count(&mut all);
        let mut from = all.into_iter();
        for k in same {
            welds[k].beads.iter_mut().zip(&mut from).for_each(|(b, n)| *b = n);
        }
    }
}

// ---- How hard it works ---------------------------------------------------------------------

/// A margin is told up to this.
const MOST: f64 = 1000.0;

/// One weld under a load case.
#[derive(Clone, Debug)]
pub struct Use {
    /// Which of the design's.
    pub weld: usize,
    /// Of each of its beads, at both its ends: how much is used (1: all of it) of what it takes, or of
    /// what the metal beside it there does; once, or over and over, as was asked.
    pub used: Vec<[f32; 2]>,
    /// What it takes, over the loads on it, and where that is least.
    pub safety: (f64, Vec3),
    /// The stress there across its throat, MPa, and what it may be.
    pub stress: (f64, f64),
    /// What goes through it, N.
    pub force: f64,
    /// Of aluminium: what the softened metal beside it takes over what is on it there, where, and
    /// of which part.
    pub beside: Option<(f64, Vec3, usize)>,
    /// Over and over: how many times these loads it takes, where, and whether the part beside it
    /// is what gives.
    pub tires: Option<(f64, Vec3, bool)>,
    /// Where what pulls on it gathers over a web behind a thin flange: how many mm of it carry that. See [`gathers`].
    pub over_webs: Option<f64>,
}

impl Use {
    /// The least there is: of the weld or, of aluminium, of what is beside it.
    pub fn least(&self) -> (f64, Vec3, bool) {
        match self.beside {
            Some((s, at, _)) if s < self.safety.0 => (s, at, true),
            _ => (self.safety.0, self.safety.1, false),
        }
    }
}

#[derive(Clone)]
pub struct Welded {
    pub together: Together,
    pub welds: Vec<Use>,
}

/// Every weld between `part` and what holds it, and between those, under one case (`cycles`: and how
/// often they take it).
pub fn welded(model: &crate::Model, part: &str, case: &str, cycles: Option<f64>) -> Res<Welded> {
    work(&Shop::of(model), part, case, cycles, true)
}

pub(crate) fn work(shop: &Shop, part: &str, case: &str, cycles: Option<f64>, all: bool) -> Res<Welded> {
    if !shop.welds.iter().any(|w| w.names.0 == part || w.names.1 == part) {
        return Err(format!("`{part}` is not welded to anything: `weld {part} to <part> fillet 4 mm`"));
    }
    // (What the metal beside a weld takes is looked at only where the heat softens it or it tires.)
    let forces = cycles.is_none() && shop.welds.iter().all(|w| w.rule.soft.is_none());
    let asked = if forces { Asked::Forces } else { Asked::Stress };
    // (What a screw presses with is there all the time and tires nothing: with it in place but not drawn up, the weld takes the most of
    // what comes and goes. A strap under 1 kN beside an M12 lasted 0.22 times for 4.3, by the 17.5 kN the screw presses with. Where
    // something comes loose so, or there is no screw, it is as it is.)
    let slack = cycles.and_then(|_| studies::hold(shop, part, case, &Glued::None, Some(1.0), asked).ok()).filter(|t| t.result.loose.is_empty());
    let t = slack.map_or_else(|| studies::hold(shop, part, case, &Glued::None, None, asked), Ok)?;
    // A weld beside screws holds all of what goes through the two: what the screws rub away counts only where they are preloaded so
    // as not to slip, which nothing here says they are (EN 1993-1-8, 2.4 and 3.9.3). So without them as well, and
    // the worse of the two. (A bead of 40 mm beside four M12 passed at 1.33 for 0.78, by a tension that was guessed.)
    let shares = |s: &(usize, usize, String, f64)| shop.welds.iter().any(|w| (w.names.0 == part || w.names.1 == part) && (w.parts == (s.0, s.1) || w.parts == (s.1, s.0)));
    let bare = if cycles.is_none() && t.screws.iter().any(shares) { studies::hold(shop, part, case, &Glued::None, Some(studies::WITHOUT), asked).ok().filter(|t| t.result.loose.is_empty()) } else { None };
    let drawn = judged(shop, part, case, t, cycles, all)?;
    let Some(bare) = bare else { return Ok(drawn) };
    let bare = judged(shop, part, case, bare, cycles, all)?;
    let least = |r: &Welded| r.welds.iter().map(|u| u.least().0).fold(f64::INFINITY, f64::min);
    Ok(if least(&bare) < least(&drawn) { bare } else { drawn })
}

/// The same of parts solved together already.
pub(crate) fn judged(shop: &Shop, part: &str, case: &str, t: Together, cycles: Option<f64>, all: bool) -> Res<Welded> {
    let mut mine: Vec<usize> = (0..shop.welds.len()).filter(|&i| shop.welds[i].names.0 == part || shop.welds[i].names.1 == part).collect();
    // (What comes off passes nothing on: the weld would be strong under what never reaches it.)
    let on = |p: &str| shop.case(case).is_ok_and(|c| c.loads.iter().any(|l| l.part == p) || c.gravity.as_ref().is_some_and(|g| g.parts.iter().any(|x| x.0 == p)));
    if let Some(&k) = t.result.loose.iter().find(|&&k| on(&shop.parts[t.parts[k]].name)) {
        return Err(format!("`{}` comes off: nothing ends up holding it, so what is on it never reaches the welds and they are strong under nothing. What holds it in the real thing is missing from the model: a screw with its nut or thread, a weld, or `fixed` where it is held", shop.parts[t.parts[k]].name));
    }
    if all {
        mine = (0..shop.welds.len()).filter(|&i| t.parts.contains(&shop.welds[i].parts.0) && t.parts.contains(&shop.welds[i].parts.1)).collect();
    }
    let mut welds = Vec::new();
    for i in mine {
        let w = &shop.welds[i];
        let place = |p: usize| t.parts.iter().position(|&m| m == p).ok_or_else(|| format!("`{}` is not among the parts solved", shop.parts[p].name));
        let (a, b) = (place(w.parts.0)?, place(w.parts.1)?);
        let both: Vec<_> = t.result.joints.iter().filter(|j| j.parts == (a, b) || j.parts == (b, a)).collect();
        let bodies = [w.parts.0, w.parts.1].map(|p| shop.parts[p].body.as_ref());
        let mut js = both.clone();
        // (What goes through the beads, and not what the two press on each other with beside them, or at another place: the beads
        // of a slanted lap had to hold all that turns it, half of which it leans on the other with.)
        if js.iter().any(|j| j.glued) {
            js.retain(|j| j.glued);
        }
        if js.is_empty() {
            return Err(format!("nothing goes through weld {}", w.title()));
        }
        // Each place they touch by itself: what goes through it is what is nearest to its beads.
        // (Two welds between the same parts share what goes through.)
        let twins: Vec<&Weld> = shop.welds.iter().filter(|o| o.joins(&w.names.0, &w.names.1)).collect();
        let beads: Vec<(Bead, usize, bool)> = twins.iter().enumerate().flat_map(|(k, o)| o.beads.iter().map(move |b| (b.0, b.1, std::ptr::eq(*o, w), k))).map(|(b, p, own, _)| (b, p, own)).collect();
        let whose = |at: Vec3| beads.iter().min_by(|x, y| off(p3(at), &x.0).total_cmp(&off(p3(at), &y.0))).map_or(0, |b| b.1);
        let mut through: std::collections::BTreeMap<usize, (Vec3, Vec3, Vec<([f64; 3], f64)>)> = Default::default();
        let mut pushes: std::collections::BTreeMap<usize, Vec<(Vec3, Vec3, f64)>> = Default::default();
        let mut fills: std::collections::BTreeMap<usize, Vec<(Vec3, Vec3, f64)>> = Default::default();
        for s in js.iter().flat_map(|j| &j.spots) {
            pushes.entry(whose(vec(s.at))).or_default().push((vec(s.at), vec(s.push), s.area));
            let e = through.entry(whose(vec(s.at))).or_insert((Vec3::ZERO, Vec3::ZERO, Vec::new()));
            let f = vec(s.push);
            e.0 += f;
            e.1 += vec(s.at).cross(f);
            if s.gap.abs() <= ON {
                e.2.push((s.at, s.area));
                fills.entry(whose(vec(s.at))).or_default().push((vec(s.at), f, s.area));
            }
        }
        // (What is said to go through the joint is all of it, with what the two lean on each other with.)
        let mut passes: std::collections::BTreeMap<usize, Vec3> = Default::default();
        for s in both.iter().flat_map(|j| &j.spots) {
            *passes.entry(whose(vec(s.at))).or_insert(Vec3::ZERO) += vec(s.push);
        }
        // (Round a tube cut to sit on another the corner narrows here and there, and a bead with it. Under a steady load such a short
        // small one gives and the rest takes over: it counts for so much less of the length, and not as one that has to hold as much
        // for each mm as the rest. One of 1.7 mm had all of a brace at half of what it holds.)
        let full = if let Kind::Fillet(leg) = w.kind { leg * std::f64::consts::FRAC_1_SQRT_2 } else { 0.0 };
        let evens = |b: &Bead, patch: usize| if cycles.is_none() && w.places[patch].coped.is_some() && b.throat < full { Bead { throat: full, counts: b.counts * b.throat / full, ..*b } } else { *b };
        let beads: Vec<(Bead, usize, bool)> = beads.iter().map(|b| (evens(&b.0, b.1), b.1, b.2)).collect();
        let evened: Vec<(Bead, usize)> = w.beads.iter().map(|b| (evens(&b.0, b.1), b.1)).collect();
        let own: Vec<&(Bead, usize)> = evened.iter().collect();
        let mut u = Use { weld: i, used: vec![[0.0; 2]; own.len()], safety: (f64::INFINITY, vec(own[0].0.at(0.5))), stress: (0.0, w.rule.holds), force: 0.0, beside: None, tires: None, over_webs: None };
        let mut worst = 0.0f64;
        // What goes through each place as a whole, and where its beads are far apart what each run of them holds
        // by itself. (A strip welded at its two ends pulls on each as a beam does, which the sum of the two says
        // nothing of.)
        let all: Vec<Bead> = beads.iter().map(|b| b.0).collect();
        let runs = runs(&all);
        let mut sets: Vec<(usize, Vec<usize>, Vec3, Vec3, Vec<([f64; 3], f64)>, Vec<(Vec3, f64)>)> = Vec::new();
        for (patch, (f, m, face)) in &through {
            u.force += passes.get(patch).map_or(0.0, |p| p.length());
            sets.push((*patch, (0..beads.len()).filter(|&i| beads[i].1 == *patch).collect(), *f, *m, face.clone(), Vec::new()));
        }
        // (Not of a ring round a rod, which holds it from all sides: nothing bends that open at its root.)
        for (patch, _) in open(&twins).iter().enumerate().filter(|o| *o.1 && w.places[o.0].up.is_some()) {
            let here: Vec<usize> = (0..beads.len()).filter(|&i| beads[i].1 == patch).collect();
            let mut each: std::collections::BTreeMap<usize, (Vec3, Vec3)> = Default::default();
            // (What goes through each, N, and how much it is bent open about its own line, N mm: what is held in from
            // it pulled apart.)
            let mut own = vec![(Vec3::ZERO, 0.0); beads.len()];
            for s in js.iter().filter(|j| j.glued).flat_map(|j| &j.spots) {
                let near = |i: usize| off(s.at, &all[i]);
                let Some(&i) = here.iter().min_by(|x, y| near(**x).total_cmp(&near(**y))) else { continue };
                if near(i) > 2.0 * HOLDS * std::f64::consts::SQRT_2 * all[i].throat {
                    continue;
                }
                let (f, e) = (vec(s.push), each.entry(runs[i]).or_insert((Vec3::ZERO, Vec3::ZERO)));
                e.0 += f;
                e.1 += vec(s.at).cross(f);
                own[i].0 += f;
                own[i].1 -= s.press * s.area * near(i);
            }
            let set: Vec<Bead> = here.iter().map(|&i| all[i]).collect();
            for (run, (f, m)) in each {
                let of: Vec<usize> = here.iter().copied().filter(|&i| runs[i] == run).collect();
                // (For each mm, over a stretch of it, and not by single spots of the mesh.)
                let each = of.iter().map(|&i| {
                    let reach = STEP.max(4.0 * all[i].throat);
                    // (As long a stretch at the end of a run as in its middle.)
                    let mut by: Vec<(f64, usize)> = of.iter().map(|&k| ((vec(all[k].at(0.5)) - vec(all[i].at(0.5))).length(), k)).collect();
                    by.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
                    let mut so_far = 0.0;
                    let by = by.iter().take_while(|x| { let on = so_far < 2.0 * reach || x.0 <= reach; so_far += all[x.1].length(); on });
                    let (f, m, l) = by.fold((Vec3::ZERO, 0.0, 1e-9), |(f, m, l), &(_, k)| (f + own[k].0, m + own[k].1, l + all[k].length() * all[k].counts));
                    // (It is taken to hold half a leg in from the corner, and the bead is outside of that. What pulls straight up on it
                    // bends it about the corner by that alone: with a bead across from it, what stands there takes that, being so
                    // much stiffer than a bead (plane models with the fillet drawn and its root open, pads 26 to 120 wide and 5 to 20 high). One by itself has nothing else to take it, and nor has a tube's wall.)
                    let mid = vec(all[i].at(0.5));
                    let (up, back, leg) = (vec(all[i].up), vec(all[i].out) * 0.3, leg_of(&all[i]));
                    // (None of it for what is no thicker than the bead's leg, which bends as easily; all of it from twice that.)
                    let backed = across(&set, mid, &all[i]).zip(bodies[0].zip(bodies[1])).map_or(0.0, |(t, (a, b))| {
                        if !solid([a, b], mid - back, &all[i], t - 0.6) {
                            return 0.0;
                        }
                        // (Where it is thinnest between the two: the floor of a tray bends, however high its walls are.)
                        let out = vec(all[i].out);
                        let high = stands([a, b], &all[i]).map_or(0.0, |s| (0..9).map(|k| deep(s, mid - back - out * ((t - 0.6) * k as f64 / 8.0) + up * (0.5 * leg), up).map_or(f64::INFINITY, |h| h + 0.5 * leg)).fold(f64::INFINITY, f64::min));
                        (high / leg - 1.0).clamp(0.0, 1.0)
                    });
                    let straight = backed * 0.5 * HOLDS * leg * (f / l).dot(up).max(0.0);
                    (f / l, (m / l - straight).max(0.0))
                }).collect();
                sets.push((patch, of, f, m, Vec::new(), each));
            }
        }
        let first = beads.iter().position(|b| b.2).unwrap_or(0);
        // What the case has pushing on either of the two, for the walls it pushes in or out.
        let aside: Vec<(Option<&crate::loads::FacePatch>, Vec3, Vec3)> = shop.case(case).map_or(Vec::new(), |c| c.loads.iter().filter(|l| l.kind != crate::loads::LoadKind::Torque && (l.part == w.names.0 || l.part == w.names.1)).map(|l| (l.faces.as_ref().filter(|_| l.spread), l.point, l.resultant())).collect());
        // (As the code has it only where the parts, solved, do gather it there: a flange that lies on something does not.)
        let mut gathered: Vec<Option<rules::Throat>> = vec![None; 3 * beads.len()];
        let behind: Vec<&Body> = shop.welds.iter().filter_map(|o| {
            let two = [o.parts.0, o.parts.1];
            let mine = |p: usize| p == w.parts.0 || p == w.parts.1;
            two.into_iter().find(|p| !mine(*p)).filter(|_| two.iter().any(|p| mine(*p)))
        }).filter_map(|p| shop.parts[p].body.as_ref()).collect();
        for (patch, (f, m, face)) in &through {
            let here: Vec<usize> = (0..beads.len()).filter(|&i| beads[i].1 == *patch).collect();
            let of: Vec<&Bead> = here.iter().map(|&i| &all[i]).collect();
            let ([Some(a), Some(b)], Some(up)) = (bodies, of.first().map(|b| vec(b.up)).filter(|_| w.places[*patch].up.is_some())) else { continue };
            // (Of a butt weld, a mm of its edge has so much of the face it fills.)
            let (leg, filled) = match w.kind {
                Kind::Fillet(leg) => (leg, None),
                Kind::Butt { .. } => (2.0, Some(face.iter().map(|x| x.1).sum::<f64>() / of.iter().map(|b| b.length()).sum::<f64>().max(1e-9))),
            };
            let webs = over_webs(&of, [a, b], &behind, leg);
            let face = if webs.is_none() { over_a_face(&of, [a, b]) } else { None };
            if webs.is_none() && face.is_none() {
                continue;
            }
            let points = webs.unwrap_or_default();
            let counts = |i: usize| {
                if let Some(s) = face { return s }
                let (n, k) = points.iter().filter(|p| p.1 == i).fold((0, 0), |(n, k), p| (n + 1, k + p.2 as usize)); k as f64 / n.max(1) as f64 };
            let there: Vec<Bead> = of.iter().enumerate().map(|(i, b)| Bead { counts: b.counts * counts(i), ..**b }).collect();
            let long = |b: &[Bead]| b.iter().map(|b| b.length() * b.counts).sum::<f64>();
            let share = long(&there) / long(&of.iter().map(|b| **b).collect::<Vec<_>>());
            let (mut on, mut sum) = (0.0, 1e-9);
            for s in js.iter().flat_map(|j| &j.spots).filter(|s| whose(vec(s.at)) == *patch) {
                let much = vec(s.push).dot(up).abs();
                sum += much;
                on += points.iter().min_by(|x, y| (x.0 - vec(s.at)).length().total_cmp(&(y.0 - vec(s.at)).length())).map_or(0.0, |p| if p.2 { much } else { 0.0 });
            }
            if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                eprintln!("  weld: {:.0}% of it over a web takes {:.0}% of what pulls", 100.0 * share, 100.0 * on / sum);
            }
            if face.is_none() && on / sum < share + 0.3 * (1.0 - share) {
                continue;
            }
            // (Only what pulls square to the flange, and tips: along it all of the bead is as stiff.)
            let mid = there.iter().fold(Vec3::ZERO, |c, b| c + vec(b.at(0.5)) * (b.length() * b.counts)) / long(&there).max(1e-9);
            let (pull, tips) = (up * f.dot(up), *m - mid.cross(*f));
            let c = rules::carry(&there, p3(pull), p3(tips - up * tips.dot(up) + mid.cross(pull)), [0.0; 3]);
            for (i, b) in here.iter().zip(&there).filter(|b| b.1.counts > 0.0) {
                [0.0, 0.5, 1.0].into_iter().enumerate().for_each(|(k, at)| gathered[3 * i + k] = Some(match filled {
                    Some(a) => rules::Throat { pull: vec(c.at(b.at(at))).dot(up).abs() / a, ..Default::default() },
                    None => c.throat(b, at),
                }));
            }
            u.over_webs = Some(long(&there));
        }
        for (patch, of, f, m, face, each) in &sets {
            let here: Vec<Bead> = of.iter().map(|&i| all[i]).collect();
            // (How thick what it sits on is, where that is met squarest: down its flanks a wall of 6 mm is 15 along the bead's way up. A bead's legs are
            // about as long as the wall on it is thick, which such a slanted cut does not tell.)
            let thin = w.places[*patch].coped.is_some() && {
                let under = |b: &Bead| -> Option<f64> {
                    let [Some(one), Some(two)] = bodies else { return None };
                    let base = if std::ptr::eq(stands([one, two], b)?, one) { two } else { one };
                    deep(base, vec(b.at(0.5)) + vec(b.out) * (0.5 * leg_of(b)), -vec(b.up))
                };
                here.iter().filter_map(under).fold(f64::INFINITY, f64::min) < 3.0 * here.iter().map(leg_of).fold(0.0, f64::max)
            };
            // (Of one held all through: stretch by stretch as well, where it is long.)
            let butt = matches!(w.kind, Kind::Butt { .. });
            let sideways = |b: &Bead, thick: f64, reach: f64| aside.iter().any(|(faces, at, f)| {
                let (mid, up, out, d) = (vec(b.at(0.5)), vec(b.up), vec(b.out), vec(b.along()));
                let p = faces.map_or(*at, |x| x.nearest(mid)) - mid;
                f.dot(out).abs() > 0.1 * f.length() && (p.dot(out) + 0.5 * thick).abs() < 0.5 * thick + 0.6 && p.dot(d).abs() < reach + p.dot(up).abs()
            });
            let by_stretch = |tiring: bool| match (bodies, each.is_empty() && !w.places[*patch].open && w.places[*patch].up.is_some()) {
                ([Some(one), Some(two)], true) => {
                    let spots = if butt { fills.get(patch) } else { pushes.get(patch) };
                    stretches(&here, [one, two], spots.map_or(&[], |p| p), w.thick.0.min(w.thick.1), butt, w.places[*patch].paired, &w.rule, tiring, &sideways)
                }
                _ => vec![None; here.len()],
            };
            let locals = by_stretch(false);
            let tired = if cycles.is_some() { by_stretch(true) } else { vec![None; here.len()] };
            let c = if butt { rules::carry_face(face, p3(*f), p3(*m), [0.0; 3]) } else { rules::carry(&here, p3(*f), p3(*m), [0.0; 3]) };
            // What bends a wall that leans does so by its own thickness, not the slanted cut the weld fills: the same moment on that
            // is 1 / cos² less. (A plate at 45 degrees held twice what it does.)
            let tipped = butt.then(|| {
                let (sum, mid) = face.iter().fold((1e-9, Vec3::ZERO), |(s, c), x| (s + x.1, c + vec(x.0) * x.1));
                let mid = mid / sum;
                rules::carry_face(face, [0.0; 3], p3(*m - mid.cross(*f)), [0.0; 3])
            });
            // (Where the two only lie on each other beside the bead, what bends it open counts, below, and not what presses them
            // together: a lap that is pulled leans on the other behind its bead.)
            let c = if !butt && w.places[*patch].open { c.no_bending() } else { c };
            // (A long bead with a short one round its end: where the long one does better by itself, it is no weaker for the other,
            // which only gives a little. Shared by how far each is from the middle, the short one had to hold all that bends.)
            let line = if butt || !each.is_empty() { None } else { best_line(&here, *f, *m, &w.rule) };
            for (place, n) in of.iter().enumerate().filter(|i| beads[*i.1].2).map(|(p, i)| (p, i - first)) {
                let bead = &own[n].0;
                for (e, k) in [(0, 0.0), (2, 0.5), (1, 1.0)] {
                    let (at, mut t) = (vec(bead.at(k)), match &line {
                        // (A rod in a hole is welded to it round its side: pushed along itself, it is sheared off.)
                        _ if butt => c.butt(bead.at(k), if w.places[*patch].round.is_some() { bead.out } else { bead.up }),
                        Some((c, on)) => if on[place] { c.throat(bead, k) } else { rules::Throat::default() },
                        None => c.throat(bead, k),
                    });
                    if let (Some(tipped), [Some(one), Some(two)], None) = (&tipped, bodies, w.places[*patch].round) {
                        let lean = stands([one, two], bead).map_or(1.0, |s| slim(leans(s, bead)));
                        t.pull += tipped.butt(bead.at(k), bead.up).pull * (1.0 / (lean * lean) - 1.0);
                    }
                    let mut worst_at = at;
                    if let Some((l, mid)) = locals[place] {
                        let here = rules::Throat { along: t.along, ..l };
                        if here.whole() > t.whole() {
                            t = here;
                            worst_at = if butt { mid } else { at };
                        }
                    }
                    // (All round a cover that is pushed up in its middle the forces along the bead undo each other, and
                    // each stretch still has its own. Along itself a bead evens out what it carries before it gives, so
                    // that goes by all of it; what bends it open at its root counts: EN 1993-1-8, 2.5 and 4.12.)
                    if let Some((q, m)) = each.get(place) {
                        let here = rules::Throat::of(bead, p3(*q), *m);
                        let here = rules::Throat { along: t.along, ..here };
                        if here.whole() > t.whole() {
                            t = here;
                        }
                    }
                    if let Some(g) = gathered[3 * of[place] + (2.0 * k) as usize] {
                        let here = rules::Throat { along: t.along, ..g };
                        if here.whole() > t.whole() {
                            t = here;
                        }
                    }
                    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                        eprintln!("  weld {} at {}: {:.0} MPa {t:.0?}; whole {:.0}, stretch {:?}, bent open {:.0?}, over webs {:?}", w.title(), crate::checks::pt(at), t.whole(), c.throat(bead, k).whole(), locals[place].map(|l| l.0.whole().round()), each.get(place), gathered[3 * of[place] + (2.0 * k) as usize].map(|l| l.whole().round()));
                    }
                    // (Round a tube on a thin one all of its length counts, but what pulls across it is taken as what shears it: joints of
                    // round tubes pulled until their welds broke, and models of 256 more, Tousignant and Packer, 2017 and 2019.)
                    if thin && !butt && cycles.is_none() {
                        t = rules::Throat { pull: 0.0, across: (t.pull.powi(2) + t.across.powi(2) + t.along.powi(2)).sqrt(), along: 0.0 };
                    }
                    let used = if butt { t.whole() / w.rule.butt } else { t.used(&w.rule) };
                    let mut much = used;
                    if used > worst {
                        worst = used;
                        u.safety = (1.0 / used, worst_at);
                        u.stress = (t.whole(), if butt { w.rule.butt } else { w.rule.holds });
                    }
                    if let Some(c) = cycles {
                        // (One that stands on a thick block tires as what goes right through it: table 8.5, and no better than 71.)
                        let how = match w.kind {
                            Kind::Butt { checked: true } => behind_it(bodies, bead).filter(|l| *l >= 80.0).map_or(Tires::Butt { checked: true }, |l| Tires::Toe(l, w.thick.0)),
                            Kind::Butt { checked } => Tires::Butt { checked },
                            _ => Tires::Root,
                        };
                        // (A butt weld of thick plates sooner than one of thin: EN 1993-1-9, table 8.3.)
                        let thin = w.thick.0.min(w.thick.1);
                        let size = if matches!(how, Tires::Butt { checked: true }) && thin > 25.0 { (25.0 / thin).dpowf(0.2) } else { 1.0 };
                        let by_place = tired[place].map(|(l, mid)| (rules::Throat { along: t.along, ..l }, mid)).filter(|l| l.0.whole() > t.whole());
                        let (t, worst_at) = by_place.map_or((t, worst_at), |(l, mid)| (l, if butt { mid } else { at }));
                        let mut s = size * how.takes(t, c, w.rule.aluminium);
                        // (Not looked through, it is no better there.)
                        if let (Kind::Butt { checked: false }, Some(l)) = (w.kind, behind_it(bodies, bead).filter(|l| *l >= 80.0)) {
                            s = s.min(Tires::Toe(l, w.thick.0).takes(t, c, w.rule.aluminium));
                        }
                        much = 1.0 / s;
                        if u.tires.is_none_or(|x| s < x.0) {
                            u.tires = Some((s, worst_at, false));
                        }
                    }
                    if let Some(x) = u.used[n].get_mut(e) {
                        *x = much as f32;
                    }
                }
            }
        }
        // What the parts themselves carry beside it, past the bead: of the same solve. Each place is
        // told by the bead it is nearest to.
        let leg = if let Kind::Fillet(l) = w.kind { l } else { 0.5 * w.thick.0 };
        // (`thick` has what stands first, whichever is named first.)
        let turned = own.iter().filter(|b| stands_first(bodies, &b.0, leg) == Some(false)).count() > own.len() / 2;
        let thick = if turned { (w.thick.1, w.thick.0) } else { w.thick };
        for (k, p, thick) in [(a, w.parts.0, thick.0), (b, w.parts.1, thick.1)] {
            let r = &t.result.bodies[k];
            let body = shop.parts[p].body.as_ref();
            // (One that lies flat on the other is as thick as it is high, not as it is wide: a hole 40 mm past a lap of 10 mm was
            // beside its weld.)
            let thick = middle(own.iter().filter_map(|b| lies(body?, &b.0, leg)).collect()).map_or(thick, |h| h.min(thick));
            let butt = matches!(w.kind, Kind::Butt { .. });
            // (Two plates end to end: the class of their weld has the metal beside it in it. What a plate stands on has its own: a rib
            // welded right through to one that is pulled tires that as a fillet does.)
            let under: Vec<Option<Bead>> = own.iter().map(|b| stood_on(body?, &b.0)).collect();
            let top = r.max_von_mises_away_from_sharp_edges.unwrap_or(r.max_von_mises).value * 1.000001;
            let soft = w.rule.soft.map(|holds| (holds, Rule::soft_for(thick)));
            let toe = cycles.filter(|_| !butt || under.iter().any(Option::is_some)).map(|c| (c, leg + thick.max(2.0)));
            let reach = soft.map_or(0.0, |s| s.1).max(toe.map_or(0.0, |t| t.1));
            let ways: Vec<[Option<Tires>; 2]> = if toe.is_some() { own.iter().zip(&under).map(|(b, u)| beside(shop, &own, &(u.filter(|_| butt).unwrap_or(b.0), b.1), p, leg)).collect() } else { Vec::new() };
            // For each place: the bead by it, and how much of what it takes is used, softened and tired.
            let found = ploceus_sim::pool::map(r.mesh.nodes.len(), |n| {
                let s = r.von_mises[n];
                let (d, bead) = own.iter().enumerate().map(|(i, b)| (off(r.mesh.nodes[n], &b.0), i)).min_by(|x, y| x.0.total_cmp(&y.0))?;
                if d < leg || d > reach || s > top || r.at_rims[n] {
                    return None;
                }
                let once = soft.filter(|x| d <= x.1).map_or(0.0, |x| s / x.0);
                let tired = toe.filter(|x| d <= x.1 && (!butt || under[bead].is_some())).map_or(0.0, |(c, _)| {
                    let dir = crate::sim::fea::principal_dir(&r.stress[n]);
                    let (b, way) = (&own[bead].0, |x: [f64; 3]| vec(x).dot(dir).abs());
                    let (along, out, up) = (way(b.along()), way(b.out), way(b.up));
                    let of = if up > along.max(out) { None } else { ways[bead][(out > along) as usize] };
                    1.0 / of.unwrap_or_else(|| Tires::Toe(length_along(&own, own[bead].1, leg, dir), thick)).takes(ploceus_sim::welds::Throat { pull: s, ..Default::default() }, c, w.rule.aluminium)
                });
                Some((bead, once, tired))
            });
            for (n, (bead, once, tired)) in found.into_iter().enumerate().filter_map(|(n, f)| Some((n, f?))) {
                let at = vec(r.mesh.nodes[n]);
                if once > 0.0 && u.beside.is_none_or(|x| 1.0 / once < x.0) {
                    u.beside = Some((1.0 / once, at, p));
                }
                if tired > 0.0 && u.tires.is_none_or(|x| 1.0 / tired < x.0) {
                    u.tires = Some((1.0 / tired, at, true));
                }
                let e = own[bead].0.ends.map(|e| (vec(e) - at).length());
                let x = &mut u.used[bead][(e[1] < e[0]) as usize];
                *x = x.max(if cycles.is_some() { tired } else { once } as f32);
            }
        }
        // The solve leaves out what is near a sharp corner, and the metal right past the bead with it.
        // There the codes go by the section of what stands on the other: what goes through the weld,
        // over its area and its bending.
        for (patch, (f, m, _)) in &through {
            let Some(up) = one_way(&own, *patch) else { continue };
            let Some(first) = own.iter().find(|b| b.1 == *patch).map(|b| vec(b.0.ends[0])) else { continue };
            // (What stands is on the side the beads look up to.)
            let k = [w.parts.0, w.parts.1].into_iter().find(|&p| shop.parts[p].body.as_ref().is_some_and(|b| own.iter().any(|x| x.1 == *patch && crate::inside_body(b, vec(x.0.at(0.5)) + up * (0.5 * leg) - vec(x.0.out) * 0.3))));
            let Some((k, body)) = k.and_then(|k| Some((k, shop.parts[k].body.as_ref()?))) else { continue };
            let Some((s, at)) = in_section(body, first + up * leg, up, *f, *m) else { continue };
            let bead = own.iter().enumerate().filter(|b| b.1.1 == *patch).min_by(|x, y| off(p3(at), &x.1.0).total_cmp(&off(p3(at), &y.1.0))).map_or(0, |b| b.0);
            let mut much = 0.0f64;
            if let Some(holds) = w.rule.soft {
                let once = s / holds;
                much = once;
                if once > 0.0 && u.beside.is_none_or(|x| 1.0 / once < x.0) {
                    u.beside = Some((1.0 / once, at, k));
                }
            }
            if let Some(c) = cycles.filter(|_| matches!(w.kind, Kind::Fillet(_))) {
                // (Pulled away from what it stands on, that is what goes right through, with a bead on each side of it.)
                let long = own.iter().filter(|b| b.1 == *patch).filter_map(|b| behind_it(bodies, &b.0)).fold(length_along(&own, *patch, leg, up), |l, t| l.max(t + 2.0 * leg));
                let safe = Tires::Toe(long, w.thick.0).takes(rules::Throat { pull: s, ..Default::default() }, c, w.rule.aluminium);
                much = 1.0 / safe;
                if u.tires.is_none_or(|x| safe < x.0) {
                    u.tires = Some((safe, at, true));
                }
            }
            let e = own[bead].0.ends.map(|e| (vec(e) - at).length());
            let x = &mut u.used[bead][(e[1] < e[0]) as usize];
            *x = x.max(much as f32);
        }
        // (Next to nothing goes through it: no margin worth telling apart.)
        u.safety.0 = u.safety.0.min(MOST);
        u.beside = u.beside.map(|x| (x.0.min(MOST), x.1, x.2));
        u.tires = u.tires.map(|x| (x.0.min(MOST), x.1, x.2));
        welds.push(u);
    }
    Ok(Welded { together: t, welds })
}

/// The way all the beads of one place look up, where it is one.
fn one_way(beads: &[&(Bead, usize)], place: usize) -> Option<Vec3> {
    let mut ups = beads.iter().filter(|b| b.1 == place).map(|b| vec(b.0.up));
    let first = ups.next()?;
    ups.all(|u| u.dot(first) > 0.9999).then_some(first)
}

/// The highest stress `f` and `m` (about the origin) make in a body's section through `at`, square to `e`, and
/// where: `N / A + M / W`, or what shears it. None where it is cut in several pieces, which share them some way
/// the section does not tell.
fn in_section(body: &Body, at: Vec3, e: Vec3, f: Vec3, m: Vec3) -> Option<(f64, Vec3)> {
    let mesh = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.35 });
    let u = e.any_perpendicular().normalized();
    let v = e.cross(u);
    let s = crate::sim::section::slice(&mesh, at, e, u, v, 0.0, None);
    if s.pieces != 1 {
        return None;
    }
    let (i, m) = (s.inv_i()?, m - s.centroid.cross(f));
    let (mu, mv) = (m.dot(u), m.dot(v));
    let (a, b) = (i[0][0] * -mv + i[0][1] * mu, i[1][0] * -mv + i[1][1] * mu);
    let pull = f.dot(e) / s.area;
    let (stress, p) = s.pts.iter().map(|&(x, y)| ((pull + a * x + b * y).abs(), (x, y))).max_by(|x, y| x.0.total_cmp(&y.0))?;
    let shear = 3f64.sqrt() * (f - e * f.dot(e)).length() / s.area;
    Some((stress.max(shear), s.centroid + u * p.0 + v * p.1))
}

/// What a part tires as beside this bead where it is pulled along the bead and where it is pulled across it, if that is not by
/// how long what is welded on is.
fn beside(shop: &Shop, own: &[&(Bead, usize)], bead: &(Bead, usize), part: usize, leg: f64) -> [Option<Tires>; 2] {
    let (b, k) = (&bead.0, bead.1);
    let Some(body) = shop.parts[part].body.as_ref() else { return [None; 2] };
    let (mid, up, out, along) = (vec(b.at(0.5)), vec(b.up), vec(b.out), vec(b.along()));
    let wide = |p: Vec3, d: Vec3| Some(deep(body, p, d)? + deep(body, p, -d)?);
    if crate::inside_body(body, mid + up * (0.5 * leg) - out * 0.3) {
        // What stands on the other, or lies on it: flat, it hands its pull on in its own plane.
        return [lies(body, b, leg).map(|_| Tires::Lap); 2];
    }
    // The other: is it a plate that this is on the edge of, and longer along the pull than it is thick?
    let edge = |pull: Vec3, side: Vec3| {
        let p = mid - out * 0.3 - up * 0.3;
        let (Some(d), Some(t)) = (deep(body, p, -up), wide(p, side)) else { return false };
        // (As thick half way down: the web under a flange is not the plate's edge.)
        let same = wide(mid - out * 0.3 - up * (0.5 * d), side).is_some_and(|x| (x - t).abs() < 0.2 * t);
        t < 0.7 * d && same && length_along(own, k, leg, pull) > length_along(own, k, leg, side)
    };
    [(along, out), (out, along)].map(|(pull, side)| edge(pull, side).then_some(Tires::Edge))
}

/// How high a body is that lies flat on the other at this bead, mm: more than twice as far across as that.
fn lies(body: &Body, b: &Bead, leg: f64) -> Option<f64> {
    let (mid, up, out) = (vec(b.at(0.5)), vec(b.up), vec(b.out));
    if !crate::inside_body(body, mid + up * (0.5 * leg) - out * 0.3) {
        return None;
    }
    let high = deep(body, mid - out * 0.3 + up * 0.01, up)?;
    deep(body, mid + up * 0.3, -out).filter(|a| *a > 2.0 * high).map(|_| high)
}

/// The bead, looking up from this body, where the other stands on it and it goes on past that.
fn stood_on(body: &Body, b: &Bead) -> Option<Bead> {
    let (mid, up, out) = (vec(b.at(0.5)), vec(b.up), vec(b.out));
    [1.0, -1.0].into_iter().find(|way| crate::inside_body(body, mid + out - up * (0.3 * way)) && !crate::inside_body(body, mid + out + up * (0.3 * way))).map(|way| Bead { up: p3(up * way), ..*b })
}

/// How long what is welded on is along `way`, mm, by the beads of one place: the longer, the more
/// stress goes round through it.
fn length_along(beads: &[&(Bead, usize)], place: usize, leg: f64, way: Vec3) -> f64 {
    let on = beads.iter().filter(|b| b.1 == place).flat_map(|(b, _)| {
        b.ends.into_iter().flat_map(|e| { let e = vec(e); [e, e + vec(b.up) * leg, e + vec(b.out) * leg] })
    });
    let (lo, hi) = on.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.dot(way)), hi.max(p.dot(way))));
    (hi - lo).max(0.0)
}

/// Whether the first of two parts is the one that stands at this bead.
fn stands_first(bodies: [Option<&Body>; 2], b: &Bead, leg: f64) -> Option<bool> {
    let p = vec(b.at(0.5)) + vec(b.up) * (0.5 * leg) - vec(b.out) * 0.35;
    bodies.iter().position(|x| x.is_some_and(|x| crate::inside_body(x, p))).map(|k| k == 0)
}

/// How thick what a bead stands on is, mm, where that goes on past what stands there (two plates end to end do not).
fn behind_it(bodies: [Option<&Body>; 2], b: &Bead) -> Option<f64> {
    let (mid, up, out) = (vec(b.at(0.5)), vec(b.up), vec(b.out));
    [1.0, -1.0].into_iter().find_map(|way| {
        let past = mid + out * 1.0 - up * (0.3 * way);
        let base = bodies.into_iter().flatten().find(|x| crate::inside_body(x, past))?;
        deep(base, mid - out * 0.35, up * -way)
    })
}

/// How far a point is from a bead's line.
fn off(p: [f64; 3], b: &Bead) -> f64 {
    let (p, a, d) = (vec(p), vec(b.ends[0]), vec(b.ends[1]) - vec(b.ends[0]));
    (a + d * ((p - a).dot(d) / d.dot(d).max(1e-12)).clamp(0.0, 1.0) - p).length()
}

pub fn digest_lines(m: &crate::Model) -> String {
    if m.welds.is_empty() {
        return String::new();
    }
    let mut o = String::from("\nwelds\n");
    for w in &m.welds {
        o += &format!("  {}: {}; {}{}\n", w.title(), w.said(), w.rule.judged, w.rule.care.iter().map(|c| format!("; {c}")).collect::<String>());
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `N / A + M / W` in a bar's section, and in a tube's; what is in two pieces there has none.
    #[test]
    fn a_section_past_a_weld_is_stressed_as_a_beam() {
        let m = crate::evaluate(
            "part bar material al6061 { r = box(40, 12, h: 60) at {x: 0, y: 0, z: 12} }\npart tube material al6061 {\n  r = cylinder(d: 30, h: 60)\n  bore = cut cylinder(d: 24, h: 80) at {x: 0, y: 0, z: -10}\n}\npart fork material al6061 {\n  r = box(40, 12, h: 60)\n  slot = cut box(20, 20, h: 40) at {x: 0, y: 0, z: -5}\n}\n",
        );
        let body = |n: &str| m.parts.iter().find(|p| p.name == n).and_then(|p| p.body.as_ref()).unwrap();
        let near = |got: f64, want: f64| assert!((got - want).abs() < 0.015 * want, "{got} for {want}");
        // Pushed at its top, 54 over the section.
        let f = Vec3 { x: -438.0, y: 138.0, z: -2423.0 };
        let top = Vec3 { x: 0.0, y: 0.0, z: 72.0 };
        let (s, at) = in_section(body("bar"), Vec3 { x: 20.0, y: 6.0, z: 18.0 }, Vec3::Z, f, top.cross(f)).unwrap();
        near(s, 2423.0 / 480.0 + 138.0 * 54.0 / (40.0 * 144.0 / 6.0) + 438.0 * 54.0 / (12.0 * 1600.0 / 6.0));
        assert!((at.x + 20.0).abs() < 0.1 && (at.y - 6.0).abs() < 0.1, "{at:?}");
        let (r, b) = (15.0f64, 12.0f64);
        let top = Vec3 { x: 0.0, y: 0.0, z: 60.0 };
        let (s, _) = in_section(body("tube"), Vec3 { x: 15.0, y: 0.0, z: 5.0 }, Vec3::Z, f, top.cross(f)).unwrap();
        let area = std::f64::consts::PI * (r * r - b * b);
        near(s, 2423.0 / area + 438f64.dhypot(138.0) * 55.0 * r / (area * (r * r + b * b) / 4.0));
        assert!(in_section(body("fork"), Vec3 { x: 20.0, y: 0.0, z: 5.0 }, Vec3::Z, f, top.cross(f)).is_none());
    }
}
