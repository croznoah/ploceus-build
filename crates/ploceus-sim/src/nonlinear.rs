//! Large bending and soft materials: how a part moves when it moves so far that its stiffness
//! changes on the way.
//!
//! ```text
//! let r: LargeResult = bend(&problem, &LargeOptions::default())?;
//! r.reached              // 1: it took the whole load; less: it gave way there
//! r.steps                // load against movement, on the way there
//! r.max_strain           // how far it is stretched at worst
//! ```
//!
//! The problem is the same [`FeaProblem`] as a static run. Everything is measured from the part as
//! made (total Lagrangian): stiff plastic as straight-line elastic in the strain that turning does
//! not change (St. Venant-Kirchhoff), rubbery ones as a compressible neo-Hookean solid. The load
//! goes on in steps, each found by Newton's method on the same quadratic tetrahedra as the static
//! solve; a step that does not settle is tried again half as long. Forces keep their direction,
//! pressure follows the surface. Faces can also be moved by a set way ([`Moved`]), as a snap hook's
//! nose is, and what force that takes is found.

use ploceus_geom::math::Math;
use crate::fea::{self, Face6, FeaError, FeaProblem, GAUSS4, Load, Model, Peak, Rests, QuadMesh, SupportKind, iso_gradients};
use crate::multigrid::{Element, Elements, System, upper_index};
use crate::sparse;
use crate::tetmesh::{P3, SizeGrid, norm};
use std::time::{Duration, Instant};

/// How the material takes strain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Law {
    /// As the problem's material says, however far it turns. For strains up to some 5%.
    Stiff,
    /// Rubbery (compressible neo-Hookean), by its small-strain modulus, MPa, and Poisson's ratio.
    Rubber { e: f64, nu: f64 },
}

/// A face moved by a set way, whatever force that takes.
#[derive(Clone, Debug)]
pub struct Moved {
    pub name: String,
    pub triangles: Vec<u32>,
    pub by: P3,
    /// Pushed evenly until the middle of it has gone that far along its own direction: free to turn
    /// and to slide across it. (Else held whole, as if gripped.)
    pub along_only: bool,
}

#[derive(Clone, Debug)]
pub struct LargeOptions {
    pub law: Law,
    pub moved: Vec<Moved>,
    /// Wall-clock budget. None: ten times the problem's.
    pub budget: Option<Duration>,
    /// The first step, of the whole load.
    pub first: f64,
    /// Also at which load it would go aside instead ([`LargeResult::aside`]), and no further than that.
    pub aside: bool,
    /// The whole load is so many times the problem's.
    pub times: f64,
}

impl Default for LargeOptions {
    fn default() -> Self {
        LargeOptions { law: Law::Stiff, moved: Vec::new(), budget: None, first: 0.25, aside: false, times: 1.0 }
    }
}

/// One moment on the way to the whole load.
#[derive(Clone, Debug)]
pub struct Step {
    /// How much of the load is on, 0..1.
    pub load: f64,
    /// The furthest any place has moved, mm.
    pub moved: f64,
    /// The most any place is stretched (0.02: 2%).
    pub strain: f64,
    /// What each moved face is pushed with, N, along the way it is moved.
    pub force: Vec<f64>,
    pub displacement: Vec<P3>,
    /// The most the material round each node is stretched.
    pub stretched: Vec<f64>,
}

#[derive(Clone, Debug)]
pub struct LargeResult {
    pub mesh: QuadMesh,
    /// From nothing to where it got, in order (the first: no load).
    pub steps: Vec<Step>,
    /// How much of the load it took: under 1, it gave way (folded or snapped through) there.
    pub reached: f64,
    /// At how much of the load it buckles, squeezed as it then is: where what it resists a small move with comes to nothing for
    /// one. (Or the last it was found in balance under, where it folds past that.) None: at none of it, or it was not asked for.
    pub aside: Option<f64>,
    /// And how much of what it resists the easiest way with was gone at the end (1: all of it).
    pub lost: f64,
    /// Time ran out there instead: what is on is found, the rest is not.
    pub cut: bool,
    pub displacement: Vec<P3>,
    /// At the end, per node: the true (Cauchy) stress, MPa, its von Mises size, and the most it is
    /// stretched.
    pub stress: Vec<[f64; 6]>,
    pub von_mises: Vec<f64>,
    pub strain: Vec<f64>,
    pub max_displacement: Peak,
    pub max_von_mises: Peak,
    pub max_strain: Peak,
    pub newton_steps: usize,
    pub time: Duration,
}

type M3 = [[f64; 3]; 3];

fn det(m: &M3) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

fn inverse(m: &M3, det: f64) -> M3 {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let (a, b, c, d) = ((j + 1) % 3, (j + 2) % 3, (i + 1) % 3, (i + 2) % 3);
            (m[a][c] * m[b][d] - m[a][d] * m[b][c]) / det
        })
    })
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Three points of a face, enough for a flat one.
const FACE3: [P3; 3] = [[2.0 / 3.0, 1.0 / 6.0, 1.0 / 6.0], [1.0 / 6.0, 2.0 / 3.0, 1.0 / 6.0], [1.0 / 6.0, 1.0 / 6.0, 2.0 / 3.0]];

/// A quadratic face's shapes at a point of it, and its two ways along: how each node counts in
/// them, and what they are.
#[allow(clippy::type_complexity)]
fn on_face(x: &[P3; 6], [a, b, c]: P3) -> ([f64; 6], ([f64; 6], P3), ([f64; 6], P3)) {
    let n = [a * (2.0 * a - 1.0), b * (2.0 * b - 1.0), c * (2.0 * c - 1.0), 4.0 * a * b, 4.0 * b * c, 4.0 * c * a];
    let ds = [1.0 - 4.0 * a, 4.0 * b - 1.0, 0.0, 4.0 * (a - b), 4.0 * c, -4.0 * c];
    let dt = [1.0 - 4.0 * a, 0.0, 4.0 * c - 1.0, -4.0 * b, 4.0 * b, 4.0 * (a - c)];
    let along = |d: &[f64; 6]| -> P3 { std::array::from_fn(|k| (0..6).map(|i| d[i] * x[i][k]).sum()) };
    (n, (ds, along(&ds)), (dt, along(&dt)))
}

