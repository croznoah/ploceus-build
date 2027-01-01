//! How several parts move about each other, roughly: each is taken as a row of stiff slices along
//! its longest side, each free to move and turn, held to the next by the part's own stiffness and
//! to the other parts by the joints between them.
//!
//! The preconditioner of [`crate::multigrid`] knows each part well but has every joint tied to the
//! ground: how a welded frame sways, all its parts going along, takes it hundreds of steps to find.
//! With this added to it those come out at once.

use crate::fea;
use crate::multigrid::{Each, LANES, System};
use crate::sparse::cholesky;
use crate::tetmesh::P3;
use std::sync::Mutex;

/// Six ways to go for each slice: along x, y and z, and round them.
const WAYS: usize = 6;
/// Slices this many apart have no element in common, nor a neighbour that has one with both: an
/// element reaches from one slice to the next, and each of its nodes goes with two.
const APART: usize = 5;
/// A part has at most this many slices, all of them together about this many.
const MOST: usize = 24;
const ALL: usize = 96;
/// So many nodes are done at a time.
const PIECE: usize = 4096;

#[inline]
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(crate) struct Spine {
    /// Per node: the first of the two slices it goes along with, and how much with each.
    of: Vec<(u32, [f64; 2])>,
    middle: Vec<P3>,
    /// Each slice's place in its part's row.
    place: Vec<u32>,
    /// How far out a slice's turning is measured, so that turning weighs as much as moving.
    arm: Vec<f64>,
    proj: Vec<[f64; 9]>,
    /// The parts' own stiffness between the slices (with nothing of the joints in it).
    own: Vec<f64>,
    factor: Vec<f64>,
}

impl Spine {
    /// `parts`: each one's nodes and elements, one after another in `nodes`; `system`: their
    /// equations, with nothing joined yet.
    pub fn new(parts: &[(&[P3], &[[u32; 10]])], proj: &[[f64; 9]], nodes: &[P3], system: &System) -> Spine {
        let mut s = Spine { of: Vec::new(), middle: Vec::new(), place: Vec::new(), arm: Vec::new(), proj: proj.to_vec(), own: Vec::new(), factor: Vec::new() };
        let most = (ALL / parts.len().max(1)).clamp(2, MOST);
        for (nodes, tets) in parts {
            let (lo, hi) = fea::bbox(nodes);
            let side: P3 = std::array::from_fn(|k| hi[k] - lo[k]);
            let k = (0..3).max_by(|&a, &b| side[a].total_cmp(&side[b])).expect("three sides");
            let deep = (0..3).filter(|&j| j != k).map(|j| side[j]).fold(0.0, f64::max).max(1e-9);
            // (An element reaches no further than from one slice to the next.)
            let reach = tets.iter().map(|t| {
                let (a, b) = t[..4].iter().map(|&v| nodes[v as usize][k]).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
                b - a
            }).fold(0.0, f64::max);
            let gap = (0.75 * deep).max(1.05 * reach).max(side[k] / most as f64);
            let gaps = ((side[k] / gap) as usize).max(1);
            let gap = side[k].max(1e-9) / gaps as f64;
            let first = s.middle.len() as u32;
            for g in 0..=gaps {
                s.middle.push(std::array::from_fn(|j| if j == k { lo[k] + g as f64 * gap } else { 0.5 * (lo[j] + hi[j]) }));
                s.place.push(g as u32);
                s.arm.push(0.5 * deep.max(gap));
            }
            s.of.extend(nodes.iter().map(|p| {
                let t = ((p[k] - lo[k]) / gap).clamp(0.0, gaps as f64);
                let g = (t as usize).min(gaps - 1);
                (first + g as u32, [1.0 - (t - g as f64), t - g as f64])
            }));
        }
        s.own = s.own(nodes, system);
        s
    }

    #[inline]
    fn size(&self) -> usize {
        WAYS * self.middle.len()
    }

    /// `x` as far as node `v` is free to go that way.
    #[inline]
    fn free(&self, v: usize, x: P3) -> P3 {
        let m = &self.proj[v];
        std::array::from_fn(|r| m[3 * r] * x[0] + m[3 * r + 1] * x[1] + m[3 * r + 2] * x[2])
    }

