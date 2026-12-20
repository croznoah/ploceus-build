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

/// Minimum-norm least-squares solution of `A x = b`, with the rank found on the way
/// (singular values below `rel_tol` times the largest are dropped).
pub fn lstsq(a: &Mat, b: &[f64], rel_tol: f64) -> (Vec<f64>, usize) {
    // x = Aᵀ (A Aᵀ)⁺ b
    let g = a.aat();
    let (w, v) = sym_eigen(&g);
    let wmax = w.iter().cloned().fold(0.0, f64::max);
    let cut = wmax * rel_tol * rel_tol;
    let n = g.rows;
    let mut y = vec![0.0; n];
    let mut rank = 0;
    for k in 0..n {
        if w[k] <= cut || w[k] <= 0.0 {
            continue;
        }
        rank += 1;
        let proj: f64 = (0..n).map(|i| v.at(i, k) * b[i]).sum::<f64>() / w[k];
        for i in 0..n {
            y[i] += v.at(i, k) * proj;
        }
    }
    (a.tmul_vec(&y), rank)
}

/// Rank of `a` (relative tolerance on singular values).
pub fn rank(a: &Mat, rel_tol: f64) -> usize {
    let g = if a.rows <= a.cols { a.aat() } else { a.t().aat() };
    let (w, _) = sym_eigen(&g);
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
}