const PAIRS: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (1, 2), (0, 2), (0, 1)];

/// How the material answers a gradient of deformation `f`: its stress (second Piola-Kirchhoff) and
/// how that changes with strain. None: it is turned inside out.
fn respond(law: Law, d: &[[f64; 6]; 6], f: &M3) -> Option<([f64; 6], [[f64; 6]; 6])> {
    let j = det(f);
    if !(j > 0.02) {
        return None;
    }
    let c: M3 = std::array::from_fn(|a| std::array::from_fn(|b| (0..3).map(|k| f[k][a] * f[k][b]).sum()));
    match law {
        Law::Stiff => {
            let e: [f64; 6] = std::array::from_fn(|k| {
                let (a, b) = PAIRS[k];
                if a == b { 0.5 * (c[a][a] - 1.0) } else { c[a][b] }
            });
            Some((std::array::from_fn(|i| (0..6).map(|k| d[i][k] * e[k]).sum()), *d))
        }
        Law::Rubber { e, nu } => {
            let (mu, la) = (e / (2.0 * (1.0 + nu)), e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu)));
            let ci = inverse(&c, j * j);
            let p = la * j.dln();
            let s = std::array::from_fn(|k| {
                let (a, b) = PAIRS[k];
                mu * ((a == b) as u8 as f64 - ci[a][b]) + p * ci[a][b]
            });
            let m = mu - p;
            let t = std::array::from_fn(|k| {
                std::array::from_fn(|l| {
                    let ((a, b), (g, h)) = (PAIRS[k], PAIRS[l]);
                    la * ci[a][b] * ci[g][h] + m * (ci[a][g] * ci[b][h] + ci[a][h] * ci[b][g])
                })
            });
            Some((s, t))
        }
    }
}

/// `to = k0 x0 + k1 x1 + ...`, in that order.
#[inline(always)]
fn six_times(to: &mut [f64], k: [f64; 6], x: [&[f64]; 6]) {
    let n = to.len();
    let [a, b, c, d, e, f] = x.map(|x| &x[..n]);
    for i in 0..n {
        to[i] = k[0] * a[i] + k[1] * b[i] + k[2] * c[i] + k[3] * d[i] + k[4] * e[i] + k[5] * f[i];
    }
}

/// What a part rests on takes its first bit softly, mm: a node that comes to touch then does not
/// turn the balance over at once.
const GIVE: f64 = 0.002;

struct Body<'a> {
    model: &'a Model,
    law: Law,
    /// Each element's shape gradients at its four points, and what volume each point stands for.
    points: Vec<[([P3; 10], f64); 4]>,
    pressure: Vec<(&'a Face6, f64)>,
    /// The element behind each, and which of its nodes the face's are.
    behind: Vec<(usize, [usize; 6])>,
    /// Which way each node that only rests on something goes into it.
    rests: std::collections::HashMap<u32, P3>,
}

/// What an element pushes its nodes with, and how that changes as they move.
struct Pushed {
    force: [P3; 10],
    stiff: Option<Box<[[f64; 9]; 55]>>,
}

