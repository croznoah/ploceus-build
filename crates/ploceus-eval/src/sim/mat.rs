//! The material a part's simulations read, from the one material table, oriented by how the
//! part is printed: the same side down as the printing notes, supports and exports use
//! ([`crate::printing::side_for`]): `part arm print: -x { … }` lays it on its -x side,
//! `print: auto` on the side picked, and a part that says nothing lies as modelled. The digest
//! says which.

use crate::PartModel;
use crate::printing::How;
use ploceus_geom::{Vec3, v3};
use ploceus_sim::infill::Core;
use ploceus_sim::material::{Grain, Made, Material, PrintFrame};

/// A part's material for the simulations.
#[derive(Clone, Debug)]
pub(crate) struct SimMat {
    /// The table's row, as the part is made.
    pub m: Material,
    /// As the digest names it (`PETG`, `PLA (assumed)`).
    pub name: String,
    /// Made in layers.
    pub printed: bool,
    /// The way it is not as the others: up off the bed, across the layers; along the grain; through
    /// a sheet.
    pub up: Vec3,
    /// How it is made and lies, for the digest: "printed on its -y side (`print: -y`)".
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
    /// Whether `dir` runs mostly across the layers of a print.
    pub fn across_layers(&self, dir: Vec3) -> bool {
        self.m.grain == Grain::Layers && self.weak(dir)
    }
    /// Whether `dir` is the way it is weak.
    fn weak(&self, dir: Vec3) -> bool {
        let near = dir.try_normalized().is_some_and(|d| d.dot(self.up).abs() > 0.7);
        match self.m.grain {
            Grain::Even => false,
            Grain::Layers | Grain::Sheet => near,
            Grain::Along => !near,
        }
    }
    /// Which way `dir` runs in it: "along the layers", "across the grain"; nothing for one that is
    /// the same every way.
    pub fn way(&self, dir: Vec3) -> &'static str {
        match (self.m.grain, self.weak(dir)) {
            (Grain::Even, _) => "",
            (Grain::Layers, false) => "along the layers",
            (Grain::Layers, true) => "across the layers",
            (Grain::Sheet, false) => "along the sheet",
            (Grain::Sheet, true) => "through the sheet",
            (Grain::Along, false) => "along the grain",
            (Grain::Along, true) => "across the grain",
        }
    }
    /// The same in brackets after something, or nothing.
    pub fn way_note(&self, dir: Vec3) -> String {
        Some(self.way(dir)).filter(|w| !w.is_empty()).map_or(String::new(), |w| format!(" ({w})"))
    }
    /// What a spot stressed so works against, of a material with a grain or plies: along that way,
    /// across it, and sliding along it (MPa, either sign).
    pub fn parts_of(&self, s: &[f64; 6]) -> [f64; 3] {
        let a = self.up;
        // Voigt [xx, yy, zz, yz, xz, xy].
        let t = v3(s[0] * a.x + s[5] * a.y + s[4] * a.z, s[5] * a.x + s[1] * a.y + s[3] * a.z, s[4] * a.x + s[3] * a.y + s[2] * a.z);
        let along = t.dot(a);
        let slide = t - a * along;
        // The two pulls in the plane across it.
        let u: Vec3 = if a.x.abs() < 0.9 { Vec3::X } else { Vec3::Y }.cross(a).normalized();
        let w = a.cross(u);
        let on = |p: Vec3, q: Vec3| -> f64 {
            let m = v3(s[0] * p.x + s[5] * p.y + s[4] * p.z, s[5] * p.x + s[1] * p.y + s[3] * p.z, s[4] * p.x + s[3] * p.y + s[2] * p.z);
            m.dot(q)
        };
        let (uu, ww, uw) = (on(u, u), on(w, w), on(u, w));
        let r: f64 = (0.25 * (uu - ww) * (uu - ww) + uw * uw).sqrt();
        [along.abs(), (0.5 * (uu + ww)).abs() + r, slide.length()]
    }
    /// What it holds of each of those.
    pub fn holds_of(&self) -> [f64; 3] {
        [self.m.tensile_z, self.m.yield_xy, self.m.shear_strength_z()]
    }
    /// The von Mises stress `vm` of a spot stressed so could be before it gives way there.
    pub fn takes(&self, s: &[f64; 6], vm: f64) -> f64 {
        if !matches!(self.m.grain, Grain::Along | Grain::Sheet) {
            return self.yield_along(super::fea::principal_dir(s));
        }
        let used = self.parts_of(s).iter().zip(self.holds_of()).map(|(x, h)| x / h).fold(0.0, f64::max);
        if used > 1e-12 { vm / used } else { self.m.tensile_xy.max(self.m.tensile_z) }
    }
    /// Whether a plate facing `n` is as strong and stiff all ways in its plane, as the plate models
    /// take it: a board with its grain in that plane is not, by many times.
    pub fn even_across(&self, n: Vec3) -> Result<(), String> {
        if self.m.grain != Grain::Along || self.up.dot(n).abs() > 0.9 {
            return Ok(());
        }
        Err("it is wood with its grain in its plane, much weaker across that than along it: the plate models take a plate the same all ways".into())
    }
    /// It comes apart along a plane: between layers, or plies.
    pub fn parts_across(&self) -> bool {
        matches!(self.m.grain, Grain::Layers | Grain::Sheet)
    }
}

