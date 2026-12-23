//! Small dense linear algebra for mechanism solving: row-major matrices, a symmetric
//! eigen-decomposition (cyclic Jacobi) and minimum-norm least squares through it, which copes
//! with the redundant constraints every planar linkage has when modelled in 3D.

#[derive(Clone, Debug)]
pub struct Mat {
    pub rows: usize,
    pub cols: usize,
    pub a: Vec<f64>,
}

impl Mat {
    pub fn zeros(rows: usize, cols: usize) -> Mat {
        Mat { rows, cols, a: vec![0.0; rows * cols] }
    }
    #[inline]
    pub fn at(&self, i: usize, j: usize) -> f64 {
        self.a[i * self.cols + j]
    }
    #[inline]
    pub fn set(&mut self, i: usize, j: usize, v: f64) {
        self.a[i * self.cols + j] = v;
    }
    pub fn mul_vec(&self, x: &[f64]) -> Vec<f64> {
        (0..self.rows).map(|i| (0..self.cols).map(|j| self.at(i, j) * x[j]).sum()).collect()
    }
    pub fn tmul_vec(&self, y: &[f64]) -> Vec<f64> {
        let mut out = vec![0.0; self.cols];
        for i in 0..self.rows {
            let yi = y[i];
            if yi == 0.0 {
                continue;
            }
            for (j, o) in out.iter_mut().enumerate() {
                *o += self.at(i, j) * yi;
            }
        }
        out
    }
    /// A·Aᵀ.
    pub fn aat(&self) -> Mat {
        let mut m = Mat::zeros(self.rows, self.rows);
        for i in 0..self.rows {
            for k in i..self.rows {
                let s: f64 = (0..self.cols).map(|j| self.at(i, j) * self.at(k, j)).sum();
                m.set(i, k, s);
                m.set(k, i, s);
            }
        }
        m
    }
    /// Aᵀ.
    pub fn t(&self) -> Mat {
        let mut m = Mat::zeros(self.cols, self.rows);
        for i in 0..self.rows {
            for j in 0..self.cols {
                m.set(j, i, self.at(i, j));
            }
        }
        m
    }
}

/// Eigenvalues and eigenvectors (columns of the returned matrix) of a symmetric matrix.
pub fn sym_eigen(m: &Mat) -> (Vec<f64>, Mat) {
    let n = m.rows;
    let mut a = m.clone();
    let mut v = Mat::zeros(n, n);
    for i in 0..n {
        v.set(i, i, 1.0);
    }
    let scale: f64 = (0..n).map(|i| a.at(i, i).abs()).sum::<f64>().max(1e-300);
    for _sweep in 0..60 {
        let mut off = 0.0;
        for p in 0..n {
            for q in p + 1..n {
                off += a.at(p, q).abs();
            }
        }
        if off < 1e-16 * scale {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                let apq = a.at(p, q);
                if apq.abs() < 1e-300 {
                    continue;
                }
                let theta = (a.at(q, q) - a.at(p, p)) / (2.0 * apq);
                let t = if theta == 0.0 { 1.0 } else { theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt()) };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (akp, akq) = (a.at(k, p), a.at(k, q));
                    a.set(k, p, c * akp - s * akq);
                    a.set(k, q, s * akp + c * akq);
                }
                for k in 0..n {
                    let (apk, aqk) = (a.at(p, k), a.at(q, k));
                    a.set(p, k, c * apk - s * aqk);
                    a.set(q, k, s * apk + c * aqk);
                }
                for k in 0..n {
                    let (vp, vq) = (v.at(k, p), v.at(k, q));
                    v.set(k, p, c * vp - s * vq);
                    v.set(k, q, s * vp + c * vq);
                }
            }
        }
    }
    ((0..n).map(|i| a.at(i, i)).collect(), v)
}

