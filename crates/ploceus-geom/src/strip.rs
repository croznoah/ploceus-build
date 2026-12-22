//! A spline surface held at one v (or one u): the curve in u (or v) that the surface is along
//! that line, with its cross-derivative, for evaluating many points at the same v (or u).
//!
//! `SplineSurface::derivs1` sums (du + 1)(dv + 1) weighted control points per point. Along a
//! line of constant v the v basis is the same at every u, so it is summed once into a reusable
//! buffer of weighted points (and their v-derivatives); each point after that costs du + 1.

use crate::nurbs::MAX_DEG;
use crate::nurbs::SplineSurface;
use crate::vec::Vec3;

/// The surface along one line of constant v (see the module notes).
#[derive(Clone, Debug)]
pub struct VRow<'a> {
    s: &'a SplineSurface,
    /// Per control column i: sum over j of N_j(v) w_ij P_ij, and with N_j'(v).
    a: Vec<Vec3>,
    av: Vec<Vec3>,
    /// Per column: sum of N_j(v) w_ij and N_j'(v) w_ij (empty when not rational).
    w: Vec<f64>,
    wv: Vec<f64>,
}

/// Reusable buffer for evaluating many u values at one v (zero heap allocation across v rows),
/// filling only the active u-column range `col_lo..col_hi`.
pub struct VRowBuf {
    a: Vec<Vec3>,
    av: Vec<Vec3>,
    w: Vec<f64>,
    wv: Vec<f64>,
}

impl VRowBuf {
    pub fn new(s: &SplineSurface) -> VRowBuf {
        let rational = !s.weights.is_empty();
        VRowBuf {
            a: vec![Vec3::ZERO; s.nu],
            av: vec![Vec3::ZERO; s.nu],
            w: if rational { vec![0.0; s.nu] } else { Vec::new() },
            wv: if rational { vec![0.0; s.nu] } else { Vec::new() },
        }
    }

    /// Collapse the v-basis at `v` into `col_lo..col_hi`.
    pub fn fill(&mut self, s: &SplineSurface, v: f64, col_lo: usize, col_hi: usize) {
        let v = if s.closed_v {
            let (a, b) = s.domain_v();
            a + (v - a).rem_euclid(b - a)
        } else {
            v
        };
        let (sv, bv) = s.bv.at::<1>(v, &s.kv);
        let j0 = sv - s.dv;
        match s.dv {
            1 => self.fill_fixed::<2>(s, j0, &bv[0], &bv[1], col_lo, col_hi),
            2 => self.fill_fixed::<3>(s, j0, &bv[0], &bv[1], col_lo, col_hi),
            3 => self.fill_fixed::<4>(s, j0, &bv[0], &bv[1], col_lo, col_hi),
            4 => self.fill_fixed::<5>(s, j0, &bv[0], &bv[1], col_lo, col_hi),
            5 => self.fill_fixed::<6>(s, j0, &bv[0], &bv[1], col_lo, col_hi),
            _ => {
                let rational = !self.w.is_empty();
                let nv = s.nv;
                for i in col_lo..col_hi {
                    let base = i * nv + j0;
                    let (mut ai, mut avi, mut wi, mut wvi) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
                    for j in 0..=s.dv {
                        let c = s.ctrl[base + j];
                        if !rational {
                            ai = ai + c * bv[0][j];
                            avi = avi + c * bv[1][j];
                        } else {
                            let wt = s.weights[base + j];
                            let f0 = wt * bv[0][j];
                            let f1 = wt * bv[1][j];
                            ai = ai + c * f0;
                            avi = avi + c * f1;
                            wi += f0;
                            wvi += f1;
                        }
                    }
                    self.a[i] = ai;
                    self.av[i] = avi;
                    if rational {
                        self.w[i] = wi;
                        self.wv[i] = wvi;
                    }
                }
            }
        }
    }