pub(crate) fn side_name(d: Vec3) -> String {
    let (i, _) = [d.x, d.y, d.z].iter().enumerate().fold((0, -1.0), |b, (i, v)| if v.abs() > b.1 { (i, v.abs()) } else { b });
    let v = [d.x, d.y, d.z][i];
    format!("{}{}", if v >= 0.0 { "+" } else { "-" }, ["x", "y", "z"][i])
}

/// The part's material as it is made: a printed one with its `side` down (decided `how`). Or why
/// there is none.
pub(crate) fn of(pm: &PartModel, pr: &crate::printer::Printer, side: &str, how: How) -> Result<SimMat, String> {
    let o = crate::material::of(pm).ok_or_else(|| crate::material::untold(pm))?;
    let m = o.row.clone();
    let printed = o.made == Made::Printed;
    let shown = if o.assumed { format!("{} (assumed)", m.name) } else { m.name.to_string() };
    // Printed, the odd way is up off the bed; else the way the grain runs, or through the sheet.
    let (up, lies) = match (printed, m.grain) {
        (true, _) => {
            let lies = match how {
                How::Written => format!("printed on its {side} side (`print: {side}`)"),
                How::Auto => format!("printed on its {side} side (picked by `print: auto`)"),
                How::Modelled => format!("taken as printed as modelled, its {side} side down (say `print: auto` or another side on the part)"),
            };
            (-crate::printing::pose::side_dir(side), lies)
        }
        (false, Grain::Even) => (Vec3::Z, format!("{}, as strong every way", o.made.word())),
        (false, grain) => {
            let (axis, said) = grain_of(pm, grain == Grain::Along);
            let name = ["x", "y", "z"][axis];
            let what = if grain == Grain::Along { format!("with its grain along {name}") } else { format!("out of sheet that lies across {name}") };
            ([Vec3::X, Vec3::Y, Vec3::Z][axis], if said { format!("{} {what} (`grain: {name}`)", o.made.word()) } else { format!("{} {what}, by its shape (say `grain: x`, y or z on the part if not)", o.made.word()) })
        }
    };
    // (A gyroid or lattice core is the part's own inside.)
    let i = Inside::of(pr);
    let core = if printed && !crate::infill::has_core(pm) { Core::new(i.infill, [up.x, up.y, up.z], i.sides, i.flats) } else { None };
    Ok(SimMat { m, name: shown, printed, up, lies, core, inside: printed.then_some(i) })
}

/// Which way a part's grain runs, or its sheet is thin (0, 1, 2 for x, y, z), and whether the
/// design says so: else along the longest of its box, and through the thinnest.
fn grain_of(pm: &PartModel, along: bool) -> (usize, bool) {
    if let Some(g) = pm.grain {
        return (match g { 'x' => 0, 'y' => 1, _ => 2 }, true);
    }
    let Some((lo, hi)) = pm.body.as_ref().and_then(|b| b.bounds()) else { return (2, false) };
    let d = hi - lo;
    let mut best = 0;
    for k in 1..3 {
        if if along { d[k] > d[best] + 1e-6 } else { d[k] < d[best] - 1e-6 } {
            best = k;
        }
    }
    (best, false)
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
