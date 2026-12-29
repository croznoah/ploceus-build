//! How well a surface is cooled by still air that nothing blows on: warmed air rises along it, and
//! between two walls close together it is held back by both.
//!
//! ```text
//! let s = Spot::Gap { wide: 6.7, path: 110.0, rises: 1.0 };
//! s.film(40.0)     // 5 W/(m² K), where a wall by itself has 7
//! ```
//!
//! An open wall goes by Churchill and Chu's formula for laminar air and what faces down by Radziemska
//! and Lewandowski's (both in Incropera, Principles of Heat and Mass Transfer, ch. 9). What faces up is
//! not cooled as those books' plate is, which is warm on its top alone: it stands in the air that the
//! sides and the bottom have warmed (see [`Spot::Floor`]). A gap between two walls goes by Bar-Cohen
//! and Rohsenow's fit to Elenbaas's measurements, but for a wide one, which is as Churchill and Chu's
//! wall.

use crate::lean::Lean;
use crate::planes::Planes;
use crate::thermal::Stream;
use ploceus_geom::Vec3;
use ploceus_geom::math::Math;

/// What is round one piece of surface, lengths in mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    /// Upright, this high.
    Wall { high: f64 },
    /// Facing up: its area over its edge's length, and how far its sides go down from there. The air
    /// that comes up along these is warm already: the higher they are, the less it takes. (Fitted to the
    /// air's flow round eight blocks and plates worked out in full, 20 to 120 mm, within a sixth; the
    /// whole of a block then agrees with Yovanovich's formula for whole bodies.)
    Floor { size: f64, high: f64 },
    /// Facing down.
    Ceiling { size: f64 },
    /// Another wall is this far off across from it, and air goes this long a way between them.
    /// `rises`: how much of that is driven by its rising, 1 for a gap that stands upright.
    Gap { wide: f64, path: f64, rises: f64 },
    /// Level, with another level surface this far over or under it, and this far across to where the air comes in
    /// and goes again (twice as far as it is deep, where it is open at one side only).
    Level { wide: f64, path: f64 },
    /// In a hollow shut all round and at one end, as a tray is: what goes out of its mouth, `size` its area over what is
    /// round it and `high` as deep, is spread over all of its inside, `share` as large as that. `up`: the mouth looks up.
    Hollow { size: f64, high: f64, share: f64, up: bool },
    /// In a level groove between two ribs of an upright wall: what goes out of its mouth, as from that wall, `high` up all
    /// its ribs, is spread over all of its inside, `share` as large as that.
    Groove { high: f64, share: f64 },
    /// Slanted or round, this long the way the air goes along it, and so much of it upright (1; level: 0);
    /// `size` as of a floor, and whether it looks up.
    Slant { long: f64, upright: f64, size: f64, up: bool },
}

/// Air at about 50 °C: W/(m K), and `g β / (ν α)`, 1/(m³ K).
const K: f64 = 0.027;
const LIFT: f64 = 6.5e7;
/// How much of what drives an upright gap drives a level one.
const LEVEL: f64 = 0.026;
/// A level gap wider than so much of its way out is none: each side is cooled as by itself.
const OPEN: f64 = 0.4;

impl Spot {
    /// W/(m² K) by the air, for a surface so many degrees warmer (or cooler) than it.
    pub fn film(&self, over: f64) -> f64 {
        self.film_by(over.abs().max(0.5))
    }

