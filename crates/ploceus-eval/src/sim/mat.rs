//! The material a part's simulations read, from the one material table, oriented by how the
//! part is printed: the same side down as the printing notes, supports and exports use
//! ([`crate::printing::side_for`]): `part arm print: -x { … }` lays it on its -x side,
//! `print: auto` on the side picked, and a part that says nothing lies as modelled. The digest
//! says which.

use crate::PartModel;
use crate::printing::How;
use ploceus_geom::{Curve, Surface, Vec3, v3};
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
    /// Of plywood, one of the two ways its plies run.
    pub plies: Option<Vec3>,
    /// How it is made and lies, for the digest: "printed on its -y side (`print: -y`)".
    pub lies: String,
    /// The infill inside its walls; `None` for a part that is solid.
    pub core: Option<Core>,
    /// How it is printed inside; `None` for a material not printed.
    pub inside: Option<Inside>,
    /// Softer and weaker than the row says, as the room it is in is warm: what is left of it (0.8), and
    /// that in words.
    pub warmed: Option<(f64, String)>,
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

/// How much of its strength may go in the warmth before that is counted.
const COUNTED: f64 = 0.995;

impl SimMat {
    /// As stiff and strong as it is in this room, °C.
    pub fn in_room(mut self, room: Option<&(f64, String)>) -> SimMat {
        let Some((t, said)) = room.filter(|_| self.warmed.is_none()) else { return self };
        // (What is not known of a metal that warm keeps the answer from being a pass: `stated`.)
        let (k, stiff) = if self.m.class.is_metal() { ploceus_sim::softening::metal_keeps(&self.m, *t).unwrap_or((1.0, 1.0)) } else { let k = ploceus_sim::softening::keeps(&ploceus_sim::softening::thermal(&self.m), *t); (k, k) };
        if k > COUNTED {
            return self;
        }
        let m = &mut self.m;
        for (x, k) in [(&mut m.e_xy, stiff), (&mut m.e_z, stiff), (&mut m.tensile_xy, k), (&mut m.tensile_z, k), (&mut m.yield_xy, k)] {
            *x *= k;
        }
        for (x, k) in [(&mut m.g_z, stiff), (&mut m.shear_z, k), (&mut m.g_plane, stiff), (&mut m.shear_plane, k)] {
            *x = x.map(|x| x * k);
        }
        m.fatigue = m.fatigue.map(|f| ploceus_sim::material::SnCurve { sf: f.sf * k, ..f });
        self.warmed = Some((k, {
            let share = |k: f64| super::g((1000.0 * k).round() / 10.0);
            format!("{} keeps {}% of its strength and {} {said}, and is counted so", m.name, share(k), if stiff == k { "stiffness".to_string() } else { format!("{}% of its stiffness", share(stiff)) })
        }));
        self
    }
    /// The same said after an answer, or nothing.
    pub fn warm_note(&self) -> String {
        self.warmed.as_ref().map_or(String::new(), |w| format!("; {}", w.1))
    }
    pub fn frame(&self) -> PrintFrame<'_> {
        let f = self.m.printed(self.up);
        self.plies.map_or(f.clone(), |w| f.laid(w))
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
        let u: Vec3 = if let Some(w) = self.plies { w } else { if a.x.abs() < 0.9 { Vec3::X } else { Vec3::Y }.cross(a).normalized() };
        let w = a.cross(u);
        let on = |p: Vec3, q: Vec3| -> f64 {
            let m = v3(s[0] * p.x + s[5] * p.y + s[4] * p.z, s[5] * p.x + s[1] * p.y + s[3] * p.z, s[4] * p.x + s[3] * p.y + s[2] * p.z);
            m.dot(q)
        };
        let (uu, ww, uw) = (on(u, u), on(w, w), on(u, w));
        // (Of plywood, along its plies either way, and its shear between them by how little of that it holds.)
        if let Some(s) = self.m.shear_plane.filter(|_| self.plies.is_some()) {
            return [along.abs(), uu.abs().max(ww.abs()).max(uw.abs() * self.m.yield_xy / s), slide.length()];
        }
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
        if self.m.g_plane.is_some() {
            return Err("it is plywood, much softer sheared in its plane than along its plies: the plate models take a plate the same all ways".into());
        }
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
            let (way, name, said) = grain_of(pm, grain == Grain::Along);
            let what = if grain == Grain::Along { format!("with its grain along {name}") } else { format!("out of sheet that lies across {name}") };
            (way, if let Some(said) = said { format!("{} {what} ({said})", o.made.word()) } else { format!("{} {what}, by its shape (say `grain: x`, y or z on the part if not)", o.made.word()) })
        }
    };
    // (A gyroid or lattice core is the part's own inside.)
    let i = Inside::of(&pr.for_part(pm));
    let core = if printed && !crate::infill::has_core(pm) { Core::new(i.infill, [up.x, up.y, up.z], i.sides, i.flats) } else { None };
    let plies = m.g_plane.map(|_| plies_of(pm, up));
    Ok(SimMat { m, name: shown, printed, up, plies, lies, core, inside: printed.then_some(i), warmed: None })
}