impl Body<'_> {
    fn gradient(&self, e: usize, g: usize, u: &[f64]) -> M3 {
        let mut f = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for (&v, n) in self.model.mesh.tets[e].iter().zip(&self.points[e][g].0) {
            for i in 0..3 {
                for j in 0..3 {
                    f[i][j] += u[3 * v as usize + i] * n[j];
                }
            }
        }
        f
    }

    /// `carried`: the stress at each point the stiffness is to go by, if not what is there.
    fn element(&self, e: usize, u: &[f64], stiff: bool, carried: Option<&[[f64; 6]; 4]>) -> Option<Pushed> {
        let mut out = Pushed { force: [[0.0; 3]; 10], stiff: stiff.then(|| Box::new([[0.0; 9]; 55])) };
        for g in 0..4 {
            let (n, w) = &self.points[e][g];
            let f = self.gradient(e, g, u);
            let (s, d) = respond(self.law, &self.model.d, &f)?;
            let sm: M3 = [[s[0], s[5], s[4]], [s[5], s[1], s[3]], [s[4], s[3], s[2]]];
            // What each node sees: S grad N, turned.
            let sn: [P3; 10] = std::array::from_fn(|a| std::array::from_fn(|i| (0..3).map(|j| sm[i][j] * n[a][j]).sum()));
            for a in 0..10 {
                for i in 0..3 {
                    out.force[a][i] += w * (0..3).map(|j| f[i][j] * sn[a][j]).sum::<f64>();
                }
            }
            let Some(k) = &mut out.stiff else { continue };
            let sn = carried.map_or(sn, |c| {
                let s = &c[g];
                let sm: M3 = [[s[0], s[5], s[4]], [s[5], s[1], s[3]], [s[4], s[3], s[2]]];
                std::array::from_fn(|a| std::array::from_fn(|i| (0..3).map(|j| sm[i][j] * n[a][j]).sum()))
            });
            // Strain per move of each node, and the stress that makes: a row for each strain, by node
            // and way. (Whole rows at a time, their terms in order: many times faster than entry by
            // entry, and the same to the last bit.)
            let mut b = [[0.0f64; 30]; 6];
            for (row, &(p, q)) in b.iter_mut().zip(&PAIRS) {
                for a in 0..10 {
                    for i in 0..3 {
                        row[3 * a + i] = if p == q { f[i][p] * n[a][p] } else { f[i][p] * n[a][q] + f[i][q] * n[a][p] };
                    }
                }
            }
            let mut db = [[0.0f64; 30]; 6];
            for (row, d) in db.iter_mut().zip(&d) {
                six_times(row, *d, b.each_ref().map(|b| &b[..]));
                row.iter_mut().for_each(|x| *x *= w);
            }
            for a in 0..10 {
                let mut rows = [[0.0f64; 30]; 3];
                for (i, row) in rows.iter_mut().enumerate() {
                    six_times(&mut row[3 * a..], b.each_ref().map(|b| b[3 * a + i]), db.each_ref().map(|d| &d[3 * a..]));
                }
                for c in a..10 {
                    let to = &mut k[upper_index(10, a, c)];
                    let geo = w * (0..3).map(|j| sn[a][j] * n[c][j]).sum::<f64>();
                    for i in 0..3 {
                        for j in 0..3 {
                            to[3 * i + j] += rows[i][3 * c + j];
                        }
                        to[4 * i] += geo;
                    }
                }
            }
        }
        Some(out)
    }

    /// What pressure pushes each node with, as the surface lies now.
    fn press(&self, u: &[f64], out: &mut [f64], by: f64) {
        for (f, p) in &self.pressure {
            let x: [P3; 6] = f.v.map(|v| std::array::from_fn(|k| self.model.mesh.nodes[v as usize][k] + u[3 * v as usize + k]));
            for l in FACE3 {
                let (n, s, t) = on_face(&x, l);
                let normal = cross(s.1, t.1);
                for (i, &v) in f.v.iter().enumerate() {
                    (0..3).for_each(|k| out[3 * v as usize + k] -= by * p * n[i] * normal[k] / 6.0);
                }
            }
        }
    }

    /// How that push changes as the surface moves, onto the elements' stiffness (what of it is the
    /// same both ways, which over a closed surface is all).
    fn press_stiffness(&self, u: &[f64], by: f64, ks: &mut [Box<[[f64; 9]; 55]>]) {
        for (k, (f, p)) in self.pressure.iter().enumerate() {
            let x: [P3; 6] = f.v.map(|v| std::array::from_fn(|k| self.model.mesh.nodes[v as usize][k] + u[3 * v as usize + k]));
            let mut m = [[[0.0; 9]; 6]; 6];
            for l in FACE3 {
                let (n, (ds, s), (dt, t)) = on_face(&x, l);
                let turn = |v: P3| [0.0, -v[2], v[1], v[2], 0.0, -v[0], -v[1], v[0], 0.0];
                let (s, t) = (turn(s), turn(t));
                for i in 0..6 {
                    for j in 0..6 {
                        (0..9).for_each(|q| m[i][j][q] += by * p * n[i] / 6.0 * (dt[j] * s[q] - ds[j] * t[q]));
                    }
                }
            }
            let (e, at) = self.behind[k];
            for i in 0..6 {
                for j in 0..6 {
                    let (a, b) = (at[i], at[j]);
                    if a <= b {
                        let to = &mut ks[e][upper_index(10, a, b)];
                        for r in 0..3 {
                            (0..3).for_each(|c| to[3 * r + c] += 0.5 * (m[i][j][3 * r + c] + m[j][i][3 * c + r]));
                        }
                    }
                }
            }
        }
    }

    /// All elements at once: the pushes added up, and their stiffnesses. None: one is inside out.
    fn all(&self, u: &[f64], stiff: bool, carried: Option<&[[[f64; 6]; 4]]>) -> Option<(Vec<f64>, Vec<Box<[[f64; 9]; 55]>>)> {
        let mesh = &self.model.mesh;
        let parts = crate::pool::runs(mesh.tets.len(), 64, |e| self.element(e, u, stiff, carried.map(|c| &c[e])));
        let mut f = vec![0.0; u.len()];
        let mut ks = Vec::with_capacity(if stiff { parts.len() } else { 0 });
        for (t, p) in mesh.tets.iter().zip(parts) {
            let p = p?;
            for (&v, o) in t.iter().zip(&p.force) {
                (0..3).for_each(|k| f[3 * v as usize + k] += o[k]);
            }
            ks.extend(p.stiff);
        }
        // What only pushes back on what goes into it.
        for (v, s) in &self.model.springs {
            let v = *v as usize;
            let (n, x) = self.into(v, u);
            if x > 0.0 {
                let g = if x < 2.0 * GIVE { x * x / (4.0 * GIVE) } else { x - GIVE };
                (0..3).for_each(|i| f[3 * v + i] += g * (0..3).map(|j| s[3 * i + j] * n[j]).sum::<f64>());
            }
        }
        Some((f, ks))
    }

    /// The stress at each point after a move `dx` from `u`, going straight on from there.
    fn carry(&self, u: &[f64], dx: &[f64]) -> Vec<[[f64; 6]; 4]> {
        crate::pool::runs(self.points.len(), 128, |e| {
            std::array::from_fn(|g| {
                let f = self.gradient(e, g, u);
                let Some((s, d)) = respond(self.law, &self.model.d, &f) else { return [0.0; 6] };
                let mut by = [[0.0; 3]; 3];
                for (&v, n) in self.model.mesh.tets[e].iter().zip(&self.points[e][g].0) {
                    for i in 0..3 {
                        (0..3).for_each(|j| by[i][j] += dx[3 * v as usize + i] * n[j]);
                    }
                }
                let m = |a: usize, b: usize| (0..3).map(|k| f[k][a] * by[k][b]).sum::<f64>();
                let de = PAIRS.map(|(a, b)| if a == b { m(a, a) } else { m(a, b) + m(b, a) });
                std::array::from_fn(|i| s[i] + (0..6).map(|k| d[i][k] * de[k]).sum::<f64>())
            })
        })
    }

    /// Which way a node goes into what it rests on, and how far it is in.
    fn into(&self, v: usize, u: &[f64]) -> (P3, f64) {
        let n = self.rests.get(&(v as u32)).copied().unwrap_or([0.0; 3]);
        (n, (0..3).map(|k| u[3 * v + k] * n[k]).sum())
    }

    /// The nodes that press on what they rest on, each with how it holds a little further on.
    fn pressing(&self, u: &[f64]) -> Vec<(usize, [f64; 9])> {
        self.model.springs.iter().filter_map(|(v, s)| {
            let x = self.into(*v as usize, u).1;
            (x > 0.0).then(|| (*v as usize, s.map(|k| k * (x / (2.0 * GIVE)).clamp(1e-3, 1.0))))
        }).collect()
    }

    /// The nodes that press on what they rest on, each with what holds it.
    fn touching<'b>(&'b self, u: &'b [f64]) -> impl Iterator<Item = (usize, [f64; 9])> + 'b {
        self.model.springs.iter().map(|s| (s.0 as usize, s.1)).filter(|(v, _)| {
            let n = self.rests.get(&(*v as u32)).copied().unwrap_or([0.0; 3]);
            (0..3).map(|k| u[3 * v + k] * n[k]).sum::<f64>() > 0.0
        })
    }
}

