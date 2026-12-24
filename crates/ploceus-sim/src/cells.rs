//! What passes between the cells of a grid and the pockets of air beside them: conjugate gradients
//! on `a x = b`, preconditioned by multigrid.
//!
//! Every other cell (as on a chessboard) touches only the ones in between, so a sweep goes over all
//! of one kind at once, on however many threads, to the same answer.

use crate::multigrid::{Shared, Team};
use std::time::Instant;

/// Cells in a piece of work.
const FEW: usize = 1024;
/// Unknowns that are solved for outright.
const LAST: usize = 200;

/// Per cell, up to six beside it (itself where there is none) and what passes to each.
type Beside<T> = ([u32; 6], [T; 6]);

/// Ways from cells to pockets, by cells and by pockets.
struct Links<T> {
    by_cell: Vec<(u32, u32, T)>,
    /// Where each piece of [`FEW`] cells begins in there.
    cells: Vec<u32>,
    by_pocket: Vec<(u32, T)>,
    /// (Which pocket, from where, to where): a big one in pieces.
    pockets: Vec<(u32, u32, u32)>,
}

impl<T: Copy> Links<T> {
    /// `links` by cells, each cell and pocket once.
    fn new(links: Vec<(u32, u32, T)>, cells: usize) -> Links<T> {
        let from = (0..=cells.div_ceil(FEW)).map(|k| links.partition_point(|l| (l.0 as usize) < k * FEW) as u32).collect();
        let mut turned: Vec<(u32, u32, T)> = links.clone();
        turned.sort_by_key(|l| (l.1, l.0));
        let mut pockets = Vec::new();
        let mut at = 0;
        for of in turned.chunk_by(|a, b| a.1 == b.1) {
            for k in 0..of.len().div_ceil(FEW) {
                pockets.push((of[0].1, (at + k * FEW) as u32, (at + of.len().min((k + 1) * FEW)) as u32));
            }
            at += of.len();
        }
        Links { by_cell: links, cells: from, by_pocket: turned.into_iter().map(|l| (l.0, l.2)).collect(), pockets }
    }
    fn of(&self, piece: usize) -> &[(u32, u32, T)] {
        &self.by_cell[self.cells[piece] as usize..self.cells[piece + 1] as usize]
    }
}

/// One level: the cells of one kind first (`red` of them), then those in between, then the pockets.
struct Level {
    red: usize,
    cells: usize,
    beside: Vec<Beside<f32>>,
    links: Links<f32>,
    /// All that passes from each to the others.
    between: Vec<f64>,
    inverse: Vec<f32>,
    /// Each cell's group in the next level (a pocket is its own).
    group: Vec<u32>,
    /// And each group's cells, [`NONE`] past the last.
    of: Vec<[u32; 8]>,
}

const NONE: u32 = u32::MAX;

impl Level {
    fn all(&self) -> usize {
        self.between.len()
    }
}

pub(crate) struct Cells {
    /// Where each unknown is here.
    turn: Vec<u32>,
    diag: Vec<f64>,
    beside: Vec<Beside<f64>>,
    links: Links<f64>,
    levels: Vec<Level>,
    /// The last level whole, as its Cholesky factor (row-major lower), unless it is too big for one
    /// (thousands of pockets).
    bottom: Option<Vec<f64>>,
    /// The last answers, the last first, each with its product with the matrix less the diagonal's.
    kept: std::collections::VecDeque<(Vec<f64>, Vec<f64>)>,
}

/// How many answers are kept.
const NEAR: usize = 5;

pub(crate) struct Report {
    pub iterations: usize,
    /// What is left, over `b`.
    pub residual: f64,
    pub converged: bool,
    pub timed_out: bool,
}

/// What a cycle works in, per level.
type Room = Vec<[Vec<f32>; 3]>;