    fn film_by(&self, over: f64) -> f64 {
        // (Of a size `mm`: `at_rest`, and `c` times its Rayleigh number to the power `p`.)
        let plate = |at_rest: f64, c: f64, p: f64, mm: f64| {
            let l = mm.max(5.0) * 1e-3;
            (at_rest + c * (LIFT * over * l.powi(3)).dpowf(p)) * K / l
        };
        match *self {
            Spot::Wall { high } => plate(0.68, 0.515, 0.25, high),
            Spot::Floor { size, high } => plate(0.0, 0.09 + 0.12 / (1.0 + high / size.max(5.0)), 0.25, size),
            Spot::Ceiling { size } => plate(0.0, 0.52, 0.2, size),
            // (As warm as its inside, the air in it hardly moves: no more gets out than from a flat top, or an underside,
            // of the mouth's size. Of trays 40 mm deep and 25 or 60 wide, and 15 deep and 60 wide, worked out in full
            // through time, 1.5, 1.8 and 2.0 W/(m² K) of the mouth; this 1.8, 1.7 and 2.0. From one 120 by 194 mm
            // three times this.)
            // Upside down the warm air is caught in it, and once deeper than what clings to an underside lets 0.42 to
            // 0.44 of that by: three trays, 15 and 40 mm deep.
            Spot::Hollow { size, high, share, up: true } => share * Spot::Floor { size, high }.film_by(over),
            Spot::Hollow { size, high, share, up: false } => share * (1.0 - 0.57 * (high / 10.0).min(1.0)) * Spot::Ceiling { size }.film_by(over),
            // (Ribs 4 to 20 deep and 5 to 10 apart on a wall 100 high, worked out in full: with them it sheds 0.96 to 1.06
            // of what it does without, whatever they add to its area.)
            Spot::Groove { high, share } => share * Spot::Wall { high }.film_by(over),
            // (A wall whose air is driven by so much of its weight as goes along it: Incropera, ch. 9, for plates up
            // to 60° off upright; for a rod lying and a ball, 2% and 10% under Churchill's formulas for those. Nearly
            // level, never less than a floor or a ceiling, driven by the rest of its weight.)
            Spot::Slant { long, upright, size, up } => {
                let wall = Spot::Wall { high: long }.film_by(over * upright);
                let level = (1.0 - upright * upright).max(0.0).sqrt();
                wall.max(if up { Spot::Floor { size, high: f64::INFINITY } } else { Spot::Ceiling { size } }.film_by(over * level))
            }
            // (What is driven by so little of its rising, and what goes to the sides through the air at rest. The air's
            // flow between two plates of 80 by 60 mm 4, 8 and 16 mm apart, worked out in full, takes 0.6, 1.1 and
            // 2.7 W/(m² K); this 0.5, 1.1 and 2.8.)
            Spot::Level { wide, path } => Spot::Gap { wide, path, rises: LEVEL }.film(over) + K / (path.max(5.0) * 1e-3),
            Spot::Gap { wide, path, rises } => {
                let (s, l) = (wide * 1e-3, path.max(wide).max(5.0) * 1e-3);
                let el = (rises * LIFT * over * s.powi(4) / l).max(1e-9);
                // (Never better than a wall by itself.)
                (K / s / (576.0 / (el * el) + 3.77 / el.sqrt()).sqrt()).min(Spot::Wall { high: path.max(wide) }.film(over))
            }
        }
    }
}

impl Spot {
    /// The same in air shut in with it, which may be the warmer of the two: a cold ceiling sheds its air as
    /// a warm floor by itself does (Incropera, ch. 9), and on a cold floor it lies still, as under a warm
    /// ceiling.
    pub fn film_within(&self, over: f64) -> f64 {
        match *self {
            Spot::Floor { size, .. } if over < 0.0 => Spot::Ceiling { size }.film(over),
            Spot::Slant { long, upright, size, up } if over < 0.0 => Spot::Slant { long, upright, size, up: !up }.film(over),
            Spot::Ceiling { size } if over < 0.0 => {
                let l = size.max(5.0) * 1e-3;
                0.54 * (LIFT * (-over).max(0.5) * l.powi(3)).dpowf(0.25) * K / l
            }
            _ => self.film(over),
        }
    }

    /// By [`Spot::film_within`] where a box is round it, else by [`Spot::film`]. `boxed`: what the air a fan
    /// drives through that box takes besides, by [`blown`], and whether it drives it up. The two together go by their
    /// cubes there (Incropera, ch. 9); blown sideways or down, the air that would rise is in the way, and the one that
    /// takes more is all there is. (A block of 40 K in a fan of 1.5 m³/h, worked out in full, sheds 2.29 W blown on from
    /// the side, 2.14 from above and 2.59 from below.)
    pub fn film_in(&self, over: f64, boxed: Option<(f64, bool)>) -> f64 {
        match boxed {
            None => self.film(over),
            Some((b, up)) if b > 0.0 => {
                let own = self.film_within(over);
                if up { (own * own * own + b * b * b).dpowf(1.0 / 3.0) } else { own.max(b) }
            }
            Some(_) => self.film_within(over),
        }
    }
}

/// W/(m² K) by air going past at `speed`, m/s, along `mm` of a flat face: a laminar layer's mean over it
/// (Incropera, ch. 7).
pub(crate) fn blown(speed: f64, mm: f64) -> f64 {
    let l = mm.max(5.0) * 1e-3;
    // (Air at about 35 °C: 1.65e-5 m²/s, Prandtl number 0.71.)
    0.664 * (speed.max(0.0) * l / 1.65e-5).sqrt() * 0.892 * K / l
}

/// W/(m² K) by air that is pushed at `speed` against a gap `wide` between two faces, open at both ends and `long`
/// the way it goes. It goes through only as fast as its push lasts against what rubs at the faces (laminar, and
/// what it takes to get in and out), and takes no more than warms it up to them (Teertstra, Yovanovich and Culham,
/// J. Electronics Manufacturing 9, 1999).
pub(crate) fn blown_between(speed: f64, wide: f64, long: f64) -> f64 {
    const NU: f64 = 1.65e-5;
    let (s, l, u) = (wide.max(0.05) * 1e-3, long.max(wide).max(1.0) * 1e-3, speed.max(0.0));
    // (½ u² = 12 ν l v / s² + ¾ v², by the density.)
    let rub = 12.0 * NU * l / (s * s);
    let v = 2.0 * (0.5 * u * u) / (rub + (rub * rub + 1.5 * u * u).sqrt()).max(1e-12);
    let re = (v * s / NU * s / l).max(1e-9);
    let (most, starts) = (0.355 * re, 0.664 * re.sqrt() * 0.892 * (1.0 + 3.65 / re.sqrt()).sqrt());
    let nu = (1.0 / (most * most * most) + 1.0 / (starts * starts * starts)).dpowf(-1.0 / 3.0);
    nu * K / s
}