/// What is known at the elements' points, at the nodes.
fn at_nodes(mesh: &QuadMesh, of: &[[f64; 4]]) -> Vec<f64> {
    let as_stress: Vec<[[f64; 6]; 4]> = of.iter().map(|s| s.map(|x| [x, 0.0, 0.0, 0.0, 0.0, 0.0])).collect();
    fea::recover(mesh, &as_stress).stress.iter().map(|s| s[0].max(0.0)).collect()
}

/// `y += K x` for elements' own stiffnesses.
fn times(mesh: &QuadMesh, ks: &[Box<[[f64; 9]; 55]>], x: &[f64], y: &mut [f64]) {
    for (t, k) in mesh.tets.iter().zip(ks) {
        if t.iter().all(|&v| x[3 * v as usize..3 * v as usize + 3] == [0.0; 3]) {
            continue;
        }
        for a in 0..10 {
            for b in a..10 {
                let (m, i, j) = (&k[upper_index(10, a, b)], 3 * t[a] as usize, 3 * t[b] as usize);
                for r in 0..3 {
                    for c in 0..3 {
                        y[i + r] += m[3 * r + c] * x[j + c];
                        if a != b {
                            y[j + c] += m[3 * r + c] * x[i + r];
                        }
                    }
                }
            }
        }
    }
}

/// How many times its loads a part of something soft goes aside or folds under, squeezed as it is by then.
#[derive(Clone, Copy, Debug)]
pub struct Aside {
    /// Or as far as it was looked, where it still stands.
    pub times: f64,
    /// By how much of itself that moved from a coarser mesh to this.
    pub change: f64,
    /// It was seen to: at `times` next to nothing is left of what it resists that with. (Else no step was found from there, which may
    /// be for a sharp corner that turns inside out, and at least that much it stands.)
    pub seen: bool,
}

/// Elements the two meshes are to have on which it is looked for. (A block of rubber 45 wide and 30 high: 3289 N with 990, 3240 with
/// 3029 and 3068 with 7508, where its sharp foot stops it sooner.)
const LOOKED: [usize; 2] = [1500, 4500];
/// By how much of itself those three differ: what is said of one mesh alone.
const APART: f64 = 0.07;
/// How near each other the loads are to be, of the higher, between which it goes aside.
const NEAR: f64 = 0.06;
/// From so much gone on, it was that which stopped it.
const ALL_BUT: f64 = 0.95;

/// Linear buckling ([`crate::buckling`]) takes the part as made and as stiff as made, which is right while it is squeezed by a
/// hundredth or two. Rubber as high as it is wide is a tenth shorter and wider by the time it could go aside, and as much stiffer:
/// the linear factor is half of what it is. So it is followed to there, up to `most` times its loads.
pub fn goes_aside(problem: &FeaProblem, law: Law, most: f64, budget: Duration) -> Result<Aside, FeaError> {
    let start = Instant::now();
    let mut found: Option<Aside> = None;
    let mut was = 0;
    for tets in LOOKED {
        let mut p = problem.clone();
        (p.options.size, p.options.initial_tets, p.options.adaptive) = (None, tets, false);
        let r = bend(&p, &LargeOptions { law, aside: true, times: most, first: 0.05, budget: Some(budget.saturating_sub(start.elapsed())), ..Default::default() })?;
        if r.cut {
            return Err(FeaError::OutOfTime { stage: "following how it is squeezed".into(), budget, used: None });
        }
        let times = most * r.aside.unwrap_or(1.0);
        found = Some(Aside { times, change: found.map_or(f64::INFINITY, |f| (f.times - times).abs() / times.max(1e-300)), seen: r.aside.is_some() && r.lost >= ALL_BUT });
        // (Nor does as good as the same mesh once more say how far off either is: walls so thin that they set how small all are.)
        let same = std::mem::replace(&mut was, r.mesh.tets.len()) * 3 > 2 * r.mesh.tets.len();
        found = found.map(|f| if same && f.change.is_finite() { Aside { change: f.change.max(APART), ..f } } else { f });
        // (Grooves and small rounds ask for so many that the next mesh would be the same one: this one is fine enough.)
        if r.mesh.tets.len() > 2 * LOOKED[1] {
            found = found.map(|f| Aside { change: if f.change.is_finite() { f.change } else { APART }, ..f });
            break;
        }
    }
    Ok(found.expect("two meshes"))
}

