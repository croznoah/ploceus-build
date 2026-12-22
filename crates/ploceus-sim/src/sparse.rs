//! Sparse linear algebra for the solvers: 3x3 block CSR matrices (one block per node pair,
//! the natural shape for 3D elasticity), a block-Jacobi preconditioned conjugate gradient
//! solver that runs on all cores, and a symmetric tridiagonal eigen solver used by Lanczos.
//!
//! The CG solver keeps one set of worker threads alive for the whole solve (lockstep over a
//! spinning barrier) so a 1000-iteration solve does not pay thread start-up per iteration.
//! It stops at its deadline and says so; the caller decides what to report.

use ploceus_geom::math::Math;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// A square matrix of 3x3 blocks in compressed-row form. Both triangles are stored so rows
/// can be multiplied independently in parallel. `vals[k]` is the row-major 3x3 block at
/// block row `i` (where `row_ptr[i] <= k < row_ptr[i+1]`) and block column `cols[k]`.
#[derive(Clone, Debug)]
pub struct BlockCsr {
    pub n: usize,
    pub row_ptr: Vec<usize>,
    pub cols: Vec<u32>,
    pub vals: Vec<[f64; 9]>,
}

impl BlockCsr {
    /// Build an all-zero matrix with the given sparsity: `adj[i]` lists the block columns of
    /// row `i` (the diagonal is always added). Columns are sorted and de-duplicated.
    pub fn from_adjacency(adj: &[Vec<u32>]) -> BlockCsr {
        let n = adj.len();
        let mut row_ptr = Vec::with_capacity(n + 1);
        row_ptr.push(0);
        let mut cols = Vec::new();
        for (i, row) in adj.iter().enumerate() {
            let mut r = row.clone();
            r.push(i as u32);
            r.sort_unstable();
            r.dedup();
            cols.extend_from_slice(&r);
            row_ptr.push(cols.len());
        }
        let nnz = cols.len();
        BlockCsr { n, row_ptr, cols, vals: vec![[0.0; 9]; nnz] }
    }

    /// Index of block (i, j) in `vals`, if it is in the pattern.
    #[inline]
    pub fn find(&self, i: usize, j: usize) -> Option<usize> {
        let (a, b) = (self.row_ptr[i], self.row_ptr[i + 1]);
        self.cols[a..b].binary_search(&(j as u32)).ok().map(|k| a + k)
    }

    /// Add `blk` to block (i, j). Panics if (i, j) is not in the pattern.
    #[inline]
    pub fn add_block(&mut self, i: usize, j: usize, blk: &[f64; 9]) {
        let k = self.find(i, j).expect("block outside sparsity pattern");
        let v = &mut self.vals[k];
        for t in 0..9 {
            v[t] += blk[t];
        }
    }

    pub fn dim(&self) -> usize {
        3 * self.n
    }

    pub fn nnz_blocks(&self) -> usize {
        self.cols.len()
    }

    pub fn diag_block(&self, i: usize) -> [f64; 9] {
        self.find(i, i).map(|k| self.vals[k]).unwrap_or([0.0; 9])
    }

    /// y[rows] = (A x)[rows] for block rows `r0..r1`; `y` is the slice for exactly those rows.
    #[inline]
    pub fn mul_rows(&self, r0: usize, r1: usize, x: &[f64], y: &mut [f64]) {
        for i in r0..r1 {
            let (mut s0, mut s1, mut s2) = (0.0, 0.0, 0.0);
            for k in self.row_ptr[i]..self.row_ptr[i + 1] {
                let j = self.cols[k] as usize * 3;
                let b = &self.vals[k];
                let (x0, x1, x2) = (x[j], x[j + 1], x[j + 2]);
                s0 += b[0] * x0 + b[1] * x1 + b[2] * x2;
                s1 += b[3] * x0 + b[4] * x1 + b[5] * x2;
                s2 += b[6] * x0 + b[7] * x1 + b[8] * x2;
            }
            let o = (i - r0) * 3;
            y[o] = s0;
            y[o + 1] = s1;
            y[o + 2] = s2;
        }
    }

    /// y = A x (single thread).
    pub fn mul(&self, x: &[f64], y: &mut [f64]) {
        self.mul_rows(0, self.n, x, y);
    }

    /// Apply nodal projections: A' = P A P + (I - P) blockwise, where `proj[i]` is the 3x3
    /// projector onto the free directions of node i (identity for a free node, zero for a
    /// fixed one). Solving A' x = P b then solves A x = b with the constrained directions held
    /// at zero, and A' stays symmetric positive definite. With `add_identity = false` the
    /// (I - P) term is left out (used for geometric stiffness in buckling).
    pub fn project(&mut self, proj: &[[f64; 9]], add_identity: bool) {
        self.project_scaled(proj, if add_identity { 1.0 } else { 0.0 });
    }

    /// [`BlockCsr::project`] with the identity on constrained directions scaled by `s`
    /// (s = 0 leaves it out).
    pub fn project_scaled(&mut self, proj: &[[f64; 9]], s: f64) {
        let add_identity = s != 0.0;
        for i in 0..self.n {
            let pi = &proj[i];
            let pi_id = is_identity(pi);
            for k in self.row_ptr[i]..self.row_ptr[i + 1] {
                let j = self.cols[k] as usize;
                let pj = &proj[j];
                if pi_id && is_identity(pj) {
                    continue;
                }
                let mut b = mat3_mul(&mat3_mul(pi, &self.vals[k]), pj);
                if add_identity && i == j {
                    for t in 0..9 {
                        let id = if t % 4 == 0 { 1.0 } else { 0.0 };
                        b[t] += s * (id - pi[t]);
                    }
                }
                self.vals[k] = b;
            }
        }
    }

    /// Scale used for the identity added on constrained directions so it matches the rest
    /// of the matrix (keeps the preconditioned spectrum tight): mean diagonal entry.
    pub fn mean_diag(&self) -> f64 {
        let mut s = 0.0;
        for i in 0..self.n {
            let d = self.diag_block(i);
            s += d[0] + d[4] + d[8];
        }
        s / (3.0 * self.n.max(1) as f64)
    }
}

#[inline]
pub fn is_identity(m: &[f64; 9]) -> bool {
    m[0] == 1.0 && m[4] == 1.0 && m[8] == 1.0 && m[1] == 0.0 && m[2] == 0.0 && m[3] == 0.0 && m[5] == 0.0 && m[6] == 0.0 && m[7] == 0.0
}

#[inline]
pub fn mat3_mul(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] {
    let mut c = [0.0; 9];
    for i in 0..3 {
        for j in 0..3 {
            c[i * 3 + j] = a[i * 3] * b[j] + a[i * 3 + 1] * b[3 + j] + a[i * 3 + 2] * b[6 + j];
        }
    }
    c
}

/// Inverse of a 3x3 matrix, or None when it is (numerically) singular.
pub fn mat3_inv(m: &[f64; 9]) -> Option<[f64; 9]> {
    let c00 = m[4] * m[8] - m[5] * m[7];
    let c01 = m[5] * m[6] - m[3] * m[8];
    let c02 = m[3] * m[7] - m[4] * m[6];
    let det = m[0] * c00 + m[1] * c01 + m[2] * c02;
    let scale = m.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    if !(det.abs() > 1e-14 * scale * scale * scale) {
        return None;
    }
    let id = 1.0 / det;
    Some([
        c00 * id,
        (m[2] * m[7] - m[1] * m[8]) * id,
        (m[1] * m[5] - m[2] * m[4]) * id,
        c01 * id,
        (m[0] * m[8] - m[2] * m[6]) * id,
        (m[2] * m[3] - m[0] * m[5]) * id,
        c02 * id,
        (m[1] * m[6] - m[0] * m[7]) * id,
        (m[0] * m[4] - m[1] * m[3]) * id,
    ])
}

