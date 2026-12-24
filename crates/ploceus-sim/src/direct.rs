//! The equations of a thin mesh solved outright, by nested dissection: one layer of elements is
//! nearly flat, so cutting it in two again and again takes few nodes, and what multigrid makes
//! slowly (its coarse meshes hardly bend) comes out in one go.
//!
//! The mesh is cut in half along the fewest nodes, each half again, down to a few elements. Those
//! are worked out first, then the cuts from the smallest up, each as one full matrix of its nodes
//! and the later ones they touch. The same sums in the same order whatever the number of threads.

/// Elements that are not cut any further.
const FEW: usize = 24;
/// Columns taken out of a matrix at a time.
const PANEL: usize = 32;

struct Front {
    /// Nodes worked out here, and the later ones they touch, both in the order of `Factor::pos`.
    own: Vec<u32>,
    rim: Vec<u32>,
    parent: usize,
    /// The fronts it is the parent of, and where each of their rims' nodes is among its own.
    below: Vec<(u32, Vec<u32>)>,
    /// By columns: `own` columns of `own + rim` rows, three numbers a node. (It aids conjugate
    /// gradients, which make up for the digits it has not.)
    l: Vec<f32>,
}

pub struct Factor {
    fronts: Vec<Front>,
    /// Those with nothing below them, then those with only such below them, and so on.
    levels: Vec<Vec<u32>>,
    /// The one that all others end in.
    end: usize,
    nodes: usize,
}

/// An entry of the matrix: `row`, `col` (either half, once) and its block by rows.
pub type Entry<'a> = (u32, u32, &'a [f64; 9]);

/// Cuts the elements `of` in two along the fewest nodes that `front` has not placed yet.
fn halves(tets: &[[u32; 10]], mid: &[[f64; 3]], of: &[u32], front: &[u32], seen: &mut [u32], tick: &mut u32) -> (Vec<u32>, Vec<u32>, Vec<u32>) {
    let mut best: Option<(Vec<u32>, Vec<u32>, Vec<u32>)> = None;
    for k in 0..3 {
        let mut by = of.to_vec();
        by.sort_unstable_by(|&a, &b| mid[a as usize][k].total_cmp(&mid[b as usize][k]).then(a.cmp(&b)));
        let b = by.split_off(by.len() / 2);
        *tick += 2;
        for &e in &by {
            tets[e as usize].iter().for_each(|&v| seen[v as usize] = *tick);
        }
        let mut cut = Vec::new();
        for &v in b.iter().flat_map(|&e| &tets[e as usize]) {
            if seen[v as usize] == *tick && front[v as usize] == u32::MAX {
                seen[v as usize] = *tick + 1;
                cut.push(v);
            }
        }
        if best.as_ref().is_none_or(|x| cut.len() < x.2.len()) {
            best = Some((by, b, cut));
        }
    }
    best.expect("three ways")
}

impl Factor {
    /// `at`: where each node is. `entries(put)`: gives every entry of one half of the matrix.
    pub fn new(at: &dyn Fn(usize) -> [f64; 3], nodes: usize, tets: &[[u32; 10]], entries: &dyn Fn(&mut dyn FnMut(Entry))) -> Factor {
        Factor::ending_in(&[], at, nodes, tets, entries).0
    }

