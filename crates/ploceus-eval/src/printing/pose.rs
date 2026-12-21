//! How a part lies on the bed: the side down (`print: -y`), as a rotation of the model.
//!
//! Each rotation turns the named side of the part to face -z and keeps the model right-handed,
//! and agrees with [`crate::printer::print_pose`] on which model axis becomes the height.

use ploceus_geom::{Vec3, v3};

/// The six sides a part can lie on, in the order automatic orientation tries them (as
/// modelled first, so a tie keeps the part the way it was drawn).
pub const SIDES: [&str; 6] = ["-z", "-y", "+y", "-x", "+x", "+z"];

/// A rotation: rows of a 3x3 matrix (integers only, a quarter-turn rotation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rot(pub [[f64; 3]; 3]);

impl Rot {
    pub const IDENTITY: Rot = Rot([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    /// The rotation that puts the part's `side` on the bed.
    pub fn for_side(side: &str) -> Rot {
        match side {
            "+z" => Rot([[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]]),
            "-y" => Rot([[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]]),
            "+y" => Rot([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]),
            "-x" => Rot([[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]),
            "+x" => Rot([[0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [-1.0, 0.0, 0.0]]),
            _ => Rot::IDENTITY,
        }
    }

    /// A quarter turn about the bed's z after this rotation (a part turned on the plate).
    pub fn turned(self) -> Rot {
        let r = self.0;
        // (x, y, z) -> (-y, x, z) applied after.
        Rot([[-r[1][0], -r[1][1], -r[1][2]], r[0], r[2]])
    }

    pub fn apply(&self, p: Vec3) -> Vec3 {
        let r = &self.0;
        v3(r[0][0] * p.x + r[0][1] * p.y + r[0][2] * p.z, r[1][0] * p.x + r[1][1] * p.y + r[1][2] * p.z, r[2][0] * p.x + r[2][1] * p.y + r[2][2] * p.z)
    }

    /// The inverse (the transpose: a rotation).
    pub fn inverse(&self) -> Rot {
        let r = &self.0;
        Rot([[r[0][0], r[1][0], r[2][0]], [r[0][1], r[1][1], r[2][1]], [r[0][2], r[1][2], r[2][2]]])
    }

    /// The model direction that points up on the bed.
    pub fn up(&self) -> Vec3 {
        self.inverse().apply(Vec3::Z)
    }

    pub fn det(&self) -> f64 {
        let r = &self.0;
        r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1]) - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0]) + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0])
    }
}

/// The unit model direction a side names (`-y` → (0, -1, 0)).
pub fn side_dir(side: &str) -> Vec3 {
    let s = if side.starts_with('-') { -1.0 } else { 1.0 };
    match side.trim_start_matches(['+', '-']) {
        "x" => Vec3::X * s,
        "y" => Vec3::Y * s,
        _ => Vec3::Z * s,
    }
}

/// The side whose direction is closest to `d` (`(0, -0.9, 0.1)` → `-y`).
pub fn side_of_dir(d: Vec3) -> &'static str {
    let a = [d.x.abs(), d.y.abs(), d.z.abs()];
    if a[0] >= a[1] && a[0] >= a[2] {
        if d.x < 0.0 { "-x" } else { "+x" }
    } else if a[1] >= a[2] {
        if d.y < 0.0 { "-y" } else { "+y" }
    } else if d.z < 0.0 {
        "-z"
    } else {
        "+z"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_side_goes_down_and_stays_right_handed() {
        for s in SIDES {
            let r = Rot::for_side(s);
            assert!((r.det() - 1.0).abs() < 1e-12, "{s}");
            let down = r.apply(side_dir(s));
            assert!((down - v3(0.0, 0.0, -1.0)).length() < 1e-12, "{s}: {down:?}");
            assert!((r.up() + side_dir(s)).length() < 1e-12, "{s}");
            assert!((r.turned().det() - 1.0).abs() < 1e-12);
            let p = v3(1.0, 2.0, 3.0);
            assert!((r.inverse().apply(r.apply(p)) - p).length() < 1e-12);
        }
    }

    #[test]
    fn height_agrees_with_the_bed_fit() {
        let d = [10.0, 20.0, 30.0];
        for s in SIDES {
            let r = Rot::for_side(s);
            let q = r.apply(v3(d[0], d[1], d[2]));
            let pose = crate::printer::print_pose(d, s);
            assert!((q.z.abs() - pose[2]).abs() < 1e-12, "{s}");
        }
    }
}