/// Eigenvalues of a symmetric matrix, as [`sym_eigen`] gives them (to rounding), without the
/// vectors.
fn sym_eigenvalues(mut a: Mat) -> Vec<f64> {
    let n = a.rows;
    let scale: f64 = (0..n).map(|i| a.at(i, i).abs()).sum::<f64>().max(1e-300);
    let (mut rp, mut rq) = (vec![0.0; n], vec![0.0; n]);
    for _sweep in 0..60 {
        let mut off = 0.0;
        for p in 0..n {
            for q in p + 1..n {
                off += a.at(p, q).abs();
            }
        }
        if off < 1e-16 * scale {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                let apq = a.at(p, q);
                if apq.abs() < 1e-300 {
                    continue;
                }
                let theta = (a.at(q, q) - a.at(p, p)) / (2.0 * apq);
                let t = if theta == 0.0 { 1.0 } else { theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt()) };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                // The two rows, then the columns as the same numbers; where they cross, one
                // after the other.
                rp.copy_from_slice(&a.a[p * n..(p + 1) * n]);
                rq.copy_from_slice(&a.a[q * n..(q + 1) * n]);
                let turn = |x: f64, y: f64| (c * x - s * y, s * x + c * y);
                let (pp, pq) = turn(rp[p], rp[q]);
                let (qp, qq) = turn(rq[p], rq[q]);
                for (x, y) in rp.iter_mut().zip(rq.iter_mut()) {
                    (*x, *y) = turn(*x, *y);
                }
                (rp[p], rq[p]) = turn(pp, qp);
                (rp[q], rq[q]) = turn(pq, qq);
                a.a[p * n..(p + 1) * n].copy_from_slice(&rp);
                a.a[q * n..(q + 1) * n].copy_from_slice(&rq);
                for (k, row) in a.a.chunks_exact_mut(n).enumerate() {
                    if k != p && k != q {
                        (row[p], row[q]) = (rp[k], rq[k]);
                    }
                }
            }
        }
    }
    (0..n).map(|i| a.at(i, i)).collect()
}

/// Minimum-norm least-squares solution of `A x = b`, with the rank found on the way
/// (directions whose singular value is below `rel_tol` times the largest are dropped).
pub fn lstsq(a: &Mat, b: &[f64], rel_tol: f64) -> (Vec<f64>, usize) {
    let f = Factor::new(a, rel_tol);
    (f.solve(b), f.rank)
}

/// `A` taken apart for [`lstsq`], for as many right sides as there are.
///
/// Complete orthogonal decomposition: a column-pivoted Householder QR of Aᵀ (Aᵀ P = Q R)
/// gives the rank and an orthonormal basis Q₁ of the row space, x = Q₁ y; then y is the
/// least-squares solution of R₁ᵀ y = Pᵀ b by a second QR. O(m·n·r), no iteration, so a
/// mechanism of a few dozen links still solves in well under a millisecond per step.
pub struct Factor {
    cols: usize,
    pub rank: usize,
    /// Which equation each column of Aᵀ P is.
    perm: Vec<usize>,
    /// The first QR's reflections, and the second's: each from its own row on.
    first: Vec<(Vec<f64>, f64)>,
    second: Vec<(Vec<f64>, f64)>,
    /// The second QR's triangle, by rows (`rank` wide).
    r: Vec<f64>,
}

/// Columns `from..` of the row-major `w` (`wide` columns), from row `k` down: less `v` times
/// `beta` times their product with it. All columns side by side, each added up in its own order.
fn reflect(w: &mut [f64], wide: usize, k: usize, from: usize, v: &[f64], beta: f64, d: &mut Vec<f64>) {
    d.clear();
    d.resize(wide - from, 0.0);
    for (i, &x) in v.iter().enumerate().filter(|x| *x.1 != 0.0) {
        let row = &w[(k + i) * wide + from..(k + i + 1) * wide];
        d.iter_mut().zip(row).for_each(|(d, y)| *d += x * y);
    }
    d.iter_mut().for_each(|d| *d *= beta);
    for (i, &x) in v.iter().enumerate().filter(|x| *x.1 != 0.0) {
        let row = &mut w[(k + i) * wide + from..(k + i + 1) * wide];
        row.iter_mut().zip(&*d).for_each(|(y, d)| *y -= d * x);
    }
}

/// The reflection taking `v` to a multiple of the first axis, `v` itself made its normal.
fn reflection(v: &mut [f64], norm: f64) -> f64 {
    let alpha = if v[0] >= 0.0 { -norm } else { norm };
    v[0] -= alpha;
    let vv: f64 = v.iter().map(|t| t * t).sum();
    if vv > 0.0 { 2.0 / vv } else { 0.0 }
}

