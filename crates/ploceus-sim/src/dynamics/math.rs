//! Small fixed-size maths for rigid bodies: 3x3 matrices and unit quaternions.

use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec3, v3};

/// Row-major 3x3 matrix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat3(pub [[f64; 3]; 3]);

impl Mat3 {
    pub const ZERO: Mat3 = Mat3([[0.0; 3]; 3]);
    pub const IDENT: Mat3 = Mat3([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    pub fn diag(d: Vec3) -> Mat3 {
        Mat3([[d.x, 0.0, 0.0], [0.0, d.y, 0.0], [0.0, 0.0, d.z]])
    }
    /// Matrix whose columns are `a`, `b`, `c`.
    pub fn from_cols(a: Vec3, b: Vec3, c: Vec3) -> Mat3 {
        Mat3([[a.x, b.x, c.x], [a.y, b.y, c.y], [a.z, b.z, c.z]])
    }
    pub fn col(&self, j: usize) -> Vec3 {
        v3(self.0[0][j], self.0[1][j], self.0[2][j])
    }
    pub fn mul_vec(&self, v: Vec3) -> Vec3 {
        let m = &self.0;
        v3(m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z, m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z, m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z)
    }
    pub fn transpose(&self) -> Mat3 {
        let m = &self.0;
        Mat3([[m[0][0], m[1][0], m[2][0]], [m[0][1], m[1][1], m[2][1]], [m[0][2], m[1][2], m[2][2]]])
    }
    pub fn mul(&self, o: &Mat3) -> Mat3 {
        let mut r = [[0.0; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, x) in row.iter_mut().enumerate() {
                *x = (0..3).map(|k| self.0[i][k] * o.0[k][j]).sum();
            }
        }
        Mat3(r)
    }
    pub fn add(&self, o: &Mat3) -> Mat3 {
        let mut r = self.0;
        for i in 0..3 {
            for j in 0..3 {
                r[i][j] += o.0[i][j];
            }
        }
        Mat3(r)
    }
    pub fn scale(&self, s: f64) -> Mat3 {
        let mut r = self.0;
        for row in r.iter_mut() {
            for x in row.iter_mut() {
                *x *= s;
            }
        }
        Mat3(r)
    }
    pub fn det(&self) -> f64 {
        let m = &self.0;
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }
    /// Inverse, or zero for a singular matrix (a body that cannot turn that way).
    pub fn inverse(&self) -> Mat3 {
        let d = self.det();
        if d.abs() < 1e-300 {
            return Mat3::ZERO;
        }
        let m = &self.0;
        let c = |a: usize, b: usize, c: usize, e: usize| m[a][b] * m[c][e] - m[a][e] * m[c][b];
        Mat3([
            [c(1, 1, 2, 2), -c(0, 1, 2, 2), c(0, 1, 1, 2)],
            [-c(1, 0, 2, 2), c(0, 0, 2, 2), -c(0, 0, 1, 2)],
            [c(1, 0, 2, 1), -c(0, 0, 2, 1), c(0, 0, 1, 1)],
        ])
        .scale(1.0 / d)
    }
    /// Cross-product matrix: `skew(a) * b == a × b`.
    pub fn skew(a: Vec3) -> Mat3 {
        Mat3([[0.0, -a.z, a.y], [a.z, 0.0, -a.x], [-a.y, a.x, 0.0]])
    }
    /// Principal moments and axes of a symmetric matrix (Jacobi rotations).
    pub fn sym_eigen(&self) -> (Vec3, Mat3) {
        let mut a = self.0;
        let mut v = Mat3::IDENT.0;
        for _ in 0..50 {
            let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
            if off < 1e-15 * (a[0][0].abs() + a[1][1].abs() + a[2][2].abs() + 1e-300) {
                break;
            }
            for (p, q) in [(0, 1), (0, 2), (1, 2)] {
                if a[p][q].abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..3 {
                    let (akp, akq) = (a[k][p], a[k][q]);
                    a[k][p] = c * akp - s * akq;
                    a[k][q] = s * akp + c * akq;
                }
                for k in 0..3 {
                    let (apk, aqk) = (a[p][k], a[q][k]);
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for row in v.iter_mut() {
                    let (vp, vq) = (row[p], row[q]);
                    row[p] = c * vp - s * vq;
                    row[q] = s * vp + c * vq;
                }
            }
        }
        (v3(a[0][0], a[1][1], a[2][2]), Mat3(v))
    }
}

/// Unit quaternion (w, x, y, z) for orientations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub w: f64,
    pub v: Vec3,
}

impl Quat {
    pub const IDENT: Quat = Quat { w: 1.0, v: Vec3::ZERO };

    /// Rotation by the vector `r` (axis times angle, radians).
    pub fn from_rotvec(r: Vec3) -> Quat {
        let t = r.length();
        if t < 1e-15 {
            return Quat { w: 1.0, v: r * 0.5 }.normalized();
        }
        let (s, c) = (t * 0.5).dsin_cos();
        Quat { w: c, v: r * (s / t) }
    }
    pub fn from_axis_angle(axis: Vec3, angle: f64) -> Quat {
        Quat::from_rotvec(axis.normalized() * angle)
    }
    pub fn mul(&self, o: &Quat) -> Quat {
        Quat { w: self.w * o.w - self.v.dot(o.v), v: o.v * self.w + self.v * o.w + self.v.cross(o.v) }
    }
    pub fn conj(&self) -> Quat {
        Quat { w: self.w, v: -self.v }
    }
    pub fn normalized(&self) -> Quat {
        let n = (self.w * self.w + self.v.length_sq()).sqrt();
        Quat { w: self.w / n, v: self.v / n }
    }
    pub fn rotate(&self, p: Vec3) -> Vec3 {
        let t = self.v.cross(p) * 2.0;
        p + t * self.w + self.v.cross(t)
    }
    pub fn to_mat(&self) -> Mat3 {
        Mat3::from_cols(self.rotate(Vec3::X), self.rotate(Vec3::Y), self.rotate(Vec3::Z))
    }
    /// The rotation vector (axis times angle, angle in [0, π]).
    pub fn to_rotvec(&self) -> Vec3 {
        let q = if self.w < 0.0 { Quat { w: -self.w, v: -self.v } } else { *self };
        let s = q.v.length();
        if s < 1e-15 {
            return q.v * 2.0;
        }
        q.v * (2.0 * s.datan2(q.w) / s)
    }
    /// Angle of the rotation, radians in [0, π].
    pub fn angle(&self) -> f64 {
        self.to_rotvec().length()
    }
    /// From an orthonormal right-handed matrix.
    pub fn from_mat(m: &Mat3) -> Quat {
        let a = &m.0;
        let tr = a[0][0] + a[1][1] + a[2][2];
        let q = if tr > 0.0 {
            let s = (tr + 1.0).sqrt() * 2.0;
            Quat { w: 0.25 * s, v: v3((a[2][1] - a[1][2]) / s, (a[0][2] - a[2][0]) / s, (a[1][0] - a[0][1]) / s) }
        } else if a[0][0] > a[1][1] && a[0][0] > a[2][2] {
            let s = (1.0 + a[0][0] - a[1][1] - a[2][2]).sqrt() * 2.0;
            Quat { w: (a[2][1] - a[1][2]) / s, v: v3(0.25 * s, (a[0][1] + a[1][0]) / s, (a[0][2] + a[2][0]) / s) }
        } else if a[1][1] > a[2][2] {
            let s = (1.0 + a[1][1] - a[0][0] - a[2][2]).sqrt() * 2.0;
            Quat { w: (a[0][2] - a[2][0]) / s, v: v3((a[0][1] + a[1][0]) / s, 0.25 * s, (a[1][2] + a[2][1]) / s) }
        } else {
            let s = (1.0 + a[2][2] - a[0][0] - a[1][1]).sqrt() * 2.0;
            Quat { w: (a[1][0] - a[0][1]) / s, v: v3((a[0][2] + a[2][0]) / s, (a[1][2] + a[2][1]) / s, 0.25 * s) }
        };
        q.normalized()
    }
}

/// A pose: rotation then translation (local → world).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub pos: Vec3,
    pub rot: Quat,
}

impl Pose {
    pub const IDENT: Pose = Pose { pos: Vec3::ZERO, rot: Quat::IDENT };
    pub fn to_world(&self, p: Vec3) -> Vec3 {
        self.pos + self.rot.rotate(p)
    }
    pub fn dir_to_world(&self, d: Vec3) -> Vec3 {
        self.rot.rotate(d)
    }
    pub fn to_local(&self, p: Vec3) -> Vec3 {
        self.rot.conj().rotate(p - self.pos)
    }
    pub fn dir_to_local(&self, d: Vec3) -> Vec3 {
        self.rot.conj().rotate(d)
    }
    pub fn frame(&self) -> Frame {
        Frame { origin: self.pos, x: self.rot.rotate(Vec3::X), y: self.rot.rotate(Vec3::Y), z: self.rot.rotate(Vec3::Z) }
    }
    pub fn from_frame(f: &Frame) -> Pose {
        Pose { pos: f.origin, rot: Quat::from_mat(&Mat3::from_cols(f.x, f.y, f.z)) }
    }
    /// `self ∘ inner`: inner's local coordinates through inner, then self.
    pub fn compose(&self, inner: &Pose) -> Pose {
        Pose { pos: self.to_world(inner.pos), rot: self.rot.mul(&inner.rot).normalized() }
    }
    /// Between this and `to`, not far from it.
    pub fn halfway(&self, to: &Pose) -> Pose {
        let (a, b) = (self.rot, to.rot);
        let same = if a.w * b.w + a.v.dot(b.v) < 0.0 { -1.0 } else { 1.0 };
        Pose { pos: (self.pos + to.pos) * 0.5, rot: Quat { w: a.w + b.w * same, v: a.v + b.v * same }.normalized() }
    }
    pub fn inverse(&self) -> Pose {
        let r = self.rot.conj();
        Pose { pos: -r.rotate(self.pos), rot: r }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quat_round_trips() {
        let q = Quat::from_rotvec(v3(0.3, -1.1, 0.7));
        let m = q.to_mat();
        let q2 = Quat::from_mat(&m);
        let p = v3(1.0, 2.0, 3.0);
        assert!((q.rotate(p) - q2.rotate(p)).length() < 1e-12);
        assert!((q.to_rotvec() - v3(0.3, -1.1, 0.7)).length() < 1e-12);
        let inv = m.inverse();
        assert!((inv.mul(&m).0[1][1] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn eigen_of_symmetric() {
        let a = Mat3([[4.0, 1.0, 0.5], [1.0, 3.0, 0.2], [0.5, 0.2, 1.0]]);
        let (d, v) = a.sym_eigen();
        let back = v.mul(&Mat3::diag(d)).mul(&v.transpose());
        for i in 0..3 {
            for j in 0..3 {
                assert!((back.0[i][j] - a.0[i][j]).abs() < 1e-10);
            }
        }
    }
}