    /// The same with the nodes `last` worked out after all others: also what the rest of the
    /// matrix comes to as those see it (a full square by columns, its lower half good), before
    /// they are worked out. (Without `last`: nothing.)
    #[allow(clippy::type_complexity)]
    pub fn ending_in(last: &[u32], at: &dyn Fn(usize) -> [f64; 3], nodes: usize, tets: &[[u32; 10]], entries: &dyn Fn(&mut dyn FnMut(Entry))) -> (Factor, Vec<f64>) {
        let mid: Vec<[f64; 3]> = tets.iter().map(|t| std::array::from_fn(|k| t[..4].iter().map(|&v| at(v as usize)[k]).sum::<f64>())).collect();
        // From the whole down; each cut's own number, and its parent's.
        let mut front = vec![u32::MAX; nodes];
        let mut cuts: Vec<(Vec<u32>, usize)> = Vec::new();
        let mut todo = vec![((0..tets.len() as u32).collect::<Vec<_>>(), usize::MAX)];
        if !last.is_empty() {
            last.iter().for_each(|&v| front[v as usize] = 0);
            cuts.push((last.to_vec(), usize::MAX));
            todo[0].1 = 0;
        }
        let (mut seen, mut tick) = (vec![0u32; nodes], 0);
        while let Some((of, parent)) = todo.pop() {
            let me = cuts.len();
            let own = if of.len() <= FEW {
                let mut own: Vec<u32> = of.iter().flat_map(|&e| tets[e as usize]).filter(|&v| front[v as usize] == u32::MAX).collect();
                own.sort_unstable();
                own.dedup();
                own
            } else {
                let (a, b, cut) = halves(tets, &mid, &of, &front, &mut seen, &mut tick);
                todo.push((a, me));
                todo.push((b, me));
                cut
            };
            own.iter().for_each(|&v| front[v as usize] = me as u32);
            cuts.push((own, parent));
        }
        // Children before their parents: a cut always comes before what it cuts, so back to front.
        let n = cuts.len();
        front.iter_mut().filter(|f| **f != u32::MAX).for_each(|f| *f = (n - 1) as u32 - *f);
        let mut fronts: Vec<Front> = cuts.into_iter().rev().map(|(own, parent)| Front { own, rim: Vec::new(), parent: if parent == usize::MAX { usize::MAX } else { n - 1 - parent }, below: Vec::new(), l: Vec::new() }).collect();
        let end = n - 1;
        // (A node of no element stands alone.)
        for v in 0..nodes {
            if front[v] == u32::MAX {
                front[v] = fronts.len() as u32;
                fronts.push(Front { own: vec![v as u32], rim: Vec::new(), parent: usize::MAX, below: Vec::new(), l: Vec::new() });
            }
        }
        let mut pos = vec![0u32; nodes];
        fronts.iter().flat_map(|f| &f.own).enumerate().for_each(|(k, &v)| pos[v as usize] = k as u32);
        // Each entry goes where the first of its two nodes is worked out.
        let mut given: Vec<Vec<(u32, u32, [f64; 9])>> = vec![Vec::new(); fronts.len()];
        entries(&mut |(i, j, b)| {
            if pos[i as usize] <= pos[j as usize] {
                given[front[i as usize] as usize].push((j, i, turned(b)));
            } else {
                given[front[j as usize] as usize].push((i, j, *b));
            }
        });
        let mut height = vec![0usize; fronts.len()];
        let mut below: Vec<Vec<usize>> = vec![Vec::new(); fronts.len()];
        for k in 0..fronts.len() {
            let mut rim: Vec<u32> = given[k].iter().map(|e| e.0).chain(below[k].iter().flat_map(|&c| fronts[c].rim.iter().copied())).filter(|&v| front[v as usize] as usize != k).collect();
            rim.sort_unstable_by_key(|&v| pos[v as usize]);
            rim.dedup();
            fronts[k].rim = rim;
            let up = fronts[k].parent;
            if up != usize::MAX {
                height[up] = height[up].max(height[k] + 1);
                below[up].push(k);
            }
        }
        // Those of a height at once.
        if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
            let mut large: Vec<(usize, usize)> = fronts.iter().map(|f| (3 * f.own.len(), 3 * f.rim.len())).collect();
            large.sort_unstable_by_key(|f| std::cmp::Reverse(f.0 + f.1));
            eprintln!("    fronts (own, rim): {:?} of {}", &large[..large.len().min(6)], fronts.len());
        }
        let mut left: Vec<Option<Vec<f64>>> = vec![None; fronts.len()];
        let mut levels = Vec::new();
        let mut seen_by_last = Vec::new();
        for h in 0..=height.iter().copied().max().unwrap_or(0) {
            let now: Vec<usize> = (0..fronts.len()).filter(|&k| height[k] == h).collect();
            let done = crate::pool::map(now.len(), |i| {
                let k = now[i];
                let whole = gathered(&fronts[k], &given[k], below[k].iter().map(|&c| (&fronts[c].rim[..], left[c].as_deref().unwrap_or(&[]))), &pos);
                let keep = if k == end && !last.is_empty() { whole.clone() } else { Vec::new() };
                // (What the last ones see may not stand on its own: that is for whoever asked.)
                let m = if keep.is_empty() { 3 * fronts[k].own.len() } else { 0 };
                let (l, rest) = worked_out(whole, m, 3 * (fronts[k].own.len() + fronts[k].rim.len()));
                ((fewer_digits(&l), if keep.is_empty() { rest } else { Vec::new() }), keep)
            });
            levels.push(now.iter().map(|&k| k as u32).collect());
            for (k, ((l, rest), keep)) in now.into_iter().zip(done) {
                if !keep.is_empty() {
                    seen_by_last = keep;
                }
                below[k].iter().for_each(|&c| left[c] = None);
                fronts[k].l = l;
                fronts[k].below = below[k].iter().map(|&c| (c as u32, fronts[c].rim.iter().map(|&v| place(&fronts[k], &pos, v) as u32).collect())).collect();
                left[k] = Some(rest);
            }
        }
        (Factor { fronts, levels, end, nodes }, seen_by_last)
    }

    /// What `b` comes to as the `last` nodes see it (in their order there).
    pub fn left_for_last(&self, b: &[f64]) -> Vec<f64> {
        let mut out = Vec::new();
        self.forward(b, &mut vec![0.0; b.len()], Some(&mut out));
        out
    }

    /// Puts another matrix in for what the `last` nodes see (after a change among them alone).
    pub fn change_last(&mut self, seen: Vec<f64>) {
        let k = self.end;
        let n = 3 * self.fronts[k].own.len();
        self.fronts[k].l = fewer_digits(&worked_out(seen, n, n).0);
    }

    /// Numbers kept.
    pub fn size(&self) -> usize {
        self.fronts.iter().map(|f| f.l.len()).sum()
    }

    /// Each front takes what those below it leave for its nodes, works its own out, and leaves
    /// something for its parent. `last`: stops at the last front, with what it is left.
    fn forward(&self, b: &[f64], x: &mut [f64], mut last: Option<&mut Vec<f64>>) {
        let end = self.end;
        let mut left: Vec<Vec<f64>> = vec![Vec::new(); self.fronts.len()];
        for now in &self.levels {
            let done = crate::pool::runs(now.len(), 8, |i| {
                let f = &self.fronts[now[i] as usize];
                let mut v = vec![0.0; 3 * (f.own.len() + f.rim.len())];
                for (to, &n) in v.chunks_exact_mut(3).zip(&f.own) {
                    to.copy_from_slice(&b[3 * n as usize..3 * n as usize + 3]);
                }
                for (c, to) in &f.below {
                    for (from, &t) in left[*c as usize].chunks_exact(3).zip(to) {
                        (0..3).for_each(|d| v[3 * t as usize + d] += from[d]);
                    }
                }
                if last.is_none() || now[i] as usize != end {
                    down(&f.l, &mut v, 3 * f.own.len());
                }
                v
            });
            for (&k, mut v) in now.iter().zip(done) {
                let f = &self.fronts[k as usize];
                if k as usize == end && let Some(out) = last.as_deref_mut() {
                    *out = v;
                    return;
                }
                f.below.iter().for_each(|b| left[b.0 as usize] = Vec::new());
                for (from, &n) in v.chunks_exact(3).zip(&f.own) {
                    x[3 * n as usize..3 * n as usize + 3].copy_from_slice(from);
                }
                v.drain(..3 * f.own.len());
                left[k as usize] = v;
            }
        }
    }

    /// `x` with `a x = b`, to about six digits.
    pub fn solve(&self, b: &[f64], x: &mut [f64]) {
        debug_assert_eq!(b.len(), 3 * self.nodes);
        self.forward(b, x, None);
        for now in self.levels.iter().rev() {
            let there = &*x;
            let done = crate::pool::runs(now.len(), 8, |i| {
                let f = &self.fronts[now[i] as usize];
                let mut v: Vec<f64> = f.own.iter().chain(&f.rim).flat_map(|&n| there[3 * n as usize..3 * n as usize + 3].iter().copied()).collect();
                up(&f.l, &mut v, 3 * f.own.len());
                v
            });
            for (&k, v) in now.iter().zip(done) {
                for (from, &n) in v.chunks_exact(3).zip(&self.fronts[k as usize].own) {
                    x[3 * n as usize..3 * n as usize + 3].copy_from_slice(from);
                }
            }
        }
    }
}