impl Factor {
    pub fn new(a: &Mat, rel_tol: f64) -> Factor {
        let (m, n) = (a.rows, a.cols);
        let mut out = Factor { cols: n, rank: 0, perm: (0..m).collect(), first: Vec::new(), second: Vec::new(), r: Vec::new() };
        if m == 0 || n == 0 {
            return out;
        }
        // Aᵀ, by rows.
        let mut w = a.t().a;
        let (mut norms, mut d) = (Vec::new(), Vec::new());
        let mut largest = 0.0;
        for k in 0..m.min(n) {
            // Pivot: the remaining column with the largest norm below row k.
            norms.clear();
            norms.resize(m - k, 0.0f64);
            for row in w.chunks_exact(m).skip(k) {
                norms.iter_mut().zip(&row[k..]).for_each(|(s, x)| *s += x * x);
            }
            let (mut best, mut best_norm) = (k, -1.0);
            for (j, &nn) in norms.iter().enumerate() {
                if nn > best_norm {
                    best = k + j;
                    best_norm = nn;
                }
            }
            let norm = best_norm.max(0.0).sqrt();
            if k == 0 {
                largest = norm;
            }
            if norm <= largest * rel_tol || norm == 0.0 {
                break;
            }
            if best != k {
                w.chunks_exact_mut(m).for_each(|row| row.swap(k, best));
                out.perm.swap(k, best);
            }
            let mut v: Vec<f64> = w.chunks_exact(m).skip(k).map(|row| row[k]).collect();
            let beta = reflection(&mut v, norm);
            reflect(&mut w, m, k, k, &v, beta, &mut d);
            out.first.push((v, beta));
        }
        let r = out.first.len();
        out.rank = r;
        if r == 0 {
            return out;
        }
        // M = R₁ᵀ (m × r), by rows, then its own QR (full column rank).
        let mut t = vec![0.0; m * r];
        for j in 0..m {
            for i in 0..if j >= r { r } else { j + 1 } {
                t[j * r + i] = w[i * m + j];
            }
        }
        for k in 0..r {
            let mut v: Vec<f64> = t.chunks_exact(r).skip(k).map(|row| row[k]).collect();
            let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if norm == 0.0 {
                out.second.push((Vec::new(), 0.0));
                continue;
            }
            let beta = reflection(&mut v, norm);
            reflect(&mut t, r, k, k, &v, beta, &mut d);
            out.second.push((v, beta));
        }
        t.truncate(r * r);
        out.r = t;
        out
    }

    pub fn solve(&self, b: &[f64]) -> Vec<f64> {
        let (n, r) = (self.cols, self.rank);
        let mut x = vec![0.0; n];
        if r == 0 {
            return x;
        }
        let apply = |(v, beta): &(Vec<f64>, f64), to: &mut [f64]| {
            let d: f64 = v.iter().zip(&*to).map(|(p, q)| p * q).sum::<f64>() * beta;
            to.iter_mut().zip(v).for_each(|(t, v)| *t -= d * v);
        };
        let mut c: Vec<f64> = self.perm.iter().map(|&j| b[j]).collect();
        self.second.iter().enumerate().for_each(|(k, h)| apply(h, &mut c[k..]));
        for i in (0..r).rev() {
            let row = &self.r[i * r..(i + 1) * r];
            let mut acc = c[i];
            for j in i + 1..r {
                acc -= row[j] * x[j];
            }
            x[i] = if row[i] != 0.0 { acc / row[i] } else { 0.0 };
        }
        // x = Q₁ y = H₀ H₁ … H_{r−1} [y; 0].
        self.first.iter().enumerate().rev().for_each(|(k, h)| apply(h, &mut x[k..]));
        x
    }
}

