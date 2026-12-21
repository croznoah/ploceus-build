//! The material a part's simulations read, from the one material table, oriented by how the
//! part is printed: `part arm print: -x { … }` lays it on its -x side; a part that says
//! nothing is taken to lie flat on its largest flat face (where a slicer would put it), and
//! the digest says so.

use crate::PartModel;
use ploceus_geom::{Surface, Vec3};
use ploceus_sim::material::{PrintFrame, PrintedMaterial};

/// A part's material for the simulations.
#[derive(Clone, Debug)]
pub(crate) struct SimMat {
    /// The table's row, or an isotropic stand-in for a material with no layer data (metals).
    pub m: PrintedMaterial,
    /// As the digest names it (`PETG`, `PLA (assumed)`).
    pub name: String,
    /// The part names no material and the design gives no printer material.
    #[allow(dead_code)]
    pub assumed: bool,
    /// From the printed-material table (layer data, S-N curve, creep law).
    pub printed: bool,
    /// The print's build direction (across the layers).
    pub up: Vec3,
    /// How it lies on the bed, for the digest: "lying on its -y side (its largest flat face)".
    pub lies: String,
    /// The side down, as `print:` writes it (`-y`).
    #[allow(dead_code)]
    pub side: String,
    /// Whether `print:` said so.
    #[allow(dead_code)]
    pub stated: bool,
}

impl SimMat {
    pub fn frame(&self) -> PrintFrame<'_> {
        self.m.printed(self.up)
    }
    /// Yield strength for stress along `dir`, after print orientation (MPa).
    pub fn yield_along(&self, dir: Vec3) -> f64 {
        let f = self.frame();
        self.m.yield_xy * f.strength_along(dir) / self.m.tensile_xy
    }
    pub fn e_along(&self, dir: Vec3) -> f64 {
        self.frame().modulus_along(dir)
    }
    /// Density, t/mm³.
    pub fn density(&self) -> f64 {
        self.m.density * 1e-9
    }
    /// Whether `dir` runs mostly across the layers.
    pub fn across_layers(&self, dir: Vec3) -> bool {
        self.printed && dir.try_normalized().is_some_and(|d| d.dot(self.up).abs() > 0.7)
    }
}

fn side_dir(s: &str) -> Option<Vec3> {
    let (sign, axis) = s.split_at(1);
    let k = match sign {
        "+" => 1.0,
        "-" => -1.0,
        _ => return None,
    };
    Some(match axis {
        "x" => Vec3::X * k,
        "y" => Vec3::Y * k,
        "z" => Vec3::Z * k,
        _ => return None,
    })
}

pub(crate) fn side_name(d: Vec3) -> String {
    let (i, _) = [d.x, d.y, d.z].iter().enumerate().fold((0, -1.0), |b, (i, v)| if v.abs() > b.1 { (i, v.abs()) } else { b });
    let v = [d.x, d.y, d.z][i];
    format!("{}{}", if v >= 0.0 { "+" } else { "-" }, ["x", "y", "z"][i])
}

/// The part's material and print orientation, or why there is none.
pub(crate) fn of(pm: &PartModel, pr: &crate::printer::Printer) -> Result<SimMat, String> {
    let (name, assumed) = match &pm.material {
        Some(m) => (m.clone(), false),
        None => (pr.material.clone(), !pr.given.contains(&"material")),
    };
    let row = crate::material::lookup(&name).ok_or_else(|| format!("`{}` is made of `{name}`, which Ploceus has no strength data for: name a material it knows (PLA, PETG, ABS, ASA, TPU, nylon, PLA-CF, …)", pm.name))?;
    let (m, printed) = match row.printed {
        Some(p) => (p.clone(), true),
        None => {
            let p = crate::matprops::props(row.name).ok_or_else(|| format!("`{}` is made of {}, which Ploceus has no strength data for", pm.name, row.name))?;
            let e = p.e * 1000.0;
            // Isotropic: the same along and across; fatigue and creep are not known.
            let base = ploceus_sim::material::lookup("PLA").expect("PLA is in the table");
            (
                PrintedMaterial {
                    name: p.name,
                    aliases: &[],
                    density: p.density,
                    e_xy: e,
                    e_z: e,
                    poisson: p.poisson,
                    tensile_xy: p.yield_mpa,
                    tensile_z: p.yield_mpa * 0.999_999,
                    yield_xy: p.yield_mpa,
                    elongation_xy: 0.1,
                    elongation_z: 0.099_999,
                    sources: "typical bulk values; isotropic",
                    ..base.clone()
                },
                false,
            )
        }
    };
    let shown = if assumed { format!("{} (assumed)", row.name) } else { row.name.to_string() };
    // How it lies on the bed.
    let stated = pr.sides.iter().find(|(p, _)| *p == pm.name).map(|(_, s)| s.clone());
    let (up, lies, side, is_stated) = match stated.as_deref().and_then(|s| side_dir(s).map(|d| (s.to_string(), d))) {
        Some((s, d)) => (-d, format!("printed on its {s} side (`print: {s}`)"), s, true),
        None => {
            let d = largest_flat_face(pm).unwrap_or(-Vec3::Z);
            let s = side_name(d);
            (-d, format!("taken as printed lying on its largest flat face, its {s} side down (say `print: {s}` or another side on the part)"), s, false)
        }
    };
    Ok(SimMat { m, name: shown, assumed, printed, up, lies, side, stated: is_stated })
}

