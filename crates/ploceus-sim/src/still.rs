//! How well a surface is cooled by still air that nothing blows on: warmed air rises along it, and
//! between two walls close together it is held back by both.
//!
//! ```text
//! let s = Spot::Gap { wide: 6.7, path: 110.0, rises: 1.0 };
//! s.film(40.0)     // 5 W/(m² K), where a wall by itself has 7
//! ```
//!
//! An open wall, floor or ceiling goes by the usual formulas for laminar air (Incropera, Principles
//! of Heat and Mass Transfer, ch. 9); a gap between two walls by Bar-Cohen and Rohsenow's fit
//! to Elenbaas's measurements, which gives the wall by itself when it is wide.

use ploceus_geom::math::Math;

/// What is round one piece of surface, lengths in mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    /// Upright, this high.
    Wall { high: f64 },
    /// Facing up: its area over its edge's length.
    Floor { size: f64 },
    /// Facing down.
    Ceiling { size: f64 },
    /// Another wall is this far off across from it, and air goes this long a way between them.
    /// `rises`: how much of that is driven by its rising, 1 for a gap that stands upright.
    Gap { wide: f64, path: f64, rises: f64 },
}

/// Air at about 50 °C: W/(m K), and `g β / (ν α)`, 1/(m³ K).
const K: f64 = 0.027;
const LIFT: f64 = 6.5e7;

impl Spot {
    /// W/(m² K) by the air, for a surface so many degrees warmer (or cooler) than it.
    pub fn film(&self, over: f64) -> f64 {
        let over = over.abs().max(0.5);
        // (Of a size `mm`: `c` times the fourth root of its Rayleigh number.)
        let plate = |c: f64, mm: f64| {
            let l = mm.max(5.0) * 1e-3;
            c * (LIFT * over * l.powi(3)).dpowf(0.25) * K / l
        };
        match *self {
            Spot::Wall { high } => plate(0.59, high),
            Spot::Floor { size } => plate(0.54, size),
            Spot::Ceiling { size } => plate(0.27, size),
            Spot::Gap { wide, path, rises } => {
                let (s, l) = (wide * 1e-3, path.max(wide).max(5.0) * 1e-3);
                let el = (rises * LIFT * over * s.powi(4) / l).max(1e-9);
                K / s / (576.0 / (el * el) + 2.873 / el.sqrt()).sqrt()
            }
        }
    }
}

/// Walls further apart than this do not feel each other, and what is this far off is not seen as
/// a wall for radiation, mm.
pub const FAR: f64 = 50.0;

/// A grid of cells, some of them solid, with z up.
///
/// What lies across from a surface is as warm as it when both are of one part (fins), so that they
/// warm the same air and radiate at each other to no end. Another part there is taken to be about
/// as warm as the air: it shares the air of an upright gap, and takes what is radiated at it.
pub struct Cells<'a> {
    pub n: [usize; 3],
    /// mm.
    pub cell: f64,
    /// Whose a cell is; `None`: air.
    pub whose: &'a (dyn Fn(usize) -> Option<u16> + Sync),
}

type At = [i64; 3];