pub fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Number of worker threads to use: all cores, capped by the problem size.
pub fn threads_for(n_rows: usize, requested: usize) -> usize {
    let hw = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let t = if requested == 0 { hw } else { requested };
    t.clamp(1, (n_rows / 2000).max(1))
}

/// Options for [`pcg`].
#[derive(Clone, Debug)]
pub struct CgOptions {
    /// Stop when ||r|| <= tol * ||b||.
    pub tol: f64,
    pub max_iter: usize,
    /// Stop (unconverged) once this instant passes.
    pub deadline: Option<Instant>,
    /// 0 = all cores.
    pub threads: usize,
}

impl Default for CgOptions {
    fn default() -> Self {
        CgOptions { tol: 1e-9, max_iter: 20000, deadline: None, threads: 0 }
    }
}

/// What a CG solve did.
#[derive(Clone, Debug)]
pub struct CgReport {
    pub iterations: usize,
    /// Final ||r|| / ||b||.
    pub rel_residual: f64,
    pub converged: bool,
    pub timed_out: bool,
}

struct SharedVec(UnsafeCell<Vec<f64>>);
unsafe impl Sync for SharedVec {}
impl SharedVec {
    fn new(v: Vec<f64>) -> Self {
        SharedVec(UnsafeCell::new(v))
    }
    /// Safety: callers write only disjoint ranges between barriers and read only after one.
    #[allow(clippy::mut_from_ref)]
    unsafe fn get(&self) -> &mut Vec<f64> {
        unsafe { &mut *self.0.get() }
    }
    fn into_inner(self) -> Vec<f64> {
        self.0.into_inner()
    }
}

/// A sense-reversing spin barrier: workers spin briefly, then yield, so short phases cost
/// microseconds instead of a futex round trip.
struct SpinBarrier {
    n: usize,
    count: AtomicUsize,
    generation: AtomicUsize,
}

impl SpinBarrier {
    fn new(n: usize) -> Self {
        SpinBarrier { n, count: AtomicUsize::new(0), generation: AtomicUsize::new(0) }
    }
    fn wait(&self) {
        let g = self.generation.load(Ordering::Acquire);
        if self.count.fetch_add(1, Ordering::AcqRel) + 1 == self.n {
            self.count.store(0, Ordering::Relaxed);
            self.generation.fetch_add(1, Ordering::Release);
        } else {
            let mut spins = 0u32;
            while self.generation.load(Ordering::Acquire) == g {
                spins += 1;
                if spins < 2000 {
                    std::hint::spin_loop();
                } else {
                    std::thread::yield_now();
                }
            }
        }
    }
}

/// Block-Jacobi preconditioner: inverse of each node's 3x3 diagonal block (scalar Jacobi on
/// a block that will not invert).
pub fn block_jacobi(a: &BlockCsr) -> Vec<[f64; 9]> {
    (0..a.n)
        .map(|i| {
            let d = a.diag_block(i);
            mat3_inv(&d).unwrap_or_else(|| {
                let f = |v: f64| if v.abs() > 0.0 { 1.0 / v } else { 0.0 };
                [f(d[0]), 0.0, 0.0, 0.0, f(d[4]), 0.0, 0.0, 0.0, f(d[8])]
            })
        })
        .collect()
}

/// Solve A x = b for symmetric positive definite A with block-Jacobi preconditioned CG.
/// `x` holds the starting guess and receives the answer.
pub fn pcg(a: &BlockCsr, b: &[f64], x: &mut [f64], opts: &CgOptions) -> CgReport {
    let minv = block_jacobi(a);
    pcg_with(a, &minv, b, x, opts)
}

/// [`pcg`] with a given block-diagonal preconditioner (inverse blocks).
pub fn pcg_with(a: &BlockCsr, minv: &[[f64; 9]], b: &[f64], x: &mut [f64], opts: &CgOptions) -> CgReport {
    let n = a.n;
    let dim = 3 * n;
    assert_eq!(b.len(), dim);
    assert_eq!(x.len(), dim);
    let bnorm = dot(b, b).sqrt();
    if bnorm == 0.0 {
        x.iter_mut().for_each(|v| *v = 0.0);
        return CgReport { iterations: 0, rel_residual: 0.0, converged: true, timed_out: false };
    }
    let nt = threads_for(n, opts.threads);
    // Row ranges balanced by non-zeros.
    let mut ranges = Vec::with_capacity(nt);
    {
        let total = a.row_ptr[n];
        let mut start = 0;
        for t in 0..nt {
            let target = total * (t + 1) / nt;
            let mut end = start;
            while end < n && (a.row_ptr[end] < target || t == nt - 1) {
                end += 1;
            }
            ranges.push((start, end));
            start = end;
        }
    }
    let xs = SharedVec::new(x.to_vec());
    let r = SharedVec::new(vec![0.0; dim]);
    let z = SharedVec::new(vec![0.0; dim]);
    let p = SharedVec::new(vec![0.0; dim]);
    let q = SharedVec::new(vec![0.0; dim]);
    // partial sums: [t * 4 + k]
    let partial = SharedVec::new(vec![0.0; nt * 4]);
    let barrier = SpinBarrier::new(nt);
    let tol2 = (opts.tol * bnorm).powi(2);
    let result = std::sync::Mutex::new(None::<CgReport>);
    let check_every = 8usize;

    std::thread::scope(|s| {
        for (t, &(r0, r1)) in ranges.iter().enumerate() {
            let (xs, r, z, p, q, partial, barrier, result) = (&xs, &r, &z, &p, &q, &partial, &barrier, &result);
            let minv = minv;
            s.spawn(move || unsafe {
                let (o0, o1) = (3 * r0, 3 * r1);
                let apply_m = |rv: &[f64], zv: &mut [f64]| {
                    for i in r0..r1 {
                        let m = &minv[i];
                        let o = 3 * i;
                        let (a0, a1, a2) = (rv[o], rv[o + 1], rv[o + 2]);
                        zv[o] = m[0] * a0 + m[1] * a1 + m[2] * a2;
                        zv[o + 1] = m[3] * a0 + m[4] * a1 + m[5] * a2;
                        zv[o + 2] = m[6] * a0 + m[7] * a1 + m[8] * a2;
                    }
                };
                // r = b - A x ; z = M r ; p = z
                {
                    let xv = xs.get();
                    let rv = r.get();
                    a.mul_rows(r0, r1, xv, &mut rv[o0..o1]);
                    for k in o0..o1 {
                        rv[k] = b[k] - rv[k];
                    }
                    apply_m(rv, z.get());
                    let zv = z.get();
                    let pv = p.get();
                    pv[o0..o1].copy_from_slice(&zv[o0..o1]);
                    let pr = partial.get();
                    pr[t * 4] = dot(&rv[o0..o1], &zv[o0..o1]);
                    pr[t * 4 + 1] = dot(&rv[o0..o1], &rv[o0..o1]);
                }
                barrier.wait();
                let sum = |k: usize| -> f64 {
                    let pr = partial.get();
                    (0..nt).map(|tt| pr[tt * 4 + k]).sum()
                };
                let mut rz = sum(0);
                let mut rr = sum(1);
                let mut it = 0usize;
                let mut timed_out = false;
                loop {
                    if rr <= tol2 || it >= opts.max_iter || timed_out {
                        break;
                    }
                    barrier.wait(); // everyone has read the partials
                    // q = A p, partial p.q
                    {
                        let pv = p.get();
                        let qv = q.get();
                        a.mul_rows(r0, r1, pv, &mut qv[o0..o1]);
                        partial.get()[t * 4 + 2] = dot(&pv[o0..o1], &qv[o0..o1]);
                    }
                    barrier.wait();
                    let pq = sum(2);
                    if !(pq > 0.0) {
                        break; // breakdown: matrix not positive definite here
                    }
                    let alpha = rz / pq;
                    {
                        let xv = xs.get();
                        let rv = r.get();
                        let pv = p.get();
                        let qv = q.get();
                        for k in o0..o1 {
                            xv[k] += alpha * pv[k];
                            rv[k] -= alpha * qv[k];
                        }
                        apply_m(rv, z.get());
                        let zv = z.get();
                        let pr = partial.get();
                        pr[t * 4] = dot(&rv[o0..o1], &zv[o0..o1]);
                        pr[t * 4 + 1] = dot(&rv[o0..o1], &rv[o0..o1]);
                        // thread 0 decides the deadline so every thread agrees
                        if t == 0 {
                            let late = it % check_every == 0 && opts.deadline.is_some_and(|d| Instant::now() > d);
                            pr[3] = if late { 1.0 } else { 0.0 };
                        }
                    }
                    barrier.wait();
                    let rz_new = sum(0);
                    rr = sum(1);
                    timed_out = partial.get()[3] != 0.0;
                    let beta = rz_new / rz;
                    rz = rz_new;
                    {
                        let zv = z.get();
                        let pv = p.get();
                        for k in o0..o1 {
                            pv[k] = zv[k] + beta * pv[k];
                        }
                    }
                    it += 1;
                    barrier.wait(); // p complete before next A p
                }
                if t == 0 {
                    let rel = rr.sqrt() / bnorm;
                    *result.lock().unwrap() = Some(CgReport { iterations: it, rel_residual: rel, converged: rr <= tol2, timed_out: timed_out && rr > tol2 });
                }
            });
        }
    });
    x.copy_from_slice(&xs.into_inner());
    result.into_inner().unwrap().unwrap()
}

