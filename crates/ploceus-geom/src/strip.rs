//! A spline surface held at one v: the curve in u that the surface is along that line, with
//! its v-derivative, for evaluating many points at the same v (an integral along u).
//!
//! `SplineSurface::derivs1` sums (du + 1)(dv + 1) weighted control points per point. Along a
//! line of constant v the v basis is the same at every u, so it is summed once into a row of
//! nu weighted points (and their v-derivatives); each point after that costs du + 1.

use crate::nurbs::{SplineSurface, ders_basis, find_span};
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

impl SplineSurface {
    /// The surface held at `v` (wrapped into a closed v domain as `derivs1` does).
    pub fn row_at_v(&self, v: f64) -> VRow<'_> {
        let v = if self.closed_v {
            let (a, b) = self.domain_v();
            a + (v - a).rem_euclid(b - a)
        } else {
            v
        };
        let sv = find_span(self.dv, &self.kv, self.nv, v);
        let bv = ders_basis(sv, v, self.dv, 1, &self.kv);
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
        let su = find_span(s.du, &s.ku, s.nu, u);
        let bu = ders_basis(su, u, s.du, 1, &s.ku);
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
                ctrl.push(v3(x * 3.0 + y * 0.2, y * 2.0 - (x * 0.7).sin(), (x * y * 0.3).cos() * 4.0));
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
                for k in 0..=40 {
                    let u = k as f64 / 40.0;
                    let (p, pu, pv) = s.derivs1(u, v);
                    let (q, qu, qv) = row.derivs1(u);
                    let scale = 1.0 + p.length() + pu.length() + pv.length();
                    assert!(p.distance(q) < 1e-12 * scale && pu.distance(qu) < 1e-12 * scale && pv.distance(qv) < 1e-12 * scale, "rational {rational} at ({u}, {v}): {p:?} {pu:?} {pv:?} vs {q:?} {qu:?} {qv:?}");
                }
            }
        }
    }
}