impl Cells {
    /// `at`: the cells' places in the grid; `beside`: per cell the cells beside it (itself where
    /// there is none) and what passes to each; `links`: from cells to pockets, by cells.
    pub fn new(at: &[[u32; 3]], pockets: usize, beside: &[Beside<f64>], links: &[(u32, u32, f64)]) -> Cells {
        let order = |at: &[[u32; 3]]| {
            let is_red = |c: &[u32; 3]| (c[0] + c[1] + c[2]) % 2 == 0;
            let red = at.iter().filter(|c| is_red(c)).count();
            let (mut r, mut b) = (0, red as u32);
            let turn: Vec<u32> = at.iter().map(|c| { let k = if is_red(c) { &mut r } else { &mut b }; *k += 1; *k - 1 }).chain((0..pockets).map(|p| (at.len() + p) as u32)).collect();
            (turn, red)
        };
        let n = at.len();
        let (turn, mut red) = order(at);
        let mut here = vec![[0; 3]; n];
        at.iter().zip(&turn).for_each(|(c, &t)| here[t as usize] = *c);
        let mut fine = vec![([0; 6], [0.0; 6]); n];
        beside.iter().zip(&turn).for_each(|(b, &t)| fine[t as usize] = (b.0.map(|j| turn[j as usize]), b.1));
        let mut tied: Vec<(u32, u32, f64)> = links.iter().map(|&(c, p, g)| (turn[c as usize], (n + p as usize) as u32, g)).collect();
        let merge = |l: &mut Vec<(u32, u32, f64)>| {
            l.sort_by_key(|l| (l.0, l.1));
            l.dedup_by(|b, a| (a.0, a.1) == (b.0, b.1) && { a.2 += b.2; true });
        };
        merge(&mut tied);

        let mut levels = Vec::new();
        let (mut b, mut t) = (fine.clone(), tied.clone());
        loop {
            let n = here.len();
            let mut between: Vec<f64> = b.iter().map(|b| b.1.iter().sum()).chain(std::iter::repeat_n(0.0, pockets)).collect();
            t.iter().for_each(|&(c, p, g)| { between[c as usize] += g; between[p as usize] += g; });
            let single = |b: &[Beside<f64>]| b.iter().map(|b| (b.0, b.1.map(|g| g as f32))).collect::<Vec<_>>();
            let mut level = Level { red, cells: n, beside: single(&b), links: Links::new(t.iter().map(|&(c, p, g)| (c, p, g as f32)).collect(), n), between, inverse: Vec::new(), group: Vec::new(), of: Vec::new() };
            if level.all() <= LAST || n == 0 {
                levels.push(level);
                break;
            }
            // Eight to a group. (Found by place: which is there already.)
            let size = here.iter().fold([0; 3], |n, c| std::array::from_fn(|k| c[k].max(n[k]))).map(|c| c as usize / 2 + 1);
            let mut found = vec![NONE; size[0] * size[1] * size[2]];
            let place = |c: &[u32; 3]| ((c[2] / 2) as usize * size[1] + (c[1] / 2) as usize) * size[0] + (c[0] / 2) as usize;
            here.iter().for_each(|c| found[place(c)] = 0);
            let mut next: Vec<[u32; 3]> = Vec::new();
            for (k, f) in found.iter_mut().enumerate().filter(|f| *f.1 == 0) {
                *f = next.len() as u32;
                next.push([(k % size[0]) as u32, (k / size[0] % size[1]) as u32, (k / size[0] / size[1]) as u32]);
            }
            let m = next.len();
            if (m + pockets) as f64 > 0.8 * (n + pockets) as f64 {
                levels.push(level);
                break;
            }
            let (turned, reds) = order(&next);
            level.group = here.iter().map(|c| turned[found[place(c)] as usize]).collect();
            level.of = vec![[NONE; 8]; m];
            for (i, &g) in level.group.iter().enumerate() {
                let of = &mut level.of[g as usize];
                *of.iter_mut().find(|k| **k == NONE).expect("eight at most") = i as u32;
            }
            let mut beyond: Vec<Beside<f64>> = (0..m).map(|g| ([g as u32; 6], [0.0; 6])).collect();
            for (i, b) in b.iter().enumerate() {
                let g = level.group[i];
                for (side, (&j, &v)) in b.0.iter().zip(&b.1).enumerate() {
                    let h = level.group[j as usize];
                    if h != g && v != 0.0 {
                        // (Twice as far from middle to middle: a sum of what passes takes in only
                        // that it is through as many cells side by side.)
                        let to = &mut beyond[g as usize];
                        to.0[side] = h;
                        to.1[side] += 0.5 * v;
                    }
                }
            }
            t = t.iter().map(|&(c, p, g)| (level.group[c as usize], (p as usize - n + m) as u32, g)).collect();
            merge(&mut t);
            levels.push(level);
            let mut to = vec![[0; 3]; m];
            next.iter().zip(&turned).for_each(|(c, &t)| to[t as usize] = *c);
            (here, b, red) = (to, beyond, reds);
        }
        Cells { turn, diag: Vec::new(), beside: fine, links: Links::new(tied, n), levels, bottom: None, kept: Default::default() }
    }