/// Run `f(chunk_index, range)` over `0..n` split into contiguous chunks on all cores.
pub fn par_chunks<F>(n: usize, threads: usize, f: F)
where
    F: Fn(usize, std::ops::Range<usize>) + Sync,
{
    let hw = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let nt = if threads == 0 { hw } else { threads }.clamp(1, n.max(1));
    if nt == 1 {
        f(0, 0..n);
        return;
    }
    std::thread::scope(|s| {
        for t in 0..nt {
            let f = &f;
            s.spawn(move || f(t, n * t / nt..n * (t + 1) / nt));
        }
    });
}

/// y = A x for a block matrix, rows split over threads.
pub fn par_mul(a: &BlockCsr, x: &[f64], y: &mut [f64], threads: usize) {
    let n = a.n;
    let nt = threads_for(n, threads);
    if nt <= 1 {
        a.mul(x, y);
        return;
    }
    let total = a.row_ptr[n];
    let mut bounds = vec![0usize];
    for t in 1..nt {
        let r = a.row_ptr.partition_point(|&p| p < total * t / nt).min(n);
        bounds.push(r.max(*bounds.last().unwrap()));
    }
    bounds.push(n);
    std::thread::scope(|s| {
        let mut rest: &mut [f64] = y;
        for t in 0..nt {
            let (r0, r1) = (bounds[t], bounds[t + 1]);
            let (mine, tail) = rest.split_at_mut(3 * (r1 - r0));
            rest = tail;
            s.spawn(move || a.mul_rows(r0, r1, x, mine));
        }
    });
}

// ---------------------------------------------------------------------------------------
// Scalar CSR and smoothed-aggregation algebraic multigrid

/// Scalar compressed-row matrix (coarse levels of the multigrid).
#[derive(Clone, Debug, Default)]
pub struct Csr {
    pub nrows: usize,
    pub ncols: usize,
    pub ptr: Vec<usize>,
    pub col: Vec<u32>,
    pub val: Vec<f64>,
}

impl Csr {
    pub fn from_block(a: &BlockCsr) -> Csr {
        let n = a.n;
        let mut ptr = Vec::with_capacity(3 * n + 1);
        ptr.push(0);
        let mut col = Vec::with_capacity(9 * a.nnz_blocks());
        let mut val = Vec::with_capacity(9 * a.nnz_blocks());
        for i in 0..n {
            for r in 0..3 {
                for k in a.row_ptr[i]..a.row_ptr[i + 1] {
                    let j = a.cols[k] as usize;
                    for c in 0..3 {
                        let v = a.vals[k][r * 3 + c];
                        if v != 0.0 {
                            col.push((3 * j + c) as u32);
                            val.push(v);
                        }
                    }
                }
                ptr.push(col.len());
            }
        }
        Csr { nrows: 3 * n, ncols: 3 * n, ptr, col, val }
    }

    pub fn mul(&self, x: &[f64], y: &mut [f64]) {
        for i in 0..self.nrows {
            let mut s = 0.0;
            for k in self.ptr[i]..self.ptr[i + 1] {
                s += self.val[k] * x[self.col[k] as usize];
            }
            y[i] = s;
        }
    }

    pub fn transpose(&self) -> Csr {
        let mut cnt = vec![0usize; self.ncols + 1];
        for &c in &self.col {
            cnt[c as usize + 1] += 1;
        }
        for i in 0..self.ncols {
            cnt[i + 1] += cnt[i];
        }
        let mut fill = cnt.clone();
        let mut col = vec![0u32; self.col.len()];
        let mut val = vec![0.0; self.val.len()];
        for i in 0..self.nrows {
            for k in self.ptr[i]..self.ptr[i + 1] {
                let c = self.col[k] as usize;
                col[fill[c]] = i as u32;
                val[fill[c]] = self.val[k];
                fill[c] += 1;
            }
        }
        Csr { nrows: self.ncols, ncols: self.nrows, ptr: cnt, col, val }
    }