/// How much of what goes up between two endless walls `wide` apart goes up a hole that wide and `other` the other way, for
/// as much of its surface (laminar, by its hydraulic diameter; what rubs in it by Shah and London's fit for such ducts). Two
/// square holes 5 to 8 mm wide and 100 long, worked out in full: 0.31, 0.58, 1.12 and 1.57 W/(m² K); so 0.34, 0.65, 1.10
/// and 1.58.
fn hole(wide: f64, other: f64) -> f64 {
    let (s, b) = (wide.min(other), wide.max(other).max(1e-6));
    let a = s / b;
    let rubs = 96.0 * (1.0 - a * (1.3553 - a * (1.9467 - a * (1.7012 - a * (0.9564 - a * 0.2537)))));
    let d = 2.0 * b / (s + b);
    // (By the narrower way; the wide sides' air is the same.)
    (12.0 * d * d * d / rubs * (s / wide).powi(3)).min(1.0)
}

/// Ribs and grooves this deep, and gaps this wide between ribs, do not stop the air that goes up a wall, mm.
const RIB: f64 = 12.0;
const RIBS_APART: f64 = 20.0;

/// Walls further apart than this do not feel each other, and what is this far off is not seen as
/// a wall for radiation, mm.
pub const FAR: f64 = 50.0;

/// Walls of one part nearer than this are fins, in a box, mm.
const FINS: f64 = 12.0;

/// A grid of cells, some of them solid, with z up.
///
/// What lies across from a surface is as warm as it when both are of one part (fins), so that they
/// warm the same air and radiate at each other to no end. Another part there shares the air of an
/// upright gap; what the two radiate at each other is [`crate::glow`]'s to say.
pub(crate) struct Cells<'a> {
    pub planes: &'a Planes,
    /// The widest cell, mm.
    pub cell: f64,
    /// Whose a cell is; `None`: air.
    pub whose: &'a (dyn Fn(usize) -> Option<u16> + Sync),
}

type At = [i64; 3];

/// What a step of a slanted or round surface has round it, by the whole of that: the step's own size says nothing.
fn slanted(step: Spot, lean: Option<(Lean, bool)>) -> Spot {
    match (step, lean) {
        (Spot::Gap { wide, path, rises }, Some((l, _))) => Spot::Gap { wide, path: path.max(l.long), rises: rises.min(l.upright.max(0.1)) },
        (_, Some((l, up))) => Spot::Slant { long: l.long, upright: l.upright, size: l.size, up },
        _ => step,
    }
}

