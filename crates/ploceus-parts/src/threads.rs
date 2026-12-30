//! The threads a part has.

use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec3};

/// A thread feature, where it is: its axis runs from `origin` along `dir` for `len`.
#[derive(Clone, Debug)]
pub struct ThreadRec {
    pub feature: String,
    pub size: String,
    pub d: f64,
    pub pitch: f64,
    pub real: bool,
    pub internal: bool,
    pub origin: Vec3,
    pub dir: Vec3,
    pub len: f64,
    /// A point on the middle of its ridge (or groove): with the axis and pitch, how it is turned.
    pub ridge: Vec3,
}

impl ThreadRec {
    pub fn new(feature: &str, size: &str, d: f64, pitch: f64, real: bool, internal: bool, frame: &Frame, len: f64, ridge: Vec3) -> ThreadRec {
        // An added thread stands out of its face; a cut one goes in.
        let dir = if internal { -frame.z } else { frame.z };
        ThreadRec { feature: feature.to_string(), size: size.to_string(), d, pitch, real, internal, origin: frame.origin, dir, len, ridge }
    }

    /// Whether the two share an axis (either way round).
    pub fn coaxial(&self, other: &ThreadRec) -> bool {
        let off = other.origin - self.origin;
        self.dir.dot(other.dir).abs() > 0.999 && (off - self.dir * off.dot(self.dir)).length() < 0.5
    }

    /// How far this thread has to turn about `axis` (its own, either way round), in degrees from
    /// 0 to 360, for its ridge to run down the middle of `other`'s groove. (Every thread is right
    /// handed, and a right-hand helix is one from either end.)
    pub fn out_of_step(&self, other: &ThreadRec, axis: Vec3) -> f64 {
        let f = Frame::from_normal(other.origin, axis);
        let start = |t: &ThreadRec| {
            let q = f.to_local(t.ridge);
            q.z / t.pitch - q.y.datan2(q.x) / std::f64::consts::TAU
        };
        (start(self) - start(other)).rem_euclid(1.0) * 360.0
    }
}