    /// What passes from each unknown to all others.
    pub fn between(&self) -> Vec<f64> {
        self.turn.iter().map(|&t| self.levels[0].between[t as usize]).collect()
    }

    /// The matrix's diagonal, by unknowns: at least what passes to others.
    pub fn set(&mut self, diag: &[f64]) {
        self.diag.resize(diag.len(), 0.0);
        diag.iter().zip(&self.turn).for_each(|(d, &t)| self.diag[t as usize] = *d);
        // What leaves the cells for good, by level.
        let mut out: Vec<f64> = self.diag.iter().zip(&self.levels[0].between).map(|(d, b)| (d - b).max(0.0)).collect();
        for k in 0..self.levels.len() {
            let l = &mut self.levels[k];
            l.inverse = l.between.iter().zip(&out).map(|(b, o)| (1.0 / (b + o).max(1e-300)) as f32).collect();
            if !l.of.is_empty() {
                let next = l.of.iter().map(|of| of.iter().take_while(|i| **i != NONE).map(|&i| out[i as usize]).sum()).chain(out[l.cells..].iter().copied()).collect();
                out = next;
            }
        }
        let l = &self.levels[self.levels.len() - 1];
        let n = l.all();
        self.bottom = (n <= 1500).then(|| {
            let mut m = vec![0.0; n * n];
            (0..n).for_each(|i| m[i * n + i] = l.between[i] + out[i]);
            for (i, b) in l.beside.iter().enumerate() {
                b.0.iter().zip(&b.1).filter(|b| *b.0 as usize != i).for_each(|(&j, &g)| m[i * n + j as usize] -= g as f64);
            }
            for &(c, p, g) in &l.links.by_cell {
                m[c as usize * n + p as usize] -= g as f64;
                m[p as usize * n + c as usize] -= g as f64;
            }
            cholesky(&mut m, n);
            m
        });
    }

    /// `y = a x`, and `x y`.
    fn mul(&self, team: &Team, x: &[f64], y: &mut [f64]) -> f64 {
        let n = self.beside.len();
        let to = Shared::of(y);
        let cells = team.sum(n.div_ceil(FEW), |k| {
            let of = k * FEW..n.min((k + 1) * FEW);
            // Safety (here and below): each piece writes its own cells.
            let y = unsafe { to.part(of.clone()) };
            for ((y, i), b) in y.iter_mut().zip(of.clone()).zip(&self.beside[of.clone()]) {
                *y = self.diag[i] * x[i] - (0..6).map(|s| b.1[s] * x[b.0[s] as usize]).sum::<f64>();
            }
            self.links.of(k).iter().for_each(|&(c, p, g)| y[c as usize - of.start] -= g * x[p as usize]);
            y.iter().zip(&x[of]).map(|(y, x)| y * x).sum()
        });
        let y = &mut y[n..];
        y.iter_mut().zip(&self.diag[n..]).zip(&x[n..]).for_each(|((y, d), x)| *y = d * x);
        let l = &self.links;
        let parts = team.map(l.pockets.len(), |k| { let (_, a, b) = l.pockets[k]; l.by_pocket[a as usize..b as usize].iter().map(|&(c, g)| g * x[c as usize]).sum::<f64>() });
        l.pockets.iter().zip(parts).for_each(|(p, s)| y[p.0 as usize - n] -= s);
        cells + y.iter().zip(&x[n..]).map(|(y, x)| y * x).sum::<f64>()
    }