impl Cells<'_> {
    /// `None` outside of the grid.
    fn at(&self, p: At) -> Option<Option<u16>> {
        let [x, y, z] = self.planes.n().map(|n| n as i64);
        ((0..x).contains(&p[0]) && (0..y).contains(&p[1]) && (0..z).contains(&p[2])).then(|| (self.whose)(((p[2] * y + p[1]) * x + p[0]) as usize))
    }
    fn is(&self, p: At) -> Option<bool> {
        self.at(p).map(|w| w.is_some())
    }

    /// From air cell `from` along `way` as long as `goes`: how many cells, how far that is (mm),
    /// and whether something solid is what ended it.
    fn run(&self, from: At, way: At, most: f64, goes: impl Fn(At) -> bool) -> (i64, f64, bool) {
        let axis = (0..3).find(|&a| way[a] != 0).unwrap_or(0);
        let (mut p, mut k, mut far) = (from, 0, 0.0);
        while far < most {
            p = plus(p, way);
            match self.is(p) {
                Some(true) => return (k, far, true),
                None => return (k, far, false),
                Some(false) if !goes(p) => return (k, far, false),
                _ => {}
            }
            (k, far) = (k + 1, far + self.planes.width(axis, p[axis] as usize));
        }
        (k, far, false)
    }

    /// What is round the face between air cell `c` and the solid one behind it, `dir` (0 to 5: −x,
    /// x, −y, y, −z, z) being where it looks; and how much of what it radiates gets away.
    /// `lean`: the slanted or round surface it is a step of, and whether that looks up there.
    pub fn look(&self, c: usize, dir: usize, lean: Option<(Lean, bool)>) -> (Spot, f64) {
        let at = self.planes.split(c).map(|k| k as i64);
        let here = self.planes.size(c);
        let axis = dir / 2;
        let along = |a: usize, s: i64| -> At { std::array::from_fn(|k| if k == a { s } else { 0 }) };
        let out = along(axis, if dir % 2 == 1 { 1 } else { -1 });
        let behind = |p: At| self.is(plus(p, out.map(|x| -x))) == Some(true);
        let mine = self.at(plus(at, out.map(|x| -x))).flatten();
        let (across, off, wall) = self.run(at, out, FAR, |_| true);
        let wide = off + here[axis];
        // (Along one of its own directions, both ways: how far, and whether shut there.)
        let both = |a: usize, goes: &dyn Fn(At) -> bool| [self.run(at, along(a, -1), f64::INFINITY, goes), self.run(at, along(a, 1), f64::INFINITY, goes)];
        let long = |a: usize, r: [(i64, f64, bool); 2]| r[0].1 + r[1].1 + here[a];
        let sides: Vec<usize> = (0..3).filter(|&a| a != axis).collect();
        let fins = self.at(plus(at, out.map(|x| x * (across + 1)))).flatten() == mine;
        let between = |p: At| {
            let mut q = p;
            (0..=across).for_each(|_| q = plus(q, out));
            // (Past the end of either of two parts it is no gap between them; of one part, as between fins of unlike
            // height, it goes on.)
            if fins { behind(p) || self.is(q) == Some(true) } else { behind(p) && self.is(q) == Some(true) }
        };
        // From side to side of a level gap, or twice as deep as it is where it is open at one only.
        let across_it = |a: usize| {
            let r = both(a, &between);
            match (r[0].2, r[1].2) {
                (true, true) => f64::INFINITY,
                (false, false) => long(a, r),
                _ => 2.0 * long(a, r),
            }
        };
        let spot = if axis == 2 {
            let (x, y) = (both(0, &behind), both(1, &behind));
            // (Whose ever the other side is: the air between them has nowhere to rise to.)
            let path = if wall { across_it(0).min(across_it(1)).min(20.0 * FAR) } else { 0.0 };
            if wide < OPEN * path {
                Spot::Level { wide, path }
            } else {
                let (a, b) = (long(0, x), long(1, y));
                let shut = [x, y].iter().zip([a, b]).filter(|(r, l)| r[0].2 && r[1].2 && *l < FAR).map(|r| r.1).fold(f64::INFINITY, f64::min);
                let size = a * b / (2.0 * (a + b));
                match (shut.is_finite(), dir == 5) {
                    // (What comes down to it has passed the walls: as a top on sides without end.)
                    (true, true) => Spot::Floor { size, high: f64::INFINITY },
                    (true, false) => Spot::Gap { wide: shut, path: a.max(b).max(FAR), rises: 0.1 },
                    (_, true) => Spot::Floor { size, high: self.sides(at, [x, y]) },
                    (_, false) => Spot::Ceiling { size },
                }
            }
        } else if wall {
            let up = both(2, &between);
            let side = sides.iter().copied().find(|&a| a != 2).expect("one of x and y");
            // (How far the air comes in from there, over all of the gap: half as far as it is long where it is
            // open at one end only, a quarter where it is at both.)
            let ends = both(side, &between);
            let beside = match (ends[0].2, ends[1].2) {
                (true, true) => f64::INFINITY,
                (false, false) => long(side, ends) / 4.0,
                _ => long(side, ends) / 2.0,
            };
            let high = long(2, up);
            let (path, rises) = match (up[0].2, up[1].2) {
                (false, false) => (high, 1.0),
                // Shut below or above: the air comes in, or goes, by the sides, and is driven only as far
                // as it rises. (The air's flow between fins on a level base, worked out in full for six
                // sinks, takes 2.8 to 5.5 W/(m² K); this 12% less to 3% more.)
                (true, true) => (high + 2.0 * beside, 0.3),
                // (Shut above, as between fins that hang down, the warm air has to turn under what shuts it and
                // go down round it: three such sinks take 1.6 to 4.2, and this 9% less to 6% more.)
                (_, above) => (high + beside, if beside.is_finite() { high / (high + beside) } else { 1.0 } * if above { 0.6 } else { 1.0 }),
            };
            // (A hole through, not a gap between two walls: all four of its sides hold the air back.)
            let rises = if up[0].2 || up[1].2 || !beside.is_infinite() { rises } else { rises * hole(wide, long(side, ends)) };
            // (Shut all round, what goes up in the middle has to come down there too.)
            let path = if path.is_finite() { path } else { 4.0 * high };
            // (Wider than it is high, and more so half as wide again, what comes down in the middle of it is in nobody's way.)
            let free = ((wide / high - 0.75) / 0.75).clamp(0.0, 1.0);
            let own = long(2, both(2, &behind)).max(high);
            let to = |a: f64, b: f64| a + (b - a) * free;
            if free >= 1.0 { Spot::Wall { high: own } } else { Spot::Gap { wide: to(wide, wide.min(own)), path: to(path, own), rises: to(rises, 1.0) } }
        } else {
            let up = both(2, &behind);
            let high = long(2, up);
            // (Between two level fins, as those are: how far they stand out over it, the nearer end of the two.)
            let deep = |r: (i64, f64, bool), s: i64| {
                let (mut p, mut far) = (plus(at, along(2, s * (r.0 + 1))), 0.0);
                while self.is(p) == Some(true) {
                    far += self.planes.width(axis, p[axis] as usize);
                    p = plus(p, out);
                }
                far
            };
            let path = if up[0].2 && up[1].2 { 2.0 * deep(up[0], -1).min(deep(up[1], 1)) } else { 0.0 };
            if high < OPEN * path { Spot::Level { wide: high, path } } else { Spot::Wall { high: self.rise(at, out).max(high) } }
        };
        let spot = slanted(spot, lean);
        let less = |spot: Spot, by: Option<Spot>| by.filter(|h| h.film(20.0) < spot.film(20.0)).unwrap_or(spot);
        let spot = less(less(spot, self.hollow(at, dir, mine)), self.groove(at));
        (spot, self.open(c, mine, dir, &sides))
    }

    /// Whether `part` is round air cell `at` on nearly all sides, as a box is and what stands between fins is not:
    /// it is met going at least five of the six ways from there, whatever else is on the way.
    fn housed(&self, at: At, part: Option<Option<u16>>) -> bool {
        let meets = |axis: usize, s: i64| {
            let way: At = std::array::from_fn(|k| if k == axis { s } else { 0 });
            let mut p = plus(at, way);
            while let Some(here) = self.at(p) {
                if Some(here) == part {
                    return true;
                }
                p = plus(p, way);
            }
            false
        };
        (0..6).filter(|&d| meets(d / 2, if d % 2 == 1 { 1 } else { -1 })).count() > 4
    }

    /// What is round a face that looks into air shut in: as [`Cells::look`], but that what lies across is as
    /// a rule not as warm as it, and holds it back only between fins.
    pub fn look_within(&self, c: usize, dir: usize, lean: Option<(Lean, bool)>) -> Spot {
        let at = self.planes.split(c).map(|k| k as i64);
        let here = self.planes.size(c);
        let axis = dir / 2;
        let along = |a: usize, s: i64| -> At { std::array::from_fn(|k| if k == a { s } else { 0 }) };
        let out = along(axis, if dir % 2 == 1 { 1 } else { -1 });
        let behind = |p: At| self.is(plus(p, out.map(|x| -x))) == Some(true);
        let (across, off, wall) = self.run(at, out, FAR, |_| true);
        let mine = self.at(plus(at, out.map(|x| -x)));
        if wall && self.at(plus(at, out.map(|x| x * (across + 1)))) == mine && (off + here[axis] < FINS || !self.housed(at, mine)) {
            return self.look(c, dir, lean).0;
        }
        if lean.is_some() {
            return slanted(Spot::Wall { high: 0.0 }, lean);
        }
        let both = |a: usize| [self.run(at, along(a, -1), f64::INFINITY, behind), self.run(at, along(a, 1), f64::INFINITY, behind)];
        let long = |a: usize, r: &[(i64, f64, bool); 2]| r[0].1 + r[1].1 + here[a];
        if axis != 2 {
            return Spot::Wall { high: self.rise(at, out).max(long(2, &both(2))) };
        }
        let (x, y) = (both(0), both(1));
        let (a, b) = (long(0, &x), long(1, &y));
        let size = a * b / (2.0 * (a + b));
        if dir == 5 { Spot::Floor { size, high: self.sides(at, [x, y]) } } else { Spot::Ceiling { size } }
    }

    /// The fastest of `streams` that gets to air cell `c`, whose middle is at `p`, straight from its opening: how
    /// fast it still is there, m/s, and the axis it goes along. (A free jet: as fast as it came for six times as far
    /// as its opening is wide, then slower as it gets further; and a tenth of its way wider to each side.)
    pub fn streamed(&self, c: usize, p: Vec3, streams: &[Stream]) -> Option<(f64, usize)> {
        let at = self.planes.split(c).map(|k| k as i64);
        let p = p.to_array();
        let mut best: Option<(f64, usize)> = None;
        for s in streams {
            let from = s.at.to_array();
            let gone = (p[s.axis] - from[s.axis]) * if s.up { 1.0 } else { -1.0 };
            let half = 0.5 * s.wide + 0.1 * gone.max(0.0);
            if gone < -self.cell || (0..3).any(|a| a != s.axis && (p[a] - from[a]).abs() > half) {
                continue;
            }
            let speed = s.speed * (6.0 * s.wide / gone.max(1.0)).min(1.0);
            let back: At = std::array::from_fn(|k| if k == s.axis { if s.up { -1 } else { 1 } } else { 0 });
            if best.is_none_or(|b| speed > b.0) && !self.run(at, back, gone - self.cell, |_| true).2 {
                best = Some((speed, s.axis));
            }
        }
        best
    }

    /// W/(m² K) a fan's air takes from a face it goes past at `speed`, m/s, along `way` (0 x, 1 y, 2 z). `reach`: how
    /// long the surface is that the face is a step of, 0 for one that is none.
    ///
    /// Along the face's longer side, which cools the least. In a gap, no more than goes through it, and
    /// nothing where the gap is shut at an end or lies across the way.
    pub fn blown(&self, c: usize, dir: usize, speed: f64, way: usize, reach: f64) -> f64 {
        let at = self.planes.split(c).map(|k| k as i64);
        let axis = dir / 2;
        let step = |a: usize, s: i64| -> At { std::array::from_fn(|k| if k == a { s } else { 0 }) };
        let out = step(axis, if dir % 2 == 1 { 1 } else { -1 });
        let open = blown(speed, self.along(c, dir).max(reach));
        let (across, off, wall) = self.run(at, out, FAR, |_| true);
        let wide = off + self.planes.size(c)[axis];
        // (As wide as it is long, it is no gap.)
        let between = |p: At| {
            let mut q = p;
            (0..=across).for_each(|_| q = plus(q, out));
            self.is(plus(p, out.map(|x| -x))) == Some(true) && self.is(q) == Some(true)
        };
        if !wall || !between(at) {
            return open;
        }
        let ends = |a: usize| [self.run(at, step(a, -1), f64::INFINITY, between), self.run(at, step(a, 1), f64::INFINITY, between)];
        let long = |a: usize, r: &[(i64, f64, bool); 2]| r[0].1 + r[1].1 + self.planes.size(c)[a];
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        if wide > OPEN * long(a, &ends(a)).max(long(b, &ends(b))) {
            return open;
        }
        if axis == way {
            return 0.0;
        }
        let r = ends(way);
        if r[0].2 || r[1].2 {
            return 0.0;
        }
        // (Open at a side, as fins are at their tips, it takes in and lets out air all along there: down to where it
        // is shut and back.)
        let other = 3 - axis - way;
        let o = ends(other);
        let deep = match (o[0].2, o[1].2) {
            (true, true) => f64::INFINITY,
            (false, false) => long(other, &o),
            _ => 2.0 * long(other, &o),
        };
        open.min(blown_between(speed, wide, long(way, &r).min(deep)))
    }

    /// How far the air goes along a face that is blown on, from whichever side it comes: its
    /// longer way, which cools the least.
    fn along(&self, c: usize, dir: usize) -> f64 {
        let at = self.planes.split(c).map(|k| k as i64);
        let here = self.planes.size(c);
        let axis = dir / 2;
        let step = |a: usize, s: i64| -> At { std::array::from_fn(|k| if k == a { s } else { 0 }) };
        let back = step(axis, if dir % 2 == 1 { -1 } else { 1 });
        let behind = |p: At| self.is(plus(p, back)) == Some(true);
        let long = |a: usize| self.run(at, step(a, -1), f64::INFINITY, behind).1 + self.run(at, step(a, 1), f64::INFINITY, behind).1 + here[a];
        long((axis + 1) % 3).max(long((axis + 2) % 3))
    }

    /// How high the wall goes that air cell `at` lies on, looking `out`: past ribs and grooves on it, which the air that
    /// comes up along it goes past too.
    fn rise(&self, at: At, out: At) -> f64 {
        let axis = (0..3).find(|&a| out[a] != 0).unwrap_or(0);
        let back = out.map(|x| -x);
        // (Whether the wall is there at that height, a rib's depth nearer or further.)
        let there = |p: At| {
            if self.is(p) == Some(true) {
                let (mut q, mut far) = (p, 0.0);
                while self.is(q) == Some(true) && far <= RIB {
                    far += self.planes.width(axis, q[axis] as usize);
                    q = plus(q, out);
                }
                far <= RIB
            } else {
                self.is(p).is_some() && self.run(p, back, RIB, |_| true).2
            }
        };
        let mut high = self.planes.width(2, at[2] as usize);
        for s in [-1, 1] {
            let (mut p, mut far, mut gap) = (at, 0.0, 0.0);
            loop {
                p[2] += s;
                if self.is(p).is_none() || gap > RIBS_APART {
                    break;
                }
                let d = self.planes.width(2, p[2] as usize);
                if there(p) {
                    far += gap + d;
                    gap = 0.0;
                } else if self.is(p) == Some(true) {
                    break;
                } else {
                    gap += d;
                }
            }
            high += far;
        }
        high
    }

    /// The level groove between two ribs of an upright wall that air cell `at` is in, if it is in one.
    fn groove(&self, at: At) -> Option<Spot> {
        let z = |s: i64| -> At { [0, 0, s] };
        let (down, up) = (self.run(at, z(-1), FAR, |_| true), self.run(at, z(1), FAR, |_| true));
        if !down.2 || !up.2 {
            return None;
        }
        let wide = down.1 + up.1 + self.planes.width(2, at[2] as usize);
        let mut best: Option<(f64, Spot)> = None;
        for d in 0..4 {
            let axis = d / 2;
            let out: At = std::array::from_fn(|k| if k == axis { if d % 2 == 1 { 1 } else { -1 } } else { 0 });
            let back = self.run(at, out.map(|x| -x), FAR, |_| true);
            if !back.2 || self.run(at, out, FAR, |_| true).2 {
                continue;
            }
            // How far out the shorter of the two ribs goes from here, and the air before its end.
            let (mut p, mut rest) = (at, 0.0);
            let rib = |p: At, s: i64, r: (i64, f64, bool)| self.is(plus(p, z(s * (r.0 + 1)))) == Some(true);
            loop {
                p = plus(p, out);
                if self.is(p) != Some(false) || !rib(p, -1, down) || !rib(p, 1, up) {
                    break;
                }
                rest += self.planes.width(axis, p[axis] as usize);
            }
            let deep = back.1 + self.planes.width(axis, at[axis] as usize) + rest;
            if self.is(p) != Some(false) || wide > FAR || best.as_ref().is_some_and(|b| b.0 <= deep) {
                continue;
            }
            // (By the lip of one that ends there.)
            let (s, r) = if rib(p, -1, down) { (1, up) } else { (-1, down) };
            let high = self.rise(plus(p, z(s * (r.0 + 1))), out);
            best = Some((deep, Spot::Groove { high, share: wide / (wide + 2.0 * deep) }));
        }
        best.map(|b| b.1)
    }

    /// The hollow that the face of `mine` looking `dir` from air cell `at` is a side of, if it is one: something solid all four
    /// ways aside, and above or below it. (What stands in a box is in no hollow: the room's air comes down to it.)
    fn hollow(&self, at: At, dir: usize, mine: Option<u16>) -> Option<Spot> {
        let way = |a: usize, s: i64| -> At { std::array::from_fn(|k| if k == a { s } else { 0 }) };
        let here: [f64; 3] = std::array::from_fn(|a| self.planes.width(a, at[a] as usize));
        let aside = [(0, -1), (0, 1), (1, -1), (1, 1)];
        let mut far = [0.0; 4];
        let mut walls = [at; 4];
        for (k, (a, s)) in aside.into_iter().enumerate() {
            let r = self.run(at, way(a, s), f64::INFINITY, |_| true);
            if !r.2 {
                return None;
            }
            far[k] = r.1;
            walls[k][a] += s * r.0;
        }
        let own = |p: At| self.at(p).flatten() == mine;
        let bottom = || {
            let under = way(2, if dir == 5 { -1 } else { 1 });
            dir / 2 == 2 && aside.iter().all(|&(a, s)| self.run(at, way(a, s), f64::INFINITY, |p| own(plus(p, under))).2)
        };
        if !aside.iter().zip(walls).all(|(&(a, s), w)| own(plus(w, way(a, s)))) && !bottom() {
            return None;
        }
        let (down, up) = (self.run(at, way(2, -1), f64::INFINITY, |_| true), self.run(at, way(2, 1), f64::INFINITY, |_| true));
        // (As deep as the lowest of its walls stands.)
        let rest = |s: i64| aside.iter().zip(walls).map(|(&(a, t), w)| self.run(w, way(2, s), f64::INFINITY, |p| self.is(plus(p, way(a, t))) == Some(true)).1).fold(f64::INFINITY, f64::min);
        let (above, below) = (rest(1), rest(-1));
        // (What is over its mouth, further off than its walls go, does not shut it.)
        let opens = match (down.2, up.2) {
            (true, true) => match (up.1 > above + self.cell, down.1 > below + self.cell) {
                (true, false) => true,
                (false, true) => false,
                _ => return None,
            },
            (false, false) => return None,
            (floor, _) => floor,
        };
        let deep = if opens { down.1 + above } else { up.1 + below } + here[2];
        let (a, b) = (far[0] + here[0] + far[1], far[2] + here[1] + far[3]);
        Some(Spot::Hollow { size: a * b / (2.0 * (a + b)), high: deep, share: a * b / (a * b + 2.0 * deep * (a + b)), up: opens })
    }

    /// How far down what holds up the floor under `at` goes at its edges, where it has one: `runs` are how
    /// far the floor goes each way from there.
    fn sides(&self, at: At, runs: [[(i64, f64, bool); 2]; 2]) -> f64 {
        let (mut sum, mut n) = (0.0, 0);
        for (a, two) in runs.iter().enumerate() {
            for (s, r) in [-1, 1].into_iter().zip(two).filter(|(_, r)| !r.2) {
                let mut p = at;
                p[a] += s * r.0;
                p[2] -= 1;
                let mut out = p;
                out[a] += s;
                while p[2] >= 0 && self.is(p) == Some(true) && self.is(out) != Some(true) {
                    sum += self.planes.width(2, p[2] as usize);
                    (p[2], out[2]) = (p[2] - 1, out[2] - 1);
                }
                n += 1;
            }
        }
        sum / f64::from(n.max(1))
    }

    /// The share of what a face radiates that does not land on its own part again.
    fn open(&self, c: usize, mine: Option<u16>, dir: usize, sides: &[usize]) -> f64 {
        // Straight out, by one ring about 50° off it and by one that goes 75° off: what goes out
        // between two angles is the difference of their sines squared.
        let (axis, up) = (dir / 2, dir % 2 == 1);
        let at = self.planes.split(c);
        let from: [f64; 3] = std::array::from_fn(|k| if k != axis { self.planes.mid(k, at[k]) } else { self.planes.at[k][at[k] + usize::from(!up)] });
        let [nx, ny, _] = self.planes.n();
        let ray = |share: f64, a: f64, b: f64| {
            let mut way = [0.0; 3];
            (way[axis], way[sides[0]], way[sides[1]]) = (if up { 1.0 } else { -1.0 }, a, b);
            let mut free = share;
            self.planes.walk(at, from, way, |p, _, t| {
                if t - self.cell >= FAR {
                    return false;
                }
                match (self.whose)((p[2] * ny + p[1]) * nx + p[0]) {
                    None => true,
                    w => {
                        if w == mine {
                            free = 0.0;
                        }
                        false
                    }
                }
            });
            free
        };
        let mut free = ray(0.15, 0.0, 0.0);
        for (a, b) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            free += ray(0.59 / 8.0, a, b);
        }
        for (a, b) in [(4.0, 0.0), (-4.0, 0.0), (0.0, 4.0), (0.0, -4.0)] {
            free += ray(0.26 / 4.0, a, b);
        }
        free
    }
}

