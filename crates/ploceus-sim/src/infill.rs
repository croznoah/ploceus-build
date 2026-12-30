//! What a printed part is inside: solid walls and skins round a sparse infill.
//!
//! A slicer prints `walls` lines round the sides, a few solid layers on tops and bottoms, and
//! fills the rest to a fraction of its volume. The infill's cells are far smaller than a part, so
//! to the stress solver it is a softer solid: [`infill_stiffness`] times the plastic's own. The
//! walls are thinner than the elements (0.9 mm against a few), and where they are is what makes a
//! part stiff in bending, so an element is not given their mean: 64 points in it are each wall or
//! infill, and its stiffness is the integral over them. The mesh, and with it the time a solve
//! takes, stays that of the solid part; an element that is all wall is the solid part's exactly.
//!
//! Stress is told as the plastic of the walls has it: the strain there times the solid stiffness.
//! Infill is judged by the same: it gives way where solid plastic strained as much would, which takes it
//! to lose as much of its strength as of its stiffness. (CalculiX, with walls and infill as two materials,
//! has the same strain in it: an arm of 14 by 8 mm on a plate, at 15%, strains the infill behind the
//! plate's wall three times as much as its own walls. What gyroid takes was not compared with
//! measurements.) That its cells buckle, or a thin top over a wide cell dents, is not modelled.

use crate::fea::{QuadMesh, shape_values};
use crate::tetmesh::P3;
use ploceus_geom::math::Math;
use std::sync::LazyLock;

/// How stiff infill of density `d` (0..1) is, as a fraction of the plastic it is made of: gyroid,
/// which is nearly the same in all directions. Fitted within 1.2% to finite elements over the whole range and
/// checked by compression tests: Bean, Lopez-Anido & Vel, "Numerical Modeling and Experimental
/// Investigation of Effective Elastic Properties of the 3D Printed Gyroid Infill", Appl. Sci. 12
/// (2022) 2180, eq. 12. (15% infill: 6%. Lines and grids are stiffer along their lines and
/// softer across.)
pub fn infill_stiffness(d: f64) -> f64 {
    let d = d.clamp(0.0, 1.0);
    d - (1.0 - d).dpowf(0.77) * d.dpowf(1.2)
}

/// A round bore of radius `ri` in a wall out to `ro`, of which the inner and the outer `wall` mm
/// are solid and what is between is `k` as stiff: the hoop stress at the bore and how far the bore
/// grows under a pressure, over those of the same wall solid. (Lamé's solution in each layer, the
/// layers moving and pushing as one where they meet.)
pub fn bore(ri: f64, ro: f64, wall: f64, k: f64, nu: f64, sphere: bool) -> (f64, f64) {
    let (a, across, m) = if sphere { (1.0 / (1.0 - 2.0 * nu), 2.0 / (1.0 + nu), 2) } else { (1.0 / (1.0 - nu), 1.0 / (1.0 + nu), 1) };
    let round = 1.0 / (1.0 + nu);
    // With `u = A r + B / r^m` in each layer, from a layer's inner side out.
    let of = |k: f64| {
        let out = |mut u: f64, mut s: f64| {
            for (r, to, e) in [(ri, ri + wall, 1.0), (ri + wall, ro - wall, k), (ro - wall, ro, 1.0)] {
                let grows = (s / e + across * u / r) / (a + across);
                let turns = (u / r - grows) * (r / to).powi(m + 1);
                (u, s) = ((grows + turns) * to, e * (a * grows - across * turns));
            }
            s
        };
        // The bore moves so that nothing pushes on the outside.
        let (still, moved) = (out(0.0, -1.0), out(1.0, 0.0));
        let u = -still / moved;
        let grows = (-1.0 + across * u / ri) / (a + across);
        (a * grows + round * (u / ri - grows), u)
    };
    let (it, solid) = (of(k), of(1.0));
    (it.0 / solid.0, it.1 / solid.1)
}