    /// How a node at `p` goes along with slice `s` going each of its ways.
    #[inline]
    fn ways(&self, p: P3, s: usize, much: f64) -> [P3; WAYS] {
        let d: P3 = std::array::from_fn(|k| (p[k] - self.middle[s][k]) / self.arm[s] * much);
        [[much, 0.0, 0.0], [0.0, much, 0.0], [0.0, 0.0, much], [0.0, -d[2], d[1]], [d[2], 0.0, -d[0]], [-d[1], d[0], 0.0]]
    }

    /// The same for both of its slices, only where it is free to go.
    #[inline]
    fn node(&self, nodes: &[P3], v: usize) -> [(usize, [P3; WAYS]); 2] {
        let (first, much) = self.of[v];
        [0, 1].map(|k| (first as usize + k, self.ways(nodes[v], first as usize + k, much[k]).map(|x| self.free(v, x))))
    }

    /// Adds what the spring `s` makes between the slices of some nodes held to each other with
    /// these shares.
    fn add(&self, to: &mut [f64], nodes: &[P3], held: &[(u32, f64)], s: &[f64; 9]) {
        let n = self.size();
        // (Slice by slice, each with all its ways.)
        let mut row: Vec<(usize, [P3; WAYS])> = Vec::with_capacity(8);
        for &(v, share) in held {
            for (slice, ways) in self.node(nodes, v as usize) {
                let ways = ways.map(|x| x.map(|x| share * x));
                match row.iter_mut().find(|r| r.0 == slice) {
                    Some(r) => (0..WAYS).for_each(|w| (0..3).for_each(|k| r.1[w][k] += ways[w][k])),
                    None => row.push((slice, ways)),
                }
            }
        }
        for (i, a) in &row {
            let f: [P3; WAYS] = a.map(|a| std::array::from_fn(|r| s[r] * a[0] + s[3 + r] * a[1] + s[6 + r] * a[2]));
            for (j, b) in &row {
                for (w, f) in f.iter().enumerate() {
                    let to = &mut to[(WAYS * i + w) * n + WAYS * j..][..WAYS];
                    (0..WAYS).for_each(|k| to[k] += f[0] * b[k][0] + f[1] * b[k][1] + f[2] * b[k][2]);
                }
            }
        }
    }

    /// The parts' own stiffness between the slices.
    fn own(&self, nodes: &[P3], system: &System) -> Vec<f64> {
        let n = self.size();
        // Each slice's nodes, and which of a node's two it is.
        let mut held: Vec<Vec<(u32, bool)>> = vec![Vec::new(); self.middle.len()];
        for (v, (first, _)) in self.of.iter().enumerate() {
            held[*first as usize].push((v as u32, false));
            held[*first as usize + 1].push((v as u32, true));
        }
        let mut own = vec![0.0; n * n];
        let mine = |s: usize, k: usize| self.place[s] as usize % APART == k / WAYS;
        // (Each of them fills columns of its own. Several at a time: it is reading the matrix that takes the time.)
        let some = |t: usize| (t * LANES..((t + 1) * LANES).min(APART * WAYS)).enumerate();
        let x = |t: usize, v: usize| {
            let mut x = [[0.0; LANES]; 3];
            for (s, ways) in self.node(nodes, v) {
                for (l, k) in some(t).filter(|k| mine(s, k.1)) {
                    (0..3).for_each(|d| x[d][l] += ways[k % WAYS][d]);
                }
            }
            x
        };
        system.mul_lanes((APART * WAYS).div_ceil(LANES), &x, &mut |t, y| {
            let rows = crate::pool::map(held.len(), |s| {
                let mut out = [[0.0; LANES]; WAYS];
                for &(v, second) in &held[s] {
                    let (v, y) = (v as usize, y(v as usize));
                    let ways = self.ways(nodes[v], s, self.of[v].1[second as usize]).map(|x| self.free(v, x));
                    for (out, x) in out.iter_mut().zip(ways) {
                        (0..LANES).for_each(|l| out[l] += y[0][l] * x[0] + y[1][l] * x[1] + y[2][l] * x[2]);
                    }
                }
                out
            });
            for (s, out) in rows.iter().enumerate().filter(|r| !held[r.0].is_empty()) {
                for (l, k) in some(t) {
                    // The one of this colour that is within reach of this slice.
                    let Some(from) = (s.saturating_sub(2)..=(s + 2).min(self.middle.len() - 1)).find(|&t| mine(t, k) && self.place[t] as i64 - self.place[s] as i64 == t as i64 - s as i64) else { continue };
                    (0..WAYS).for_each(|u| own[(WAYS * s + u) * n + WAYS * from + k % WAYS] = out[u][l]);
                }
            }
        });
        own
    }

