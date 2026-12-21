//! Right-handed orthonormal frames: the only way geometry is placed in Ploceus.
//!
//! The language never exposes rotations. It places things "on a face", and the face's
//! frame (origin on the face, +z out of the material) is what features are built in.

use crate::vec::{Vec3, v3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub origin: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

impl Frame {
    pub const WORLD: Frame = Frame { origin: Vec3::ZERO, x: Vec3::X, y: Vec3::Y, z: Vec3::Z };

    /// Frame from an origin, a z direction and a preferred x direction (projected to be perpendicular).
    /// Falls back to a deterministic perpendicular if `x_hint` is parallel to `z`.
    pub fn new(origin: Vec3, z: Vec3, x_hint: Vec3) -> Frame {
        let z = z.normalized();
        let xp = x_hint - z * x_hint.dot(z);
        let x = xp.try_normalized().filter(|_| xp.length() > 1e-9).unwrap_or_else(|| z.any_perpendicular());
        let y = z.cross(x);
        Frame { origin, x, y, z }
    }

    /// Frame with a given z, choosing x so that, for faces whose normal is horizontal,
    /// local y points up (+Z world) and, for horizontal faces, local x is world X.
    /// This is the convention "named coordinates on a face" rely on.
    pub fn from_normal(origin: Vec3, z: Vec3) -> Frame {
        let z = z.normalized();
        if z.z.abs() > 1.0 - 1e-12 {
            // Horizontal face: x = world X, y follows (so bottom faces see y = -Y).
            Frame::new(origin, z, Vec3::X)
        } else {
            // Vertical or slanted face: y should be as close to world up as possible.
            let x = Vec3::Z.cross(z).normalized();
            let y = z.cross(x);
            Frame { origin, x, y, z }
        }
    }

    #[inline]
    pub fn to_world(&self, p: Vec3) -> Vec3 {
        self.origin + self.x * p.x + self.y * p.y + self.z * p.z
    }
    #[inline]
    pub fn dir_to_world(&self, d: Vec3) -> Vec3 {
        self.x * d.x + self.y * d.y + self.z * d.z
    }
    #[inline]
    pub fn to_local(&self, p: Vec3) -> Vec3 {
        let d = p - self.origin;
        v3(d.dot(self.x), d.dot(self.y), d.dot(self.z))
    }
    #[inline]
    pub fn dir_to_local(&self, d: Vec3) -> Vec3 {
        v3(d.dot(self.x), d.dot(self.y), d.dot(self.z))
    }
    /// Same frame moved along its own axes.
    pub fn offset(&self, d: Vec3) -> Frame {
        Frame { origin: self.to_world(d), ..*self }
    }
    /// Flip z (and y, to stay right-handed).
    pub fn flipped(&self) -> Frame {
        Frame { origin: self.origin, x: self.x, y: -self.y, z: -self.z }
    }
    /// Express `inner` (given in this frame's local coordinates) in world coordinates.
    pub fn compose(&self, inner: &Frame) -> Frame {
        Frame {
            origin: self.to_world(inner.origin),
            x: self.dir_to_world(inner.x),
            y: self.dir_to_world(inner.y),
            z: self.dir_to_world(inner.z),
        }
    }
    /// How far from orthonormal and right-handed this frame is.
    pub fn orthonormality_error(&self) -> f64 {
        let e = [
            (self.x.length() - 1.0).abs(),
            (self.y.length() - 1.0).abs(),
            (self.z.length() - 1.0).abs(),
            self.x.dot(self.y).abs(),
            self.y.dot(self.z).abs(),
            self.z.dot(self.x).abs(),
            (self.x.cross(self.y) - self.z).length(),
        ];
        e.into_iter().fold(0.0, f64::max)
    }
}

/// A reflection in the plane through `point` with unit normal `normal`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mirror {
    pub point: Vec3,
    pub normal: Vec3,
}

impl Mirror {
    pub fn new(point: Vec3, normal: Vec3) -> Mirror {
        Mirror { point, normal: normal.normalized() }
    }
    #[inline]
    pub fn point(&self, p: Vec3) -> Vec3 {
        p - self.normal * (2.0 * (p - self.point).dot(self.normal))
    }
    #[inline]
    pub fn dir(&self, d: Vec3) -> Vec3 {
        d - self.normal * (2.0 * d.dot(self.normal))
    }
    /// The mirror image of a frame, made right-handed again by turning its x round: a
    /// point at local (a, b, c) in `f` is the mirror of the point at (-a, b, c) in the result.
    /// Shapes round the frame's z (circles, cylinders, cones, spheres, tori, at angle u)
    /// then land at angle pi - u.
    pub fn frame(&self, f: &Frame) -> Frame {
        Frame { origin: self.point(f.origin), x: -self.dir(f.x), y: self.dir(f.y), z: self.dir(f.z) }
    }
}
