//! Sparse and small dense linear algebra for the solvers: 3x3 block CSR matrices (one block per
//! node pair, the natural shape for 3D elasticity), dense factors, and a symmetric tridiagonal
//! eigen solver used by Lanczos. (The FEA's own equations: [`crate::multigrid`].)

use ploceus_geom::math::Math;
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

/// Options for a solve by conjugate gradients.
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

/// In-place inverse of a small dense SPD-ish matrix (Gauss-Jordan with pivoting).
pub(crate) fn invert_dense(a: &mut [f64], n: usize) -> bool {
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

/// Dense Cholesky in place (lower triangle). Non-positive pivots are lifted slightly so the
/// coarse solve stays usable as a preconditioner.
pub(crate) fn cholesky(a: &mut [f64], n: usize, scale: f64) -> bool {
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
        let x: Vec<f64> = (0..3 * n).map(|i| 1.0 + i as f64).collect();
        let mut y = vec![0.0; 3 * n];
        a.mul(&x, &mut y);
        // A held direction is an equation of its own, and in nobody else's.
        for held in [0, 1, 2, 32] {
            let mut moved = x.clone();
            moved[held] += 1.0;
            let mut z = vec![0.0; 3 * n];
            a.mul(&moved, &mut z);
            assert!((0..3 * n).all(|i| (i == held) == (z[i] != y[i])), "{held}");
        }
    }
}
