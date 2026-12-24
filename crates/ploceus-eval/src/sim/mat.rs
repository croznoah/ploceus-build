//! The material a part's simulations read, from the one material table, oriented by how the
//! part is printed: the same side down as the printing notes, supports and exports use
//! ([`crate::printing::side_for`]): `part arm print: -x { … }` lays it on its -x side,
//! `print: auto` on the side picked, and a part that says nothing lies as modelled. The digest
//! says which.

use crate::PartModel;
use crate::printing::How;
use ploceus_geom::Vec3;
use ploceus_sim::infill::Core;
use ploceus_sim::material::{PrintFrame, PrintedMaterial};

/// A part's material for the simulations.
#[derive(Clone, Debug)]
pub(crate) struct SimMat {
    /// The table's row, or an isotropic stand-in for a material with no layer data (metals).
    pub m: PrintedMaterial,
    /// As the digest names it (`PETG`, `PLA (assumed)`).
    pub name: String,
    /// From the printed-material table (layer data, S-N curve, creep law).
    pub printed: bool,
    /// The print's build direction (across the layers).
    pub up: Vec3,
    /// How it lies on the bed, for the digest: "printed on its -y side (`print: -y`)".
    pub lies: String,
    /// The infill inside its walls; `None` for a part that is solid.
    pub core: Option<Core>,
    /// How it is printed inside; `None` for a material not printed.
    pub inside: Option<Inside>,
}

/// What a printed part is made of inside, as its strength is worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inside {
    /// Infill, 0..1.
    pub infill: f64,
    /// Lines round the sides, and how thick they are together (mm).
    pub walls: f64,
    pub sides: f64,
    /// Solid layers on tops and bottoms, and how thick they are together (mm).
    pub skins: f64,
    pub flats: f64,
    /// The design does not say its infill.
    pub assumed: bool,
}

impl Inside {
    pub(crate) fn of(pr: &crate::printer::Printer) -> Inside {
        let r = crate::printing::recipe(pr);
        Inside { infill: r.infill, walls: r.walls, sides: r.walls * crate::printing::mass::line(pr.nozzle), skins: r.skins, flats: r.skins * pr.layer, assumed: !pr.given.contains(&"infill") }
    }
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
    // (A gyroid or lattice core is the part's own inside.)
    let i = Inside::of(pr);
    let core = if printed && !crate::infill::has_core(pm) { Core::new(i.infill, [up.x, up.y, up.z], i.sides, i.flats) } else { None };
    Ok(SimMat { m, name: shown, printed, up, lies, core, inside: printed.then_some(i) })
}

/// What a printed part's strength takes it to be inside, for the digest. `None` for a material
/// not printed.
pub(crate) fn inside_note(pm: &PartModel, m: &SimMat) -> Option<String> {
    use ploceus_lang::units::trim;
    if !m.printed {
        return None;
    }
    if crate::infill::has_core(pm) {
        return Some("solid plastic: its gyroid or lattice core is not in the strength model, so it is weaker than this".into());
    }
    let i = m.inside?;
    if m.core.is_none() {
        return Some(if i.assumed { "solid, as the design gives no infill (a sparse print is much weaker)" } else { "solid (100% infill)" }.into());
    }
    let mm = |x: f64| trim((x * 100.0).round() / 100.0);
    Some(format!(
        "{} walls ({} mm) and {} top and bottom layers ({} mm) round {}% infill",
        trim(i.walls),
        mm(i.sides),
        trim(i.skins),
        mm(i.flats),
        trim((i.infill * 1000.0).round() / 10.0)
    ))
}

/// A flat wall `t` thick whose faces look along `n`: how stiff it bends and stretches and what it
/// weighs, of the same wall solid.
pub(crate) fn wall_of(core: &Option<Core>, n: Vec3, t: f64) -> (f64, f64, f64) {
    let Some(c) = core else { return (1.0, 1.0, 1.0) };
    let inside = (1.0 - 2.0 * c.wall([n.x, n.y, n.z]) / t).max(0.0);
    (1.0 - (1.0 - c.stiff) * inside.powi(3), 1.0 - (1.0 - c.stiff) * inside, 1.0 - (1.0 - c.fill) * inside)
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
