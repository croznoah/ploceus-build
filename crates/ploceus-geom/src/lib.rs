//! Ploceus geometry: the exact math under the B-rep kernel.
//!
//! Units are millimetres and radians throughout.

pub mod basis;
pub mod curve;
pub mod fingerprint;
pub mod frame;
pub mod gauss;
pub mod math;
pub mod nurbs;
pub mod outline;
pub mod pcurve;
pub mod predicates;
pub mod strip;
pub mod surface;
pub mod vec;

pub use curve::{Curve, Section, real_roots};
pub use nurbs::{SplineCurve, SplineSurface, arc_nurbs, circle_nurbs};
pub use fingerprint::Fingerprint;
pub use frame::Frame;
pub use outline::{Outline, Within};
pub use pcurve::{PCurve, Track};
pub use surface::{Moving, Surface};
pub use vec::{Vec2, Vec3, v2, v3};

/// Tolerances, in the spirit of Parasolid's: one global resolution, with local tolerances
/// on vertices and edges allowed to grow when an intersection is only approximate.
pub mod tol {
    /// Two points closer than this are the same point (mm).
    pub const LINEAR: f64 = 1e-5;
    /// Two directions closer than this are the same direction (rad).
    pub const ANGULAR: f64 = 1e-11;
    /// The model must fit in a cube of this half-size (mm).
    pub const SIZE_BOX: f64 = 10_000.0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, TAU};

    fn close(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-12
    }

    #[test]
    fn frames_round_trip_and_face_convention() {
        let f = Frame::new(v3(1.0, 2.0, 3.0), v3(1.0, 1.0, 0.0), Vec3::Z);
        assert!(f.orthonormality_error() < 1e-14);
        let p = v3(4.0, -5.0, 6.0);
        assert!(close(f.to_world(f.to_local(p)), p));
        // A vertical face's frame has y pointing up.
        let side = Frame::from_normal(Vec3::ZERO, Vec3::X);
        assert!(close(side.y, Vec3::Z));
        let back = Frame::from_normal(Vec3::ZERO, -Vec3::Y);
        assert!(close(back.y, Vec3::Z));
        assert!(back.orthonormality_error() < 1e-14);
    }

    #[test]
    fn surfaces_project_inverts_eval() {
        let f = Frame::new(v3(1.0, -2.0, 0.5), v3(0.2, 0.3, 1.0), Vec3::X);
        let surfaces = [
            Surface::Plane { frame: f },
            Surface::Cylinder { frame: f, radius: 3.0 },
            Surface::Cone { frame: f, radius: 3.0, half_angle: 0.4 },
            Surface::Sphere { frame: f, radius: 3.0 },
            Surface::Torus { frame: f, major: 5.0, minor: 1.5 },
        ];
        for s in surfaces {
            for (u, v) in [(0.3, 0.2), (2.0, -0.7), (5.5, 1.1)] {
                let p = s.eval(u, v);
                let uv = s.project(p);
                assert!(close(s.eval(uv.x, uv.y), p), "{} at {u},{v}", s.kind());
                // Natural normal agrees with the derivative cross product.
                let (su, sv) = s.derivs(u, v);
                assert!(su.cross(sv).normalized().dot(s.normal(u, v)) > 1.0 - 1e-12, "{}", s.kind());
            }
        }
    }

    #[test]
    fn circle_bounds_are_exact() {
        let c = Curve::Circle { frame: Frame::WORLD, radius: 2.0 };
        let (lo, hi) = c.bounds(0.0, TAU);
        assert!(close(lo, v3(-2.0, -2.0, 0.0)) && close(hi, v3(2.0, 2.0, 0.0)));
        let (lo, hi) = c.bounds(0.0, FRAC_PI_2);
        assert!(close(lo, v3(0.0, 0.0, 0.0)) && close(hi, v3(2.0, 2.0, 0.0)));
    }

    #[test]
    fn same_domain_ignores_parameterisation() {
        let a = Surface::Plane { frame: Frame::WORLD };
        let b = Surface::Plane { frame: Frame::new(v3(5.0, 3.0, 0.0), -Vec3::Z, Vec3::Y) };
        assert!(a.same_domain(&b, tol::LINEAR));
        let c = Surface::Cylinder { frame: Frame::WORLD, radius: 2.0 };
        let d = Surface::Cylinder { frame: Frame::new(v3(0.0, 0.0, 7.0), -Vec3::Z, Vec3::Y), radius: 2.0 };
        assert!(c.same_domain(&d, tol::LINEAR));
    }
}