/// The same work with wider sums where the processor has them: each number is multiplied and then
/// added on its own, so they come out the same to the last bit.
macro_rules! wide {
    ($name:ident, $plain:ident, ($($arg:ident: $ty:ty),*)) => {
        fn $name($($arg: $ty),*) {
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2")]
                fn wide($($arg: $ty),*) {
                    $plain($($arg),*);
                }
                if std::arch::is_x86_feature_detected!("avx2") {
                    // Safety: the processor has it.
                    return unsafe { wide($($arg),*) };
                }
            }
            $plain($($arg),*);
        }
    };
}
wide!(down, down_plain, (l: &[f32], v: &mut [f64], m: usize));
wide!(up, up_plain, (l: &[f32], v: &mut [f64], m: usize));
wide!(take_off, by_fours, (done: &[f64], rest: &mut [f64], n: usize, c0: usize));

/// The first `m` of `v` worked out, and what they leave of the rest.
#[inline(always)]
fn down_plain(l: &[f32], v: &mut [f64], m: usize) {
    let n = v.len();
    for c in 0..m {
        let col = &l[c * n..(c + 1) * n];
        let y = v[c] / col[c] as f64;
        v[c] = y;
        v[c + 1..].iter_mut().zip(&col[c + 1..]).for_each(|(v, l)| *v -= *l as f64 * y);
    }
}