    /// C = self * b, rows computed in parallel.
    pub fn matmul(&self, b: &Csr, threads: usize) -> Csr {
        assert_eq!(self.ncols, b.nrows);
        let n = self.nrows;
        let hw = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let work = self.val.len() * (b.val.len() / b.nrows.max(1) + 1);
        let nt = (if threads == 0 { hw } else { threads }).min((work / 2_000_000).max(1)).min(n.max(1));
        let chunk = n.div_ceil(nt).max(1);
        let parts: Vec<(Vec<usize>, Vec<u32>, Vec<f64>)> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..nt)
                .map(|t| {
                    s.spawn(move || {
                        let (r0, r1) = ((t * chunk).min(n), ((t + 1) * chunk).min(n));
                        let mut acc = vec![0.0; b.ncols];
                        let mut mark = vec![u32::MAX; b.ncols];
                        let mut cols: Vec<u32> = Vec::new();
                        let mut lens = Vec::with_capacity(r1 - r0);
                        let mut oc = Vec::new();
                        let mut ov = Vec::new();
                        for i in r0..r1 {
                            cols.clear();
                            for k in self.ptr[i]..self.ptr[i + 1] {
                                let a = self.val[k];
                                let j = self.col[k] as usize;
                                for q in b.ptr[j]..b.ptr[j + 1] {
                                    let c = b.col[q];
                                    if mark[c as usize] != i as u32 {
                                        mark[c as usize] = i as u32;
                                        acc[c as usize] = 0.0;
                                        cols.push(c);
                                    }
                                    acc[c as usize] += a * b.val[q];
                                }
                            }
                            cols.sort_unstable();
                            let mut len = 0;
                            for &c in &cols {
                                let v = acc[c as usize];
                                if v != 0.0 {
                                    oc.push(c);
                                    ov.push(v);
                                    len += 1;
                                }
                            }
                            lens.push(len);
                        }
                        (lens, oc, ov)
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let mut ptr = vec![0usize];
        let mut col = Vec::new();
        let mut val = Vec::new();
        for (lens, oc, ov) in parts {
            for l in lens {
                ptr.push(ptr.last().unwrap() + l);
            }
            col.extend(oc);
            val.extend(ov);
        }
        Csr { nrows: n, ncols: b.ncols, ptr, col, val }
    }

    fn diag(&self) -> Vec<f64> {
        (0..self.nrows)
            .map(|i| (self.ptr[i]..self.ptr[i + 1]).find(|&k| self.col[k] as usize == i).map(|k| self.val[k]).unwrap_or(0.0))
            .collect()
    }
}

/// A level operator: the fine level keeps the block matrix (fast, parallel), coarse levels
/// are scalar.
enum LevelOp {
    Block(BlockCsr),
    Scalar(Csr),
}

impl LevelOp {
    fn n(&self) -> usize {
        match self {
            LevelOp::Block(b) => b.dim(),
            LevelOp::Scalar(c) => c.nrows,
        }
    }
    fn mul(&self, x: &[f64], y: &mut [f64], threads: usize) {
        match self {
            LevelOp::Block(b) => par_mul(b, x, y, threads),
            LevelOp::Scalar(c) => c.mul(x, y),
        }
    }
}

struct Level {
    a: LevelOp,
    /// Inverse (block) diagonal used by the Chebyshev smoother, applied per dof group.
    dinv: Vec<f64>,
    /// Groups of dofs ("nodes"): dofs node_ptr[k]..node_ptr[k+1].
    node_ptr: Vec<usize>,
    lmax: f64,
    p: Csr,
    r: Csr,
}

/// Smoothed-aggregation algebraic multigrid for elasticity, used as a CG preconditioner.
/// The near-null space is the rigid body motions of the nodes, so coarse levels keep
/// translations and rotations. One V-cycle with Chebyshev smoothing per application.
pub struct Amg {
    levels: Vec<Level>,
    coarse_chol: Vec<f64>,
    coarse_n: usize,
    threads: usize,
    pub setup_levels: Vec<usize>,
    /// Chebyshev degree on the finest level.
    pub fine_degree: usize,
    /// Chebyshev degree on coarser levels.
    pub coarse_degree: usize,
}

fn apply_dinv(dinv: &[f64], node_ptr: &[usize], r: &[f64], z: &mut [f64]) {
    // dinv stores a dense inverse block per node, packed
    let mut off = 0;
    for k in 0..node_ptr.len() - 1 {
        let (a, b) = (node_ptr[k], node_ptr[k + 1]);
        let m = b - a;
        for i in 0..m {
            let mut s = 0.0;
            for j in 0..m {
                s += dinv[off + i * m + j] * r[a + j];
            }
            z[a + i] = s;
        }
        off += m * m;
    }
}

/// Dense inverse diagonal blocks of a scalar matrix for the given dof groups.
fn block_diag_inv(diag_block: &dyn Fn(usize, usize) -> f64, node_ptr: &[usize]) -> Vec<f64> {
    let mut out = Vec::new();
    for k in 0..node_ptr.len() - 1 {
        let (a, b) = (node_ptr[k], node_ptr[k + 1]);
        let m = b - a;
        let mut blk: Vec<f64> = (0..m * m).map(|t| diag_block(a + t / m, a + t % m)).collect();
        if !invert_dense(&mut blk, m) {
            // fall back to scalar Jacobi on this block
            let d: Vec<f64> = (0..m).map(|i| diag_block(a + i, a + i)).collect();
            blk = vec![0.0; m * m];
            for i in 0..m {
                blk[i * m + i] = if d[i].abs() > 0.0 { 1.0 / d[i] } else { 0.0 };
            }
        }
        out.extend(blk);
    }
    out
}

/// In-place inverse of a small dense SPD-ish matrix (Gauss-Jordan with pivoting).
fn invert_dense(a: &mut [f64], n: usize) -> bool {
    let mut inv = vec![0.0; n * n];
    for i in 0..n {
        inv[i * n + i] = 1.0;
    }
    let scale = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for c in 0..n {
        let p = (c..n).max_by(|&x, &y| a[x * n + c].abs().partial_cmp(&a[y * n + c].abs()).unwrap()).unwrap();
        if a[p * n + c].abs() <= 1e-13 * scale {
            return false;
        }
        for j in 0..n {
            a.swap(c * n + j, p * n + j);
            inv.swap(c * n + j, p * n + j);
        }
        let d = a[c * n + c];
        for j in 0..n {
            a[c * n + j] /= d;
            inv[c * n + j] /= d;
        }
        for r in 0..n {
            if r != c {
                let f = a[r * n + c];
                if f != 0.0 {
                    for j in 0..n {
                        a[r * n + j] -= f * a[c * n + j];
                        inv[r * n + j] -= f * inv[c * n + j];
                    }
                }
            }
        }
    }
    a.copy_from_slice(&inv);
    true
}

/// Largest eigenvalue of D^-1 A by power iteration.
fn estimate_lmax(a: &LevelOp, dinv: &[f64], node_ptr: &[usize], threads: usize) -> f64 {
    let n = a.n();
    let mut x: Vec<f64> = (0..n).map(|i| 1.0 + ((i * 2654435761) % 1000) as f64 / 1000.0).collect();
    let mut y = vec![0.0; n];
    let mut z = vec![0.0; n];
    let mut lam = 1.0;
    for _ in 0..12 {
        a.mul(&x, &mut y, threads);
        apply_dinv(dinv, node_ptr, &y, &mut z);
        let nz = dot(&z, &z).sqrt();
        let nx = dot(&x, &x).sqrt();
        if nz == 0.0 || nx == 0.0 {
            break;
        }
        lam = nz / nx;
        for i in 0..n {
            x[i] = z[i] / nz;
        }
    }
    lam
}

/// Largest eigenvalue of D^-1 A for scalar D (a few power steps; used to damp the
/// prolongator smoother, where a rough value is enough).
fn estimate_lmax_scalar(a: &Csr, dinv: &[f64]) -> f64 {
    let n = a.nrows;
    let mut x: Vec<f64> = (0..n).map(|i| 1.0 + ((i * 2654435761) % 1000) as f64 / 1000.0).collect();
    let mut y = vec![0.0; n];
    let mut lam = 1.0;
    for _ in 0..8 {
        a.mul(&x, &mut y);
        for i in 0..n {
            y[i] *= dinv[i];
        }
        let ny = dot(&y, &y).sqrt();
        let nx = dot(&x, &x).sqrt();
        if ny == 0.0 || nx == 0.0 {
            break;
        }
        lam = ny / nx;
        for i in 0..n {
            x[i] = y[i] / ny;
        }
    }
    lam
}

/// Group strength graph and greedy aggregation over dof groups.
fn aggregate(a: &Csr, node_ptr: &[usize], theta: f64) -> (Vec<u32>, usize) {
    let nn = node_ptr.len() - 1;
    let mut node_of = vec![0u32; a.nrows];
    for k in 0..nn {
        for d in node_ptr[k]..node_ptr[k + 1] {
            node_of[d] = k as u32;
        }
    }
    // block Frobenius norms
    let mut strong: Vec<Vec<u32>> = vec![Vec::new(); nn];
    let mut dnorm = vec![0.0; nn];
    let mut rows: Vec<HashMapLite> = Vec::with_capacity(nn);
    for k in 0..nn {
        let mut m = HashMapLite::default();
        for d in node_ptr[k]..node_ptr[k + 1] {
            for q in a.ptr[d]..a.ptr[d + 1] {
                let j = node_of[a.col[q] as usize];
                m.add(j, a.val[q] * a.val[q]);
            }
        }
        dnorm[k] = m.get(k as u32).sqrt();
        rows.push(m);
    }
    for k in 0..nn {
        for &(j, v) in &rows[k].items {
            if j as usize != k && v.sqrt() >= theta * (dnorm[k] * dnorm[j as usize]).sqrt() {
                strong[k].push(j);
            }
        }
    }
    drop(rows);
    const NO: u32 = u32::MAX;
    let mut agg = vec![NO; nn];
    let mut na = 0u32;
    // pass 1: roots whose strong neighbours are all free
    for k in 0..nn {
        if agg[k] != NO || strong[k].is_empty() {
            continue;
        }
        if strong[k].iter().all(|&j| agg[j as usize] == NO) {
            agg[k] = na;
            for &j in &strong[k] {
                agg[j as usize] = na;
            }
            na += 1;
        }
    }
    // pass 2: join a neighbouring aggregate
    let snapshot = agg.clone();
    for k in 0..nn {
        if agg[k] != NO {
            continue;
        }
        if let Some(&j) = strong[k].iter().find(|&&j| snapshot[j as usize] != NO) {
            agg[k] = snapshot[j as usize];
        }
    }
    // pass 3: leftovers form aggregates with free strong neighbours
    for k in 0..nn {
        if agg[k] != NO {
            continue;
        }
        agg[k] = na;
        for &j in &strong[k] {
            if agg[j as usize] == NO {
                agg[j as usize] = na;
            }
        }
        na += 1;
    }
    (agg, na as usize)
}

#[derive(Default)]
struct HashMapLite {
    items: Vec<(u32, f64)>,
}
impl HashMapLite {
    fn add(&mut self, k: u32, v: f64) {
        if let Some(e) = self.items.iter_mut().find(|e| e.0 == k) {
            e.1 += v;
        } else {
            self.items.push((k, v));
        }
    }
    fn get(&self, k: u32) -> f64 {
        self.items.iter().find(|e| e.0 == k).map(|e| e.1).unwrap_or(0.0)
    }
}

/// Tentative prolongator from aggregates and near-null space `b` (ndof x k, row-major):
/// per aggregate a thin QR; dependent columns are dropped. Returns T, the coarse near-null
/// space and the coarse dof groups.
fn tentative(agg: &[u32], na: usize, node_ptr: &[usize], b: &[f64], k: usize) -> (Csr, Vec<f64>, Vec<usize>) {
    let nn = node_ptr.len() - 1;
    let ndof = node_ptr[nn];
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); na];
    for nd in 0..nn {
        members[agg[nd] as usize].push(nd);
    }
    // entries per fine dof: (coarse col, value)
    let mut rows: Vec<Vec<(u32, f64)>> = vec![Vec::new(); ndof];
    let mut bc: Vec<f64> = Vec::new();
    let mut cptr = vec![0usize];
    let mut ccol = 0usize;
    for m in &members {
        let dofs: Vec<usize> = m.iter().flat_map(|&nd| node_ptr[nd]..node_ptr[nd + 1]).collect();
        let r = dofs.len();
        // local B (r x k)
        let mut q: Vec<Vec<f64>> = (0..k).map(|c| dofs.iter().map(|&d| b[d * k + c]).collect()).collect();
        let mut rmat = vec![0.0; k * k]; // R (kept x k), row per kept column
        let mut kept: Vec<usize> = Vec::new();
        let colnorm0: Vec<f64> = q.iter().map(|c| dot(c, c).sqrt()).collect();
        let mut qk: Vec<Vec<f64>> = Vec::new();
        for c in 0..k {
            let mut v = std::mem::take(&mut q[c]);
            let mut coeffs = vec![0.0; qk.len()];
            for _ in 0..2 {
                for (t, qq) in qk.iter().enumerate() {
                    let h = dot(qq, &v);
                    coeffs[t] += h;
                    for i in 0..r {
                        v[i] -= h * qq[i];
                    }
                }
            }
            for (t, &h) in coeffs.iter().enumerate() {
                rmat[t * k + c] = h;
            }
            let nv = dot(&v, &v).sqrt();
            if nv > 1e-8 * colnorm0[c].max(1e-300) && nv > 0.0 {
                for x in v.iter_mut() {
                    *x /= nv;
                }
                rmat[qk.len() * k + c] = nv;
                kept.push(c);
                qk.push(v);
            }
        }
        let kk = qk.len();
        for (t, qq) in qk.iter().enumerate() {
            for (i, &d) in dofs.iter().enumerate() {
                if qq[i] != 0.0 {
                    rows[d].push(((ccol + t) as u32, qq[i]));
                }
            }
        }
        for t in 0..kk {
            for c in 0..k {
                bc.push(rmat[t * k + c]);
            }
        }
        ccol += kk;
        cptr.push(ccol);
    }
    let mut ptr = vec![0usize];
    let mut col = Vec::new();
    let mut val = Vec::new();
    for r in rows {
        for (c, v) in r {
            col.push(c);
            val.push(v);
        }
        ptr.push(col.len());
    }
    (Csr { nrows: ndof, ncols: ccol, ptr, col, val }, bc, cptr)
}

/// A fixed interpolation from coarse nodes to fine ones: per fine node, (coarse node, 3x3
/// block) pairs (a quadratic mesh's mid-side node: half of each corner's motion).
#[derive(Clone, Debug, Default)]
pub struct NodeInterp {
    pub nc: usize,
    pub rows: Vec<Vec<(u32, [f64; 9])>>,
}

fn is_scaled_identity(m: &[f64; 9]) -> Option<f64> {
    (m[1] == 0.0 && m[2] == 0.0 && m[3] == 0.0 && m[5] == 0.0 && m[6] == 0.0 && m[7] == 0.0 && m[0] == m[4] && m[4] == m[8]).then_some(m[0])
}

fn mat3_tmul(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] {
    // a^T b
    let mut c = [0.0; 9];
    for i in 0..3 {
        for j in 0..3 {
            c[i * 3 + j] = a[i] * b[j] + a[3 + i] * b[3 + j] + a[6 + i] * b[6 + j];
        }
    }
    c
}

/// P^T A P for block matrix `a` and node interpolation `p`, row by coarse row in parallel.
pub fn galerkin_blocks(a: &BlockCsr, p: &NodeInterp, threads: usize) -> BlockCsr {
    let nc = p.nc;
    // fine nodes each coarse node interpolates to
    let mut cnt = vec![0usize; nc + 1];
    for row in &p.rows {
        for &(c, _) in row {
            cnt[c as usize + 1] += 1;
        }
    }
    for i in 0..nc {
        cnt[i + 1] += cnt[i];
    }
    let mut fill = cnt.clone();
    let mut tlist = vec![(0u32, [0.0; 9]); cnt[nc]];
    for (i, row) in p.rows.iter().enumerate() {
        for &(c, b) in row {
            tlist[fill[c as usize]] = (i as u32, b);
            fill[c as usize] += 1;
        }
    }
    let hw = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let nt = (if threads == 0 { hw } else { threads }).clamp(1, (nc / 256).max(1));
    let chunk = nc.div_ceil(nt).max(1);
    let parts: Vec<(Vec<usize>, Vec<u32>, Vec<[f64; 9]>)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..nt)
            .map(|t| {
                let (cnt, tlist) = (&cnt, &tlist);
                s.spawn(move || {
                    let (c0, c1) = ((t * chunk).min(nc), ((t + 1) * chunk).min(nc));
                    let mut pos = vec![usize::MAX; nc];
                    let mut lens = Vec::with_capacity(c1 - c0);
                    let (mut cols, mut vals): (Vec<u32>, Vec<[f64; 9]>) = (Vec::new(), Vec::new());
                    for c in c0..c1 {
                        let start = cols.len();
                        for &(i, pic) in &tlist[cnt[c]..cnt[c + 1]] {
                            let wi = is_scaled_identity(&pic);
                            let i = i as usize;
                            for q in a.row_ptr[i]..a.row_ptr[i + 1] {
                                let j = a.cols[q] as usize;
                                let aij = &a.vals[q];
                                // P_ic^T A_ij
                                let left = match wi {
                                    Some(w) => aij.map(|x| x * w),
                                    None => mat3_tmul(&pic, aij),
                                };
                                for &(d, pjd) in &p.rows[j] {
                                    let blk = match is_scaled_identity(&pjd) {
                                        Some(w) => left.map(|x| x * w),
                                        None => mat3_mul(&left, &pjd),
                                    };
                                    let d = d as usize;
                                    if pos[d] == usize::MAX || pos[d] < start {
                                        pos[d] = cols.len();
                                        cols.push(d as u32);
                                        vals.push(blk);
                                    } else {
                                        let dst = &mut vals[pos[d]];
                                        for k in 0..9 {
                                            dst[k] += blk[k];
                                        }
                                    }
                                }
                            }
                        }
                        // sort the row by column
                        let mut order: Vec<usize> = (start..cols.len()).collect();
                        order.sort_unstable_by_key(|&k| cols[k]);
                        let rc: Vec<u32> = order.iter().map(|&k| cols[k]).collect();
                        let rv: Vec<[f64; 9]> = order.iter().map(|&k| vals[k]).collect();
                        cols.truncate(start);
                        vals.truncate(start);
                        cols.extend(rc);
                        vals.extend(rv);
                        lens.push(cols.len() - start);
                    }
                    (lens, cols, vals)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut row_ptr = vec![0usize];
    let (mut cols, mut vals) = (Vec::new(), Vec::new());
    for (lens, c, v) in parts {
        for l in lens {
            row_ptr.push(row_ptr.last().unwrap() + l);
        }
        cols.extend(c);
        vals.extend(v);
    }
    BlockCsr { n: nc, row_ptr, cols, vals }
}

impl Amg {
    /// Build the hierarchy for block matrix `a` with near-null space `b` (3n x 6, row-major).
    pub fn new(a: &BlockCsr, b: &[f64], threads: usize) -> Amg {
        let fine_ptr: Vec<usize> = (0..=a.n).map(|i| 3 * i).collect();
        Amg::coarsen_from(Vec::new(), LevelOp::Block(a.clone()), Csr::from_block(a), fine_ptr, b.to_vec(), vec![a.dim()], threads)
    }

    /// A hierarchy whose first coarsening is the fixed node interpolation `p0` (a quadratic
    /// mesh's corner nodes: p-multigrid), its operator P0^T A P0 then coarsened by smoothed
    /// aggregation with near-null space `bc` (the coarse nodes' rigid motions, 3 nc x 6).
    /// The coarse operator of a quadratic elasticity matrix is about as sparse as a linear
    /// one's on a seventh of the unknowns, so the hierarchy costs a fraction of aggregating the
    /// quadratic matrix itself, and the Chebyshev smoother on the quadratic level takes the
    /// high-frequency error.
    pub fn new_p(a: &BlockCsr, p0: &NodeInterp, bc: &[f64], threads: usize) -> Amg {
        let dbg = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();
        let t0 = Instant::now();
        let n = a.n;
        let fine_ptr: Vec<usize> = (0..=n).map(|i| 3 * i).collect();
        let ac = galerkin_blocks(a, p0, threads);
        let t1 = Instant::now();
        // level 0: the quadratic matrix, block-Jacobi Chebyshev smoothing
        let dinv: Vec<f64> = (0..n)
            .flat_map(|i| {
                let d = a.diag_block(i);
                mat3_inv(&d).unwrap_or_else(|| {
                    let mut m = [0.0; 9];
                    for k in 0..3 {
                        m[k * 4] = if d[k * 4].abs() > 0.0 { 1.0 / d[k * 4] } else { 0.0 };
                    }
                    m
                })
            })
            .collect();
        let op = LevelOp::Block(a.clone());
        let lmax = estimate_lmax(&op, &dinv, &fine_ptr, threads);
        // the interpolation as a scalar matrix
        let (mut ptr, mut col, mut val) = (vec![0usize], Vec::new(), Vec::new());
        for row in &p0.rows {
            for r in 0..3 {
                for &(c, ref blk) in row {
                    for q in 0..3 {
                        let v = blk[r * 3 + q];
                        if v != 0.0 {
                            col.push(3 * c + q as u32);
                            val.push(v);
                        }
                    }
                }
                ptr.push(col.len());
            }
        }
        let p = Csr { nrows: 3 * n, ncols: 3 * p0.nc, ptr, col, val };
        let r = p.transpose();
        if dbg {
            eprintln!("    amg p-level: galerkin {:?}, smoother {:?}, coarse blocks {} for {} nodes", t1 - t0, t1.elapsed(), ac.nnz_blocks(), ac.n);
        }
        let levels = vec![Level { a: op, dinv, node_ptr: fine_ptr, lmax, p, r }];
        let cptr: Vec<usize> = (0..=ac.n).map(|i| 3 * i).collect();
        let scalar = Csr::from_block(&ac);
        let sizes = vec![a.dim(), ac.dim()];
        let mut amg = Amg::coarsen_from(levels, LevelOp::Block(ac), scalar, cptr, bc.to_vec(), sizes, threads);
        // The corner level is a fine mesh's operator still: smoothed a little harder. The
        // quadratic level's products are the costly ones (memory-bound): degree 2 there costs
        // 5 of them per iteration against 7, for a couple more iterations.
        amg.coarse_degree = 2;
        amg.fine_degree = 2;
        amg
    }

    /// Smoothed aggregation from operator `cur_op` (also as `cur_scalar`), with dof groups
    /// `cur_ptr` and near-null space `cur_b`, below the given levels.
    fn coarsen_from(mut levels: Vec<Level>, mut cur_op: LevelOp, mut cur_scalar: Csr, mut cur_ptr: Vec<usize>, mut cur_b: Vec<f64>, mut sizes: Vec<usize>, threads: usize) -> Amg {
        let k = 6;
        let first = levels.len();
        let dbg = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();
        let mut tm = Instant::now();
        let mut lap = |what: &str| {
            if dbg {
                eprintln!("    amg {what}: {:?}", tm.elapsed());
            }
            tm = Instant::now();
        };
        lap("from_block");
        loop {
            let n = cur_scalar.nrows;
            if n <= 1200 || levels.len() >= 8 {
                break;
            }
            let theta = if levels.len() == first { 0.08 } else { 0.04 };
            let (agg, na) = aggregate(&cur_scalar, &cur_ptr, theta);
            lap("aggregate");
            let (t, bc, cptr) = tentative(&agg, na, &cur_ptr, &cur_b, k);
            lap("tentative");
            if t.ncols as f64 > 0.7 * n as f64 {
                break; // not coarsening
            }
            // smoothing of the prolongator: P = T - w D^-1 A T, with scalar D
            let dg = cur_scalar.diag();
            let dinv_s: Vec<f64> = dg.iter().map(|d| if d.abs() > 0.0 { 1.0 / d } else { 0.0 }).collect();
            let lam = estimate_lmax_scalar(&cur_scalar, &dinv_s);
            let w = 4.0 / (3.0 * lam.max(1e-300));
            lap("lmax scalar");
            let at = cur_scalar.matmul(&t, threads);
            lap("A*T");
            let p = {
                // P = T - w D^-1 (A T): merge rows
                let mut ptr = vec![0usize];
                let mut col = Vec::with_capacity(at.col.len());
                let mut val = Vec::with_capacity(at.col.len());
                for i in 0..n {
                    let (mut x, xe) = (t.ptr[i], t.ptr[i + 1]);
                    let (mut y, ye) = (at.ptr[i], at.ptr[i + 1]);
                    let f = -w * dinv_s[i];
                    while x < xe || y < ye {
                        let cx = if x < xe { t.col[x] } else { u32::MAX };
                        let cy = if y < ye { at.col[y] } else { u32::MAX };
                        if cx == cy {
                            col.push(cx);
                            val.push(t.val[x] + f * at.val[y]);
                            x += 1;
                            y += 1;
                        } else if cx < cy {
                            col.push(cx);
                            val.push(t.val[x]);
                            x += 1;
                        } else {
                            col.push(cy);
                            val.push(f * at.val[y]);
                            y += 1;
                        }
                    }
                    ptr.push(col.len());
                }
                Csr { nrows: n, ncols: t.ncols, ptr, col, val }
            };
            drop(at);
            let r = p.transpose();
            lap("P, R");
            let ap = cur_scalar.matmul(&p, threads);
            lap("A*P");
            let ac = r.matmul(&ap, threads);
            lap("R*AP");
            if dbg { eprintln!("    nnz A {} P {} Ac {}", cur_scalar.val.len(), p.val.len(), ac.val.len()); }
            drop(ap);
            // smoother data for this level
            let a_ref = &cur_scalar;
            let lookup = |i: usize, j: usize| -> f64 {
                let (s, e) = (a_ref.ptr[i], a_ref.ptr[i + 1]);
                a_ref.col[s..e].binary_search(&(j as u32)).map(|q| a_ref.val[s + q]).unwrap_or(0.0)
            };
            let dinv = block_diag_inv(&lookup, &cur_ptr);
            lap("block dinv");
            let lmax = estimate_lmax(&cur_op, &dinv, &cur_ptr, threads);
            lap("lmax");
            sizes.push(ac.nrows);
            let op = std::mem::replace(&mut cur_op, LevelOp::Scalar(ac.clone()));
            levels.push(Level { a: op, dinv, node_ptr: cur_ptr.clone(), lmax, p, r });
            cur_scalar = ac;
            cur_ptr = cptr;
            cur_b = bc;
        }
        // coarsest: dense Cholesky
        let n = cur_scalar.nrows;
        let mut dense = vec![0.0; n * n];
        for i in 0..n {
            for q in cur_scalar.ptr[i]..cur_scalar.ptr[i + 1] {
                dense[i * n + cur_scalar.col[q] as usize] = cur_scalar.val[q];
            }
        }
        let maxd = (0..n).map(|i| dense[i * n + i].abs()).fold(0.0, f64::max);
        let chol = cholesky(&mut dense, n, maxd);
        let _ = chol;
        Amg { levels, coarse_chol: dense, coarse_n: n, threads, setup_levels: sizes, fine_degree: 3, coarse_degree: 1 }
    }

    fn coarse_solve(&self, b: &[f64], x: &mut [f64]) {
        let n = self.coarse_n;
        let l = &self.coarse_chol;
        let mut y = b.to_vec();
        for i in 0..n {
            let mut s = y[i];
            for j in 0..i {
                s -= l[i * n + j] * y[j];
            }
            y[i] = s / l[i * n + i];
        }
        for i in (0..n).rev() {
            let mut s = y[i];
            for j in i + 1..n {
                s -= l[j * n + i] * x[j];
            }
            x[i] = s / l[i * n + i];
        }
    }

    /// Chebyshev smoothing of A x = b (degree 3) on [lmax/30, 1.1 lmax] of D^-1 A.
    fn smooth(&self, lv: &Level, b: &[f64], x: &mut [f64], zero_start: bool, degree: usize) {
        let n = b.len();
        let hi = 1.1 * lv.lmax;
        let lo = hi / 30.0;
        let theta = 0.5 * (hi + lo);
        let delta = 0.5 * (hi - lo);
        let sigma = theta / delta;
        let mut rho = 1.0 / sigma;
        let mut r = vec![0.0; n];
        let mut z = vec![0.0; n];
        let mut d = vec![0.0; n];
        if zero_start {
            r.copy_from_slice(b);
        } else {
            lv.a.mul(x, &mut r, self.threads);
            for i in 0..n {
                r[i] = b[i] - r[i];
            }
        }
        apply_dinv(&lv.dinv, &lv.node_ptr, &r, &mut z);
        for i in 0..n {
            d[i] = z[i] / theta;
        }
        let mut ad = vec![0.0; n];
        for step in 0..degree {
            for i in 0..n {
                x[i] = if zero_start && step == 0 { d[i] } else { x[i] + d[i] };
            }
            if step + 1 == degree {
                break;
            }
            lv.a.mul(&d, &mut ad, self.threads);
            for i in 0..n {
                r[i] -= ad[i];
            }
            apply_dinv(&lv.dinv, &lv.node_ptr, &r, &mut z);
            let rho_new = 1.0 / (2.0 * sigma - rho);
            for i in 0..n {
                d[i] = rho_new * rho * d[i] + 2.0 * rho_new / delta * z[i];
            }
            rho = rho_new;
        }
    }

    fn vcycle(&self, lvl: usize, b: &[f64], x: &mut [f64]) {
        if lvl == self.levels.len() {
            self.coarse_solve(b, x);
            return;
        }
        let lv = &self.levels[lvl];
        let n = b.len();
        let degree = if lvl == 0 { self.fine_degree } else { self.coarse_degree };
        self.smooth(lv, b, x, true, degree);
        let mut r = vec![0.0; n];
        lv.a.mul(x, &mut r, self.threads);
        for i in 0..n {
            r[i] = b[i] - r[i];
        }
        let mut rc = vec![0.0; lv.r.nrows];
        lv.r.mul(&r, &mut rc);
        let mut xc = vec![0.0; lv.r.nrows];
        self.vcycle(lvl + 1, &rc, &mut xc);
        let mut e = vec![0.0; n];
        lv.p.mul(&xc, &mut e);
        for i in 0..n {
            x[i] += e[i];
        }
        self.smooth(lv, b, x, false, degree);
    }

    /// z = M^-1 r (one V-cycle).
    pub fn apply(&self, r: &[f64], z: &mut [f64]) {
        z.iter_mut().for_each(|v| *v = 0.0);
        self.vcycle(0, r, z);
    }
}

/// Dense Cholesky in place (lower triangle). Non-positive pivots are lifted slightly so the
/// coarse solve stays usable as a preconditioner.
fn cholesky(a: &mut [f64], n: usize, scale: f64) -> bool {
    let mut ok = true;
    for j in 0..n {
        let mut s = a[j * n + j];
        for k in 0..j {
            s -= a[j * n + k] * a[j * n + k];
        }
        if !(s > 1e-12 * scale) {
            ok = false;
            s = 1e-12 * scale.max(1e-300);
        }
        let d = s.sqrt();
        a[j * n + j] = d;
        // Each row below takes its own sum from what is there already.
        let below = |a: &[f64], i: usize| {
            let mut t = a[i * n + j];
            for k in 0..j {
                t -= a[i * n + k] * a[j * n + k];
            }
            t / d
        };
        let rows = n - j - 1;
        if rows * j < 1 << 15 {
            for i in j + 1..n {
                a[i * n + j] = below(a, i);
            }
            continue;
        }
        // Enough to share out: the rows in runs, every sum made as it is one after another.
        let per = rows.div_ceil(8);
        let done = {
            let a = &*a;
            crate::pool::map(rows.div_ceil(per), |c| (j + 1 + c * per..(j + 1 + (c + 1) * per).min(n)).map(|i| below(a, i)).collect::<Vec<f64>>())
        };
        for (i, t) in (j + 1..n).zip(done.into_iter().flatten()) {
            a[i * n + j] = t;
        }
    }
    ok
}

/// Preconditioned CG with any preconditioner; parallel matrix products.
pub fn pcg_prec(a: &BlockCsr, b: &[f64], x: &mut [f64], prec: &dyn Fn(&[f64], &mut [f64]), opts: &CgOptions) -> CgReport {
    let n = b.len();
    let bnorm = dot(b, b).sqrt();
    if bnorm == 0.0 {
        x.iter_mut().for_each(|v| *v = 0.0);
        return CgReport { iterations: 0, rel_residual: 0.0, converged: true, timed_out: false };
    }
    let mut r = vec![0.0; n];
    par_mul(a, x, &mut r, opts.threads);
    for i in 0..n {
        r[i] = b[i] - r[i];
    }
    let mut z = vec![0.0; n];
    prec(&r, &mut z);
    let mut p = z.clone();
    let mut q = vec![0.0; n];
    let mut rz = dot(&r, &z);
    let tol2 = (opts.tol * bnorm).powi(2);
    let mut rr = dot(&r, &r);
    let mut it = 0;
    let mut timed_out = false;
    while rr > tol2 && it < opts.max_iter {
        // a handful of iterations always run, so a spent budget still gives a usable answer
        if it >= 8 && opts.deadline.is_some_and(|d| Instant::now() > d) {
            timed_out = true;
            break;
        }
        par_mul(a, &p, &mut q, opts.threads);
        let pq = dot(&p, &q);
        if !(pq > 0.0) {
            break;
        }
        let alpha = rz / pq;
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * q[i];
        }
        prec(&r, &mut z);
        let rz_new = dot(&r, &z);
        rr = dot(&r, &r);
        let beta = rz_new / rz;
        rz = rz_new;
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
        it += 1;
    }
    CgReport { iterations: it, rel_residual: rr.sqrt() / bnorm, converged: rr <= tol2, timed_out }
}

/// Rigid body modes of nodes (3n x 6, row-major), centred and scaled, with each node's
/// projector applied so held directions carry no motion.
pub fn rigid_modes(nodes: &[[f64; 3]], proj: Option<&[[f64; 9]]>) -> Vec<f64> {
    let n = nodes.len();
    let mut c = [0.0; 3];
    for p in nodes {
        for k in 0..3 {
            c[k] += p[k] / n as f64;
        }
    }
    let mut ext: f64 = 0.0;
    for p in nodes {
        ext = ext.max(((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt());
    }
    let ext = ext.max(1e-12);
    let mut b = vec![0.0; 3 * n * 6];
    for (i, p) in nodes.iter().enumerate() {
        let r = [(p[0] - c[0]) / ext, (p[1] - c[1]) / ext, (p[2] - c[2]) / ext];
        // translations
        let mut m = [[0.0; 6]; 3];
        m[0][0] = 1.0;
        m[1][1] = 1.0;
        m[2][2] = 1.0;
        // rotations: e_k x r
        m[1][3] = -r[2];
        m[2][3] = r[1];
        m[0][4] = r[2];
        m[2][4] = -r[0];
        m[0][5] = -r[1];
        m[1][5] = r[0];
        if let Some(pr) = proj {
            let q = &pr[i];
            let mut mm = [[0.0; 6]; 3];
            for a in 0..3 {
                for col in 0..6 {
                    mm[a][col] = q[a * 3] * m[0][col] + q[a * 3 + 1] * m[1][col] + q[a * 3 + 2] * m[2][col];
                }
            }
            m = mm;
        }
        for a in 0..3 {
            for col in 0..6 {
                b[(3 * i + a) * 6 + col] = m[a][col];
            }
        }
    }
    b
}

/// Eigenvalues and eigenvectors of a symmetric tridiagonal matrix (diagonal `d`, off-diagonal
/// `e`, `e.len() == d.len() - 1`) by implicit QL. Returns eigenvalues ascending and the
/// matching eigenvectors as columns: `vecs[k]` is the k-th eigenvector.
pub fn tridiag_eigen(d: &[f64], e: &[f64]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = d.len();
    let mut d = d.to_vec();
    let mut e: Vec<f64> = e.iter().copied().chain(std::iter::once(0.0)).collect();
    e.truncate(n);
    // z[i][k]: component i of eigenvector k
    let mut z = vec![vec![0.0; n]; n];
    for (i, zi) in z.iter_mut().enumerate() {
        zi[i] = 1.0;
    }
    for l in 0..n {
        let mut iter = 0;
        loop {
            let mut m = l;
            while m + 1 < n {
                let dd = d[m].abs() + d[m + 1].abs();
                if e[m].abs() <= f64::EPSILON * dd {
                    break;
                }
                m += 1;
            }
            if m == l {
                break;
            }
            iter += 1;
            if iter > 60 {
                break;
            }
            let mut g = (d[l + 1] - d[l]) / (2.0 * e[l]);
            let mut r = g.dhypot(1.0);
            g = d[m] - d[l] + e[l] / (g + if g >= 0.0 { r.abs() } else { -r.abs() });
            let (mut s, mut c, mut p) = (1.0, 1.0, 0.0);
            let mut i = m;
            let mut early = false;
            while i > l {
                i -= 1;
                let f = s * e[i];
                let b = c * e[i];
                r = f.dhypot(g);
                e[i + 1] = r;
                if r == 0.0 {
                    d[i + 1] -= p;
                    e[m] = 0.0;
                    early = true;
                    break;
                }
                s = f / r;
                c = g / r;
                g = d[i + 1] - p;
                r = (d[i] - g) * s + 2.0 * c * b;
                p = s * r;
                d[i + 1] = g + p;
                g = c * r - b;
                for zk in z.iter_mut() {
                    let f2 = zk[i + 1];
                    zk[i + 1] = s * zk[i] + c * f2;
                    zk[i] = c * zk[i] - s * f2;
                }
            }
            if early {
                continue;
            }
            d[l] -= p;
            e[l] = g;
            e[m] = 0.0;
        }
    }
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| d[a].partial_cmp(&d[b]).unwrap_or(std::cmp::Ordering::Equal));
    let vals = idx.iter().map(|&k| d[k]).collect();
    let vecs = idx.iter().map(|&k| (0..n).map(|i| z[i][k]).collect()).collect();
    (vals, vecs)
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;

    fn laplace3(n: usize) -> BlockCsr {
        // block tridiagonal: diag 4I (+ coupling inside block), off -I
        let adj: Vec<Vec<u32>> = (0..n).map(|i| {
            let mut v = vec![];
            if i > 0 { v.push(i as u32 - 1); }
            if i + 1 < n { v.push(i as u32 + 1); }
            v
        }).collect();
        let mut a = BlockCsr::from_adjacency(&adj);
        for i in 0..n {
            a.add_block(i, i, &[4.0, 0.5, 0.0, 0.5, 4.0, 0.2, 0.0, 0.2, 4.0]);
            if i > 0 { a.add_block(i, i - 1, &[-1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0]); }
            if i + 1 < n { a.add_block(i, i + 1, &[-1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, -1.0]); }
        }
        a
    }

    #[test]
    fn cg_solves_block_system() {
        for &threads in &[1usize, 4] {
            let n = 20000;
            let a = laplace3(n);
            let xs: Vec<f64> = (0..3 * n).map(|i| ((i * 7919) % 13) as f64 - 6.0).collect();
            let mut b = vec![0.0; 3 * n];
            a.mul(&xs, &mut b);
            let mut x = vec![0.0; 3 * n];
            let rep = pcg(&a, &b, &mut x, &CgOptions { tol: 1e-12, threads, ..Default::default() });
            assert!(rep.converged, "{rep:?}");
            let err = xs.iter().zip(&x).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(err < 1e-8, "err {err}");
        }
    }

    #[test]
    fn tridiagonal_eigen_matches_closed_form() {
        // tridiag(-1, 2, -1): eigenvalues 2 - 2 cos(k pi / (n+1))
        let n = 30;
        let d = vec![2.0; n];
        let e = vec![-1.0; n - 1];
        let (vals, vecs) = tridiag_eigen(&d, &e);
        for k in 0..n {
            let exact = 2.0 - 2.0 * ((k + 1) as f64 * std::f64::consts::PI / (n as f64 + 1.0)).dcos();
            assert!((vals[k] - exact).abs() < 1e-12, "{k}: {} vs {exact}", vals[k]);
            // check T v = lambda v
            let v = &vecs[k];
            for i in 0..n {
                let mut tv = 2.0 * v[i];
                if i > 0 { tv -= v[i - 1]; }
                if i + 1 < n { tv -= v[i + 1]; }
                assert!((tv - vals[k] * v[i]).abs() < 1e-10);
            }
        }
    }

    #[test]
    fn projection_holds_directions() {
        let n = 50;
        let mut a = laplace3(n);
        let mut proj = vec![[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]; n];
        proj[0] = [0.0; 9];
        // node 10: z held
        proj[10] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        a.project(&proj, true);
        let b = vec![1.0; 3 * n];
        let mut pb = b.clone();
        pb[0] = 0.0; pb[1] = 0.0; pb[2] = 0.0; pb[32] = 0.0;
        let mut x = vec![0.0; 3 * n];
        let rep = pcg(&a, &pb, &mut x, &CgOptions::default());
        assert!(rep.converged);
        assert!(x[0].abs() < 1e-12 && x[1].abs() < 1e-12 && x[2].abs() < 1e-12 && x[32].abs() < 1e-12);
        assert!(x[30].abs() > 1e-3);
    }
}
