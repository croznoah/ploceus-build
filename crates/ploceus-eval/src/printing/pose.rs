//! How a part lies on the bed: the side down (`print: -y`), as a rotation of the model.
//!
//! Each rotation turns the named side of the part to face -z and keeps the model right-handed,
//! and agrees with [`crate::printer::print_pose`] on which model axis becomes the height.

use ploceus_geom::math::Math;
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
            _ => match tilted(side) {
                Some(d) => Rot::down(d),
                None => Rot::IDENTITY,
            },
        }
    }

    /// The rotation that turns the unit direction `d` down.
    fn down(d: Vec3) -> Rot {
        let up = -d;
        // (The model's x as near the bed's as it goes; its y for a part lying on its end.)
        let a = if up.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
        let x = (a - up * a.dot(up)).normalized();
        let y = up.cross(x);
        Rot([[x.x, x.y, x.z], [y.x, y.y, y.z], [up.x, up.y, up.z]])
    }

    /// Turned about the bed's z by `deg`, anticlockwise, after this rotation (a part turned on
    /// the plate).
    pub fn spun(self, deg: f64) -> Rot {
        let r = self.0;
        // (Quarter turns to the bit.)
        let (s, c) = match deg.rem_euclid(360.0) {
            0.0 => (0.0, 1.0),
            90.0 => (1.0, 0.0),
            180.0 => (0.0, -1.0),
            270.0 => (-1.0, 0.0),
            d => d.to_radians().dsin_cos(),
        };
        let mix = |a: f64, b: f64| [0, 1, 2].map(|k| a * r[0][k] + b * r[1][k]);
        Rot([mix(c, -s), mix(s, c), r[2]])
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
    if let Some(d) = tilted(side) {
        return d;
    }
    let s = if side.starts_with('-') { -1.0 } else { 1.0 };
    match side.trim_start_matches(['+', '-']) {
        "x" => Vec3::X * s,
        "y" => Vec3::Y * s,
        _ => Vec3::Z * s,
    }
}

/// The direction in a side lying on a face at a slant, as [`on_face`] writes it:
/// `tie.bottom[0.17, 0, -0.98]`.
fn tilted(side: &str) -> Option<Vec3> {
    let (_, v) = side.strip_suffix(']')?.rsplit_once('[')?;
    let mut n = v.split(", ").map(|x| x.parse::<f64>().ok());
    let d = v3(n.next()??, n.next()??, n.next()??);
    ((d.length() - 1.0).abs() < 1e-6).then_some(d)
}

/// Whether a `print:` names a face of the part (`tie.bottom`) and not a side (`-y`).
pub fn names_face(side: &str) -> bool {
    side != "auto" && !side.starts_with(['+', '-'])
}

/// The side that lies on the bed for `print: tie.bottom`: that flat face of the built part, as
/// `-y` when it looks that way, else with the way it looks. None when it has no such flat face.
pub fn on_face(pm: &crate::PartModel, name: &str) -> Option<String> {
    let b = pm.body.as_ref()?;
    let name = name.strip_prefix(&format!("{}.", pm.name)).unwrap_or(name);
    let is = |t: &ploceus_kernel::Tag| format!("{}.{}", t.feature, t.role) == name || t.instance > 0 && format!("{}.{}[{}]", t.feature, t.role, t.instance) == name;
    let d = b.faces.iter().enumerate().filter(|(_, f)| is(&f.tag) || f.merged.iter().any(is)).find_map(|(i, _)| {
        let f = ploceus_kernel::FaceId(i as u32);
        let ploceus_geom::Surface::Plane { .. } = b.surface_of(f) else { return None };
        Some(b.face_normal(f, 0.0, 0.0))
    })?;
    if let Some(s) = SIDES.iter().find(|s| (side_dir(s) - d).length() < 1e-7) {
        return Some(s.to_string());
    }
    Some(format!("{name}[{:.10}, {:.10}, {:.10}]", d.x, d.y, d.z))
}

/// `text` with the sides [`on_face`] writes as the face's name alone.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(k) = rest.find('[') {
        let end = rest[k..].find(']').map(|e| k + e + 1);
        if let Some(e) = end
            && tilted(&rest[k..e]).is_some()
            && rest[..k].ends_with(|c: char| c.is_alphanumeric() || c == ')' || c == ']')
        {
            out.push_str(&rest[..k]);
            rest = &rest[e..];
        } else {
            out.push_str(&rest[..=k]);
            rest = &rest[k + 1..];
        }
    }
    out.push_str(rest);
    out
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
            assert!((r.spun(90.0).det() - 1.0).abs() < 1e-12 && (r.spun(33.0).det() - 1.0).abs() < 1e-12);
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