/// How well infill of density `d` in a plastic that conducts `k` W/(m·K) conducts: the most a mix
/// of it and still air can and be the same in all directions (Hashin & Shtrikman, J. Appl. Phys.
/// 33 (1962) 3125), which walls that run through everywhere, like gyroid's, come near. (PLA's
/// 0.13 at 15%: 0.038.)
pub fn infill_conductivity(d: f64, k: f64) -> f64 {
    const AIR: f64 = 0.026;
    let d = d.clamp(0.0, 1.0);
    if k <= AIR || d >= 1.0 {
        return k;
    }
    k + (1.0 - d) / (1.0 / (AIR - k) + d / (3.0 * k))
}

/// The least stiffness infill is given: a part with none still has equations to solve.
const LEAST: f64 = 2e-3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Core {
    /// The infill's stiffness, of the solid plastic's.
    pub stiff: f64,
    /// The infill's density, 0..1.
    pub fill: f64,
    /// The way the layers stack.
    pub up: P3,
    /// How thick the walls round the sides are, and the solid layers on tops and bottoms (faces
    /// within 45 degrees of level), mm.
    pub sides: f64,
    pub flats: f64,
}

impl Core {
    /// `None`: it prints solid.
    pub fn new(fill: f64, up: P3, sides: f64, flats: f64) -> Option<Core> {
        (fill < 0.999).then(|| Core { stiff: infill_stiffness(fill).max(LEAST), fill: fill.max(0.0), up, sides, flats })
    }

    /// How thick the solid plastic is under a face that looks along `n` (a unit vector).
    pub fn wall(&self, n: P3) -> f64 {
        if (n[0] * self.up[0] + n[1] * self.up[1] + n[2] * self.up[2]).abs() >= std::f64::consts::FRAC_1_SQRT_2 { self.flats } else { self.sides }
    }
}

/// Which of each element's [`POINTS`] are in the walls.
#[derive(Clone, Debug)]
pub struct Printed {
    pub core: Core,
    pub walls: Vec<u64>,
}

impl Printed {
    /// Element `e`'s mean weight and stiffness, of the solid's.
    pub(crate) fn weight(&self, e: usize) -> f64 {
        self.mean(e, self.core.fill)
    }
    pub(crate) fn mean_stiffness(&self, e: usize) -> f64 {
        self.mean(e, self.core.stiff)
    }
    fn mean(&self, e: usize, inside: f64) -> f64 {
        inside + (1.0 - inside) * self.walls[e].count_ones() as f64 / 64.0
    }
}

/// The middles of the 64 equal pieces a tetrahedron cut in four along each side falls into, and
/// what a piece's own size adds to the mean of `L_p L_q` over it.
struct Points {
    at: [[f64; 4]; 64],
    within: [f64; 10],
}

/// `p <= q` of four, in order.
const PAIRS: [(usize, usize); 10] = [(0, 0), (0, 1), (0, 2), (0, 3), (1, 1), (1, 2), (1, 3), (2, 2), (2, 3), (3, 3)];

fn whole(p: usize, q: usize) -> f64 {
    if p == q { 0.1 } else { 0.05 }
}