    /// `x` of the cells `of` by what is beside them now. (Of one kind: none reads another's.)
    fn sweep(team: &Team, l: &Level, of: std::ops::Range<usize>, b: &[f32], x: &mut [f32], pockets: bool) {
        let to = Shared::of(x);
        let first = of.start / FEW;
        team.run(of.end.div_ceil(FEW).saturating_sub(first), |k| {
            let k = first + k;
            let of = of.start.max(k * FEW)..of.end.min((k + 1) * FEW);
            for i in of.clone() {
                let e = &l.beside[i];
                // (With none beside it, nothing passes: itself, times nothing.)
                let s: [f32; 6] = std::array::from_fn(|s| e.1[s] * unsafe { *to.at(e.0[s] as usize) });
                unsafe { *to.at(i) = b[i] + (s[0] + s[1] + s[2]) + (s[3] + s[4] + s[5]) };
            }
            if pockets {
                for &(c, p, g) in l.links.of(k).iter().filter(|c| of.contains(&(c.0 as usize))) {
                    unsafe { *to.at(c as usize) += g * *to.at(p as usize) };
                }
            }
            of.for_each(|i| unsafe { *to.at(i) *= l.inverse[i] });
        });
    }

    fn pockets(team: &Team, l: &Level, b: &[f32], x: &mut [f32]) {
        let of = &l.links;
        let parts = team.map(of.pockets.len(), |k| { let (_, a, b) = of.pockets[k]; of.by_pocket[a as usize..b as usize].iter().map(|&(c, g)| g * x[c as usize]).sum::<f32>() });
        x[l.cells..].copy_from_slice(&b[l.cells..]);
        of.pockets.iter().zip(parts).for_each(|(p, s)| x[p.0 as usize] += s);
        x[l.cells..].iter_mut().zip(&l.inverse[l.cells..]).for_each(|(x, i)| *x *= i);
    }

    fn cycle(&self, team: &Team, k: usize, room: &mut [[Vec<f32>; 3]]) {
        let l = &self.levels[k];
        let ([[b, x, left]], next) = room.split_at_mut(1) else { return };
        let (red, black) = (0..l.red, l.red..l.cells);
        let up = |b: &[f32], x: &mut [f32]| {
            Self::pockets(team, l, b, x);
            Self::sweep(team, l, black.clone(), b, x, true);
            Self::sweep(team, l, red.clone(), b, x, true);
        };
        if k + 1 == self.levels.len() {
            if let Some(m) = &self.bottom {
                let mut y: Vec<f64> = b.iter().map(|&v| v as f64).collect();
                solve(m, y.len(), &mut y);
                x.iter_mut().zip(&y).for_each(|(x, y)| *x = *y as f32);
                return;
            }
            x.fill(0.0);
            for _ in 0..30 {
                Self::sweep(team, l, red.clone(), b, x, true);
                Self::sweep(team, l, black.clone(), b, x, true);
                Self::pockets(team, l, b, x);
                up(b, x);
            }
            return;
        }
        // From nothing: the first kind by themselves, the others by those, the pockets by all.
        {
            let to = Shared::of(x);
            team.run(l.red.div_ceil(FEW), |k| (k * FEW..l.red.min((k + 1) * FEW)).for_each(|i| unsafe { *to.at(i) = b[i] * l.inverse[i] }));
        }
        Self::sweep(team, l, black.clone(), b, x, false);
        Self::pockets(team, l, b, x);
        // What that leaves: what has come since each was done.
        {
            let to = Shared::of(left);
            let x = &*x;
            team.run(l.cells.div_ceil(FEW), |k| {
                let of = k * FEW..l.cells.min((k + 1) * FEW);
                let left = unsafe { to.part(of.clone()) };
                for (left, i) in left.iter_mut().zip(of.clone()) {
                    let e = &l.beside[i];
                    *left = if i < l.red { (0..6).map(|s| e.1[s] * x[e.0[s] as usize]).sum() } else { 0.0 };
                }
                l.links.of(k).iter().for_each(|&(c, p, g)| left[c as usize - of.start] += g * x[p as usize]);
            });
            let m = l.of.len();
            let down = &mut next[0][0];
            down[m..].fill(0.0);
            let to = Shared::of(down);
            let left = &*left;
            team.run(m.div_ceil(FEW), |k| {
                for g in k * FEW..m.min((k + 1) * FEW) {
                    unsafe { *to.at(g) = l.of[g].iter().take_while(|i| **i != NONE).map(|&i| left[i as usize]).sum() };
                }
            });
        }
        self.cycle(team, k + 1, next);
        {
            let from = &next[0][1];
            let to = Shared::of(x);
            team.run(l.cells.div_ceil(FEW), |k| (k * FEW..l.cells.min((k + 1) * FEW)).for_each(|i| unsafe { *to.at(i) += from[l.group[i] as usize] }));
        }
        // Backwards what the way down did forwards: that keeps the whole cycle symmetric, as
        // conjugate gradients needs. (The pockets are found anew from the cells.)
        up(b, x);
    }