    /// Takes the joints as they are now: nodes with shares, and the spring that holds them.
    pub fn joined<'a>(&mut self, nodes: &[P3], more: impl Iterator<Item = (&'a [(u32, f64)], [f64; 9])>) {
        let n = self.size();
        let mut all = self.own.clone();
        // (In pieces that are always the same, as in [`Self::go`].)
        let more: Vec<(&[(u32, f64)], [f64; 9])> = more.collect();
        let each = more.len().div_ceil(16).max(2000);
        let some = crate::pool::map(more.len().div_ceil(each), |k| {
            let mut to = vec![0.0; n * n];
            more[k * each..more.len().min((k + 1) * each)].iter().for_each(|(held, s)| self.add(&mut to, nodes, held, s));
            to
        });
        some.iter().for_each(|m| all.iter_mut().zip(m).for_each(|(a, b)| *a += b));
        let most = (0..n).map(|i| all[i * n + i]).fold(0.0, f64::max);
        // (One that is held fast goes nowhere.)
        for i in 0..n {
            let d = &mut all[i * n + i];
            *d = if *d < 1e-9 * most { most } else { *d * (1.0 + 1e-9) };
        }
        cholesky(&mut all, n, most);
        self.factor = all;
    }

    /// Adds to `z` how the slices go under `r`. (In pieces that are always the same, so that what
    /// comes out does not hang on how many threads there are.)
    pub fn go(&self, each: Each, nodes: &[P3], r: &[f64], z: &mut [f64]) {
        let n = self.size();
        let pieces = nodes.len().div_ceil(PIECE);
        let part = |c: usize| c * PIECE..((c + 1) * PIECE).min(nodes.len());
        // What pushes and turns each slice.
        let sums: Vec<Mutex<Vec<f64>>> = (0..pieces).map(|_| Mutex::new(Vec::new())).collect();
        each(pieces, &|c| {
            let mut f = vec![0.0; n];
            for v in part(c) {
                let x = self.free(v, [r[3 * v], r[3 * v + 1], r[3 * v + 2]]);
                let (first, much) = self.of[v];
                for (s, much) in [(first as usize, much[0]), (first as usize + 1, much[1])] {
                    let d: P3 = std::array::from_fn(|k| (nodes[v][k] - self.middle[s][k]) / self.arm[s]);
                    let turn = cross(d, x);
                    (0..3).for_each(|k| {
                        f[WAYS * s + k] += much * x[k];
                        f[WAYS * s + 3 + k] += much * turn[k];
                    });
                }
            }
            *sums[c].lock().unwrap() = f;
        });
        let mut f = vec![0.0; n];
        for one in sums {
            f.iter_mut().zip(one.into_inner().unwrap()).for_each(|(f, x)| *f += x);
        }
        let l = &self.factor;
        for i in 0..n {
            let s: f64 = l[i * n..i * n + i].iter().zip(&f).map(|(l, f)| l * f).sum();
            f[i] = (f[i] - s) / l[i * n + i];
        }
        for i in (0..n).rev() {
            f[i] /= l[i * n + i];
            let x = f[i];
            f[..i].iter_mut().zip(&l[i * n..]).for_each(|(f, l)| *f -= l * x);
        }
        let to: Vec<Mutex<&mut [f64]>> = z.chunks_mut(3 * PIECE).map(Mutex::new).collect();
        each(pieces, &|c| {
            let mut to = to[c].lock().unwrap();
            for (v, z) in part(c).zip(to.chunks_exact_mut(3)) {
                let (first, much) = self.of[v];
                let mut goes = [0.0; 3];
                for (s, much) in [(first as usize, much[0]), (first as usize + 1, much[1])] {
                    let d: P3 = std::array::from_fn(|k| (nodes[v][k] - self.middle[s][k]) / self.arm[s]);
                    let w = &f[WAYS * s..WAYS * s + WAYS];
                    let turn = cross([w[3], w[4], w[5]], d);
                    (0..3).for_each(|k| goes[k] += much * (w[k] + turn[k]));
                }
                z.iter_mut().zip(self.free(v, goes)).for_each(|(z, x)| *z += x);
            }
        });
    }
}