#[inline(always)]
fn up_plain(l: &[f32], v: &mut [f64], m: usize) {
    let n = v.len();
    for c in (0..m).rev() {
        let col = &l[c * n..(c + 1) * n];
        // (Eight sums side by side, the same ones everywhere.)
        let mut sums = [0.0f64; 8];
        let (a, b) = (&v[c + 1..], &col[c + 1..]);
        for (a, b) in a.chunks_exact(8).zip(b.chunks_exact(8)) {
            (0..8).for_each(|k| sums[k] += a[k] * b[k] as f64);
        }
        let done = a.len() / 8 * 8;
        let mut sum = (sums[0] + sums[1] + sums[2] + sums[3]) + (sums[4] + sums[5] + sums[6] + sums[7]);
        a[done..].iter().zip(&b[done..]).for_each(|(a, b)| sum += a * *b as f64);
        v[c] = (v[c] - sum) / col[c] as f64;
    }
}

/// Takes what the columns `done` give (each of `n` rows) off the columns `rest`, the first of which
/// is column `c0`: from its own row down.
#[inline(always)]
fn by_fours(done: &[f64], rest: &mut [f64], n: usize, c0: usize) {
    let panel = done.len() / n;
    for (k, col) in rest.chunks_exact_mut(n).enumerate() {
        let c = c0 + k;
        let col = &mut col[c..];
        let len = col.len();
        let mut p = 0;
        while p + 4 <= panel {
            let l: [&[f64]; 4] = std::array::from_fn(|q| &done[(p + q) * n + c..(p + q + 1) * n]);
            let by = l.map(|l| l[0]);
            let (l0, l1, l2, l3) = (&l[0][..len], &l[1][..len], &l[2][..len], &l[3][..len]);
            for i in 0..len {
                col[i] -= (by[0] * l0[i] + by[1] * l1[i]) + (by[2] * l2[i] + by[3] * l3[i]);
            }
            p += 4;
        }
        for p in p..panel {
            let l = &done[p * n + c..(p + 1) * n];
            let by = l[0];
            col.iter_mut().zip(l).for_each(|(v, l)| *v -= by * l);
        }
    }
}

fn turned(b: &[f64; 9]) -> [f64; 9] {
    std::array::from_fn(|k| b[3 * (k % 3) + k / 3])
}

fn fewer_digits(l: &[f64]) -> Vec<f32> {
    l.iter().map(|&v| v as f32).collect()
}