    /// Conjugate gradients on `a x = b` until what is left is `tol` of `b`: from `x`, or once it has
    /// been solved with `again` from the best mix of the last few answers, for questions that follow
    /// from each other.
    pub fn solve(&mut self, b: &[f64], x: &mut [f64], again: bool, tol: f64, deadline: Instant) -> Report {
        let n = b.len();
        let threads = crate::sparse::threads_for(n, 0);
        let mut kept = std::mem::take(&mut self.kept);
        let mut spare = if kept.len() < NEAR { Default::default() } else { kept.pop_back().unwrap_or_default() };
        let me = &*self;
        let out = Team::with(threads, |team| {
            let pieces = n.div_ceil(FEW);
            let of = |k: usize| k * FEW..n.min((k + 1) * FEW);
            // Safety (all through): each piece writes its own, and each unknown has its own place.
            let there = |v: &[f64]| {
                let mut to = vec![0.0; n];
                let at = Shared::of(&mut to);
                team.run(pieces, |k| of(k).for_each(|i| unsafe { *at.at(me.turn[i] as usize) = v[i] }));
                to
            };
            let b = there(b);
            let (mut y, mut r) = if again && !kept.is_empty() { me.mix(team, &b, &kept) } else { (there(x), Vec::new()) };
            let out = me.iterate(team, &b, &mut y, &mut r, tol, deadline);
            let at = Shared::of(x);
            team.run(pieces, |k| of(k).for_each(|i| unsafe { *at.at(i) = y[me.turn[i] as usize] }));
            if again {
                // What passes between them now: all there is but what the diagonal has of it.
                spare.1.resize(n, 0.0);
                let to = Shared::of(&mut spare.1);
                team.run(pieces, |k| unsafe { to.part(of(k)) }.iter_mut().zip(of(k)).for_each(|(to, i)| *to = b[i] - r[i] - me.diag[i] * y[i]));
                spare.0 = y;
            }
            (out, spare)
        });
        if again {
            kept.push_front(out.1);
            self.kept = kept;
        }
        out.0
    }