/// How a part bends, however far. See the module docs.
pub fn bend(problem: &FeaProblem, opts: &LargeOptions) -> Result<LargeResult, FeaError> {
    let start = Instant::now();
    let budget = opts.budget.unwrap_or(problem.options.budget * 10);
    let deadline = start + budget;
    let (lo, hi) = fea::bbox(&problem.vertices);
    let volume = crate::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs();
    let h0 = problem.options.size.unwrap_or_else(|| fea::auto_size(volume, problem.options.initial_tets));
    let longest = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
    let size = SizeGrid::uniform(lo, hi, h0, ((longest / (h0 * 0.5)).ceil() as usize).clamp(4, 96));
    let mut p = problem.clone();
    // (Solved some twenty times over, and quadratic elements a few times as long as they are thick
    // bend as well: a thin part would come out in ten times as many as asked for.)
    p.options.walls = 3.0;
    let still = p.loads.is_empty();
    if still {
        p.loads.push(Load::Gravity { g: [0.0; 3] });
    }
    for m in opts.moved.iter().filter(|m| !m.along_only) {
        p.supports.push(fea::Support { name: m.name.clone(), triangles: m.triangles.clone(), kind: SupportKind::Fixed });
    }
    let (model, _) = fea::build_model(&p, &size, Some(deadline), p.options.max_tets)?;
    let mesh = &model.mesh;
    let (n, held) = (mesh.nodes.len(), problem.supports.len());
    let dim = 3 * n;
    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        eprintln!("    bend: {} tets of {h0:.2} mm for {} asked, {n} nodes, {} faces, at {:?}", mesh.tets.len(), problem.options.initial_tets, problem.triangles.len(), start.elapsed());
    }
    // An element next to flat is nothing of the part, but turns inside out at a touch (or lies so from
    // the start), as if the part gave way: left out, where others hold all its nodes.
    let flat = crate::pool::runs(mesh.tets.len(), 2048, |e| mesh.tamed(e) < 1.0);
    let mut held_by_others = vec![false; if flat.contains(&true) { n } else { 0 }];
    if !held_by_others.is_empty() {
        mesh.tets.iter().zip(&flat).filter(|x| !*x.1).for_each(|(t, _)| t.iter().for_each(|&v| held_by_others[v as usize] = true));
    }
    let points = crate::pool::runs(mesh.tets.len(), 128, |e| {
        if flat[e] && mesh.tets[e].iter().all(|&v| held_by_others[v as usize]) {
            return [([[0.0; 3]; 10], 0.0); 4];
        }
        let x: [P3; 10] = std::array::from_fn(|a| mesh.nodes[mesh.tets[e][a] as usize]);
        let scale = mesh.scale_of(e) * mesh.printed.as_ref().map_or(1.0, |p| p.mean_stiffness(e));
        GAUSS4.map(|l| {
            let (g, det) = iso_gradients(&x, l);
            (g, det / 24.0 * scale)
        })
    });
    let mut pressure = Vec::new();
    for l in &problem.loads {
        if let Load::Pressure { triangles, pressure: p, .. } = l {
            pressure.extend(mesh.boundary.iter().filter(|f| triangles.contains(&f.source_tri)).map(|f| (f, opts.times * p)));
        }
    }
    let behind = {
        let mut of: std::collections::HashMap<u32, usize> = Default::default();
        // (By the middle of its first side and its third corner.)
        let near: std::collections::HashMap<[u32; 2], usize> = pressure.iter().enumerate().map(|(k, (f, _))| ([f.v[3], f.v[2]], k)).collect();
        if !near.is_empty() {
            for (e, t) in mesh.tets.iter().enumerate() {
                for &m in &t[4..] {
                    for &c in &t[..4] {
                        if let Some(&k) = near.get(&[m, c]) && pressure[k].0.v.iter().all(|v| t.contains(v)) {
                            of.insert(k as u32, e);
                        }
                    }
                }
            }
        }
        (0..pressure.len()).map(|k| {
            let e = of[&(k as u32)];
            (e, pressure[k].0.v.map(|v| mesh.tets[e].iter().position(|t| *t == v).expect("the face is the element's")))
        }).collect()
    };
    let body = Body { model: &model, law: opts.law, points, pressure, behind, rests: Rests::of(&model, &p).0.into_iter().map(|(v, n, _)| (v, n)).collect() };
    if body.all(&vec![0.0; dim], false, None).is_none() {
        return Err(FeaError::Mesh(crate::tetmesh::MeshError::NotConforming { volume_error: 0.0, missing: 1 }));
    }
    // The loads that keep their direction: all of them, less pressure as the part lies unloaded.
    let mut dead: Vec<f64> = model.f_full.iter().map(|f| opts.times * f).collect();
    body.press(&vec![0.0; dim], &mut dead, -1.0);
    // Where the moved faces' nodes go. (A node held and moved is held.)
    let mut set = vec![0.0; dim];
    let mut handles: Vec<Vec<usize>> = Vec::new();
    let mut gripped = 0..;
    // Those pushed evenly instead: how much of 1 N each node gets (which is how it counts in how
    // far the middle has gone too), and how far that is to be.
    let mut even: Vec<(Vec<f64>, f64)> = Vec::new();
    let mut place: Vec<Result<usize, usize>> = Vec::new();
    for m in &opts.moved {
        if m.along_only {
            let far = norm(m.by).max(1e-12);
            let mut c = vec![0.0; dim];
            let mut all = 0.0;
            for f in mesh.boundary.iter().filter(|f| m.triangles.contains(&f.source_tri)) {
                let a = fea::face_area_normal(f, &mesh.nodes).0 / 3.0;
                all += 3.0 * a;
                f.v[3..].iter().for_each(|&v| (0..3).for_each(|k| c[3 * v as usize + k] += a * m.by[k] / far));
            }
            if all <= 0.0 {
                return Err(FeaError::EmptySet { name: m.name.clone() });
            }
            c.iter_mut().for_each(|x| *x /= all);
            crate::modal::sparse_project(&model.proj, &mut c);
            place.push(Err(even.len()));
            even.push((c, far));
            continue;
        }
        let k: usize = gripped.next().expect("endless");
        place.push(Ok(k));
        let own: Vec<usize> = (0..n).filter(|&v| {
            let dirs = &model.node_dirs[v];
            // (One held against it as well stays.)
            dirs.iter().any(|d| d.0 == held + k) && dirs.iter().all(|d| d.0 >= held || (0..3).map(|i| d.1[i] * m.by[i]).sum::<f64>().abs() < 1e-9 * norm(m.by))
        }).collect();
        for &v in &own {
            (0..3).for_each(|i| set[3 * v + i] = m.by[i]);
        }
        handles.push(own);
    }
    let kin = crate::multigrid::Kin::default();
    let elements = |ks: &[Box<[[f64; 9]; 55]>], u: &[f64], touching: &[(usize, [f64; 9])]| {
        let mut sprung: std::collections::HashMap<u32, [f64; 9]> = touching.iter().map(|(v, s)| (*v as u32, *s)).collect();
        let mut at: std::collections::HashMap<u32, Vec<(usize, [f64; 9])>> = Default::default();
        for (e, t) in mesh.tets.iter().enumerate() {
            if sprung.is_empty() {
                break;
            }
            for (k, v) in t.iter().enumerate().skip(4) {
                if let Some(s) = sprung.remove(v) {
                    at.entry(e as u32).or_default().push((k, s));
                }
            }
        }
        // (Where the nodes are now: that is what turns it as a whole.)
        let now: Vec<P3> = mesh.nodes.iter().zip(u.chunks_exact(3)).map(|(p, u)| std::array::from_fn(|k| p[k] + u[k])).collect();
        System::new(
            &Elements {
                nodes: n,
                tets: &mesh.tets,
                blocks: &|e| {
                    let mut quadratic = *ks[e];
                    for (k, s) in at.get(&(e as u32)).into_iter().flatten() {
                        let b = &mut quadratic[upper_index(10, *k, *k)];
                        (0..9).for_each(|t| b[t] += s[t]);
                    }
                    Element { quadratic, linear: [[0.0; 9]; 10], curved: true }
                },
                free: &model.proj,
                at: &now,
                worth: if mesh.through.is_empty() { crate::multigrid::worth::AGAIN } else { crate::multigrid::worth::LAYER },
                kin: Some(&kin),
                last: &[],
                changes: false,
            },
            model.threads,
        )
    };
    // What is out of balance at a load, over the directions that are free.
    let outside = |load: f64, u: &[f64]| {
        let mut f: Vec<f64> = dead.iter().map(|x| load * x).collect();
        body.press(u, &mut f, load);
        f
    };
    // What the evenly pushed ones are pushed with, N.
    let mut pushes = vec![0.0; even.len()];
    // How all of it goes with 1 N of each.
    let mut each = vec![vec![0.0; dim]; even.len()];
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let mut u = vec![0.0; dim];
    let mut load = 0.0;
    let mut step = opts.first.clamp(0.01, 1.0);
    let mut done = vec![Step { load: 0.0, moved: 0.0, strain: 0.0, force: vec![0.0; opts.moved.len()], displacement: vec![[0.0; 3]; n], stretched: vec![0.0; n] }];
    let mut newton = 0;
    // The tangent where it stands. (Made when a step starts from there: one that starts from a
    // guess makes its own.)
    let tangent = |u: &[f64], load: f64| {
        let mut ks = body.all(u, true, None).expect("it was there before").1;
        if load > 0.0 {
            body.press_stiffness(u, load, &mut ks);
        }
        ks
    };
    let out_of_time = |load: f64| FeaError::OutOfTime { stage: format!("with {:.0}% of the load on", 100.0 * load), budget, used: None };
    // What rests on something touches nowhere yet when nothing has moved: found first with all as
    // stiff as it is there. (That is as far off for twice the load, so it also says how much of it
    // the first step may take.)
    let mut ahead: Option<(f64, Vec<f64>)> = None;
    if !body.rests.is_empty() && even.is_empty() && set.iter().all(|x| *x == 0.0) {
        let mut push = outside(1.0, &u);
        crate::modal::sparse_project(&model.proj, &mut push);
        let ks = tangent(&u, 0.0);
        let mut on: Vec<(usize, [f64; 9])> = model.springs.iter().map(|s| (s.0 as usize, s.1)).collect();
        for _ in 0..5 {
            let mut x = vec![0.0; dim];
            let rep = elements(&ks, &u, &on).solve(&push, &mut x, &sparse::CgOptions { tol: 1e-2, max_iter: 600, deadline: Some(deadline), threads: model.threads }, false);
            if rep.timed_out {
                return Err(out_of_time(0.0));
            }
            if !rep.converged {
                break;
            }
            let next: Vec<(usize, [f64; 9])> = body.touching(&x).collect();
            let same = next.len() == on.len() && next.iter().zip(&on).all(|(a, b)| a.0 == b.0);
            on = next;
            ahead = Some((1.0, x));
            if same {
                break;
            }
        }
        if let Some((_, x)) = &ahead {
            let small: Vec<f64> = x.iter().map(|v| 1e-3 * v).collect();
            let strain = 1e3 * body.strains(&small).iter().flatten().copied().fold(0.0, f64::max);
            step = step.min(0.04 / strain.max(1e-9)).max(0.01);
        }
    }
    // Where it was before the last step.
    let mut before: Option<(f64, Vec<f64>, Vec<f64>)> = None;
    let mut cut = false;
    // How stiff it is as made; and of that, how much is gone for the way it gives most easily, at the step before.
    let made = if opts.aside { tangent(&u, 0.0) } else { Vec::new() };
    let (mut gone, mut aside) = (0.0, None);
    // A load at which more than all was gone, and how much.
    let mut over: Option<(f64, f64)> = None;
    while load < 1.0 - 1e-9 {
        // (A step takes about as long as the one before.)
        if load > 0.0 && Instant::now() > deadline {
            cut = true;
            break;
        }
        let to = (load + step).min(1.0);
        let mut at = u.clone();
        let mut with = pushes.clone();
        // It goes on about as it went: a start nearer the answer than where it is now.
        let mut guessed = false;
        let guess = match (&before, &ahead) {
            (Some((l, b, w)), _) => {
                let k = (to - load) / (load - l);
                Some((u.iter().zip(b).map(|(u, b)| u + k * (u - b)).collect::<Vec<f64>>(), pushes.iter().zip(w).map(|(p, w)| p + k * (p - w)).collect::<Vec<f64>>()))
            }
            (None, Some((l, x))) if load == 0.0 => Some((x.iter().map(|x| to / l * x).collect(), with.clone())),
            _ => None,
        };
        if let Some((a, w)) = guess.filter(|g| body.all(&g.0, false, None).is_some()) {
            (at, with, guessed) = (a, w, true);
        }
        let mut ks = if guessed { Vec::new() } else { tangent(&u, load) };
        let mut settled = None;
        // A thin part's stiffness goes by the stress in it; that of a step just taken, which stretches
        // it a little, is far off. So the stress goes its own way from step to step (Magisano et al.
        // 2017, "How to improve efficiency and robustness of the Newton method"): the answer is
        // the same, in fewer steps and longer ones.
        let mut carried: Option<Vec<[[f64; 6]; 4]>> = None;
        let mut last = f64::INFINITY;
        // The moved faces go first, everything else with them as stiff as it is now.
        let mut jump: Vec<f64> = if guessed { vec![0.0; dim] } else { set.iter().map(|s| (to - load) * s).collect() };
        let jumps = jump.iter().any(|x| *x != 0.0);
        for round in 0..14 {
            if Instant::now() > deadline {
                cut = true;
                break;
            }
            let (inside, _) = body.all(&at, false, None).expect("checked before it was taken");
            let mut push = outside(to, &at);
            for ((c, _), f) in even.iter().zip(&with) {
                push.iter_mut().zip(c).for_each(|(p, c)| *p += f * c);
            }
            let short: Vec<f64> = even.iter().map(|(c, far)| to * far - dot(c, &at)).collect();
            let there = short.iter().zip(&even).all(|(s, e)| s.abs() < 1e-5 * e.1);
            let mut r: Vec<f64> = push.iter().zip(&inside).map(|(p, i)| p - i).collect();
            // (Of what holds it all: the loads, or what the held faces are pushed with.)
            let mut free = r.clone();
            crate::modal::sparse_project(&model.proj, &mut free);
            let size = push.iter().map(|x| x * x).sum::<f64>().sqrt().max(r.iter().map(|x| x * x).sum::<f64>().sqrt());
            let off = if size > 0.0 { free.iter().map(|x| x * x).sum::<f64>().sqrt() / size } else { 0.0 };
            let moving = round == 0 && jumps;
            if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                eprintln!("    bend: load {to:.4} round {round}: off by {off:.2e} at {:?}", start.elapsed());
            }
            if off < if to < 1.0 { 1e-3 } else { 3e-4 } && there && !moving {
                settled = Some(round);
                break;
            }
            if round > 6 && off > 0.9 * last && off > 1e-2 {
                break;
            }
            last = off;
            if round > 0 || guessed {
                let Some((_, k)) = body.all(&at, true, carried.as_deref()) else { break };
                ks = k;
            }
            if round > 0 || guessed || load == 0.0 {
                body.press_stiffness(&at, to, &mut ks);
            }
            if moving {
                let mut kx = vec![0.0; dim];
                times(mesh, &ks, &jump, &mut kx);
                r.iter_mut().zip(&kx).for_each(|(r, k)| *r -= k);
            }
            crate::modal::sparse_project(&model.proj, &mut r);
            let sys = elements(&ks, &at, &body.pressing(&at));
            let mut dx = vec![0.0; dim];
            newton += 1;
            let how = sparse::CgOptions { tol: (0.1 * off).clamp(1e-6, 1e-3), max_iter: 600, deadline: Some(deadline), threads: model.threads };
            let mut rep = sparse::CgReport { iterations: 0, rel_residual: 0.0, converged: true, timed_out: false };
            // How much more the even pushes take: each one's own answer, by as much as brings all of
            // them where they are to be.
            // (As near as the step itself: whether it is in balance is looked at after. And from what
            // it was the last time, which is much the same.)
            // (All of them at once: they go through the same equations side by side.)
            let asked: Vec<(&[f64], std::sync::Mutex<&mut Vec<f64>>)> = std::iter::once((&r[..], &mut dx)).filter(|(r, _)| r.iter().any(|x| *x != 0.0)).chain(even.iter().map(|e| &e.0[..]).zip(&mut each)).map(|(b, x)| (b, std::sync::Mutex::new(x))).collect();
            let own = asked.len() > even.len();
            let reps = crate::pool::map(asked.len(), |k| sys.solve(asked[k].0, asked[k].1.lock().expect("each once").as_mut_slice(), &how, false));
            for (k, one) in reps.into_iter().enumerate() {
                if k == 0 && own {
                    rep = one;
                } else {
                    rep.converged &= one.converged;
                    rep.timed_out |= one.timed_out;
                }
            }
            if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                eprintln!("    bend: solved {rep:?}");
            }
            if rep.timed_out {
                cut = true;
                break;
            }
            if !rep.converged {
                break;
            }
            if moving {
                dx.iter_mut().zip(&jump).for_each(|(d, j)| *d += j);
                jump.fill(0.0);
            }
            if !even.is_empty() {
                let m = even.len();
                let mut a: Vec<Vec<f64>> = (0..m).map(|i| (0..m).map(|j| dot(&even[i].0, &each[j])).chain([short[i] - dot(&even[i].0, &dx)]).collect()).collect();
                for i in 0..m {
                    let p = a[i].clone();
                    for (_, row) in a.iter_mut().enumerate().filter(|(r, _)| *r != i) {
                        let f = row[i] / p[i];
                        row.iter_mut().zip(&p).for_each(|(x, y)| *x -= f * y);
                    }
                }
                for i in 0..m {
                    let more = a[i][m] / a[i][i];
                    if !more.is_finite() {
                        rep.converged = false;
                        break;
                    }
                    with[i] += more;
                    dx.iter_mut().zip(&each[i]).for_each(|(d, x)| *d += more * x);
                }
                if !rep.converged {
                    break;
                }
            }
            // (Turned inside out on the way: too long a step.)
            let next: Vec<f64> = at.iter().zip(&dx).map(|(a, d)| a + d).collect();
            if body.all(&next, false, None).is_none() {
                break;
            }
            carried = Some(body.carry(&at, &dx));
            at = next;
        }
        if cut && settled.is_none() {
            if load == 0.0 {
                // (What it has: how far it would go if it stayed as stiff as it starts.)
                let far = ahead.as_ref().map(|a| a.1.chunks(3).map(|x| norm([x[0], x[1], x[2]])).fold(0.0, f64::max));
                return Err(match far {
                    Some(mm) => FeaError::OutOfTime { stage: format!("before it could follow how it turns; were it as stiff all the way as at first, it would move {mm:.1} mm"), budget, used: None },
                    None => out_of_time(load),
                });
            }
            break;
        }
        let Some(rounds) = settled else {
            step *= 0.5;
            // (Where it goes aside, by how far it has come: steps by the whole of what is looked at left it a tenth too low where that
            // is ten times as much, and another the stronger what it is made of.)
            let least = if opts.aside { (load / 64.0).clamp(1.0 / 2048.0, 1.0 / 128.0) } else { 1.0 / 128.0 };
            if step < least {
                break;
            }
            // (Not on as it went, then: it is folding.)
            before = None;
            continue;
        };
        before = Some((load, std::mem::replace(&mut u, at), std::mem::replace(&mut pushes, with)));
        load = to;
        let (inside, _) = body.all(&u, false, None).expect("it is in balance");
        let strains = body.strains(&u);
        let strain = strains.iter().flatten().copied().fold(0.0, f64::max);
        let displacement: Vec<P3> = u.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let force = place
            .iter()
            .zip(&opts.moved)
            .map(|(k, m)| match k {
                Err(k) => pushes[*k],
                Ok(k) => {
                    let l = norm(m.by).max(1e-12);
                    handles[*k].iter().map(|&v| (0..3).map(|k| (inside[3 * v + k] - load * dead[3 * v + k]) * m.by[k] / l).sum::<f64>()).sum()
                }
            })
            .collect();
        if opts.aside {
            // (K0 - K now) x = m K0 x: at m = 1 it resists x with nothing. With small moves only this is linear buckling, m the
            // share of the load that buckles it; here the shape is the one it has by then, and so is its stiffness. (That a block
            // of rubber as high as two thirds of its width goes aside at 15% of its modulus is what the linear sum says: it is a
            // third shorter before it can.)
            let mut lost = tangent(&u, load);
            lost.iter_mut().zip(&made).for_each(|(k, m)| k.iter_mut().flatten().zip(m.iter().flatten()).for_each(|(k, m)| *k = m - *k));
            let sys = elements(&made, &vec![0.0; dim], &body.pressing(&u));
            let presses = |x: &[f64], y: &mut [f64]| {
                y.fill(0.0);
                times(mesh, &lost, x, y);
                crate::modal::sparse_project(&model.proj, y);
            };
            let solve = |b: &[f64], x: &mut [f64]| sys.solve(b, x, &sparse::CgOptions { tol: 1e-7, max_iter: 2000, deadline: Some(deadline), threads: model.threads }, false);
            let it = crate::buckling::Pressed { presses: &presses, solve: &solve, holds: &|x, y| sys.mul(x, y), free: &model.proj, stands: &|_, _| None, quick: None };
            let found = crate::buckling::lowest(&it, &u, &crate::buckling::BucklingOptions { modes: 1, tolerance: 1e-2, max_steps: 400, ..Default::default() }, deadline).map_err(|e| e.with(budget))?;
            if !found.converged {
                return Err(FeaError::OutOfTime { stage: "looking for how it goes aside (the steps did not settle)".into(), budget, used: None });
            }
            let now = found.factors.first().map_or(0.0, |f| 1.0 / f);
            if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                eprintln!("    bend: at {load:.4} {now:.4} of its stiffness is gone for the way it gives most easily, {} steps, stretched {strain:.3}", found.steps);
            }
            // (Between two steps it is taken to go evenly, so they are to be near each other: one step went from 2.4 times the loads
            // with nine tenths gone to 4.7 with more than all.)
            let goes = |from: f64, gone: f64, to: f64, now: f64| from + (to - from) * (1.0 - gone) / (now - gone);
            if now >= 1.0 {
                let (from, back) = before.take().map_or((0.0, None), |b| (b.0, Some((b.1, b.2))));
                match back.filter(|_| load - from > NEAR * load) {
                    Some(b) => {
                        over = Some((load, now));
                        step = 0.5 * (load - from);
                        (load, (u, pushes)) = (from, b);
                        continue;
                    }
                    None => aside = Some(goes(from, gone, load, now)),
                }
            } else if let Some((to, past)) = over {
                step = 0.5 * (to - load);
                if to - load <= NEAR * to {
                    aside = Some(goes(load, now, to, past));
                }
            }
            gone = if aside.is_some() { now.max(over.map_or(0.0, |o| o.1)) } else { now };
        }
        done.push(Step { load, moved: displacement.iter().map(|d| norm(*d)).fold(0.0, f64::max), strain, force, displacement, stretched: at_nodes(mesh, &strains) });
        if aside.is_some() {
            break;
        }
        if over.is_some() {
            continue;
        }
        if rounds <= 4 {
            step *= 1.6;
        } else if rounds >= 8 {
            step *= 0.6;
        }
    }
    // (Where no step from there settles it gives way at the next: it has all but gone aside, or folds.)
    let folds = opts.aside && !cut && aside.is_none() && load < 1.0 - 1e-9;
    if folds {
        aside = Some(load);
    }
    // Per node, by the volume of the elements round it.
    let strains = body.strains(&u);
    let es: Vec<[[f64; 6]; 4]> = crate::pool::runs(mesh.tets.len(), 128, |e| {
        std::array::from_fn(|g| {
            let f = body.gradient(e, g, &u);
            let (s, _) = respond(opts.law, &model.d, &f).expect("it is in balance");
            let (s, j) = ([[s[0], s[5], s[4]], [s[5], s[1], s[3]], [s[4], s[3], s[2]]], det(&f));
            let scale = mesh.scale_of(e);
            PAIRS.map(|(a, b)| scale * (0..3).map(|p| (0..3).map(|q| f[a][p] * s[p][q] * f[b][q]).sum::<f64>()).sum::<f64>() / j)
        })
    });
    let stress = fea::recover(mesh, &es).stress;
    let von_mises: Vec<f64> = stress.iter().map(fea::von_mises).collect();
    let strain = at_nodes(mesh, &strains);
    let displacement: Vec<P3> = u.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let peak = |v: &dyn Fn(usize) -> f64| {
        let i = (0..n).max_by(|&a, &b| v(a).total_cmp(&v(b))).unwrap_or(0);
        Peak { value: v(i), at: mesh.nodes[i] }
    };
    let (max_displacement, max_von_mises, max_strain) = (peak(&|i| norm(displacement[i])), peak(&|i| von_mises[i]), peak(&|i| strain[i]));
    Ok(LargeResult { steps: done, reached: load, aside, lost: gone, cut, displacement, stress, von_mises, strain, max_displacement, max_von_mises, max_strain, newton_steps: newton, time: start.elapsed(), mesh: model.mesh })
}

impl Body<'_> {
    /// The most each element is stretched, at its four points. (One made softer for being next to flat
    /// gives way by as much more, which is none of the part's.)
    fn strains(&self, u: &[f64]) -> Vec<[f64; 4]> {
        crate::pool::runs(self.points.len(), 128, |e| {
            let soft = self.model.mesh.tamed(e);
            std::array::from_fn(|g| {
                let f = self.gradient(e, g, u);
                let c: [f64; 9] = std::array::from_fn(|k| (0..3).map(|i| f[i][k / 3] * f[i][k % 3]).sum());
                (fea::sym_eigen(3, &c).0[2].max(0.0).sqrt() - 1.0) * soft
            })
        })
    }
}