static POINTS: LazyLock<Points> = LazyLock::new(|| {
    let mut at = Vec::with_capacity(64);
    let mut add = |v: [[usize; 3]; 4]| {
        let m: [f64; 3] = std::array::from_fn(|k| v.iter().map(|p| p[k] as f64).sum::<f64>() / 16.0);
        at.push([1.0 - m[0] - m[1] - m[2], m[0], m[1], m[2]]);
    };
    for i in 0..4 {
        for j in 0..4 - i {
            for k in 0..4 - i - j {
                let p = |a: usize, b: usize, c: usize| [i + a, j + b, k + c];
                add([p(0, 0, 0), p(1, 0, 0), p(0, 1, 0), p(0, 0, 1)]);
                if i + j + k < 3 {
                    // The octahedron between, in four.
                    let (a, b) = (p(1, 0, 0), p(0, 1, 1));
                    for (c, d) in [(p(0, 1, 0), p(1, 1, 0)), (p(1, 1, 0), p(1, 0, 1)), (p(1, 0, 1), p(0, 0, 1)), (p(0, 0, 1), p(0, 1, 0))] {
                        add([a, b, c, d]);
                    }
                }
                if i + j + k < 2 {
                    add([p(1, 1, 0), p(1, 0, 1), p(0, 1, 1), p(1, 1, 1)]);
                }
            }
        }
    }
    let at: [[f64; 4]; 64] = at.try_into().expect("64 pieces");
    let within = PAIRS.map(|(p, q)| whole(p, q) - at.iter().map(|l| l[p] * l[q]).sum::<f64>() / 64.0);
    Points { at, within }
});

/// The mean over an element of its stiffness (of the solid's) times `L_p L_q`, `p <= q`.
pub(crate) fn moments(walls: u64, stiff: f64) -> [f64; 10] {
    let t = &*POINTS;
    let mut m = [0.0; 10];
    let mut left = walls;
    while left != 0 {
        let l = &t.at[left.trailing_zeros() as usize];
        left &= left - 1;
        for (m, &(p, q)) in m.iter_mut().zip(&PAIRS) {
            *m += l[p] * l[q];
        }
    }
    let n = walls.count_ones() as f64;
    std::array::from_fn(|k| stiff * whole(PAIRS[k].0, PAIRS[k].1) + (1.0 - stiff) * (m[k] + n * t.within[k]) / 64.0)
}

/// The points of an element in its walls, each with its share of the volume.
pub(crate) fn wall_points(walls: u64) -> impl Iterator<Item = ([f64; 4], f64)> {
    (0..64).filter(move |i| walls >> i & 1 == 1).map(|i| (POINTS.at[i], 1.0 / 64.0))
}