    /// What of `kept` (each with its product with the matrix, less the diagonal's) adds up nearest to
    /// the answer, as the matrix measures it; and what that leaves of `b`.
    fn mix(&self, team: &Team, b: &[f64], kept: &std::collections::VecDeque<(Vec<f64>, Vec<f64>)>) -> (Vec<f64>, Vec<f64>) {
        let n = b.len();
        let pieces = n.div_ceil(FEW);
        let of = |k: usize| k * FEW..n.min((k + 1) * FEW);
        // From the last one, by how the others differ from it.
        let (x, ax) = &kept[0];
        let m = kept.len() - 1;
        let w = m + 1;
        let sums = team.map(pieces, |k| {
            let mut s = [0.0; NEAR * NEAR];
            for i in of(k) {
                let left = b[i] - ax[i] - self.diag[i] * x[i];
                let mut v = [0.0; NEAR];
                let mut av = [0.0; NEAR];
                for q in 0..m {
                    let (y, ay) = &kept[q + 1];
                    v[q] = y[i] - x[i];
                    av[q] = ay[i] - ax[i] + self.diag[i] * v[q];
                }
                for p in 0..m {
                    (0..=p).for_each(|q| s[p * w + q] += v[p] * av[q]);
                    s[p * w + m] += v[p] * left;
                }
            }
            s
        });
        let mut all = [0.0; NEAR * NEAR];
        sums.iter().for_each(|s| all.iter_mut().zip(s).for_each(|(a, s)| *a += s));
        let (mut l, mut y) = ([[0.0f64; NEAR]; NEAR], [0.0f64; NEAR]);
        for i in 0..m {
            for j in (0..i).filter(|&j| l[j][j] > 0.0).collect::<Vec<_>>() {
                l[i][j] = (all[i * w + j] - (0..j).map(|k| l[i][k] * l[j][k]).sum::<f64>()) / l[j][j];
            }
            let own = all[i * w + i];
            let d = own - (0..i).map(|k| l[i][k] * l[i][k]).sum::<f64>();
            // (Next to nothing of its own is only rounding.)
            if d > 1e-10 * own {
                l[i][i] = d.sqrt();
                y[i] = (all[i * w + m] - (0..i).map(|k| l[i][k] * y[k]).sum::<f64>()) / l[i][i];
            }
        }
        for i in (0..m).rev() {
            y[i] = if l[i][i] > 0.0 { (y[i] - (i + 1..m).map(|k| l[k][i] * y[k]).sum::<f64>()) / l[i][i] } else { 0.0 };
        }
        let (mut to, mut r) = (vec![0.0; n], vec![0.0; n]);
        let (tx, tr) = (Shared::of(&mut to), Shared::of(&mut r));
        let first = 1.0 - y[..m].iter().sum::<f64>();
        team.run(pieces, |k| {
            // Safety: each piece writes its own.
            let (to, r) = unsafe { (tx.part(of(k)), tr.part(of(k))) };
            for (j, i) in of(k).enumerate() {
                let (mut v, mut av) = (first * x[i], first * ax[i]);
                for q in 0..m {
                    v += y[q] * kept[q + 1].0[i];
                    av += y[q] * kept[q + 1].1[i];
                }
                to[j] = v;
                r[j] = b[i] - av - self.diag[i] * v;
            }
        });
        (to, r)
    }