    #[inline(always)]
    fn fill_fixed<const C: usize>(
        &mut self,
        s: &SplineSurface,
        j0: usize,
        b0: &[f64; MAX_DEG + 1],
        b1: &[f64; MAX_DEG + 1],
        col_lo: usize,
        col_hi: usize,
    ) {
        let nv = s.nv;
        if self.w.is_empty() {
            for i in col_lo..col_hi {
                let base = i * nv + j0;
                let c: &[Vec3; C] = s.ctrl[base..base + C].try_into().expect("row");
                let mut ai = c[0] * b0[0];
                let mut avi = c[0] * b1[0];
                for j in 1..C {
                    ai = ai + c[j] * b0[j];
                    avi = avi + c[j] * b1[j];
                }
                self.a[i] = ai;
                self.av[i] = avi;
            }
        } else {
            for i in col_lo..col_hi {
                let base = i * nv + j0;
                let c: &[Vec3; C] = s.ctrl[base..base + C].try_into().expect("row");
                let wt: &[f64; C] = s.weights[base..base + C].try_into().expect("weights");
                let p0 = c[0] * wt[0];
                let mut ai = p0 * b0[0];
                let mut avi = p0 * b1[0];
                let mut wi = wt[0] * b0[0];
                let mut wvi = wt[0] * b1[0];
                for j in 1..C {
                    let pj = c[j] * wt[j];
                    ai = ai + pj * b0[j];
                    avi = avi + pj * b1[j];
                    wi += wt[j] * b0[j];
                    wvi += wt[j] * b1[j];
                }
                self.a[i] = ai;
                self.av[i] = avi;
                self.w[i] = wi;
                self.wv[i] = wvi;
            }
        }
    }

    /// (S, S_u, S_v) at `u` using an already-known u span `su` and basis `bu0, bu1`.
    #[inline(always)]
    pub fn derivs1_with_basis(&self, du: usize, su: usize, bu0: &[f64; MAX_DEG + 1], bu1: &[f64; MAX_DEG + 1]) -> (Vec3, Vec3, Vec3) {
        let i0 = su - du;
        match du {
            1 => self.derivs1_fixed::<2>(i0, bu0, bu1),
            2 => self.derivs1_fixed::<3>(i0, bu0, bu1),
            3 => self.derivs1_fixed::<4>(i0, bu0, bu1),
            4 => self.derivs1_fixed::<5>(i0, bu0, bu1),
            5 => self.derivs1_fixed::<6>(i0, bu0, bu1),
            _ => {
                let rational = !self.w.is_empty();
                let (mut a, mut au, mut av) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
                let (mut w, mut wu, mut wv) = (0.0, 0.0, 0.0);
                for i in 0..=du {
                    let ii = i0 + i;
                    let (u0, u1) = (bu0[i], bu1[i]);
                    a = a + self.a[ii] * u0;
                    au = au + self.a[ii] * u1;
                    av = av + self.av[ii] * u0;
                    if rational {
                        w += self.w[ii] * u0;
                        wu += self.w[ii] * u1;
                        wv += self.wv[ii] * u0;
                    }
                }
                if !rational {
                    return (a, au, av);
                }
                let inv = 1.0 / w;
                let p = a * inv;
                (p, (au - p * wu) * inv, (av - p * wv) * inv)
            }
        }
    }

    #[inline(always)]
    fn derivs1_fixed<const C: usize>(&self, i0: usize, bu0: &[f64; MAX_DEG + 1], bu1: &[f64; MAX_DEG + 1]) -> (Vec3, Vec3, Vec3) {
        let a_s: &[Vec3; C] = self.a[i0..i0 + C].try_into().unwrap();
        let av_s: &[Vec3; C] = self.av[i0..i0 + C].try_into().unwrap();
        let (mut p, mut pu, mut pv) = (a_s[0] * bu0[0], a_s[0] * bu1[0], av_s[0] * bu0[0]);
        for i in 1..C {
            let u0 = bu0[i];
            p = p + a_s[i] * u0;
            pu = pu + a_s[i] * bu1[i];
            pv = pv + av_s[i] * u0;
        }
        if self.w.is_empty() {
            return (p, pu, pv);
        }
        let w_s: &[f64; C] = self.w[i0..i0 + C].try_into().unwrap();
        let wv_s: &[f64; C] = self.wv[i0..i0 + C].try_into().unwrap();
        let (mut w, mut wu, mut wv) = (w_s[0] * bu0[0], w_s[0] * bu1[0], wv_s[0] * bu0[0]);
        for i in 1..C {
            let u0 = bu0[i];
            w += w_s[i] * u0;
            wu += w_s[i] * bu1[i];
            wv += wv_s[i] * u0;
        }
        let inv = 1.0 / w;
        let q = p * inv;
        (q, (pu - q * wu) * inv, (pv - q * wv) * inv)
    }