/// Which way the plies of a part cut from plywood lie, that is thin along `up`: the way most of its
/// straight edges run, or square to it, as boards are cut along the sheet; else an axis.
fn plies_of(pm: &PartModel, up: Vec3) -> Vec3 {
    let flat = |v: Vec3| (v - up * v.dot(up)).try_normalized();
    let axis = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().filter(|a| a.dot(up).abs() < 0.6).find_map(flat).unwrap_or_else(|| up.any_perpendicular());
    let mut ways: Vec<(Vec3, f64)> = vec![(axis, 0.0)];
    let Some(b) = pm.body.as_ref() else { return axis };
    for e in &b.edges {
        let Curve::Line { dir, .. } = e.curve else { continue };
        let Some(d) = dir.try_normalized().filter(|d| d.dot(up).abs() < 0.02).and_then(flat) else { continue };
        let long = b.vertices[e.end.ix()].point.distance(b.vertices[e.start.ix()].point);
        // (Within a degree of it, or of square to it.)
        match ways.iter_mut().find(|w| { let c = w.0.dot(d).abs(); !(0.0175..=0.99985).contains(&c) }) {
            Some(w) => w.1 += long,
            None => ways.push((d, long)),
        }
    }
    ways.into_iter().fold((axis, 0.0), |m, w| if w.1 > 1.001 * m.1 { w } else { m }).0
}

/// Which way a part's grain runs, or its sheet is thin, as the digest calls that, and whether the
/// design says so: else along the longest of its box, and through the thinnest; or, of a board
/// drawn at a slant, along its longest straight edge, and through its own thinnest.
///
/// Of sheet, `grain:` is the way through it. One written along the sheet instead (the way the face
/// plies run, as one says of a board) leaves the sheet the way its shape has it: it is as strong
/// along those plies as across them.
fn grain_of(pm: &PartModel, along: bool) -> (Vec3, String, Option<String>) {
    const AXES: [(Vec3, &str); 3] = [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")];
    let of = |k: usize| (AXES[k].0, AXES[k].1.to_string());
    let said = pm.grain.map(|g| match g { 'x' => 0, 'y' => 1, _ => 2 });
    let Some((b, (lo, hi))) = pm.body.as_ref().and_then(|b| Some((b, b.bounds()?))) else {
        let (way, name) = of(said.unwrap_or(2));
        return (way, name, None);
    };
    let d = hi - lo;
    let flat = said.is_some_and(|g| !along && d[g] > 3.0 * d[0].min(d[1]).min(d[2]));
    let note = said.map(|g| if flat { format!("`grain: {}` runs along it", AXES[g].1) } else { format!("`grain: {}`", AXES[g].1) });
    if let Some(g) = said.filter(|_| !flat) {
        let (way, name) = of(g);
        return (way, name, note);
    }
    let mut best = 0;
    for k in 1..3 {
        if if along { d[k] > d[best] + 1e-6 } else { d[k] < d[best] - 1e-6 } {
            best = k;
        }
    }
    // How far the part reaches along `n`, by its corners.
    let reach = |n: Vec3| {
        let (l, h) = b.vertices.iter().map(|v| v.point.dot(n)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), z| (l.min(z), h.max(z)));
        h - l
    };
    let slant = |n: &Vec3| AXES.iter().all(|a| n.dot(a.0).abs() < 0.9998);
    let own = if along {
        let long = b.edges.iter().filter_map(|e| match e.curve {
            Curve::Line { dir, .. } => Some((b.vertices[e.end.ix()].point.distance(b.vertices[e.start.ix()].point), dir.try_normalized()?)),
            _ => None,
        });
        long.max_by(|a, b| a.0.total_cmp(&b.0)).map(|e| e.1).filter(|n| slant(n) && reach(*n) > 1.02 * d[best])
    } else {
        let faces = b.faces.iter().filter_map(|f| match &b.surfaces[f.surface.ix()] {
            Surface::Plane { frame } => Some(frame.z),
            _ => None,
        });
        // (Of two much the same, the first.)
        faces.filter(slant).map(|n| (reach(n), n)).fold(None, |m: Option<(f64, Vec3)>, x| if m.is_none_or(|m| x.0 < m.0 - 1e-6) { Some(x) } else { m }).filter(|x| x.0 > 1e-6 && x.0 < 0.98 * d[best]).map(|x| x.1)
    };
    let Some(n) = own else {
        let (way, name) = of(best);
        return (way, name, note);
    };
    let near = (0..3).max_by(|i, j| n[*i].abs().total_cmp(&n[*j].abs())).unwrap_or(2);
    let off = ploceus_geom::math::Math::dacos(n[near].abs().min(1.0)).to_degrees();
    (n, format!("a line {} degrees off {}", ploceus_lang::units::trim(off.round()), AXES[near].1), note)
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
        return Some("solid (100% infill)".into());
    }
    let mm = |x: f64| trim((x * 100.0).round() / 100.0);
    Some(format!(
        "{} walls ({} mm) and {} top and bottom layers ({} mm) round {}% infill{}",
        trim(i.walls),
        mm(i.sides),
        trim(i.skins),
        mm(i.flats),
        trim((i.infill * 1000.0).round() / 10.0),
        if i.assumed { ", as slicers print when the design gives none (`printer { infill: 100 }` for solid)" } else { "" }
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