    /// `r`: what `x` leaves of `b`, if that is known, and then what is left.
    fn iterate(&self, team: &Team, b: &[f64], x: &mut [f64], r: &mut Vec<f64>, tol: f64, deadline: Instant) -> Report {
        let n = b.len();
        let pieces = n.div_ceil(FEW);
        let of = |k: usize| k * FEW..n.min((k + 1) * FEW);
        let dot = |a: &[f64], b: &[f64]| team.sum(pieces, |k| a[of(k)].iter().zip(&b[of(k)]).map(|(a, b)| a * b).sum());
        let size = dot(b, b).sqrt().max(1e-300);
        if r.is_empty() {
            r.resize(n, 0.0);
            self.mul(team, x, r);
            r.iter_mut().zip(b).for_each(|(r, b)| *r = b - *r);
        }
        let mut rr = dot(r, r);
        let said = |iterations, rr: f64, timed_out| { let residual = rr.sqrt() / size; Report { iterations, residual, converged: residual <= tol, timed_out } };
        let mut room: Room = self.levels.iter().map(|l| std::array::from_fn(|_| vec![0.0; l.all()])).collect();
        let (mut z, mut p, mut q, mut was) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        let mut rz = 1.0;
        for it in 0..2000 {
            if rr.sqrt() <= tol * size {
                return said(it, rr, false);
            }
            if Instant::now() > deadline {
                return said(it, rr, true);
            }
            // (In units of what is left, so nothing gets too small for single precision.)
            let unit = rr.sqrt();
            {
                let to = Shared::of(&mut room[0][0]);
                team.run(pieces, |k| of(k).for_each(|i| unsafe { *to.at(i) = (r[i] / unit) as f32 }));
            }
            self.cycle(team, 0, &mut room);
            let (to, from) = (Shared::of(&mut z), &room[0][1]);
            // Against the residual before too, for a cycle symmetric only to its precision.
            let sums = team.map(pieces, |k| {
                let z = unsafe { to.part(of(k)) };
                let (mut now, mut then) = (0.0, 0.0);
                for (z, i) in z.iter_mut().zip(of(k)) {
                    *z = from[i] as f64 * unit;
                    now += r[i] * *z;
                    then += was[i] * *z;
                }
                (now, then)
            });
            let (now, then) = sums.iter().fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            let beta = if it == 0 { 0.0 } else { (now - then) / rz };
            rz = now;
            let to = Shared::of(&mut p);
            team.run(pieces, |k| unsafe { to.part(of(k)) }.iter_mut().zip(&z[of(k)]).for_each(|(p, z)| *p = z + beta * *p));
            let pq = self.mul(team, &p, &mut q);
            if !(pq > 0.0) {
                return said(it, rr, false);
            }
            let alpha = rz / pq;
            let (tx, tr, tw) = (Shared::of(x), Shared::of(r), Shared::of(&mut was));
            rr = team.sum(pieces, |k| {
                let (x, r, w) = unsafe { (tx.part(of(k)), tr.part(of(k)), tw.part(of(k))) };
                w.copy_from_slice(r);
                let mut rr = 0.0;
                for (j, i) in of(k).enumerate() {
                    x[j] += alpha * p[i];
                    r[j] -= alpha * q[i];
                    rr += r[j] * r[j];
                }
                rr
            });
        }
        said(2000, rr, false)
    }
}

fn cholesky(m: &mut [f64], n: usize) {
    for j in 0..n {
        let (above, below) = m.split_at_mut((j + 1) * n);
        let row = &mut above[j * n..];
        let d = (row[j] - row[..j].iter().map(|v| v * v).sum::<f64>()).max(1e-300).sqrt();
        row[j] = d;
        for r in below.chunks_exact_mut(n) {
            r[j] = (r[j] - r[..j].iter().zip(&row[..j]).map(|(a, b)| a * b).sum::<f64>()) / d;
        }
    }
}