    #[inline(always)]
    pub fn derivs1(&self, s: &SplineSurface, u: f64) -> (Vec3, Vec3, Vec3) {
        let u = if s.closed_u {
            let (a, b) = s.domain_u();
            a + (u - a).rem_euclid(b - a)
        } else {
            u
        };
        let (su, bu) = s.bu.at::<1>(u, &s.ku);
        self.derivs1_with_basis(s.du, su, &bu[0], &bu[1])
    }

    #[inline(always)]
    pub fn derivs1_in_span(&self, s: &SplineSurface, su: usize, u: f64) -> (Vec3, Vec3, Vec3) {
        let bu = s.bu.at_in_span::<1>(su, u, &s.ku);
        self.derivs1_with_basis(s.du, su, &bu[0], &bu[1])
    }
}

/// Reusable buffer for evaluating many v values at one u (transpose of `VRowBuf`).
pub struct UColBuf {
    a: Vec<Vec3>,
    au: Vec<Vec3>,
    w: Vec<f64>,
    wu: Vec<f64>,
}

impl UColBuf {
    pub fn new(s: &SplineSurface) -> UColBuf {
        let rational = !s.weights.is_empty();
        UColBuf {
            a: vec![Vec3::ZERO; s.nv],
            au: vec![Vec3::ZERO; s.nv],
            w: if rational { vec![0.0; s.nv] } else { Vec::new() },
            wu: if rational { vec![0.0; s.nv] } else { Vec::new() },
        }
    }

    /// Collapse the u-basis at `u` into `row_lo..row_hi`.
    pub fn fill(&mut self, s: &SplineSurface, u: f64, row_lo: usize, row_hi: usize) {
        let u = if s.closed_u {
            let (a, b) = s.domain_u();
            a + (u - a).rem_euclid(b - a)
        } else {
            u
        };
        let (su, bu) = s.bu.at::<1>(u, &s.ku);
        let du = s.du;
        let base = su - du;
        let nv = s.nv;
        if self.w.is_empty() {
            for j in row_lo..row_hi {
                let mut a = Vec3::ZERO;
                let mut au = Vec3::ZERO;
                for i in 0..=du {
                    let c = s.ctrl[(base + i) * nv + j];
                    a = a + c * bu[0][i];
                    au = au + c * bu[1][i];
                }
                self.a[j] = a;
                self.au[j] = au;
            }
        } else {
            for j in row_lo..row_hi {
                let mut a = Vec3::ZERO;
                let mut au = Vec3::ZERO;
                let mut w = 0.0;
                let mut wu = 0.0;
                for i in 0..=du {
                    let idx = (base + i) * nv + j;
                    let c = s.ctrl[idx];
                    let wi = s.weights[idx];
                    let f0 = wi * bu[0][i];
                    let f1 = wi * bu[1][i];
                    a = a + c * f0;
                    au = au + c * f1;
                    w += f0;
                    wu += f1;
                }
                self.a[j] = a;
                self.au[j] = au;
                self.w[j] = w;
                self.wu[j] = wu;
            }
        }
    }

    /// (S, S_u, S_v) at `v` using an already-known v span `sv` and basis `bv0, bv1`.
    #[inline(always)]
    pub fn derivs1_with_basis(&self, dv: usize, sv: usize, bv0: &[f64; MAX_DEG + 1], bv1: &[f64; MAX_DEG + 1]) -> (Vec3, Vec3, Vec3) {
        let j0 = sv - dv;
        match dv {
            1 => self.derivs1_fixed::<2>(j0, bv0, bv1),
            2 => self.derivs1_fixed::<3>(j0, bv0, bv1),
            3 => self.derivs1_fixed::<4>(j0, bv0, bv1),
            4 => self.derivs1_fixed::<5>(j0, bv0, bv1),
            5 => self.derivs1_fixed::<6>(j0, bv0, bv1),
            _ => {
                let rational = !self.w.is_empty();
                let (mut a, mut au, mut av) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
                let (mut w, mut wu, mut wv) = (0.0, 0.0, 0.0);
                for j in 0..=dv {
                    let jj = j0 + j;
                    let (v0, v1) = (bv0[j], bv1[j]);
                    a = a + self.a[jj] * v0;
                    au = au + self.au[jj] * v0;
                    av = av + self.a[jj] * v1;
                    if rational {
                        w += self.w[jj] * v0;
                        wu += self.wu[jj] * v0;
                        wv += self.w[jj] * v1;
                    }
                }
                if !rational {
                    return (a, au, av);
                }
                let inv = 1.0 / w;
                let p = a * inv;
                (p, (au - p * wu) * inv, (av - p * wv) * inv)
            }
        }
    }