fn plus(a: At, b: At) -> At {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64, off: f64) {
        assert!((a - b).abs() <= off * b.abs(), "{a} is not {b}");
    }

    #[test]
    fn walls_and_gaps_are_cooled_as_the_books_say() {
        // Simplified for air: 1.42 (ΔT / L)^¼ upright, of which Churchill and Chu have a tenth less.
        near(Spot::Wall { high: 100.0 }.film(30.0), 0.9 * 1.42 * 300f64.dpowf(0.25), 0.03);
        // The air's flow round a block worked out in full (OpenFOAM), W/(m² K): size, sides, how much warmer,
        // and the bottom, the sides and the top.
        for (size, high, over, under, beside, on) in [(30.0, 30.0, 30.0, 4.14, 6.58, 1.93), (12.0, 50.0, 50.0, 6.79, 7.22, 1.99), (12.5, 50.0, 30.0, 5.92, 6.41, 1.95), (7.5, 120.0, 30.0, 7.31, 5.61, 1.75)] {
            near(Spot::Ceiling { size }.film(over), under, 0.05);
            near(Spot::Wall { high }.film(over), beside, 0.17);
            near(Spot::Floor { size, high }.film(over), on, 0.17);
        }
        // Far apart it is a wall by itself; very near, what fully developed flow gives, El / 24.
        near(Spot::Gap { wide: 100.0, path: 100.0, rises: 1.0 }.film(30.0), Spot::Wall { high: 100.0 }.film(30.0), 0.04);
        let el = LIFT * 30.0 * 0.002f64.powi(4) / 0.1;
        near(Spot::Gap { wide: 2.0, path: 100.0, rises: 1.0 }.film(30.0), el / 24.0 * K / 0.002, 0.02);
        // The best gap for the whole of a stack of plates is where El is 54 (Bar-Cohen).
        let whole = |s: f64| Spot::Gap { wide: s, path: 100.0, rises: 1.0 }.film(30.0) / s;
        let best = 1e3 * (54.0 * 0.1 / (LIFT * 30.0)).dpowf(0.25);
        assert!(whole(best) > whole(0.8 * best) && whole(best) > whole(1.25 * best));
    }

    #[test]
    fn a_fin_sees_its_neighbour_and_the_air_its_way_out() {
        // Fins 2 thick, 6 apart, 40 high and 30 long on a base, cells of 1 mm.
        let n = [40, 34, 46];
        let solid = |c: usize| {
            let (x, y, z) = (c % 40, (c / 40) % 34, c / (40 * 34));
            (2..32).contains(&y) && (2..36).contains(&x) && ((2..5).contains(&z) || ((5..45).contains(&z) && (x - 2) % 8 < 2))
        };
        let whose = |c: usize| solid(c).then_some(0);
        let planes = Planes::even(ploceus_geom::Vec3::ZERO, 1.0, n);
        let g = Cells { planes: &planes, cell: 1.0, whose: &whose };
        let at = |x: usize, y: usize, z: usize| (z * 34 + y) * 40 + x;
        assert!(solid(at(11, 17, 20)) && !solid(at(12, 17, 20)));
        let (spot, open) = g.look(at(12, 17, 20), 1, None);
        let Spot::Gap { wide, path, rises } = spot else { panic!("{spot:?}") };
        // (Shut below: a quarter of its 30 in, and then 40 up.)
        assert!(wide == 6.0 && (rises * path - 40.0).abs() < 1e-9 && (path - 47.5).abs() < 0.5, "{spot:?}");
        // (Worked out in full: 0.09.)
        assert!(open < 0.15, "{open}");
        // The outermost one looks out.
        let (spot, open) = g.look(at(1, 17, 20), 0, None);
        assert!(matches!(spot, Spot::Wall { high } if high > 40.0), "{spot:?}");
        assert!(open > 0.99);
        // Two parts as near as that: the same air between them, but one is seen by the other.
        let two = |c: usize| solid(c).then_some((c % 40 > 14) as u16);
        let (other, open) = Cells { planes: &planes, cell: 1.0, whose: &two }.look(at(12, 17, 20), 1, None);
        assert!(other == Spot::Gap { wide, path, rises } && open > 0.99, "{other:?} {open}");
        // Under the base.
        assert!(matches!(g.look(at(17, 17, 1), 4, None).0, Spot::Ceiling { size } if (size - 34.0 * 30.0 / 128.0).abs() < 0.5));
    }
}
