//! The material a part's simulations read, from the one material table, oriented by how the
//! part is printed: the same side down as the printing notes, supports and exports use
//! ([`crate::printing::side_for`]): `part arm print: -x { … }` lays it on its -x side,
//! `print: auto` on the side picked, and a part that says nothing lies as modelled. The digest
//! says which.

use crate::PartModel;
use crate::printing::How;
use ploceus_geom::Vec3;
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
    /// How it lies on the bed, for the digest: "printed on its -y side (`print: -y`)".
    pub lies: String,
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

pub(crate) fn side_name(d: Vec3) -> String {
    let (i, _) = [d.x, d.y, d.z].iter().enumerate().fold((0, -1.0), |b, (i, v)| if v.abs() > b.1 { (i, v.abs()) } else { b });
    let v = [d.x, d.y, d.z][i];
    format!("{}{}", if v >= 0.0 { "+" } else { "-" }, ["x", "y", "z"][i])
}

/// The part's material, printed with its `side` down (decided `how`), or why there is none.
pub(crate) fn of(pm: &PartModel, pr: &crate::printer::Printer, side: &str, how: How) -> Result<SimMat, String> {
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
    let up = -crate::printing::pose::side_dir(side);
    let lies = match how {
        How::Written => format!("printed on its {side} side (`print: {side}`)"),
        How::Auto => format!("printed on its {side} side (picked by `print: auto`)"),
        How::Modelled => format!("taken as printed as modelled, its {side} side down (say `print: auto` or another side on the part)"),
    };
    Ok(SimMat { m, name: shown, assumed, printed, up, lies })
}

/// What the strength solvers leave out of a printed part, for the digest: they solve the
/// modelled solid, at the table's 100 % infill strength. `None` for a material not printed.
pub(crate) fn solid_note(pm: &PartModel, m: &SimMat) -> Option<String> {
    m.printed.then(|| match crate::infill::has_core(pm) {
        true => "solid plastic: its gyroid or lattice core is not in the strength model, so it is weaker than this".to_string(),
        false => "solid plastic (100% infill): sparse infill is weaker than this".to_string(),
    })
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