/// The outward normal of the part's largest flat face it can rest on (by area, faces in one
/// plane added up), snapped to an axis when it is within a degree of one.
fn largest_flat_face(pm: &PartModel) -> Option<Vec3> {
    let b = pm.body.as_ref()?;
    // Faces facing the same way in one plane add up (a base split by a slot is still the base).
    let mut groups: Vec<(f64, Vec3, f64)> = Vec::new();
    for (i, f) in b.faces.iter().enumerate() {
        let Surface::Plane { frame } = b.surface_of(ploceus_kernel::FaceId(i as u32)) else { continue };
        let n = if f.sense { frame.z } else { -frame.z };
        let (a, _) = ploceus_kernel::face_area_centroid(b, ploceus_kernel::FaceId(i as u32));
        let h = frame.origin.dot(n);
        match groups.iter_mut().find(|g| g.1.dot(n) > 0.999999 && (g.2 - h).abs() < 1e-6) {
            Some(g) => g.0 += a.abs(),
            None => groups.push((a.abs(), n, h)),
        }
    }
    // Only a face the part can rest on: the plane is the part's extreme the way it faces (no
    // material sticks out past it). An arm's underside with a base below it is not on the bed.
    let bounds = b.bounds();
    let rests = |n: Vec3, h: f64| -> bool {
        for (k, ax) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().enumerate() {
            if let Some((lo, hi)) = bounds {
                if n.dot(ax) > 0.9998 {
                    return (hi[k] - h).abs() < 1e-4;
                }
                if n.dot(ax) < -0.9998 {
                    return (lo[k] + h).abs() < 1e-4;
                }
            }
        }
        b.vertices.iter().all(|v| v.point.dot(n) <= h + 1e-4)
    };
    let mut best: Option<(f64, Vec3)> = None;
    for (a, n, h) in groups {
        if !rests(n, h) {
            continue;
        }
        if best.is_none_or(|(ba, _)| a > ba + 1e-9) {
            best = Some((a, n));
        }
    }
    let n = best?.1;
    for ax in [Vec3::X, Vec3::Y, Vec3::Z] {
        if n.dot(ax) > 0.9998 {
            return Some(ax);
        }
        if n.dot(ax) < -0.9998 {
            return Some(-ax);
        }
    }
    Some(n)
}

/// The side to print a part on so that `dir` runs along the layers, and the part lies as flat
/// as it can that way: `(side, extent of the part along up)`.
pub(crate) fn side_along(pm: &PartModel, dir: Vec3) -> Option<String> {
    let (lo, hi) = pm.body.as_ref()?.bounds()?;
    let ext = hi - lo;
    let mut best: Option<(f64, String)> = None;
    for (ax, e) in [(Vec3::X, ext.x), (Vec3::Y, ext.y), (Vec3::Z, ext.z)] {
        if dir.dot(ax).abs() > 0.3 {
            continue;
        }
        if best.as_ref().is_none_or(|b| e < b.0) {
            best = Some((e, format!("-{}", side_name(ax).trim_start_matches('+'))));
        }
    }
    best.map(|b| b.1)
}