impl Cells<'_> {
    /// `None` outside of the grid.
    fn at(&self, p: At) -> Option<Option<u16>> {
        let [x, y, z] = self.n.map(|n| n as i64);
        ((0..x).contains(&p[0]) && (0..y).contains(&p[1]) && (0..z).contains(&p[2])).then(|| (self.whose)(((p[2] * y + p[1]) * x + p[0]) as usize))
    }
    fn is(&self, p: At) -> Option<bool> {
        self.at(p).map(|w| w.is_some())
    }

    /// From air cell `from` along `way` as long as `goes`: how many cells, and whether something
    /// solid is what ended it.
    fn run(&self, from: At, way: At, most: i64, goes: impl Fn(At) -> bool) -> (i64, bool) {
        let mut p = from;
        for k in 0..most {
            p = plus(p, way);
            match self.is(p) {
                Some(true) => return (k, true),
                None => return (k, false),
                Some(false) if !goes(p) => return (k, false),
                _ => {}
            }
        }
        (most, false)
    }

    /// What is round the face between air cell `c` and the solid one behind it, `dir` (0 to 5: −x,
    /// x, −y, y, −z, z) being where it looks; and how much of what it radiates gets away.
    pub fn look(&self, c: usize, dir: usize) -> (Spot, f64) {
        let [nx, ny, _] = self.n;
        let at = [(c % nx) as i64, ((c / nx) % ny) as i64, (c / (nx * ny)) as i64];
        let axis = dir / 2;
        let along = |a: usize, s: i64| -> At { std::array::from_fn(|k| if k == a { s } else { 0 }) };
        let out = along(axis, if dir % 2 == 1 { 1 } else { -1 });
        let most = (FAR / self.cell).ceil() as i64;
        let mm = |cells: i64| cells as f64 * self.cell;
        let behind = |p: At| self.is(plus(p, out.map(|x| -x))) == Some(true);
        let mine = self.at(plus(at, out.map(|x| -x))).flatten();
        let (across, wall) = self.run(at, out, most, |_| true);
        let own = wall && self.at(plus(at, out.map(|x| x * (across + 1)))).flatten() == mine;
        let far = 4 * most.max(1) + self.n.iter().sum::<usize>() as i64;
        // (Along one of its own directions, both ways: how far, and whether shut there.)
        let both = |a: usize, goes: &dyn Fn(At) -> bool| [self.run(at, along(a, -1), far, goes), self.run(at, along(a, 1), far, goes)];
        let long = |r: [(i64, bool); 2]| mm(r[0].0 + r[1].0 + 1);
        let sides: Vec<usize> = (0..3).filter(|&a| a != axis).collect();
        let between = |p: At| {
            let mut q = p;
            (0..=across).for_each(|_| q = plus(q, out));
            behind(p) || self.is(q) == Some(true)
        };
        // The nearest way out of a gap to its sides.
        let aside = |r: [(i64, bool); 2]| r.iter().filter(|r| !r.1).map(|r| mm(r.0)).fold(f64::INFINITY, f64::min);
        let spot = if axis == 2 {
            let (x, y) = (both(0, &behind), both(1, &behind));
            if own {
                // A flat gap: the air has nowhere to rise to.
                let path = aside(both(0, &between)).min(aside(both(1, &between)));
                Spot::Gap { wide: mm(across + 1), path: if path.is_finite() { 2.0 * path + self.cell } else { 20.0 * FAR }, rises: 0.1 }
            } else {
                let (a, b) = (long(x), long(y));
                // (The floor between two walls has the air that these have.)
                let shut = [x, y].iter().zip([a, b]).filter(|(r, l)| r[0].1 && r[1].1 && *l < FAR).map(|r| r.1).fold(f64::INFINITY, f64::min);
                let size = a * b / (2.0 * (a + b));
                match (shut.is_finite(), dir == 5) {
                    (true, up) => Spot::Gap { wide: shut, path: a.max(b).max(FAR), rises: if up { 1.0 } else { 0.1 } },
                    (_, true) => Spot::Floor { size },
                    (_, false) => Spot::Ceiling { size },
                }
            }
        } else if wall {
            let up = both(2, &between);
            let side = sides.iter().copied().find(|&a| a != 2).expect("one of x and y");
            let beside = aside(both(side, &between));
            let (path, rises) = match (up[0].1, up[1].1) {
                (false, false) => (long(up), 1.0),
                // Shut below or above: the air comes in, or goes, by the sides.
                (true, true) => (long(up) + 2.0 * beside, 0.3),
                _ => (long(up) + beside, 1.0),
            };
            // (Shut all round, what goes up in the middle has to come down there too.)
            Spot::Gap { wide: mm(across + 1), path: if path.is_finite() { path } else { 4.0 * long(up) }, rises }
        } else {
            Spot::Wall { high: long(both(2, &behind)) }
        };
        (spot, self.open(at, mine, axis, out, &sides, most))
    }

    /// The share of what a face radiates that does not land on its own part again.
    fn open(&self, at: At, mine: Option<u16>, axis: usize, out: At, sides: &[usize], most: i64) -> f64 {
        // Straight out, by one ring about 50° off it and by one that goes 75° off: what goes out
        // between two angles is the difference of their sines squared.
        let mut free = 0.0;
        let way = |a: i64, b: i64| -> At { std::array::from_fn(|k| if k == axis { 0 } else if k == sides[0] { a } else { b }) };
        let mut ray = |share: f64, side: At, times: i64| {
            let mut p = at;
            for _ in 0..most {
                for _ in 0..times {
                    p = plus(p, side);
                    match self.at(p) {
                        Some(w) if w == mine => return,
                        None | Some(Some(_)) => { free += share; return }
                        _ => {}
                    }
                }
                p = plus(p, out);
                match self.at(p) {
                    Some(w) if w == mine => return,
                    None | Some(Some(_)) => { free += share; return }
                    _ => {}
                }
            }
            free += share;
        };
        ray(0.15, [0; 3], 0);
        for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            ray(0.59 / 8.0, way(a, b), 1);
        }
        for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            ray(0.26 / 4.0, way(a, b), 4);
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
        // Simplified for air: 1.42 (ΔT / L)^¼ upright, 1.32 facing up, 0.59 (more lately 0.66) down.
        near(Spot::Wall { high: 100.0 }.film(30.0), 1.42 * 300f64.dpowf(0.25), 0.03);
        near(Spot::Floor { size: 25.0 }.film(30.0), 1.32 * 1200f64.dpowf(0.25), 0.03);
        near(Spot::Ceiling { size: 25.0 }.film(30.0), 0.66 * 1200f64.dpowf(0.25), 0.03);
        // Far apart it is a wall by itself; very near, what fully developed flow gives, El / 24.
        near(Spot::Gap { wide: 100.0, path: 100.0, rises: 1.0 }.film(30.0), Spot::Wall { high: 100.0 }.film(30.0), 0.02);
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
        let g = Cells { n, cell: 1.0, whose: &whose };
        let at = |x: usize, y: usize, z: usize| (z * 34 + y) * 40 + x;
        assert!(solid(at(11, 17, 20)) && !solid(at(12, 17, 20)));
        let (spot, open) = g.look(at(12, 17, 20), 1);
        let Spot::Gap { wide, path, rises } = spot else { panic!("{spot:?}") };
        assert!(wide == 6.0 && rises == 1.0 && (path - 54.0).abs() < 2.0, "{spot:?}");
        // (Worked out in full: 0.09.)
        assert!(open < 0.15, "{open}");
        // The outermost one looks out.
        let (spot, open) = g.look(at(1, 17, 20), 0);
        assert!(matches!(spot, Spot::Wall { high } if high > 40.0), "{spot:?}");
        assert!(open > 0.99);
        // Two parts as near as that: the same air between them, but one is seen by the other.
        let two = |c: usize| solid(c).then_some((c % 40 > 14) as u16);
        let (other, open) = Cells { n, cell: 1.0, whose: &two }.look(at(12, 17, 20), 1);
        assert!(other == Spot::Gap { wide, path, rises } && open > 0.99, "{other:?} {open}");
        // Under the base.
        assert!(matches!(g.look(at(17, 17, 1), 4).0, Spot::Ceiling { size } if (size - 34.0 * 30.0 / 128.0).abs() < 0.5));
    }
}