struct Facet {
    p: [P3; 3],
    n: P3,
    wall: f64,
    /// The box of all that is so near it.
    lo: P3,
    hi: P3,
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The outside of a mesh in flat pieces.
fn facets(mesh: &QuadMesh, core: &Core) -> Vec<Facet> {
    let mut facets = Vec::with_capacity(mesh.boundary.len() * 2);
    for f in &mesh.boundary {
        let v = f.v.map(|i| mesh.nodes[i as usize]);
        let bent = [(3, 0, 1), (4, 1, 2), (5, 2, 0)].iter().any(|&(m, a, b)| {
            let off: P3 = std::array::from_fn(|k| v[m][k] - 0.5 * (v[a][k] + v[b][k]));
            dot(off, off) > 1e-6
        });
        let mut add = |a: P3, b: P3, c: P3| {
            let (u, w) = (sub(b, a), sub(c, a));
            let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            let l = dot(n, n).sqrt();
            if l > 1e-12 {
                let n = n.map(|x| x / l);
                let wall = core.wall(n);
                // (A little more, so that rounding never puts a point outside it that is near.)
                let more = wall * (1.0 + 1e-9) + 1e-9;
                let (lo, hi) = (std::array::from_fn(|k| a[k].min(b[k]).min(c[k]) - more), std::array::from_fn(|k| a[k].max(b[k]).max(c[k]) + more));
                facets.push(Facet { p: [a, b, c], n, wall, lo, hi });
            }
        };
        if bent {
            add(v[0], v[3], v[5]);
            add(v[3], v[1], v[4]);
            add(v[5], v[4], v[2]);
            add(v[3], v[4], v[5]);
        } else {
            add(v[0], v[1], v[2]);
        }
    }
    facets
}

/// Which of each element's points are within a wall's thickness of the part's outside. `None` when
/// all are: a part this thin prints solid.
pub(crate) fn printed(mesh: &QuadMesh, core: &Core) -> Option<Printed> {
    let facets = facets(mesh, core);
    // A grid of cells, each with the facets a point in it may be near.
    let reach = core.sides.max(core.flats);
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &mesh.nodes {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let size = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
    let cell = (1.5 * reach).max(size / 80.0).max(1e-9);
    let n: [usize; 3] = std::array::from_fn(|k| ((hi[k] - lo[k]) / cell) as usize + 1);
    let index = |x: f64, k: usize| (((x - lo[k]) / cell).max(0.0) as usize).min(n[k] - 1);
    let mut cells: Vec<Vec<u32>> = vec![Vec::new(); n[0] * n[1] * n[2]];
    for (i, f) in facets.iter().enumerate() {
        let end = |k: usize, far: bool| {
            let x = f.p.iter().map(|p| p[k]);
            if far { index(x.fold(f64::NEG_INFINITY, f64::max) + f.wall, k) } else { index(x.fold(f64::INFINITY, f64::min) - f.wall, k) }
        };
        for x in end(0, false)..=end(0, true) {
            for y in end(1, false)..=end(1, true) {
                for z in end(2, false)..=end(2, true) {
                    cells[(x * n[1] + y) * n[2] + z].push(i as u32);
                }
            }
        }
    }
    let shapes = POINTS.at.map(shape_values);
    let walls = crate::pool::runs(mesh.tets.len(), 128, |e| {
        let x: [P3; 10] = std::array::from_fn(|a| mesh.nodes[mesh.tets[e][a] as usize]);
        let curved = mesh.curved.get(e) == Some(&true);
        let near = |p: P3, f: &Facet, wall: f64| {
            if dot(sub(p, f.p[0]), f.n).abs() > wall {
                return false;
            }
            let d = sub(p, crate::tetmesh::closest_on_tri(p, f.p[0], f.p[1], f.p[2]));
            dot(d, d) <= wall * wall
        };
        let mut at = [[0.0; 64]; 3];
        for i in 0..64 {
            for k in 0..3 {
                at[k][i] = if curved { (0..10).map(|a| shapes[i][a] * x[a][k]).sum() } else { (0..4).map(|a| POINTS.at[i][a] * x[a][k]).sum() };
            }
        }
        // Whose wall may reach one of them: those whose box meets theirs, and whose plane is no
        // farther from their middle than the farthest of them and a wall.
        let (a, b): (P3, P3) = (at.map(|x| x.iter().fold(f64::INFINITY, |m, v| m.min(*v))), at.map(|x| x.iter().fold(f64::NEG_INFINITY, |m, v| m.max(*v))));
        let mid: P3 = std::array::from_fn(|k| 0.5 * (a[k] + b[k]));
        let round = (0..64).map(|i| (0..3).map(|k| (at[k][i] - mid[k]).powi(2)).sum::<f64>()).fold(0.0, f64::max).sqrt() * (1.0 + 1e-9) + 1e-9;
        thread_local! {
            /// Which facets this element has looked at.
            static SEEN: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let mut some: Vec<u32> = Vec::new();
        SEEN.with_borrow_mut(|seen| {
            seen.clear();
            seen.resize(facets.len().div_ceil(32), 0);
            for i in index(a[0], 0)..=index(b[0], 0) {
                for j in index(a[1], 1)..=index(b[1], 1) {
                    for k in index(a[2], 2)..=index(b[2], 2) {
                        for &i in &cells[(i * n[1] + j) * n[2] + k] {
                            let (word, bit) = (&mut seen[i as usize / 32], 1 << (i % 32));
                            let f = &facets[i as usize];
                            if *word & bit != 0 || (0..3).any(|k| f.lo[k] > b[k] || f.hi[k] < a[k]) {
                                continue;
                            }
                            *word |= bit;
                            if dot(sub(mid, f.p[0]), f.n).abs() <= f.wall + round {
                                some.push(i);
                            }
                        }
                    }
                }
            }
        });
        let mut mask = 0u64;
        for &f in &some {
            let f = &facets[f as usize];
            let mut left = 0u64;
            for i in 0..64 {
                let d = (at[0][i] - f.p[0][0]) * f.n[0] + (at[1][i] - f.p[0][1]) * f.n[1] + (at[2][i] - f.p[0][2]) * f.n[2];
                left |= ((d.abs() <= f.wall) as u64) << i;
            }
            left &= !mask;
            while left != 0 {
                let i = left.trailing_zeros() as usize;
                left &= left - 1;
                let p = [at[0][i], at[1][i], at[2][i]];
                mask |= (((0..3).all(|k| p[k] >= f.lo[k] && p[k] <= f.hi[k]) && near(p, f, f.wall)) as u64) << i;
            }
            if mask == u64::MAX {
                break;
            }
        }
        mask
    });
    (!walls.iter().all(|&w| w == u64::MAX)).then_some(Printed { core: *core, walls })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_fill_the_tetrahedron() {
        for (k, m) in moments(u64::MAX, 0.3).iter().enumerate() {
            assert!((m - whole(PAIRS[k].0, PAIRS[k].1)).abs() < 1e-14);
        }
        for (k, m) in moments(0, 0.3).iter().enumerate() {
            assert!((m - 0.3 * whole(PAIRS[k].0, PAIRS[k].1)).abs() < 1e-14);
        }
        for l in &POINTS.at {
            assert!(l.iter().all(|x| *x > 0.0) && (l.iter().sum::<f64>() - 1.0).abs() < 1e-14);
        }
        // Half of one corner's side of it: more of that corner's `L`.
        let near: u64 = (0..64).filter(|&i| POINTS.at[i][0] > 0.5).map(|i| 1 << i).sum();
        assert_eq!(near.count_ones(), 8);
    }

    /// Which points are in the walls, against every point asked of every facet.
    #[test]
    fn points_in_the_walls_are_those_near_a_facet() {
        let (mesh, ..) = crate::fea::tests::bar();
        for (sides, flats, up) in [(0.9, 0.6, [0.0, 0.0, 1.0]), (1.7, 0.2, [0.0, 0.6, 0.8]), (0.3, 1.4, [1.0, 0.0, 0.0])] {
            let core = Core { stiff: 0.1, fill: 0.2, up, sides, flats };
            let got = printed(&mesh, &core).expect("not all of it is wall").walls;
            let facets = facets(&mesh, &core);
            let mut some = 0;
            for (e, t) in mesh.tets.iter().enumerate() {
                let x = t.map(|i| mesh.nodes[i as usize]);
                for (i, l) in POINTS.at.iter().enumerate() {
                    let p: P3 = std::array::from_fn(|k| if mesh.curved[e] { (0..10).map(|a| shape_values(*l)[a] * x[a][k]).sum() } else { (0..4).map(|a| l[a] * x[a][k]).sum() });
                    let near = facets.iter().any(|f| {
                        let c = crate::tetmesh::closest_on_tri(p, f.p[0], f.p[1], f.p[2]);
                        (0..3).map(|k| (p[k] - c[k]).powi(2)).sum::<f64>() <= f.wall * f.wall
                    });
                    some += near as usize;
                    assert_eq!(got[e] >> i & 1 == 1, near, "element {e} point {i}");
                }
            }
            assert!(some > 1000 && some < 64 * mesh.tets.len() - 1000);
        }
    }

    #[test]
    fn infill_by_the_paper() {
        assert!((infill_stiffness(1.0) - 1.0).abs() < 1e-12 && infill_stiffness(0.0) == 0.0);
        // Its Table 1 (tests, of a solid print's 2300 MPa): 145 at 22%, 490 at 47%, 520 at 51%.
        for (d, e) in [(0.22, 145.0), (0.47, 490.0), (0.51, 520.0)] {
            assert!((infill_stiffness(d) - e / 2300.0).abs() < 0.03, "{d}");
        }
        assert!((infill_stiffness(0.15) - 0.059).abs() < 1e-3);
    }
}