    #[inline(always)]
    fn derivs1_fixed<const C: usize>(&self, base: usize, bv0: &[f64; MAX_DEG + 1], bv1: &[f64; MAX_DEG + 1]) -> (Vec3, Vec3, Vec3) {
        let a_s: &[Vec3; C] = self.a[base..base + C].try_into().unwrap();
        let au_s: &[Vec3; C] = self.au[base..base + C].try_into().unwrap();
        let (mut p, mut pu, mut pv) = (a_s[0] * bv0[0], au_s[0] * bv0[0], a_s[0] * bv1[0]);
        for j in 1..C {
            let b0 = bv0[j];
            p = p + a_s[j] * b0;
            pu = pu + au_s[j] * b0;
            pv = pv + a_s[j] * bv1[j];
        }
        if self.w.is_empty() {
            return (p, pu, pv);
        }
        let w_s: &[f64; C] = self.w[base..base + C].try_into().unwrap();
        let wu_s: &[f64; C] = self.wu[base..base + C].try_into().unwrap();
        let (mut w, mut wu, mut wv) = (w_s[0] * bv0[0], wu_s[0] * bv0[0], w_s[0] * bv1[0]);
        for j in 1..C {
            let b0 = bv0[j];
            w += w_s[j] * b0;
            wu += wu_s[j] * b0;
            wv += w_s[j] * bv1[j];
        }
        let inv = 1.0 / w;
        let q = p * inv;
        (q, (pu - q * wu) * inv, (pv - q * wv) * inv)
    }

    #[inline(always)]
    pub fn derivs1_in_span(&self, s: &SplineSurface, sv: usize, v: f64) -> (Vec3, Vec3, Vec3) {
        let bv = s.bv.at_in_span::<1>(sv, v, &s.kv);
        self.derivs1_with_basis(s.dv, sv, &bv[0], &bv[1])
    }
}

impl SplineSurface {
    /// Span and 0th/1st u-basis values at `u` (wrapped for closed u), for precomputing u quadrature plans.
    #[inline]
    pub fn basis_u_at1(&self, u: f64) -> (usize, [f64; MAX_DEG + 1], [f64; MAX_DEG + 1]) {
        let u = if self.closed_u {
            let (a, b) = self.domain_u();
            a + (u - a).rem_euclid(b - a)
        } else {
            u
        };
        let (su, bu) = self.bu.at::<1>(u, &self.ku);
        (su, bu[0], bu[1])
    }

    /// Span and 0th/1st v-basis values at `v` (wrapped for closed v), for precomputing v quadrature plans.
    #[inline]
    pub fn basis_v_at1(&self, v: f64) -> (usize, [f64; MAX_DEG + 1], [f64; MAX_DEG + 1]) {
        let v = if self.closed_v {
            let (a, b) = self.domain_v();
            a + (v - a).rem_euclid(b - a)
        } else {
            v
        };
        let (sv, bv) = self.bv.at::<1>(v, &self.kv);
        (sv, bv[0], bv[1])
    }

    /// The surface held at `v` (wrapped into a closed v domain as `derivs1` does).
    pub fn row_at_v(&self, v: f64) -> VRow<'_> {
        let v = if self.closed_v {
            let (a, b) = self.domain_v();
            a + (v - a).rem_euclid(b - a)
        } else {
            v
        };
        let (sv, bv) = self.bv.at::<1>(v, &self.kv);
        let rational = !self.weights.is_empty();
        let mut a = vec![Vec3::ZERO; self.nu];
        let mut av = vec![Vec3::ZERO; self.nu];
        let (mut w, mut wv) = if rational { (vec![0.0; self.nu], vec![0.0; self.nu]) } else { (Vec::new(), Vec::new()) };
        for i in 0..self.nu {
            for j in 0..=self.dv {
                let idx = i * self.nv + sv - self.dv + j;
                let wi = if rational { self.weights[idx] } else { 1.0 };
                let p = self.ctrl[idx] * wi;
                a[i] = a[i] + p * bv[0][j];
                av[i] = av[i] + p * bv[1][j];
                if rational {
                    w[i] += wi * bv[0][j];
                    wv[i] += wi * bv[1][j];
                }
            }
        }
        VRow { s: self, a, av, w, wv }
    }
}