/// Rank of `a` (relative tolerance on singular values).
pub fn rank(a: &Mat, rel_tol: f64) -> usize {
    let g = if a.rows <= a.cols { a.aat() } else { a.t().aat() };
    let w = sym_eigenvalues(g);
    let wmax = w.iter().cloned().fold(0.0, f64::max);
    w.iter().filter(|&&x| x > wmax * rel_tol * rel_tol && x > 0.0).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn least_squares_min_norm_and_rank() {
        // Two identical rows: rank 1, min-norm solution.
        let a = Mat { rows: 2, cols: 2, a: vec![1.0, 1.0, 1.0, 1.0] };
        let (x, r) = lstsq(&a, &[2.0, 2.0], 1e-7);
        assert_eq!(r, 1);
        assert!((x[0] - 1.0).abs() < 1e-12 && (x[1] - 1.0).abs() < 1e-7);
        let a = Mat { rows: 3, cols: 3, a: vec![4.0, 1.0, 0.0, 1.0, 3.0, 1.0, 0.0, 1.0, 2.0] };
        let (x, r) = lstsq(&a, &[1.0, 2.0, 3.0], 1e-7);
        assert_eq!(r, 3);
        let back = a.mul_vec(&x);
        for (p, q) in back.iter().zip([1.0, 2.0, 3.0]) {
            assert!((p - q).abs() < 1e-7);
        }
        assert_eq!(rank(&Mat { rows: 2, cols: 3, a: vec![1.0, 2.0, 3.0, 2.0, 4.0, 6.0] }, 1e-10), 1);
    }

    /// The least squares as they were, column by column: what the ones side by side must give to
    /// the last bit.
    fn lstsq_by_columns(a: &Mat, b: &[f64], rel_tol: f64) -> (Vec<f64>, usize) {
        let (m, n) = (a.rows, a.cols);
        if m == 0 || n == 0 {
            return (vec![0.0; n], 0);
        }
        // Columns of Aᵀ are the rows of A (each of length n).
        let mut cols: Vec<Vec<f64>> = (0..m).map(|i| a.a[i * n..(i + 1) * n].to_vec()).collect();
        let mut perm: Vec<usize> = (0..m).collect();
        let mut house: Vec<(Vec<f64>, f64)> = Vec::new();
        let kmax = m.min(n);
        let mut first = 0.0;
        let mut rank = 0;
        for k in 0..kmax {
            // Pivot: the remaining column with the largest norm below row k.
            let (mut best, mut best_norm) = (k, -1.0);
            for (j, c) in cols.iter().enumerate().skip(k) {
                let nn: f64 = c[k..].iter().map(|x| x * x).sum();
                if nn > best_norm {
                    best = j;
                    best_norm = nn;
                }
            }
            let norm = best_norm.max(0.0).sqrt();
            if k == 0 {
                first = norm;
            }
            if norm <= first * rel_tol || norm == 0.0 {
                break;
            }
            cols.swap(k, best);
            perm.swap(k, best);
            let x = &cols[k][k..];
            let alpha = if x[0] >= 0.0 { -norm } else { norm };
            let mut v = x.to_vec();
            v[0] -= alpha;
            let vv: f64 = v.iter().map(|t| t * t).sum();
            let beta = if vv > 0.0 { 2.0 / vv } else { 0.0 };
            for c in cols.iter_mut().skip(k) {
                let d: f64 = v.iter().zip(&c[k..]).map(|(p, q)| p * q).sum::<f64>() * beta;
                for (ci, vi) in c[k..].iter_mut().zip(&v) {
                    *ci -= d * vi;
                }
            }
            house.push((v, beta));
            rank += 1;
        }
        let r = rank;
        if r == 0 {
            return (vec![0.0; n], 0);
        }
        // M = R₁ᵀ (m × r): row j is (R₁[0..r, j]); stored by columns: mc[i][j] = cols[j][i].
        let mut mc: Vec<Vec<f64>> = (0..r).map(|i| (0..m).map(|j| if i <= j || j >= r { cols[j][i] } else { 0.0 }).collect()).collect();
        let mut c: Vec<f64> = perm.iter().map(|&j| b[j]).collect();
        // Least squares M y = c by Householder QR of M (full column rank).
        for k in 0..r {
            let norm = mc[k][k..].iter().map(|x| x * x).sum::<f64>().sqrt();
            if norm == 0.0 {
                continue;
            }
            let alpha = if mc[k][k] >= 0.0 { -norm } else { norm };
            let mut v = mc[k][k..].to_vec();
            v[0] -= alpha;
            let vv: f64 = v.iter().map(|t| t * t).sum();
            let beta = if vv > 0.0 { 2.0 / vv } else { 0.0 };
            for col in mc.iter_mut().skip(k) {
                let d: f64 = v.iter().zip(&col[k..]).map(|(p, q)| p * q).sum::<f64>() * beta;
                for (ci, vi) in col[k..].iter_mut().zip(&v) {
                    *ci -= d * vi;
                }
            }
            let d: f64 = v.iter().zip(&c[k..]).map(|(p, q)| p * q).sum::<f64>() * beta;
            for (ci, vi) in c[k..].iter_mut().zip(&v) {
                *ci -= d * vi;
            }
        }
        let mut y = vec![0.0; r];
        for i in (0..r).rev() {
            let mut acc = c[i];
            for j in i + 1..r {
                acc -= mc[j][i] * y[j];
            }
            y[i] = if mc[i][i] != 0.0 { acc / mc[i][i] } else { 0.0 };
        }
        // x = Q₁ y = H₀ H₁ … H_{r−1} [y; 0].
        let mut x = vec![0.0; n];
        x[..r].copy_from_slice(&y);
        for (k, (v, beta)) in house.iter().enumerate().rev() {
            let d: f64 = v.iter().zip(&x[k..]).map(|(p, q)| p * q).sum::<f64>() * beta;
            for (xi, vi) in x[k..].iter_mut().zip(v) {
                *xi -= d * vi;
            }
        }
        (x, rank)
    }

    #[test]
    fn side_by_side_is_the_same_to_the_last_bit() {
        let mut seed = 0x9e3779b97f4a7c15u64;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        for (m, n, r) in [(1, 1, 1), (5, 8, 5), (8, 5, 5), (9, 12, 4), (12, 7, 3), (30, 24, 23), (47, 42, 41), (6, 6, 0)] {
            for sparse in [false, true] {
                let mut u: Vec<f64> = (0..m * r).map(|_| rnd()).collect();
                let v: Vec<f64> = (0..r * n).map(|_| rnd()).collect();
                if sparse {
                    u.iter_mut().filter(|x| **x < 0.2).for_each(|x| *x = 0.0);
                }
                let mut a = Mat::zeros(m, n);
                for i in 0..m {
                    for j in 0..n {
                        a.set(i, j, (0..r).map(|k| u[i * r + k] * v[k * n + j]).sum());
                    }
                }
                let f = Factor::new(&a, 1e-9);
                for _ in 0..2 {
                    let b: Vec<f64> = (0..m).map(|_| rnd()).collect();
                    let (was, rank_was) = lstsq_by_columns(&a, &b, 1e-9);
                    assert_eq!((f.solve(&b), f.rank), (was, rank_was), "{m} x {n} of rank {r}");
                }
                let g = a.aat();
                let (some, all) = (sym_eigenvalues(g.clone()), sym_eigen(&g).0);
                let most = all.iter().fold(0.0f64, |m, x| m.max(x.abs()));
                assert!(some.iter().zip(&all).all(|(x, y)| (x - y).abs() <= 1e-13 * most), "{m} x {n} of rank {r}: {some:?} {all:?}");
            }
        }
    }

    #[test]
    fn least_squares_matches_the_eigen_route() {
        // Random wide, tall and rank-deficient systems, consistent or not: the QR route gives
        // the same minimum-norm least-squares answer as Aᵀ(AAᵀ)⁺b through the eigen-solver.
        let mut seed = 0x2545f4914f6cdd1du64;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        for (m, n, r) in [(5, 8, 5), (8, 5, 5), (9, 12, 4), (12, 7, 3), (6, 6, 6), (10, 10, 7)] {
            // A = U V with U m×r, V r×n: rank r.
            let u: Vec<f64> = (0..m * r).map(|_| rnd()).collect();
            let v: Vec<f64> = (0..r * n).map(|_| rnd()).collect();
            let mut a = Mat::zeros(m, n);
            for i in 0..m {
                for j in 0..n {
                    a.set(i, j, (0..r).map(|k| u[i * r + k] * v[k * n + j]).sum());
                }
            }
            let b: Vec<f64> = (0..m).map(|_| rnd()).collect();
            let (x, rk) = lstsq(&a, &b, 1e-9);
            assert_eq!(rk, r, "{m}x{n}");
            // Reference: x = Aᵀ (A Aᵀ)⁺ b by eigen-decomposition.
            let g = a.aat();
            let (w, ev) = sym_eigen(&g);
            let wmax = w.iter().cloned().fold(0.0, f64::max);
            let mut yy = vec![0.0; m];
            for k in 0..m {
                if w[k] <= wmax * 1e-12 {
                    continue;
                }
                let p: f64 = (0..m).map(|i| ev.at(i, k) * b[i]).sum::<f64>() / w[k];
                for i in 0..m {
                    yy[i] += ev.at(i, k) * p;
                }
            }
            let want = a.tmul_vec(&yy);
            for (p, q) in x.iter().zip(&want) {
                assert!((p - q).abs() < 1e-8, "{m}x{n}: {x:?} vs {want:?}");
            }
        }
    }
}