/// Where node `v` is among a front's own nodes and its rim.
fn place(f: &Front, pos: &[u32], v: u32) -> usize {
    let (p, first) = (pos[v as usize], f.own.first().map_or(0, |&v| pos[v as usize]));
    if (first..first + f.own.len() as u32).contains(&p) { (p - first) as usize } else { f.own.len() + f.rim.partition_point(|&r| pos[r as usize] < p) }
}

/// Puts a front together: a full square by columns, its lower half good.
fn gathered<'a>(f: &Front, given: &[(u32, u32, [f64; 9])], below: impl Iterator<Item = (&'a [u32], &'a [f64])>, pos: &[u32]) -> Vec<f64> {
    let n = 3 * (f.own.len() + f.rim.len());
    let place = |v: u32| place(f, pos, v);
    let mut a = vec![0.0; n * n];
    for (i, j, b) in given {
        let (r, c) = (3 * place(*i), 3 * place(*j));
        for q in 0..9 {
            a[(c + q % 3) * n + r + q / 3] += b[q];
        }
    }
    for (rim, left) in below {
        let to: Vec<usize> = rim.iter().map(|&v| 3 * place(v)).collect();
        let w = 3 * rim.len();
        for c in 0..w {
            let col = &mut a[(to[c / 3] + c % 3) * n..][..n];
            let from = &left[c * w..(c + 1) * w];
            for (k, t) in to.iter().enumerate().skip(c / 3) {
                (0..3).for_each(|d| col[t + d] += from[3 * k + d]);
            }
        }
    }
    a
}

/// The `x` with `a x = b`, `a` a full square by columns, its lower half good.
pub fn dense(a: Vec<f64>, b: &[f64]) -> Vec<f64> {
    let n = b.len();
    let (l, _) = worked_out(a, n, n);
    let mut x = b.to_vec();
    for c in 0..n {
        let col = &l[c * n..(c + 1) * n];
        x[c] /= col[c];
        let y = x[c];
        x[c + 1..].iter_mut().zip(&col[c + 1..]).for_each(|(x, l)| *x -= l * y);
    }
    for c in (0..n).rev() {
        let col = &l[c * n..(c + 1) * n];
        let sum: f64 = x[c + 1..].iter().zip(&col[c + 1..]).map(|(x, l)| x * l).sum();
        x[c] = (x[c] - sum) / col[c];
    }
    x
}

/// Works the first `m` columns of a front of `n` out: those, and what is left for its parent (a
/// full square of its rim).
fn worked_out(mut a: Vec<f64>, m: usize, n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut c0 = 0;
    while c0 < m {
        let c1 = (c0 + PANEL).min(m);
        for c in c0..c1 {
            let (done, rest) = a.split_at_mut(c * n);
            let col = &mut rest[..n];
            for p in c0..c {
                let l = &done[p * n..(p + 1) * n];
                let by = l[c];
                col[c..].iter_mut().zip(&l[c..]).for_each(|(v, l)| *v -= by * l);
            }
            // (Only rounding makes one that is not over nothing.)
            let d = if col[c] > 0.0 { col[c].sqrt() } else { 1e150 };
            col[c] = d;
            let by = 1.0 / d;
            col[c + 1..].iter_mut().for_each(|v| *v *= by);
        }
        // What the panel takes off all columns behind it, some columns to each thread there is.
        let (done, rest) = a.split_at_mut(c1 * n);
        let done = &done[c0 * n..];
        const RUN: usize = 24;
        if rest.len() < 60_000 {
            take_off(done, rest, n, c1);
        } else {
            let runs: Vec<std::sync::Mutex<&mut [f64]>> = rest.chunks_mut(RUN * n).map(std::sync::Mutex::new).collect();
            crate::pool::map(runs.len(), |k| take_off(done, &mut runs[k].lock().unwrap_or_else(|e| e.into_inner()), n, c1 + k * RUN));
        }
        c0 = c1;
    }
    let w = n - m;
    let mut left = vec![0.0; w * w];
    for c in 0..w {
        left[c * w + c..(c + 1) * w].copy_from_slice(&a[(m + c) * n + m + c..(m + c + 1) * n]);
    }
    a.truncate(m * n);
    (a, left)
}