impl VRow<'_> {
    /// (S, S_u, S_v) at u on this row: the same as `derivs1(u, v)`.
    pub fn derivs1(&self, u: f64) -> (Vec3, Vec3, Vec3) {
        let s = self.s;
        let u = if s.closed_u {
            let (a, b) = s.domain_u();
            a + (u - a).rem_euclid(b - a)
        } else {
            u
        };
        let (su, bu) = s.bu.at::<1>(u, &s.ku);
        let (mut a, mut au, mut av) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
        let (mut w, mut wu, mut wv) = (0.0, 0.0, 0.0);
        let rational = !self.w.is_empty();
        for i in 0..=s.du {
            let ii = su - s.du + i;
            a = a + self.a[ii] * bu[0][i];
            au = au + self.a[ii] * bu[1][i];
            av = av + self.av[ii] * bu[0][i];
            if rational {
                w += self.w[ii] * bu[0][i];
                wu += self.w[ii] * bu[1][i];
                wv += self.wv[ii] * bu[0][i];
            }
        }
        if !rational {
            return (a, au, av);
        }
        let p = a * (1.0 / w);
        (p, (au - p * wu) * (1.0 / w), (av - p * wv) * (1.0 / w))
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Math;
    use super::*;
    use crate::vec::v3;

    fn surface(rational: bool, closed_u: bool) -> SplineSurface {
        let (du, dv, nu, nv) = (3, 2, 6, 5);
        let ku = if closed_u {
            (0..nu + du + 1).map(|k| k as f64 * 0.5).collect()
        } else {
            vec![0.0, 0.0, 0.0, 0.0, 0.3, 0.7, 1.0, 1.0, 1.0, 1.0]
        };
        let kv = vec![0.0, 0.0, 0.0, 0.4, 0.6, 1.0, 1.0, 1.0];
        let mut ctrl = Vec::new();
        let mut w = Vec::new();
        for i in 0..nu {
            for j in 0..nv {
                let (x, y) = (i as f64, j as f64);
                ctrl.push(v3(x * 3.0 + y * 0.2, y * 2.0 - (x * 0.7).dsin(), (x * y * 0.3).dcos() * 4.0));
                w.push(1.0 + 0.3 * ((i * 7 + j * 3) % 5) as f64 / 4.0);
            }
        }
        SplineSurface::new(du, dv, ku, kv, nu, nv, ctrl, if rational { w } else { Vec::new() }, false, false, 0.0)
    }

    #[test]
    fn a_row_agrees_with_derivs1() {
        for rational in [false, true] {
            let s = surface(rational, false);
            for &v in &[0.0, 0.13, 0.4, 0.5, 0.99, 1.0] {
                let row = s.row_at_v(v);
                let mut rbuf = VRowBuf::new(&s);
                rbuf.fill(&s, v, 0, s.nu);
                for k in 0..=40 {
                    let u = k as f64 / 40.0;
                    let (p, pu, pv) = s.derivs1(u, v);
                    let (q, qu, qv) = row.derivs1(u);
                    let (su, bu0, bu1) = s.basis_u_at1(u);
                    let (r, ru, rv) = rbuf.derivs1_with_basis(s.du, su, &bu0, &bu1);
                    let scale = 1.0 + p.length() + pu.length() + pv.length();
                    assert!(p.distance(q) < 1e-12 * scale && pu.distance(qu) < 1e-12 * scale && pv.distance(qv) < 1e-12 * scale);
                    assert!(p.distance(r) < 1e-12 * scale && pu.distance(ru) < 1e-12 * scale && pv.distance(rv) < 1e-12 * scale);
                }
            }
        }
    }
}