fn solve(l: &[f64], n: usize, y: &mut [f64]) {
    for i in 0..n {
        let s: f64 = l[i * n..i * n + i].iter().zip(&*y).map(|(a, b)| a * b).sum();
        y[i] = (y[i] - s) / l[i * n + i];
    }
    for i in (0..n).rev() {
        y[i] /= l[i * n + i];
        let v = y[i];
        l[i * n..i * n + i].iter().zip(&mut *y).for_each(|(a, y)| *y -= a * v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_of_cells_is_as_warm_as_worked_out_by_hand() {
        let n = 2000;
        let at: Vec<[u32; 3]> = (0..n as u32).map(|i| [i, 0, 0]).collect();
        let beside: Vec<Beside<f64>> = (0..n as u32).map(|i| {
            let (mut to, mut g) = ([i; 6], [0.0; 6]);
            if i > 0 { (to[0], g[0]) = (i - 1, 1.0) }
            if i + 1 < n as u32 { (to[1], g[1]) = (i + 1, 1.0) }
            (to, g)
        }).collect();
        let mut a = Cells::new(&at, 0, &beside, &[]);
        // Held at nothing past both ends.
        a.set(&vec![2.0; n]);
        let mut x = vec![0.0; n];
        let r = a.solve(&vec![1.0; n], &mut x, false, 1e-10, Instant::now() + std::time::Duration::from_secs(60));
        assert!(r.converged, "{} left after {}", r.residual, r.iterations);
        for i in [0, n / 3, n / 2, n - 1] {
            let exact = (i as f64 + 1.0) * (n - i) as f64 / 2.0;
            assert!((x[i] - exact).abs() < 1e-5 * exact, "{i}: {} and not {exact}", x[i]);
        }
    }

    /// A block with a pocket of air in it, held at nothing on one side.
    #[test]
    fn heat_goes_the_same_way_on_any_number_of_threads() {
        let n = [30u32, 24, 26];
        let hollow = |c: [u32; 3]| c.iter().zip(&n).all(|(c, n)| *c >= n / 3 && *c < 2 * n / 3);
        let mut of = std::collections::HashMap::new();
        let mut at = Vec::new();
        for c in (0..n[0] * n[1] * n[2]).map(|k| [k % n[0], k / n[0] % n[1], k / n[0] / n[1]]).filter(|c| !hollow(*c)) {
            of.insert(c, at.len() as u32);
            at.push(c);
        }
        let mut links = Vec::new();
        let beside: Vec<Beside<f64>> = at.iter().enumerate().map(|(u, c)| {
            let mut b = ([u as u32; 6], [0.0; 6]);
            for side in 0..6 {
                let mut d = *c;
                d[side / 2] = d[side / 2].wrapping_add_signed(if side % 2 == 0 { -1 } else { 1 });
                match of.get(&d) {
                    Some(&v) => (b.0[side], b.1[side]) = (v, 1.0 + ((u as u32 ^ v) % 7) as f64),
                    None if d.iter().zip(&n).all(|(d, n)| d < n) => links.push((u as u32, 0, 0.1)),
                    None => {}
                }
            }
            b
        }).collect();
        let mut a = Cells::new(&at, 1, &beside, &links);
        let mut diag = a.between();
        at.iter().zip(&mut diag).filter(|c| c.0[0] == 0).for_each(|(_, d)| *d += 2.0);
        a.set(&diag);
        let b: Vec<f64> = (0..diag.len()).map(|i| ((i * 37) % 11) as f64).collect();
        let there = |v: &[f64]| { let mut to = vec![0.0; v.len()]; v.iter().zip(&a.turn).for_each(|(v, &t)| to[t as usize] = *v); to };
        let made: Vec<(Vec<f64>, usize)> = [1, 8].map(|threads| {
            let mut x = vec![0.0; b.len()];
            let r = Team::with(threads, |team| a.iterate(team, &there(&b), &mut x, &mut Vec::new(), 1e-9, Instant::now() + std::time::Duration::from_secs(60)));
            assert!(r.converged && r.iterations < 40, "{} iterations", r.iterations);
            (x, r.iterations)
        }).into();
        assert!(made[0] == made[1]);
        let mut y = vec![0.0; b.len()];
        Team::with(1, |team| a.mul(team, &made[0].0, &mut y));
        assert!(there(&b).iter().zip(&y).all(|(b, y)| (b - y).abs() < 1e-5));
        // From others' answers, to the same one.
        for by in [1.0, 1.1, 1.3, 1.2, 1.7, 1.25, 1.0] {
            let c: Vec<f64> = b.iter().enumerate().map(|(i, b)| b * by + (i % 5) as f64 * (by - 1.0) * by).collect();
            a.set(&diag.iter().map(|d| d * by).collect::<Vec<_>>());
            let mut x = vec![0.0; b.len()];
            assert!(a.solve(&c, &mut x, true, 1e-10, Instant::now() + std::time::Duration::from_secs(60)).converged);
            let mut y = vec![0.0; b.len()];
            Team::with(1, |team| a.mul(team, &{ let mut to = vec![0.0; x.len()]; x.iter().zip(&a.turn).for_each(|(v, &t)| to[t as usize] = *v); to }, &mut y));
            assert!(c.iter().zip(&a.turn).all(|(c, &t)| (c - y[t as usize]).abs() < 1e-5));
        }
        // As the matrix written out has it.
        let x: Vec<f64> = a.turn.iter().map(|&t| made[0].0[t as usize]).collect();
        let u = at.len() / 2;
        let own = diag[u] * x[u] - beside[u].0.iter().zip(&beside[u].1).map(|(&j, g)| g * x[j as usize]).sum::<f64>() - links.iter().filter(|l| l.0 as usize == u).map(|l| l.2 * x[at.len()]).sum::<f64>();
        assert!((own - b[u]).abs() < 1e-5);
    }
}
