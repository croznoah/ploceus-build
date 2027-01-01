//! Mechanism components with their rules built in: gears beyond the spur (helical, bevel,
//! rack, worm, internal ring), springs (compression, torsion, flat), living hinges, compliant
//! flexures, print-in-place pin joints, captive nut traps, and lattice or gyroid cores.
//!
//! Each is one shape call. Sizes the rules decide are worked out when the part is known (a
//! hinge's bending length from its material, a nut trap's side slot out to the nearest
//! outside, a pin's clearance from the printer), and every one reports what it is and what it
//! does in the digest: a gear's pitch and tip diameters, a spring's rate and safe travel, a
//! hinge's strain against what its material takes, a core's weight. `check meshes(a, b)` tests
//! that two gears run together.

use ploceus_geom::math::Math;
use crate::expr::{Args, R};
use crate::reads::Fp;
use crate::value::{Shape, ShapeKind, Value};
use crate::{Ev, Fail, Model, PartModel};
use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
use ploceus_kernel::gearing::{self, ToothForm};
use ploceus_kernel::{Body, ExtrudeNames, Profile, ProfileLoop, Seg};
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::units::{Dim, trim};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

/// Shape calls this module evaluates (a `gear` with `helix:` comes here too).
pub const NAMES: &[&str] = &["bevel_gear", "rack", "worm", "ring_gear", "spring", "torsion_spring", "flat_spring", "living_hinge", "flexure", "pin_joint", "nut_trap", "gyroid", "lattice"];

#[derive(Clone, Debug, PartialEq)]
pub enum GearKind {
    Spur,
    Helical,
    Bevel,
    Rack,
    Worm,
    Ring,
}

/// A gear: `m` the normal module (a worm's axial module), `alpha` the normal pressure angle,
/// `helix` signed (right hand positive), `h` the face width (a worm's length), `cone` a bevel's
/// pitch cone half-angle, `d` a worm's pitch diameter, `rim` a ring's outer diameter, `back`
/// a rack's thickness below its roots.
#[derive(Clone, Debug)]
pub struct GearSpec {
    pub kind: GearKind,
    pub teeth: usize,
    pub m: f64,
    pub alpha: f64,
    pub helix: f64,
    pub h: f64,
    pub cone: f64,
    pub starts: usize,
    pub d: f64,
    pub rim: f64,
    pub back: f64,
    /// A first-layer chamfer round the bottom outline (helical and spur gears; 0: none).
    pub chamfer: f64,
    /// How much thinner than standard its teeth are at the pitch circle, mm: the play it gives
    /// a pair (both gears' add up).
    pub backlash: f64,
}

impl GearSpec {
    /// Transverse module and pressure angle.
    pub fn transverse(&self) -> (f64, f64) {
        let c = self.helix.dcos();
        (self.m / c, (self.alpha.dtan() / c).datan())
    }
    /// Pitch radius (transverse; a bevel's at its large end; a worm's half its `d`).
    pub fn rp(&self) -> f64 {
        match self.kind {
            GearKind::Worm => self.d / 2.0,
            GearKind::Rack => f64::INFINITY,
            _ => self.transverse().0 * self.teeth as f64 / 2.0,
        }
    }
    pub fn rb(&self) -> f64 {
        self.rp() * self.transverse().1.dcos()
    }
    /// Tip radius (a ring's inner).
    pub fn ra(&self) -> f64 {
        match self.kind {
            GearKind::Ring => (self.rp() - self.m).max(self.rb() + 1e-3 * self.m),
            _ => self.rp() + self.m,
        }
    }
    pub fn rf(&self) -> f64 {
        match self.kind {
            GearKind::Ring => self.rp() + 1.25 * self.m,
            _ => self.rp() - 1.25 * self.m,
        }
    }
    /// A worm's lead angle (radians).
    pub fn lead_angle(&self) -> f64 {
        (self.starts as f64 * self.m / self.d).datan()
    }
    fn name(&self) -> &'static str {
        match self.kind {
            GearKind::Spur => "spur gear",
            GearKind::Helical => "helical gear",
            GearKind::Bevel => "bevel gear",
            GearKind::Rack => "rack",
            GearKind::Worm => "worm",
            GearKind::Ring => "ring gear",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SpringKind {
    Compression,
    Torsion,
    Flat,
}

/// A spring. Compression and torsion: mean coil diameter `d`, `wire` diameter, active
/// `turns`, length `l` (torsion: legs `leg` long). Flat: a strip `t` thick and `h` high
/// folded into `legs` legs across `w`, `l` long in all.
#[derive(Clone, Debug)]
pub struct SpringSpec {
    pub kind: SpringKind,
    pub d: f64,
    pub wire: f64,
    pub turns: f64,
    pub l: f64,
    pub leg: f64,
    pub w: f64,
    pub t: f64,
    pub h: f64,
    pub legs: usize,
    /// How far it is meant to move (mm, or radians for a torsion spring), if given.
    pub travel: Option<f64>,
}

/// A living hinge cut into a plate: a groove `l` across the fold and `w` along it, leaving a
/// strip `t` thick, folded by `fold` radians. `l` and `t` are worked out from the material when
/// not given; `depth` from the plate's thickness where it goes.
#[derive(Clone, Debug)]
pub struct HingeSpec {
    pub w: f64,
    pub fold: f64,
    pub t: Option<f64>,
    pub l: Option<f64>,
    pub cycles: Option<f64>,
    pub depth: f64,
}

/// A compliant flexure blade standing out of a face: `t` thick (bending across, along its
/// frame's x), `w` wide, `l` long out of the face; it moves `travel` at its end, guided (the
/// end stays parallel, a parallel-blade stage) or free (a cantilever).
#[derive(Clone, Debug)]
pub struct FlexSpec {
    pub w: f64,
    pub travel: f64,
    pub t: Option<f64>,
    pub l: Option<f64>,
    pub guided: bool,
    pub dir: Option<Vec3>,
}

/// A print-in-place pin joint: a pin `d` across through a part `l` thick, with a 45-degree head
/// `lip` wider, and the clearance `c` all round (from the printer when not given).
#[derive(Clone, Debug)]
pub struct PinSpec {
    pub d: f64,
    pub l: f64,
    pub c: f64,
    pub lip: f64,
}

/// A captive nut trap: a hex pocket for `size` (an ISO 4032 nut, `af` across flats, `nh` high)
/// with `c` clearance, `roof` below the face, and a slot out to the nearest outside toward
/// `side` (world) when it is loaded from the side; `slot` its length once placed.
#[derive(Clone, Debug)]
pub struct NutSpec {
    pub size: String,
    pub af: f64,
    pub nh: f64,
    pub c: f64,
    pub roof: f64,
    pub side: Option<Vec3>,
    pub slot: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InfillKind {
    Gyroid,
    Lattice,
}

/// A light core: the part's inside, deeper than `skin` from its outside, filled with a gyroid
/// sheet `wall` thick or a cubic strut lattice of struts `wall` across, `cell` the repeat.
#[derive(Clone, Debug)]
pub struct InfillSpec {
    pub kind: InfillKind,
    pub cell: f64,
    pub wall: f64,
    pub skin: f64,
}

#[derive(Clone, Debug)]
pub enum MechSpec {
    Gear(GearSpec),
    Spring(SpringSpec),
    Hinge(HingeSpec),
    Flexure(FlexSpec),
    Pin(PinSpec),
    NutTrap(NutSpec),
    Infill(InfillSpec),
}

/// The gear a component makes with its first line, in the component's own frame: a part that
/// uses the component has that gear.
pub type GearIn = (Arc<MechSpec>, Frame);

/// One placed mechanism component of a part: what it is, where (its frame as placed: z out of
/// the face it is on), and the line that made it.
#[derive(Clone, Debug)]
pub struct MechRec {
    pub feature: String,
    pub spec: Arc<MechSpec>,
    pub cutting: bool,
    pub frame: Frame,
    pub span: Span,
}

fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Fail {
    Fail::D(Diag::error(code, msg, span))
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn t1(x: f64) -> String {
    trim(r1(x))
}

fn t2(x: f64) -> String {
    trim(r2(x))
}

/// Four decimals (`trim` keeps three): a worm wheel's module must match closely.
fn t4(x: f64) -> String {
    let s = format!("{:.4}", x);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// An angle argument: a bare number is degrees.
fn angle_arg(a: &mut Args, name: &str, def_deg: Option<f64>, s: Span) -> R<Option<f64>> {
    match a.take(Some(name), None) {
        None => Ok(def_deg.map(f64::to_radians)),
        Some((Value::Num(x, None), _)) => Ok(Some(x.to_radians())),
        Some((Value::Num(x, Some(d)), _)) if d == Dim::NONE => Ok(Some(x.to_radians())),
        Some((Value::Num(x, Some(d)), _)) if d == Dim::ANGLE => Ok(Some(x)),
        Some((v, sp)) => {
            let _ = s;
            Err(err("E0680", format!("`{name}` is an angle in degrees, got {}", v.describe()), sp))
        }
    }
}

fn number_arg(a: &mut Args, name: &str) -> R<Option<f64>> {
    match a.take(Some(name), None) {
        None => Ok(None),
        Some((Value::Num(x, d), _)) if d.is_none_or(|d| d == Dim::NONE) => Ok(Some(x)),
        Some((v, sp)) => Err(err("E0680", format!("`{name}` is a number, got {}", v.describe()), sp)),
    }
}

fn bool_arg(a: &mut Args, name: &str) -> R<Option<bool>> {
    match a.take(Some(name), None) {
        None => Ok(None),
        Some((Value::Bool(b), _)) => Ok(Some(b)),
        Some((v, sp)) => Err(err("E0680", format!("`{name}` is true or false, got {}", v.describe()), sp)),
    }
}

fn dir_arg(a: &mut Args, name: &str) -> R<Option<Vec3>> {
    match a.take(Some(name), None) {
        None => Ok(None),
        Some((Value::Dir(d), _)) => {
            let sign = if d.starts_with('-') { -1.0 } else { 1.0 };
            Ok(Some(match d.trim_start_matches(['+', '-']) {
                "x" => Vec3::X * sign,
                "y" => Vec3::Y * sign,
                _ => Vec3::Z * sign,
            }))
        }
        Some((v, sp)) => Err(err("E0680", format!("`{name}` takes a direction like +x or -y, got {}", v.describe()), sp)),
    }
}

/// The printer's clearance for parts printed together (gaps under it fuse).
pub(crate) fn clearance() -> f64 {
    crate::printer::current().clearance
}

fn shape(spec: MechSpec, h: Option<f64>, desc: String) -> Value {
    Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(crate::freeform::Spec::Mech(Arc::new(spec)))), h, desc, was: None }))
}

/// The mechanism a shape is, if it is one.
pub(crate) fn spec_of(kind: &ShapeKind) -> Option<&Arc<MechSpec>> {
    match kind {
        ShapeKind::Freeform(f) => match f.as_ref() {
            crate::freeform::Spec::Mech(m) => Some(m),
            _ => None,
        },
        _ => None,
    }
}

/// Evaluate a call to one of `NAMES` (or `helical_gear`, a `gear` with `helix:`).
pub(crate) fn call(n: &str, a: &mut Args, s: Span) -> R<Value> {
    let printer = crate::printer::current();
    Ok(match n {
        "helical_gear" | "bevel_gear" | "ring_gear" | "rack" => {
            let teeth = a.count("teeth", Some(0))?;
            let m = a.req_len("module", Some(1))?;
            let alpha = angle_arg(a, "pressure", Some(20.0), s)?.unwrap();
            if !(m > 0.0) {
                return Err(err("E0680", "the module must be positive", s));
            }
            if !(alpha > 10f64.to_radians() && alpha < 30f64.to_radians()) {
                return Err(Fail::D(Diag::error("E0680", "`pressure` must be between 10 and 30 degrees", s).fix("20 is standard")));
            }
            let mut g = GearSpec { kind: GearKind::Spur, teeth, m, alpha, helix: 0.0, h: 0.0, cone: 0.0, starts: 0, d: 0.0, rim: 0.0, back: 0.0, chamfer: 0.0, backlash: 0.0 };
            g.backlash = a.len("backlash", None)?.unwrap_or(0.0);
            if !(0.0..=0.25 * m + 1e-9).contains(&g.backlash) {
                return Err(Fail::D(
                    Diag::error("E0680", format!("`backlash` thins the teeth by that much at the pitch circle: 0 to {} mm here (a quarter of the module), got {} mm", trim(0.25 * m), trim(g.backlash)), s)
                        .fix("`backlash: 0.15` on one gear of a pair runs freely when printed (both gears' add up)"),
                ));
            }
            match n {
                "helical_gear" => {
                    g.kind = GearKind::Helical;
                    g.h = a.req_len("h", Some(2))?;
                    let helix_given = a.has("helix");
                    g.helix = angle_arg(a, "helix", None, s)?.unwrap_or(0.0);
                    g.chamfer = crate::gear_chamfer::arg(a, g.m, g.h, s)?;
                    a.finish(&["teeth", "module", "h", "depth", "pressure", "helix", "chamfer", "backlash"])?;
                    if g.helix == 0.0 && (g.chamfer > 0.0 || g.backlash > 0.0 || !helix_given) {
                        // A plain gear with its bottom outline chamfered, or its teeth thinned.
                        g.kind = GearKind::Spur;
                    } else if !(g.helix.abs() >= 1f64.to_radians() && g.helix.abs() <= 45f64.to_radians()) {
                        return Err(Fail::D(Diag::error("E0681", format!("a helix angle of {} degrees: helical gears run between 1 and 45 degrees", t1(g.helix.to_degrees())), s).fix("`helix: 20 deg` (right hand) or `helix: -20 deg` (left hand); 0 is a plain `gear`")));
                    }
                }
                "bevel_gear" => {
                    g.kind = GearKind::Bevel;
                    let face = a.len("face", None)?.or(a.len("h", Some(2))?);
                    let mate = match a.take(Some("mate"), None) {
                        None => None,
                        Some((Value::Num(x, d), _)) if d.is_none_or(|d| d == Dim::NONE) && x >= 6.0 && x.fract() == 0.0 => Some(x),
                        Some((v, sp)) => return Err(err("E0682", format!("`mate` is the other gear's number of teeth, got {}", v.describe()), sp)),
                    };
                    let cone = angle_arg(a, "cone", None, s)?;
                    let shaft = angle_arg(a, "shaft", Some(90.0), s)?.unwrap();
                    a.finish(&["teeth", "module", "face", "h", "depth", "pressure", "mate", "cone", "shaft", "backlash"])?;
                    g.cone = match (mate, cone) {
                        (Some(zm), None) => shaft.dsin().datan2(zm / teeth as f64 + shaft.dcos()),
                        (None, Some(c)) => c,
                        _ => {
                            return Err(Fail::D(
                                Diag::error("E0682", "a bevel gear needs the gear it runs with: `mate:` (its teeth, shafts at 90 degrees or `shaft:`) or `cone:` (the pitch cone's half-angle)", s)
                                    .fix(format!("e.g. `bevel_gear(teeth: {teeth}, module: {}, mate: {teeth}, face: {})` for a 1:1 pair at right angles", trim(m), t1(m * teeth as f64 / 2.0 / 45f64.to_radians().dsin() / 3.5))),
                            ));
                        }
                    };
                    let cone_d = g.rp() / g.cone.dsin();
                    g.h = face.unwrap_or_else(|| r1(cone_d / 3.5).max(m));
                }
                "ring_gear" => {
                    g.kind = GearKind::Ring;
                    g.h = a.req_len("h", Some(2))?;
                    let rim = a.len("rim", None)?;
                    a.finish(&["teeth", "module", "h", "depth", "pressure", "rim", "backlash"])?;
                    let wall = rim.unwrap_or((2.5 * m).max(2.0));
                    g.rim = 2.0 * (g.rp() + 1.25 * m + wall);
                    if teeth < 20 {
                        return Err(Fail::D(Diag::error("E0683", format!("a ring gear of {teeth} teeth leaves no room for a pinion inside it"), s).fix("use 20 teeth or more (a planetary ring has the sun's teeth plus twice a planet's)")));
                    }
                }
                _ => {
                    g.kind = GearKind::Rack;
                    g.h = a.req_len("h", Some(2))?;
                    g.back = a.len("back", None)?.unwrap_or((2.0 * m).max(2.0));
                    a.finish(&["teeth", "module", "h", "depth", "pressure", "back", "backlash"])?;
                }
            }
            if !(g.h > 0.0) {
                return Err(err("E0680", "a gear needs a positive face width (`h:`)", s));
            }
            if g.kind != GearKind::Rack && teeth < 6 {
                return Err(Fail::D(Diag::error("E0680", format!("a gear needs at least 6 teeth (got {teeth})"), s).fix("use more teeth or a smaller module")));
            }
            let desc = gear_desc(&g);
            let h = match g.kind {
                GearKind::Bevel => g.h * g.cone.dcos(),
                _ => g.h,
            };
            shape(MechSpec::Gear(g), Some(h), desc)
        }
        "worm" => {
            let m = a.req_len("module", Some(0))?;
            let d = a.req_len("d", None)?;
            let l = a.req_len("l", None)?.max(0.0);
            let starts = match number_arg(a, "starts")? {
                None => 1,
                Some(x) if x >= 1.0 && x <= 6.0 && x.fract() == 0.0 => x as usize,
                Some(x) => return Err(err("E0684", format!("`starts` is a whole number from 1 to 6 (got {})", trim(x)), s)),
            };
            let left = bool_arg(a, "left")?.unwrap_or(false);
            let alpha = angle_arg(a, "pressure", Some(20.0), s)?.unwrap();
            a.finish(&["module", "d", "l", "starts", "left", "pressure"])?;
            let g = GearSpec { kind: GearKind::Worm, teeth: starts, m, alpha, helix: 0.0, h: l, cone: 0.0, starts, d, rim: 0.0, back: if left { -1.0 } else { 1.0 }, chamfer: 0.0, backlash: 0.0 };
            let desc = gear_desc(&g);
            shape(MechSpec::Gear(g), Some(l), desc)
        }
        "spring" | "torsion_spring" => {
            let d = a.req_len("d", Some(0))?;
            let wire = a.req_len("wire", None)?;
            let turns = number_arg(a, "turns")?.ok_or_else(|| Fail::D(Diag::error("E0320", format!("`{n}` needs `turns`"), s).fix("e.g. turns: 6")))?;
            let c = printer.clearance;
            let (l, leg, travel) = if n == "spring" {
                let l = a.req_len("l", None)?;
                let travel = a.len("travel", None)?;
                a.finish(&["d", "wire", "turns", "l", "travel"])?;
                (l, 0.0, travel)
            } else {
                let leg = a.len("leg", None)?.unwrap_or(d);
                let ang = angle_arg(a, "angle", None, s)?;
                a.finish(&["d", "wire", "turns", "leg", "angle"])?;
                (0.0, leg, ang)
            };
            if !(d > 0.0 && wire > 0.0 && turns >= 1.0) {
                return Err(err("E0685", "a spring needs a positive diameter `d`, `wire` and at least 1 turn", s));
            }
            if d < 2.5 * wire {
                return Err(Fail::D(Diag::error("E0685", format!("coils {} across of {} wire are wound too tight (under 2.5 wires across)", trim(d), trim(wire)), s).fix(format!("make `d` at least {}", t1(2.5 * wire)))));
            }
            let kind = if n == "spring" { SpringKind::Compression } else { SpringKind::Torsion };
            let mut sp = SpringSpec { kind, d, wire, turns, l, leg, w: 0.0, t: 0.0, h: 0.0, legs: 0, travel };
            if sp.kind == SpringKind::Compression {
                let pitch = (l - 1.5 * wire) / turns;
                if pitch - wire < c - 1e-9 {
                    let need = 1.5 * wire + turns * (wire + c);
                    let fewer = ((l - 1.5 * wire) / (wire + c)).floor();
                    return Err(Fail::D(
                        Diag::error("E0686", format!("{} turns of {} wire in {} leave {} mm between coils, under the printer's {} mm clearance: the coils fuse as they print", trim(turns), trim(wire), trim(l), t2((pitch - wire).max(0.0)), trim(c)), s)
                            .fix(if fewer >= 1.0 { format!("`spring(d: {}, wire: {}, turns: {}, l: {})`, or keep {} turns with `l: {}`", trim(d), trim(wire), trim(fewer), trim(l), trim(turns), t1(need + 0.05)) } else { format!("make it longer: `l: {}`", t1(need + 0.05)) }),
                    ));
                }
                let desc = format!("compression spring d{} wire {} x{} turns l{}", trim(d), trim(wire), trim(turns), trim(l));
                shape(MechSpec::Spring(sp), Some(l), desc)
            } else {
                // Coils wound with the printer's clearance between them.
                sp.l = turns * (wire + c) + wire;
                let desc = format!("torsion spring d{} wire {} x{} turns, legs {}", trim(d), trim(wire), trim(turns), trim(leg));
                let h = sp.l;
                shape(MechSpec::Spring(sp), Some(h), desc)
            }
        }
        "flat_spring" => {
            let l = a.req_len("l", Some(0))?;
            let w = a.req_len("w", None)?;
            let t = a.req_len("t", None)?;
            let h = a.req_len("h", None)?;
            let legs = match number_arg(a, "legs")? {
                None => 6,
                Some(x) if x >= 2.0 && x <= 60.0 && x.fract() == 0.0 => x as usize,
                Some(x) => return Err(err("E0685", format!("`legs` is a whole number from 2 to 60 (got {})", trim(x)), s)),
            };
            let travel = a.len("travel", None)?;
            a.finish(&["l", "w", "t", "h", "legs", "travel"])?;
            let pitch = l / legs as f64;
            let c = printer.clearance;
            if !(t > 0.0 && h > 0.0 && w > 0.0 && l > 0.0) {
                return Err(err("E0685", "a flat spring needs a positive `l`, `w`, `t` and `h`", s));
            }
            if pitch - t < c - 1e-9 {
                let most = (l / (t + c)).floor().max(2.0);
                return Err(Fail::D(Diag::error("E0686", format!("{legs} legs of {} strip in {} leave {} mm between them, under the printer's {} mm clearance: they fuse", trim(t), trim(l), t2((pitch - t).max(0.0)), trim(c)), s).fix(format!("use `legs: {}` or fewer, or make `l` at least {}", trim(most), t1(legs as f64 * (t + c) + 0.05)))));
            }
            if w < 2.0 * pitch + t {
                return Err(Fail::D(Diag::error("E0685", format!("a flat spring {} across with legs {} apart has no straight legs", trim(w), t2(pitch)), s).fix(format!("make `w` at least {}", t1(2.0 * pitch + t + 1.0)))));
            }
            let sp = SpringSpec { kind: SpringKind::Flat, d: 0.0, wire: 0.0, turns: 0.0, l, leg: 0.0, w, t, h, legs, travel };
            let desc = format!("flat spring {}x{} strip {} x{} legs h{}", trim(l), trim(w), trim(t), legs, trim(h));
            shape(MechSpec::Spring(sp), Some(h), desc)
        }
        "living_hinge" => {
            let w = a.req_len("w", Some(0))?;
            let fold = angle_arg(a, "fold", Some(180.0), s)?.unwrap();
            let t = a.len("t", None)?;
            let l = a.len("l", None)?;
            let cycles = number_arg(a, "cycles")?;
            a.finish(&["w", "fold", "t", "l", "cycles"])?;
            if !(w > 0.0) || !(fold > 0.0 && fold <= PI + 1e-9) {
                return Err(Fail::D(Diag::error("E0687", "a living hinge needs a width `w` along its fold line and a `fold` of up to 180 degrees", s).fix("e.g. `living_hinge(w: 30, fold: 180)`")));
            }
            let hs = HingeSpec { w, fold, t, l, cycles, depth: 1.0 };
            let desc = format!("living hinge w{} folds {} deg", trim(w), trim(r1(fold.to_degrees())));
            shape(MechSpec::Hinge(hs), None, desc)
        }
        "flexure" => {
            let w = a.req_len("w", Some(0))?;
            let travel = a.req_len("travel", None)?;
            let t = a.len("t", None)?;
            let l = a.len("l", None)?;
            let guided = bool_arg(a, "guided")?.unwrap_or(true);
            let dir = dir_arg(a, "bends")?;
            a.finish(&["w", "travel", "t", "l", "guided", "bends"])?;
            if !(w > 0.0 && travel > 0.0) {
                return Err(err("E0688", "a flexure needs a positive width `w` and `travel`", s));
            }
            let fs = FlexSpec { w, travel, t, l, guided, dir };
            let desc = format!("flexure w{} travel {}{}", trim(w), trim(travel), if guided { " (guided)" } else { " (cantilever)" });
            shape(MechSpec::Flexure(fs), None, desc)
        }
        "pin_joint" => {
            let d = a.req_len("d", Some(0))?;
            let l = a.req_len("l", None)?;
            let c = a.len("clearance", None)?;
            let lip = a.len("lip", None)?;
            a.finish(&["d", "l", "clearance", "lip"])?;
            let c = c.unwrap_or(printer.clearance);
            if !(d > 0.0 && l > 0.0 && c > 0.0) {
                return Err(err("E0689", "a pin joint needs a positive `d`, `l` and clearance", s));
            }
            let lip = lip.unwrap_or((0.25 * d).max(0.8).max(c + 0.5));
            if lip <= c + 0.2 {
                return Err(Fail::D(Diag::error("E0689", format!("a head {} wider than the pin holds nothing in a bore {} wider", trim(lip), trim(c)), s).fix(format!("`lip: {}`", t1(c + 0.6)))));
            }
            let ps = PinSpec { d, l, c, lip };
            let desc = format!("pin joint d{} through {} ({} clearance)", trim(d), trim(l), trim(c));
            shape(MechSpec::Pin(ps), Some(l), desc)
        }
        "nut_trap" => {
            let size = match a.take(None, Some(0)) {
                Some((Value::Words(w), _)) => w.first().cloned().unwrap_or_default(),
                Some((v, vs)) => return Err(err("E0690", format!("`nut_trap` takes a nut size like M3, got {}", v.describe()), vs)),
                None => return Err(Fail::D(Diag::error("E0320", "`nut_trap` needs a nut size", s).fix("e.g. `nut_trap(M3, side_load: +x, roof: 1.5)`"))),
            };
            let roof = a.len("roof", None)?.unwrap_or(0.0);
            let side = dir_arg(a, "side_load")?;
            let c = a.len("clearance", None)?;
            a.finish(&["roof", "side_load", "clearance"])?;
            let Some((af, nh)) = crate::catalog::nut(&size) else {
                return Err(Fail::D(Diag::error("E0690", format!("no nut size `{size}`"), s).fix(format!("ISO nut sizes: {}", crate::catalog::named("hex_nut").map(|e| e.sizes.join(", ")).unwrap_or_default()))));
            };
            if roof < 0.0 {
                return Err(err("E0690", "`roof` is the material left over the nut: 0 or more", s));
            }
            if roof > 0.0 && side.is_none() {
                return Err(Fail::D(
                    Diag::error("E0691", format!("a nut under a {} mm roof has no way in", trim(roof)), s)
                        .fix(format!("load it from the side: `nut_trap({size}, side_load: +x, roof: {})`, or leave out `roof` to open the pocket on the face", trim(roof))),
                ));
            }
            if roof > 0.0 && roof < printer.min_wall() {
                return Err(Fail::D(Diag::error("E0691", format!("a {} mm roof over the nut is thinner than the printer's thinnest wall ({} mm)", trim(roof), trim(printer.min_wall())), s).fix(format!("`roof: {}`", trim(printer.sturdy_wall())))));
            }
            let c = c.unwrap_or(printer.clearance);
            let ns = NutSpec { size: size.clone(), af, nh, c, roof, side, slot: 3.0 * af };
            let desc = format!("nut trap {size}{}{}", if roof > 0.0 { format!(" under a {} roof", trim(roof)) } else { String::new() }, if side.is_some() { ", loaded from the side" } else { "" });
            shape(MechSpec::NutTrap(ns), Some(roof + nh + c), desc)
        }
        "gyroid" | "lattice" => {
            let cell = a.req_len("cell", Some(0))?;
            let wall = if n == "gyroid" { a.req_len("wall", None)? } else { a.req_len("strut", None)? };
            let skin = a.len("skin", None)?.unwrap_or(printer.sturdy_wall().max(1.2));
            a.finish(&["cell", "wall", "strut", "skin"])?;
            if !(cell > 0.0 && wall > 0.0 && skin > 0.0) {
                return Err(err("E0692", "a core needs a positive `cell`, wall or strut, and `skin`", s));
            }
            if wall < printer.min_wall() {
                return Err(Fail::D(Diag::error("E0692", format!("{} mm {} are thinner than the printer's thinnest wall ({} mm)", trim(wall), if n == "gyroid" { "walls" } else { "struts" }, trim(printer.min_wall())), s).fix(format!("`{}: {}`", if n == "gyroid" { "wall" } else { "strut" }, trim(printer.min_wall())))));
            }
            if wall > 0.45 * cell {
                return Err(Fail::D(Diag::error("E0692", format!("{} mm {} in a {} mm cell leave almost no space: the core would be nearly solid", trim(wall), if n == "gyroid" { "walls" } else { "struts" }, trim(cell)), s).fix(format!("`cell: {}` or more", t1(wall / 0.25)))));
            }
            let kind = if n == "gyroid" { InfillKind::Gyroid } else { InfillKind::Lattice };
            let desc = format!("{n} core cell {} {} {} inside a {} skin", trim(cell), if n == "gyroid" { "wall" } else { "strut" }, trim(wall), trim(skin));
            shape(MechSpec::Infill(InfillSpec { kind, cell, wall, skin }), None, desc)
        }
        _ => unreachable!(),
    })
}

fn gear_desc(g: &GearSpec) -> String {
    let base = match g.kind {
        GearKind::Helical => format!("helical gear {} teeth m{} helix {} deg {} h{}", g.teeth, trim(g.m), t1(g.helix.abs().to_degrees()), if g.helix > 0.0 { "right" } else { "left" }, trim(g.h)),
        GearKind::Bevel => format!("bevel gear {} teeth m{} cone {} deg face {}", g.teeth, trim(g.m), t1(g.cone.to_degrees()), t1(g.h)),
        GearKind::Ring => format!("ring gear {} teeth m{} h{} (outside d{})", g.teeth, trim(g.m), trim(g.h), t1(g.rim)),
        GearKind::Rack => format!("rack {} teeth m{} h{}", g.teeth, trim(g.m), trim(g.h)),
        GearKind::Worm => format!("worm m{} d{} {} start{} {} l{}", trim(g.m), trim(g.d), g.starts, if g.starts == 1 { "" } else { "s" }, if g.back < 0.0 { "left" } else { "right" }, trim(g.h)),
        GearKind::Spur => format!("gear {} teeth m{}", g.teeth, trim(g.m)),
    };
    let base = if g.backlash > 0.0 { format!("{base}, backlash {}", trim(g.backlash)) } else { base };
    if g.chamfer > 0.0 { format!("{base}, bottom chamfered {}", trim(g.chamfer)) } else { base }
}

fn kernel_err(span: Span) -> impl Fn(ploceus_kernel::KernelError) -> Fail {
    move |e: ploceus_kernel::KernelError| {
        let d = crate::part::with_fault(Diag::error("E0520", e.message.clone(), span), &e);
        Fail::D(match e.hint {
            Some(h) => d.fix(h),
            None => d,
        })
    }
}

/// A cylinder from z0 to z1 about the z axis.
fn rod(r: f64, z0: f64, z1: f64, role: &str, feature: &str) -> Result<Body, ploceus_kernel::KernelError> {
    ploceus_kernel::extrude(&Frame::WORLD.offset(v3(0.0, 0.0, z0)), &Profile::circle(r, role), z1 - z0, &ExtrudeNames::new(feature))
}

fn union(a: Body, b: &Body) -> Result<Body, ploceus_kernel::KernelError> {
    ploceus_kernel::boolean(&a, b, ploceus_kernel::BoolOp::Union)
}

/// Build a mechanism in its own frame (z = 0 on the face, +z out of it; into the part when
/// `cutting`).
pub(crate) fn build(spec: &MechSpec, feature: &str, cutting: bool, span: Span) -> R<Body> {
    let ke = kernel_err(span);
    match spec {
        MechSpec::Gear(g) => {
            if cutting && g.kind != GearKind::Ring {
                // A gear cut into a part: the cavity it turns in, grown by the printer's clearance.
            }
            let (mt, at) = g.transverse();
            let names = ExtrudeNames::new(feature);
            match g.kind {
                GearKind::Helical | GearKind::Spur => {
                    let form = ToothForm { z: g.teeth as f64, m: mt, alpha: at, add: g.m, ded: 1.25 * g.m, thin: g.backlash };
                    let p = gearing::outline(g.teeth, &form).map_err(|e| err("E0680", e, span))?;
                    let twist = g.h * g.helix.dtan() / g.rp();
                    if g.chamfer > 0.0 {
                        return gearing::chamfered(&Frame::WORLD, &p, g.h, twist, g.chamfer, feature).map_err(ke);
                    }
                    gearing::helical(&Frame::WORLD, &p, g.h, twist, feature).map_err(ke)
                }
                GearKind::Bevel => gearing::bevel(&Frame::WORLD, g.teeth, g.m, g.alpha, g.cone, g.h, g.backlash, feature).map_err(ke),
                GearKind::Ring => {
                    let (p, _) = gearing::ring_outline(g.teeth, g.m, g.alpha, g.rim / 2.0, g.backlash).map_err(|e| err("E0683", e, span))?;
                    ploceus_kernel::extrude(&Frame::WORLD, &p, g.h, &names).map_err(ke)
                }
                GearKind::Rack => {
                    let p = gearing::rack_outline(g.teeth, g.m, g.alpha, g.back, g.backlash).map_err(|e| err("E0680", e, span))?;
                    ploceus_kernel::extrude(&Frame::WORLD, &p, g.h, &names).map_err(ke)
                }
                GearKind::Worm => gearing::worm(&Frame::WORLD, g.m, g.starts, g.d, g.alpha, g.h, g.back, feature).map_err(ke),
            }
        }
        MechSpec::Spring(sp) => build_spring(sp, feature, span),
        MechSpec::Hinge(hs) => {
            if !cutting {
                return Err(Fail::D(Diag::error("E0687", "a living hinge is cut into a plate, not added", span).fix("`cut living_hinge(w: 30) on plate.top`: the groove leaves the thin strip that folds")));
            }
            let l = hs.l.unwrap_or(4.0);
            ploceus_kernel::extrude(&Frame::WORLD.offset(v3(0.0, 0.0, -0.5)), &Profile::rect(l, hs.w), hs.depth + 0.5, &ExtrudeNames { feature, top: "floor", bottom: "opening" }).map_err(ke)
        }
        MechSpec::Flexure(fs) => {
            if cutting {
                return Err(Fail::D(Diag::error("E0688", "a flexure is added, not cut", span).fix("`add flexure(w: 8, travel: 2) on base.top`")));
            }
            let (t, l) = (fs.t.unwrap_or(1.0), fs.l.unwrap_or(10.0));
            ploceus_kernel::extrude(&Frame::WORLD, &Profile::rect(t, fs.w), l, &ExtrudeNames { feature, top: "end", bottom: "root" }).map_err(ke)
        }
        MechSpec::Pin(ps) => {
            let r = ps.d / 2.0;
            if cutting {
                // The bore: the pin's own size grown by the clearance, through the turning part.
                let depth = ps.l + 2.0 * ps.c + ps.lip + 1.0;
                return rod(r + ps.c, -0.5, depth, "bore", feature).map_err(ke);
            }
            let z0 = ps.l + 2.0 * ps.c;
            let cap = ps.lip.max(0.8);
            let pts = [(0.0, 0.0), (r, 0.0), (r, z0), (r + ps.lip, z0 + ps.lip), (r + ps.lip, z0 + ps.lip + cap), (0.0, z0 + ps.lip + cap)];
            let roles = ["bottom", "pin", "head", "rim", "top", "axis"];
            let segs: Vec<Seg> = (0..pts.len()).map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % pts.len()].0, pts[(i + 1) % pts.len()].1), role: roles[i].into() }).collect();
            let prof = Profile { outer: ProfileLoop { segs }, holes: vec![] };
            ploceus_kernel::revolve(&Frame::WORLD, &prof, TAU, &ploceus_kernel::RevolveNames::new(feature)).map_err(ke)
        }
        MechSpec::NutTrap(ns) => {
            if !cutting {
                return Err(Fail::D(Diag::error("E0690", "a nut trap is cut, not added", span).fix(format!("`cut nut_trap({}) on …`", ns.size))));
            }
            let af = ns.af + ns.c;
            let h = ns.nh + ns.c;
            let rc = af / 3f64.sqrt();
            let (z0, hh) = if ns.roof > 0.0 { (ns.roof, h) } else { (-0.5, h + 0.5) };
            let prof = if ns.side.is_some() {
                // Half a hex on the far side, the slot running out toward +x.
                let pts = [v2(-rc, 0.0), v2(-rc / 2.0, -af / 2.0), v2(ns.slot, -af / 2.0), v2(ns.slot, af / 2.0), v2(-rc / 2.0, af / 2.0)];
                let roles = ["side", "side", "slot_end", "side", "side"];
                let segs = (0..5).map(|i| Seg::Line { a: pts[i], b: pts[(i + 1) % 5], role: roles[i].into() }).collect();
                Profile { outer: ProfileLoop { segs }, holes: vec![] }
            } else {
                Profile::hex(af)
            };
            ploceus_kernel::extrude(&Frame::WORLD.offset(v3(0.0, 0.0, z0)), &prof, hh, &ExtrudeNames { feature, top: "floor", bottom: "roof" }).map_err(ke)
        }
        MechSpec::Infill(_) => Err(Fail::D(Diag::error("E0692", "a core is not a solid shape by itself", span).fix("`core = cut gyroid(cell: 10, wall: 0.8)` in the part it lightens"))),
    }
}

fn build_spring(sp: &SpringSpec, feature: &str, span: Span) -> R<Body> {
    let ke = kernel_err(span);
    let names = ploceus_kernel::SweepNames::new(feature);
    match sp.kind {
        SpringKind::Compression => {
            let w = sp.wire;
            let pad = 0.75 * w;
            let pitch = (sp.l - 2.0 * pad) / sp.turns;
            let r = sp.d / 2.0;
            let path = ploceus_kernel::Path::helix(&Frame::WORLD.offset(v3(0.0, 0.0, pad)), r, pitch, sp.turns, w / 2.0).map_err(|e| err("E0685", e, span))?;
            let coil = ploceus_kernel::sweep(&Profile::circle(w / 2.0, "wire"), &path, &names).map_err(&ke)?;
            let ring = |z0: f64, role: &'static str| {
                let p = Profile { outer: ploceus_kernel::circle_loop(Vec2::ZERO, r + 0.6 * w, "pad"), holes: vec![ploceus_kernel::circle_loop(Vec2::ZERO, r - 0.6 * w, "pad")] };
                ploceus_kernel::extrude(&Frame::WORLD.offset(v3(0.0, 0.0, z0)), &p, pad, &ExtrudeNames { feature, top: role, bottom: role })
            };
            let body = union(coil, &ring(0.0, "bottom").map_err(&ke)?).map_err(&ke)?;
            union(body, &ring(sp.l - pad, "top").map_err(&ke)?).map_err(ke)
        }
        SpringKind::Torsion => {
            let (w, r) = (sp.wire, sp.d / 2.0);
            let pitch = w + clearance();
            let c = pitch / TAU;
            let speed = (r * r + c * c).sqrt();
            let tl = sp.leg / speed;
            let tt = TAU * sp.turns;
            let z0 = 0.2 * w + c * tl;
            let helix = move |t: f64| {
                let (s, co) = t.dsin_cos();
                (v3(r * co, r * s, z0 + c * t), v3(-r * s, r * co, c), v3(-r * co, -r * s, 0.0))
            };
            // Each leg leaves the coil with its curvature easing to straight over `b` (P''
            // falls as (1 - |u|/b)²), so the path's frame turns smoothly into the leg.
            let b = (0.4f64).min(0.5 * tl);
            let leg = move |tj: f64, u: f64| {
                let (p0, d, acc) = helix(tj);
                let q = (1.0 - u.abs() / b).max(0.0);
                let pos = p0 + d * u + acc * (b / 3.0 * (u.abs() - b / 4.0 * (1.0 - q.powi(4))));
                let vel = d + acc * (u.signum() * b / 3.0 * (1.0 - q.powi(3)));
                (pos, vel, acc * (q * q))
            };
            let f = move |t: f64| {
                if t < 0.0 {
                    leg(0.0, t)
                } else if t > tt {
                    leg(tt, t - tt)
                } else {
                    helix(t)
                }
            };
            let path = ploceus_kernel::Path::fitted_at(&f, &[-tl, -b, 0.0, tt, tt + b, tt + tl], Vec3::Z, w / 2.0, 1e-6).map_err(|e| err("E0685", e, span))?;
            ploceus_kernel::sweep(&Profile::circle(w / 2.0, "wire"), &path, &names).map_err(ke)
        }
        SpringKind::Flat => {
            let p = flat_outline(sp).map_err(|e| err("E0685", e, span))?;
            ploceus_kernel::extrude(&Frame::WORLD, &p, sp.h, &ExtrudeNames::new(feature)).map_err(ke)
        }
    }
}

/// A flat spring's centre line: `legs` legs along y joined by half-turns, from its first end
/// (on the left, at the bottom) to its last; and where the ends are.
enum Piece {
    Line(Vec2, Vec2),
    Arc { c: Vec2, r: f64, a0: f64, sweep: f64 },
}

fn flat_centre(sp: &SpringSpec) -> Vec<Piece> {
    let n = sp.legs;
    let s = sp.l / n as f64;
    let rr = s / 2.0;
    let a = sp.w - 2.0 * rr - sp.t;
    let x0 = -sp.l / 2.0 + s / 2.0;
    let mut out = Vec::new();
    // The first end: a stub as long as a half-turn's reach, below the first leg.
    out.push(Piece::Line(v2(x0, -a / 2.0 - rr), v2(x0, -a / 2.0)));
    for i in 0..n {
        let x = x0 + s * i as f64;
        let up = i % 2 == 0;
        let (y0, y1) = if up { (-a / 2.0, a / 2.0) } else { (a / 2.0, -a / 2.0) };
        out.push(Piece::Line(v2(x, y0), v2(x, y1)));
        if i + 1 < n {
            // A half-turn to the next leg: over the top (clockwise) or under the bottom.
            if up {
                out.push(Piece::Arc { c: v2(x + rr, y1), r: rr, a0: PI, sweep: -PI });
            } else {
                out.push(Piece::Arc { c: v2(x + rr, y1), r: rr, a0: PI, sweep: PI });
            }
        } else {
            let end = if up { a / 2.0 + rr } else { -a / 2.0 - rr };
            out.push(Piece::Line(v2(x, y1), v2(x, end)));
        }
    }
    out
}

/// The strip round the centre line, `t` wide: the left side forward, an end, the right side
/// back, the other end.
fn flat_outline(sp: &SpringSpec) -> Result<Profile, String> {
    let half = sp.t / 2.0;
    let pieces = flat_centre(sp);
    let mut left: Vec<Seg> = Vec::new();
    let mut right: Vec<Seg> = Vec::new();
    for p in &pieces {
        match p {
            Piece::Line(a, b) => {
                let d = (*b - *a).normalized();
                let n = v2(-d.y, d.x) * half;
                left.push(Seg::Line { a: *a + n, b: *b + n, role: "side".into() });
                right.push(Seg::Line { a: *b - n, b: *a - n, role: "side".into() });
            }
            Piece::Arc { c, r, a0, sweep } => {
                // Turning left (counter-clockwise) the left side is inside.
                let (rl, rr) = if *sweep > 0.0 { (r - half, r + half) } else { (r + half, r - half) };
                if rl <= 0.0 || rr <= 0.0 {
                    return Err("the strip is wider than its turns".into());
                }
                left.push(Seg::Arc { c: *c, r: rl, a0: *a0, sweep: *sweep, role: "side".into() });
                right.push(Seg::Arc { c: *c, r: rr, a0: a0 + sweep, sweep: -sweep, role: "side".into() });
            }
        }
    }
    let first = left[0].start();
    let last = left[left.len() - 1].end();
    let mut segs = left;
    right.reverse();
    let rs = right[0].start();
    segs.push(Seg::Line { a: last, b: rs, role: "end".into() });
    let re = right[right.len() - 1].end();
    segs.extend(right);
    segs.push(Seg::Line { a: re, b: first, role: "end".into() });
    Ok(Profile { outer: ProfileLoop { segs }, holes: vec![] }.normalized())
}

/// Sizes the rules decide from the part's material and the printer, filled in before the
/// shape is placed: a living hinge's strip and bending length, a flexure's blade.
pub(crate) fn resolve(sh: &Shape, pm: &PartModel, span: Span) -> R<Option<Shape>> {
    let Some(spec) = spec_of(&sh.kind) else { return Ok(None) };
    let printer = crate::printer::current();
    if !matches!(spec.as_ref(), MechSpec::Hinge(_) | MechSpec::Flexure(_)) {
        return Ok(None);
    }
    let Some(mat) = material(pm) else {
        return Err(Fail::D(Diag::error("E0622", format!("{}, which decides the size of this", crate::material::untold(pm).split(':').next().unwrap_or_default()), span).fix(format!("`part {} material PP` (or PETG, TPU, …)", pm.name))));
    };
    let frame = mat.printed(Vec3::Z);
    let out = match spec.as_ref() {
        MechSpec::Hinge(hs) => {
            let t = hs.t.unwrap_or_else(|| ((0.4f64.max(2.0 * printer.layer)) / printer.layer).ceil() * printer.layer);
            if t < printer.layer * 2.0 - 1e-9 {
                return Err(Fail::D(Diag::error("E0687", format!("a {} mm strip is under two layers ({} mm each): it will not print whole", trim(t), trim(printer.layer)), span).fix(format!("`t: {}`", trim(2.0 * printer.layer)))));
            }
            let allowed = frame.strain_repeated_along(Vec3::X);
            let need = t * hs.fold / (2.0 * allowed);
            let l = match hs.l {
                Some(l) if l + 1e-9 < need => {
                    let strain = t * hs.fold / (2.0 * l);
                    return Err(Fail::D(
                        Diag::error("E0687", format!("a {} mm strip folded {} degrees over {} mm strains {}%, more than {} takes over and over ({}%)", trim(t), t1(hs.fold.to_degrees()), trim(l), t1(strain * 100.0), mat.name, t1(allowed * 100.0)), span)
                            .fix(format!("`living_hinge(w: {}, fold: {}, t: {}, l: {})`, or leave out `l` (it is worked out)", trim(hs.w), t1(hs.fold.to_degrees()), trim(t), t1((need * 1.05 * 10.0).ceil() / 10.0))),
                    ));
                }
                Some(l) => l,
                None => ((need * 1.1) * 2.0).ceil() / 2.0,
            };
            MechSpec::Hinge(HingeSpec { t: Some(t), l: Some(l), ..hs.clone() })
        }
        MechSpec::Flexure(fs) => {
            let t = fs.t.unwrap_or(printer.min_wall());
            if t < printer.min_wall() - 1e-9 {
                return Err(Fail::D(Diag::error("E0688", format!("a {} mm blade is thinner than the printer's thinnest wall ({} mm)", trim(t), trim(printer.min_wall())), span).fix(format!("`t: {}`", trim(printer.min_wall())))));
            }
            let allowed = frame.strain_repeated_along(Vec3::Z);
            // Guided: ε = 3 t δ / L²; free end: ε = 1.5 t δ / L².
            let k = if fs.guided { 3.0 } else { 1.5 };
            let need = (k * t * fs.travel / allowed).sqrt();
            let l = match fs.l {
                Some(l) if l + 1e-9 < need => {
                    return Err(Fail::D(
                        Diag::error("E0688", format!("a {} mm blade {} mm long moving {} mm strains {}%, more than {} takes over and over ({}%)", trim(t), trim(l), trim(fs.travel), t1(k * t * fs.travel / (l * l) * 100.0), mat.name, t1(allowed * 100.0)), span)
                            .fix(format!("`flexure(w: {}, travel: {}, t: {}, l: {})`, or leave out `l`", trim(fs.w), trim(fs.travel), trim(t), t1((need * 1.05 * 10.0).ceil() / 10.0))),
                    ));
                }
                Some(l) => l,
                None => ((need * 1.1) * 2.0).ceil() / 2.0,
            };
            MechSpec::Flexure(FlexSpec { t: Some(t), l: Some(l), ..fs.clone() })
        }
        _ => return Ok(None),
    };
    let h = match &out {
        MechSpec::Flexure(f) => f.l,
        _ => sh.h,
    };
    Ok(Some(Shape { kind: ShapeKind::Freeform(Arc::new(crate::freeform::Spec::Mech(Arc::new(out)))), h, desc: sh.desc.clone(), was: None }))
}

/// The direction (world) a mechanism points along its face, set as its frame's x: a nut
/// trap's side slot, a flexure's bending.
pub(crate) fn toward(kind: &ShapeKind) -> Option<Vec3> {
    match spec_of(kind)?.as_ref() {
        MechSpec::NutTrap(n) => n.side,
        MechSpec::Flexure(f) => f.dir,
        _ => None,
    }
}

/// Material spans along a ray, from a body's crossings.
fn spans(b: &Body, o: Vec3, dir: Vec3) -> Vec<(f64, f64)> {
    let mut ts: Vec<f64> = ploceus_kernel::ray_hits(b, o, dir).into_iter().map(|(t, _)| t).filter(|t| *t > 0.0).collect();
    ts.sort_by(|a, b| a.total_cmp(b));
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    ts.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1])).collect()
}

/// How far along `dir` from `o` the ray leaves the body's material: the first exit when `o`
/// is inside, else the exit of the first stretch of material it meets.
fn exit_along(b: &Body, o: Vec3, dir: Vec3) -> Option<f64> {
    let mut ts: Vec<f64> = ploceus_kernel::ray_hits(b, o, dir).into_iter().map(|(t, _)| t).filter(|t| *t > 1e-9).collect();
    ts.sort_by(|a, b| a.total_cmp(b));
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    if ts.len() % 2 == 1 { ts.first().copied() } else { ts.get(1).copied() }
}

/// Rebuild the tool for one placement where its size depends on the part there: a side-loaded
/// nut trap's slot runs out to the nearest outside; a living hinge's groove leaves its strip
/// above the far face. `fr` is the face frame (z out of the face).
pub(crate) fn refit(kind: &ShapeKind, body: Option<&Body>, fr: &Frame, feature: &str, span: Span) -> R<Option<Body>> {
    let Some(spec) = spec_of(kind) else { return Ok(None) };
    let Some(b) = body else { return Ok(None) };
    match spec.as_ref() {
        MechSpec::NutTrap(ns) if ns.side.is_some() => {
            let h = ns.nh + ns.c;
            // The part's thickness under the pocket (beside the screw's hole, which may already
            // run through on the axis): the pocket must stop short of the far face.
            let r = (ns.af + ns.c) * 0.6;
            let thick = [fr.x, -fr.x, fr.y, -fr.y]
                .iter()
                .filter_map(|&d| spans(b, fr.origin + d * r + fr.z * 0.01, -fr.z).first().map(|(_, z)| z - 0.01))
                .fold(0.0f64, f64::max);
            let floor = crate::printer::current().min_wall();
            if thick > 0.0 && ns.roof + h > thick - floor + 1e-9 {
                let fits = ((thick - h - floor) * 10.0).floor() / 10.0;
                let fix = if fits >= floor {
                    format!("`nut_trap({}, side_load: {}, roof: {})` keeps {} mm under it", ns.size, crate::part::lean_name(ns.side.unwrap_or(fr.x)), trim(fits), trim(floor))
                } else {
                    format!("put the nut where the part is at least {} mm thick ({} roof, the {} mm pocket, {} floor)", t1(2.0 * floor + h), trim(floor), t2(h), trim(floor))
                };
                return Err(Fail::D(
                    Diag::error("E0691", format!("under a {} mm roof the {} mm nut pocket reaches the far face: the part is {} mm thick here", trim(ns.roof), t2(h), t2(thick)), span).fix(fix),
                ));
            }
            let mid = ns.roof.max(0.0) + h / 2.0;
            let p = fr.origin - fr.z * mid;
            // Out of the material the pocket is in, along the slot: the first exit.
            let first = exit_along(b, p - fr.x * 1e-3, fr.x);
            let Some(exit) = first else { return Ok(None) };
            let n = NutSpec { slot: exit + 1.0, ..ns.clone() };
            Ok(Some(build(&MechSpec::NutTrap(n), feature, true, span)?))
        }
        MechSpec::Hinge(hs) => {
            let t = hs.t.unwrap_or(0.4);
            let thick = spans(b, fr.origin + fr.z * 0.01, -fr.z).first().map(|(_, z)| z - 0.01);
            let Some(thick) = thick else { return Ok(None) };
            if thick <= t + 0.2 {
                return Err(Fail::D(Diag::error("E0687", format!("the plate is {} mm thick here, no more than the hinge's {} mm strip", t2(thick), trim(t)), span).fix("put the hinge on a thicker plate, or give a thinner strip with `t:`")));
            }
            let l = hs.l.unwrap_or(4.0);
            let depth = thick - t;
            // A hinge goes across the broad face of a thin plate: under a part's side or end
            // the groove would hollow out the whole part down to one strip.
            if depth > l.max(5.0 * t).max(3.0) {
                return Err(Fail::D(
                    Diag::error("E0687", format!("the part is {} mm thick under this face: the groove would hollow it out {} mm deep to leave the hinge's {} mm strip", t2(thick), t2(depth), trim(t)), span)
                        .fix("put the hinge on the broad face of the thin plate that folds (`on plate.top` or `on plate.bottom`), where the plate is a few millimetres thick"),
                ));
            }
            // Across the fold the groove needs plate on both sides of it, or the strip joins
            // nothing to nothing.
            let mid = fr.origin - fr.z * (thick / 2.0);
            let run = |d: Vec3| exit_along(b, mid, d).unwrap_or(0.0);
            let side = run(fr.x).min(run(-fr.x));
            if side < l / 2.0 + 1.0 {
                let fits = 2.0 * (side - 1.0);
                let fold = (hs.fold.to_degrees() * (fits - 0.5) / l).floor();
                let less = if fold >= 10.0 {
                    format!(", or fold it less: `living_hinge(w: {}, fold: {fold})` fits", trim(hs.w))
                } else {
                    String::new()
                };
                return Err(Fail::D(
                    Diag::error("E0687", format!("the hinge's strip is {} mm across the fold, but the plate runs only {} mm from the hinge's middle to its nearer edge here: the groove would run off the plate", trim(l), t2(side)), span)
                        .fix(format!("give the plate at least {} mm each side of the hinge's middle ({} mm across the fold; the strip's length comes from how far the material stretches over and over){less}", t1(l / 2.0 + 1.0), t1(l + 2.0))),
                ));
            }
            let h = HingeSpec { depth, ..hs.clone() };
            Ok(Some(build(&MechSpec::Hinge(h), feature, true, span)?))
        }
        _ => Ok(None),
    }
}

/// The way the layers of `pm` stack: the side the printing puts down (as modelled, written, or
/// picked by `print: auto`).
fn print_up(pm: &PartModel, model: &Model) -> Vec3 {
    side_up(&crate::printing::side_for(pm, &model.loads, None).0)
}

/// The build direction of a part that lies on its `side` (`-z` as modelled).
fn side_up(side: &str) -> Vec3 {
    let sign = if side.starts_with('+') { 1.0 } else { -1.0 };
    let axis = match side.trim_start_matches(['+', '-']) {
        "x" => Vec3::X,
        "y" => Vec3::Y,
        _ => Vec3::Z,
    };
    -(axis * sign)
}

/// The part's material (the printer's when it names none).
fn material(pm: &PartModel) -> Option<&'static ploceus_sim::material::Material> {
    crate::material::of(pm).map(|o| o.row)
}

// ---------------------------------------------------------------------------------------
// Cores: `cut gyroid(…)` and `cut lattice(…)` change no faces; they are kept as a field.

/// A core line: recorded, not cut into the B-rep (the outer skin stays exact).
pub(crate) fn infill_feature(pm: &mut PartModel, name: &str, sh: &Shape, cutting: bool, span: Span) -> Option<Result<String, (String, Fail)>> {
    let spec = spec_of(&sh.kind)?;
    let MechSpec::Infill(_) = spec.as_ref() else { return None };
    if !cutting {
        return Some(Err((sh.desc.clone(), Fail::D(Diag::error("E0692", "a core is cut into the part it lightens", span).fix(format!("`{name} = cut {}`", sh.desc.split(' ').next().unwrap_or("gyroid")))))));
    }
    if pm.body.is_none() {
        return Some(Err((sh.desc.clone(), Fail::D(Diag::error("E0692", "a core needs a part to fill: it comes after the part's shape", span)))));
    }
    pm.mechs.push(MechRec { feature: name.to_string(), spec: spec.clone(), cutting: true, frame: Frame::WORLD, span });
    Some(Ok(format!("{} (kept as a field: the outside stays exact, the core is meshed for export)", sh.desc)))
}

pub use crate::infill::{Core, core_of};

// ---------------------------------------------------------------------------------------
// Facts and warnings once every part is built.

fn note_gear(pm: &PartModel, r: &MechRec, g: &GearSpec) -> String {
    let path = format!("{}.{}", pm.name, r.feature);
    match g.kind {
        GearKind::Rack => format!("gears: `{path}` rack, {} teeth of module {} ({} mm pitch), pressure {} deg, {} mm long: its pitch line runs along its x through the point it is placed at, the teeth toward its +y, {} mm out of the face; a gear meshes with its axis out of the same face, its pitch radius from that line", g.teeth, trim(g.m), t2(PI * g.m), t1(g.alpha.to_degrees()), t2(g.teeth as f64 * PI * g.m), trim(g.h)),
        GearKind::Worm => format!(
            "gears: `{path}` worm, axial module {}, {} start{} {} hand, pitch d {}, tip d {}, root d {}, lead {} mm, lead angle {} deg: a wheel for it is `gear(teeth: N, module: {}, h: …, helix: {} deg)` with its axis square to the worm's, {} mm + half the wheel's pitch diameter away",
            trim(g.m), g.starts, if g.starts == 1 { "" } else { "s" }, if g.back < 0.0 { "left" } else { "right" }, t2(g.d), t2(g.d + 2.0 * g.m), t2(g.d - 2.5 * g.m), t2(g.starts as f64 * PI * g.m), t2(g.lead_angle().to_degrees()), t4(g.m * g.lead_angle().dcos()), t2(g.lead_angle().to_degrees() * if g.back < 0.0 { -1.0 } else { 1.0 }), t2(g.d / 2.0)
        ),
        _ => {
            let (mt, _) = g.transverse();
            let extra = match g.kind {
                GearKind::Helical => format!(", helix {} deg {} hand (transverse module {}), axial overlap {}", t1(g.helix.abs().to_degrees()), if g.helix > 0.0 { "right" } else { "left" }, t2(mt), t2(g.h * g.helix.dtan().abs() / (PI * g.m))),
                GearKind::Bevel => format!(", pitch cone {} deg, face {}, apex {} mm up its axis (both gears' apexes must meet)", t1(g.cone.to_degrees()), t1(g.h), t2(g.rp() / g.cone.dtan())),
                GearKind::Ring => format!(", outside d {}; a pinion inside runs on centres m(z_ring − z_pinion)/2", t1(g.rim)),
                _ => String::new(),
            };
            let undercut = undercut_teeth(g);
            format!(
                "gears: `{path}` {} {} teeth, module {}, pressure {} deg: pitch d {}, tip d {}, root d {}, base d {}{extra}{}",
                g.name(), g.teeth, trim(g.m), t1(g.alpha.to_degrees()), t2(2.0 * g.rp()), t2(2.0 * g.ra()), t2(2.0 * g.rf()), t2(2.0 * g.rb()),
                if g.kind != GearKind::Ring && (g.teeth as f64) < undercut { format!("; under {} teeth the cutter would undercut the roots (as modelled the flanks run straight in below the base circle)", trim(undercut.ceil())) } else { String::new() }
            )
        }
    }
}

/// Fewest teeth without undercut (virtual teeth for helical and bevel gears).
fn undercut_teeth(g: &GearSpec) -> f64 {
    let base = 2.0 / g.alpha.dsin().powi(2);
    match g.kind {
        GearKind::Helical => base * g.helix.dcos().powi(3),
        GearKind::Bevel => base * g.cone.dcos(),
        _ => base,
    }
}

fn spring_facts(pm: &PartModel, r: &MechRec, sp: &SpringSpec, out: &mut Vec<crate::Note>, diags: &mut Vec<Diag>) {
    let path = format!("{}.{}", pm.name, r.feature);
    // (A bought spring's rate is its maker's; of no material said, it is not the printer's plastic.)
    if pm.given && pm.material.is_none() {
        return;
    }
    let Some(mat) = material(pm) else { return };
    let e = mat.e_xy;
    let g_mod = mat.g_xy();
    let eps = mat.strain_repeated;
    let sigma_ok = e * eps;
    let tau_ok = sigma_ok / 3f64.sqrt();
    let matname = mat.name;
    match sp.kind {
        SpringKind::Compression => {
            let (d, w, n) = (sp.d, sp.wire, sp.turns);
            let k = g_mod * w.powi(4) / (8.0 * d.powi(3) * n);
            let c = d / w;
            let wahl = (4.0 * c - 1.0) / (4.0 * c - 4.0) + 0.615 / c;
            let pitch = (sp.l - 1.5 * w) / n;
            let to_solid = n * (pitch - w);
            // τ = K 8 F D / (π d³), F = k δ.
            let per_mm = wahl * 8.0 * k * d / (PI * w.powi(3));
            let safe = tau_ok / per_mm;
            out.push(crate::Note::new("N0651", format!(
                "springs: `{path}` compression spring in {matname}: rate {} N/mm, {} mm of travel to solid, safe to {} mm ({} N) at {}% strain repeated; spring index {} (wire {} on coils {} across), assumes round wire, G = E/2(1+ν), Wahl factor {}",
                t2(k), t2(to_solid), t2(safe.min(to_solid)), t2(k * safe.min(to_solid)), t1(eps * 100.0), t1(c), trim(w), trim(d), t2(wahl)
            )));
            if let Some(tr) = sp.travel {
                let solid_hit = tr > to_solid + 1e-9;
                if solid_hit || tr > safe + 1e-9 {
                    // More turns spread the stress; a longer spring keeps the coils apart.
                    let need_n = (n * tr / safe * 1.05).ceil().max(n + 1.0);
                    let need_l = (1.5 * w + need_n * (w + clearance()) + tr) * 1.02;
                    let need_l = (need_l * 2.0).ceil() / 2.0;
                    diags.push(
                        Diag::warning(
                            "W0680",
                            if solid_hit {
                                format!("`{path}` must move {} mm but goes solid after {} mm", trim(tr), t2(to_solid))
                            } else {
                                format!("`{path}` moving {} mm overstresses it: {matname} takes {} mm of this spring before it sets", trim(tr), t2(safe))
                            },
                            r.span,
                        )
                        .path(path.clone())
                        .fix(format!("`spring(d: {}, wire: {}, turns: {}, l: {}, travel: {})`", trim(d), trim(w), trim(need_n), trim(need_l), trim(tr))),
                    );
                }
            }
        }
        SpringKind::Torsion => {
            let (d, w, n) = (sp.d, sp.wire, sp.turns);
            let k = e * w.powi(4) / (64.0 * d * n);
            let c = d / w;
            let ki = (4.0 * c * c - c - 1.0) / (4.0 * c * (c - 1.0));
            let per_rad = ki * 32.0 * k / (PI * w.powi(3));
            let safe = sigma_ok / per_rad;
            out.push(crate::Note::new("N0651", format!(
                "springs: `{path}` torsion spring in {matname}: {} N·mm per degree, safe to {} deg ({} N·mm) at {}% strain repeated; legs {} long, assumes round wire and stiff legs",
                t2(k * PI / 180.0), t1(safe.to_degrees()), t1(k * safe), t1(eps * 100.0), trim(sp.leg)
            )));
            if let Some(a) = sp.travel
                && a > safe + 1e-9
            {
                let need_n = (n * a / safe * 1.05).ceil();
                diags.push(
                    Diag::warning("W0680", format!("`{path}` wound {} deg overstresses it: {matname} takes {} deg of this spring", t1(a.to_degrees()), t1(safe.to_degrees())), r.span)
                        .path(path.clone())
                        .fix(format!("`torsion_spring(d: {}, wire: {}, turns: {}, leg: {}, angle: {})`", trim(d), trim(w), trim(need_n), trim(sp.leg), t1(a.to_degrees()))),
                );
            }
        }
        SpringKind::Flat => {
            let pts = flat_points(sp);
            let i = sp.h * sp.t.powi(3) / 12.0;
            let ei = e * i;
            let pull = v2(1.0, 0.0);
            let dx = ploceus_sim::reduced::planar_path_deflection(&pts, ei, pull).x;
            let k = 1.0 / dx;
            let end = *pts.last().unwrap();
            let arm = pts.iter().map(|p| (end.y - p.y).abs()).fold(0.0, f64::max);
            // Strain at the worst bend for 1 mm of pull.
            let per_mm = k * arm * (sp.t / 2.0) / ei;
            let safe = eps / per_mm;
            out.push(crate::Note::new("N0651", format!(
                "springs: `{path}` flat spring in {matname}: rate {} N/mm pulled end to end along x, safe to {} mm ({} N) at {}% strain repeated (beam model of its centre line, bending only; printed flat, bending in the layers)",
                t2(k), t2(safe), t2(k * safe), t1(eps * 100.0)
            )));
            if let Some(tr) = sp.travel
                && tr > safe + 1e-9
            {
                // Strain per mm goes as 1/legs at a fixed leg length: more legs, same pitch room.
                let need = ((sp.legs as f64) * tr / safe * 1.1).ceil() as usize;
                let need_l = r1(need as f64 * sp.l / sp.legs as f64);
                diags.push(
                    Diag::warning("W0680", format!("`{path}` stretched {} mm overstresses it: {matname} takes {} mm of this spring", trim(tr), t2(safe)), r.span)
                        .path(path.clone())
                        .fix(format!("`flat_spring(l: {}, w: {}, t: {}, h: {}, legs: {need}, travel: {})`", trim(need_l), trim(sp.w), trim(sp.t), trim(sp.h), trim(tr))),
                );
            }
        }
    }
}

/// A flat spring's centre line as points, from its first end to its last.
fn flat_points(sp: &SpringSpec) -> Vec<Vec2> {
    let mut pts: Vec<Vec2> = Vec::new();
    for p in flat_centre(sp) {
        let seg: Vec<Vec2> = match p {
            Piece::Line(a, b) => (0..=8).map(|k| a + (b - a) * (k as f64 / 8.0)).collect(),
            Piece::Arc { c, r, a0, sweep } => ploceus_sim::reduced::arc_points(c, r, a0, a0 + sweep, 24),
        };
        for q in seg {
            if pts.last().is_none_or(|l: &Vec2| l.distance(q) > 1e-9) {
                pts.push(q);
            }
        }
    }
    pts
}

/// Notes and warnings for every mechanism in the design.
pub(crate) fn facts(ev: &mut Ev, model: &mut Model) {
    let mut together = Vec::new();
    let mut notes: Vec<crate::Note> = Vec::new();
    let mut diags: Vec<Diag> = Vec::new();
    for pm in &ev.parts {
        // Spur gears made by `gear(…)`, read from their lines.
        for f in &pm.features {
            if let Some(g) = spur_from_summary(&f.summary) {
                let rec = MechRec { feature: f.name.clone(), spec: Arc::new(MechSpec::Gear(g.clone())), cutting: false, frame: Frame::WORLD, span: Span::default() };
                notes.push(crate::Note::new("N0650", note_gear(pm, &rec, &g)));
            }
        }
        let mut seen: Vec<&str> = Vec::new();
        for r in &pm.mechs {
            // One note per feature, not per copy.
            if seen.contains(&r.feature.as_str()) {
                continue;
            }
            seen.push(&r.feature);
            if !pm.features.iter().any(|f| f.name == r.feature && f.status == crate::Status::Ok) {
                continue;
            }
            match r.spec.as_ref() {
                MechSpec::Gear(g) => notes.push(crate::Note::new("N0650", note_gear(pm, r, g))),
                MechSpec::Spring(sp) => spring_facts(pm, r, sp, &mut notes, &mut diags),
                MechSpec::Hinge(hs) => hinge_facts(pm, r, hs, print_up(pm, model), &mut notes, &mut diags),
                MechSpec::Flexure(fs) => flex_facts(pm, r, fs, print_up(pm, model), &mut notes),
                MechSpec::Pin(_) | MechSpec::NutTrap(_) => {}
                MechSpec::Infill(sp) => {
                    if let Some(c) = core_of(pm) {
                        let Some(mat) = material(pm) else { continue };
                        let solid = pm.mass_props().map_or(0.0, |m| m.volume);
                        let printed = solid - c.void_volume;
                        notes.push(crate::Note::new("N0654", format!(
                            "infill: `{}.{}` {} core, cell {}, {} {}, {} skin: {}% of the core is solid; the part is {} cm³ as modelled and {} cm³ printed ({}% lighter), {} g in {}. Exported meshes carry the core; the views show the outside",
                            pm.name, r.feature, if sp.kind == InfillKind::Gyroid { "gyroid" } else { "cubic lattice" }, trim(sp.cell), if sp.kind == InfillKind::Gyroid { "walls" } else { "struts" }, trim(sp.wall), trim(sp.skin),
                            t1(c.solid_fraction * 100.0), t2(solid / 1000.0), t2(printed / 1000.0), t1(c.void_volume / solid.max(1e-9) * 100.0), t1(printed / 1000.0 * mat.density), mat.name
                        )));
                        if c.core_volume <= 0.0 {
                            diags.push(
                                Diag::warning("W0684", format!("`{}.{}` leaves no core: the part is nowhere thicker than twice its {} mm skin", pm.name, r.feature, trim(sp.skin)), r.span)
                                    .path(format!("{}.{}", pm.name, r.feature))
                                    .fix(format!("give a thinner skin (`skin: {}`), or leave the core out", trim(crate::printer::current().sturdy_wall()))),
                            );
                        }
                    }
                }
            }
        }
        pin_facts(ev, pm, &mut together, &mut notes, &mut diags);
        nut_slots_cross(pm, &mut diags);
    }
    ev.diags.extend(diags);
    model.notes.extend(notes);
    model.in_place.extend(together);
}

/// The gear a `gear(…)` line made, from what is said of it.
pub fn spur_from_summary(s: &str) -> Option<GearSpec> {
    let rest = s.strip_prefix("gear ")?;
    let mut w = rest.split_whitespace();
    let teeth: usize = w.next()?.parse().ok()?;
    if w.next()? != "teeth" {
        return None;
    }
    let m: f64 = w.next()?.strip_prefix('m')?.parse().ok()?;
    let alpha = rest.split(" pressure ").nth(1).and_then(|p| p.split(' ').next()?.parse().ok()).unwrap_or(20f64);
    Some(GearSpec { kind: GearKind::Spur, teeth, m, alpha: alpha.to_radians(), helix: 0.0, h: 0.0, cone: 0.0, starts: 0, d: 0.0, rim: 0.0, back: 0.0, chamfer: 0.0, backlash: 0.0 })
}

fn hinge_facts(pm: &PartModel, r: &MechRec, hs: &HingeSpec, up: Vec3, out: &mut Vec<crate::Note>, diags: &mut Vec<Diag>) {
    let path = format!("{}.{}", pm.name, r.feature);
    let Some(mat) = material(pm) else { return };
    let (t, l) = (hs.t.unwrap_or(0.4), hs.l.unwrap_or(4.0));
    let frame = mat.printed(up);
    let along = r.frame.x;
    match ploceus_sim::fasteners::living_hinge(&frame, along, t, l, hs.w, hs.fold.to_degrees(), hs.cycles) {
        Ok(h) => {
            out.push(crate::Note::new("N0652", format!(
                "hinges: `{path}` living hinge in {}: strip {} thick and {} across the fold, {} along it; folded {} deg it strains {}% (allowed {}% repeated), {} N·mm holds it folded{}. Assumes the strip bends to an even arc (ε = tθ/2L)",
                mat.name, trim(t), trim(l), trim(hs.w), t1(hs.fold.to_degrees()), t2(h.strain * 100.0), t2(h.allowed_strain * 100.0), t1(h.moment),
                h.fatigue.as_ref().map(|f| format!(", lasts {}", f.cycles_text())).unwrap_or_default()
            )));
            let across = along.dot(up).abs();
            if across > 0.5 {
                diags.push(
                    Diag::warning("W0681", format!("`{path}` bends across the layers (its strip runs {}): printed hinges break along a layer line", crate::part::lean_name(along)), r.span)
                        .path(path.clone())
                        .fix("print the part so the hinge strip lies flat on the bed (the fold line in the layers), or turn the hinge so its strip runs along the bed"),
                );
            }
            if !h.passes {
                let need_l = t * hs.fold / (2.0 * h.allowed_strain) * 1.05;
                diags.push(
                    Diag::warning("W0682", format!("`{path}` does not last: {}", h.fix.clone().unwrap_or_default()), r.span)
                        .path(path.clone())
                        .fix(format!("`living_hinge(w: {}, fold: {}, t: {}, l: {})`", trim(hs.w), t1(hs.fold.to_degrees()), trim(t), t1((need_l.max(l * 1.2) * 10.0).ceil() / 10.0))),
                );
            }
        }
        Err(e) => out.push(crate::Note::new("N0652", format!("hinges: `{path}`: {e}"))),
    }
}

fn flex_facts(pm: &PartModel, r: &MechRec, fs: &FlexSpec, up: Vec3, out: &mut Vec<crate::Note>) {
    let path = format!("{}.{}", pm.name, r.feature);
    let Some(mat) = material(pm) else { return };
    let (t, l) = (fs.t.unwrap_or(1.0), fs.l.unwrap_or(10.0));
    let frame = mat.printed(up);
    let e = frame.modulus_along(r.frame.z);
    let ei = e * fs.w * t.powi(3) / 12.0;
    let (k, strain) = if fs.guided { (12.0 * ei / l.powi(3), 3.0 * t * fs.travel / (l * l)) } else { (3.0 * ei / l.powi(3), 1.5 * t * fs.travel / (l * l)) };
    // Large deflection: the pseudo-rigid-body model's force for the same travel.
    let big = if fs.guided {
        // Bisection on the fixed-guided model.
        let (mut lo, mut hi) = (0.0, 10.0 * k * fs.travel + 1.0);
        for _ in 0..80 {
            let mid = 0.5 * (lo + hi);
            if ploceus_sim::fasteners::prbm_fixed_guided(l, ei, mid).tip_y < fs.travel { lo = mid } else { hi = mid }
        }
        Some(0.5 * (lo + hi))
    } else {
        ploceus_sim::fasteners::prbm_force_for(l, ei, fs.travel)
    };
    let allowed = frame.strain_repeated_along(r.frame.z);
    out.push(crate::Note::new("N0653", format!(
        "flexures: `{path}` {} blade in {}: {} thick, {} wide, {} long; stiffness {} N/mm, {} N to move it {} mm{}; strain {}% (allowed {}% repeated)",
        if fs.guided { "guided (parallel)" } else { "cantilever" }, mat.name, trim(t), trim(fs.w), trim(l), t2(k), t2(k * fs.travel), trim(fs.travel),
        big.map(|f| format!(" (large-deflection model {} N)", t2(f))).unwrap_or_default(), t2(strain * 100.0), t2(allowed * 100.0)
    )));
}

/// Side-loaded nut traps whose slot runs through another trap's pocket: the nut loaded for the
/// far one slides past the near one, and the near one has no end to stop against.
fn nut_slots_cross(pm: &PartModel, diags: &mut Vec<Diag>) {
    let traps: Vec<(usize, &MechRec, &NutSpec)> = pm
        .mechs
        .iter()
        .filter_map(|r| match r.spec.as_ref() {
            MechSpec::NutTrap(n) if n.side.is_some() => Some((r, n)),
            _ => None,
        })
        .enumerate()
        .map(|(i, (r, n))| (i, r, n))
        .collect();
    for &(i, a, na) in &traps {
        let h = na.nh + na.c;
        let ca = a.frame.origin - a.frame.z * (na.roof + h / 2.0);
        for &(j, b, nb) in &traps {
            if i == j {
                continue;
            }
            let cb = b.frame.origin - b.frame.z * (nb.roof + (nb.nh + nb.c) / 2.0);
            let off = cb - ca;
            let along = off.dot(a.frame.x);
            // Its pocket inside this one's slot: further along the slot, within its width and height.
            if along > 0.5 * na.af && off.dot(a.frame.y).abs() < (na.af + nb.af) / 2.0 && off.dot(a.frame.z).abs() < (h + nb.nh + nb.c) / 2.0 {
                let at = |p: Vec3| format!("({}, {}, {})", t1(p.x), t1(p.y), t1(p.z));
                let name = |r: &MechRec| if r.feature == a.feature && r.feature == b.feature { format!("`{}.{}` at {}", pm.name, r.feature, at(r.frame.origin)) } else { format!("`{}.{}`", pm.name, r.feature) };
                diags.push(
                    Diag::warning("W0686", format!("the side slot of {} runs {} through the pocket of {}: a nut slid in for one slides on past the other, so neither stays put", name(a), crate::part::lean_name(a.frame.x), name(b)), a.span)
                        .path(format!("{}.{}", pm.name, a.feature))
                        .fix(format!("load each nut from the side nearest it: give the traps on the far side their own line with `side_load: {}`, or load these along another direction", crate::part::lean_name(-a.frame.x))),
                );
                return;
            }
        }
    }
}

/// Print-in-place pins: each pin with the bore it turns in, and the gaps that must print open.
fn pin_facts(ev: &Ev, pm: &PartModel, together: &mut Vec<(String, String)>, out: &mut Vec<crate::Note>, diags: &mut Vec<Diag>) {
    let printer = crate::printer::current();
    for r in pm.mechs.iter().filter(|r| !r.cutting) {
        let MechSpec::Pin(ps) = r.spec.as_ref() else { continue };
        let path = format!("{}.{}", pm.name, r.feature);
        // The bore: a cut pin joint on another part on the same axis.
        let mut found = None;
        for q in &ev.parts {
            for b in q.mechs.iter().filter(|b| b.cutting) {
                let MechSpec::Pin(bs) = b.spec.as_ref() else { continue };
                let off = b.frame.origin - r.frame.origin;
                let perp = (off - r.frame.z * off.dot(r.frame.z)).length();
                if perp < 0.3 && b.frame.z.dot(r.frame.z).abs() > 0.999 {
                    found = Some((q, b, bs));
                }
            }
        }
        let Some((q, b, bs)) = found else {
            diags.push(
                Diag::warning("W0683", format!("`{path}` has no bore to turn in: no `cut pin_joint` on another part on its axis"), r.span)
                    .path(path.clone())
                    .fix(format!("cut the bore in the part that turns on it, at the same place: `cut pin_joint(d: {}, l: {}) on <its face facing this one>`", trim(ps.d), trim(ps.l))),
            );
            continue;
        };
        let radial = (bs.d / 2.0 + bs.c) - ps.d / 2.0;
        // The turning part's thickness along the pin, from the pin's foot.
        // Probed just outside the bore (along the axis itself is the empty bore).
        let probe = r.frame.origin + r.frame.x * (bs.d / 2.0 + bs.c + 0.4) - r.frame.z * 0.01;
        let thick = q.body.as_ref().map(|qb| spans(qb, probe, r.frame.z)).unwrap_or_default();
        let z_head = ps.l + 2.0 * ps.c;
        let (lo, hi) = thick.iter().filter(|(a, _)| *a < z_head + ps.lip + 1.0).fold((f64::INFINITY, 0.0f64), |(l, h), (a, z)| (l.min(*a), h.max(*z)));
        let mut faults = Vec::new();
        if radial < printer.clearance - 1e-9 {
            faults.push(format!("the bore is only {} mm wider than the pin all round (the printer needs {})", t2(radial), trim(printer.clearance)));
        }
        if lo.is_finite() {
            let below = lo - 0.01;
            let above = z_head - (hi - 0.01);
            if below < printer.clearance - 1e-6 {
                faults.push(format!("`{}` sits {} mm above `{}` at the pin, under the {} mm clearance", q.name, t2(below.max(0.0)), pm.name, trim(printer.clearance)));
            }
            if above < printer.clearance - 1e-6 {
                faults.push(format!("`{}` is {} mm thick at the pin, so the pin's head is {} mm above it (under the {} mm clearance)", q.name, t2(hi - lo), t2(above), trim(printer.clearance)));
            }
        }
        if faults.is_empty() {
            let vertical = r.frame.z.z.abs() > 0.99;
            together.push((pm.name.clone(), q.name.clone()));
            out.push(crate::Note::new("N0302", format!(
                "print in place: pin `{path}` turns in `{}.{}`: {} mm clearance round it and {} mm above and below `{}`; the head's underside slopes 45 degrees{}",
                q.name, b.feature, t2(radial), trim(ps.c), q.name,
                if vertical {
                    format!(", but with the pin's axis up `{}` lies {} mm over `{}` round the pin, a flat gap that fuses as it prints: print the pair side by side with the pin along the bed, or open that gap to 1 mm or more", q.name, trim(ps.c), pm.name)
                } else {
                    format!("; the pin lies along the bed, so print the pair side by side as modelled (the gaps between them stand upright); the bore's roof bridges {} mm over the pin: if it sags onto it, raise `clearance:` in the printer block", t1(bs.d + 2.0 * bs.c))
                }
            )));
        } else {
            diags.push(
                Diag::warning("W0683", format!("`{path}` in `{}.{}` fuses as it prints: {}", q.name, b.feature, faults.join("; ")), r.span)
                    .path(path.clone())
                    .fix(format!("make `l` the turning part's thickness at the pin, on the pin and its bore: `pin_joint(d: {}, l: {})` on both lines, and leave `{}` {} mm clear of `{}`", trim(ps.d), t2(if lo.is_finite() { hi - lo } else { ps.l }), q.name, trim(printer.clearance), pm.name)),
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// `check meshes(a.g, b.g)`

/// Every gear of a part: its feature's name, what it is and where it was placed.
pub(crate) fn gears_of(ev: &Ev, part: usize) -> Vec<(String, GearSpec, Frame)> {
    let Some(pm) = ev.parts.get(part) else { return Vec::new() };
    pm.features.iter().filter(|f| f.status == crate::Status::Ok).filter_map(|f| gear_at(ev, part, &f.name).map(|(g, fr, _)| (f.name.to_string(), g, fr))).collect()
}

fn gear_at(ev: &Ev, part: usize, feat: &str) -> Option<(GearSpec, Frame, String)> {
    gear_in(ev.parts.get(part)?, feat)
}

/// The gear `feat` of a part or a component is.
pub(crate) fn gear_in(pm: &PartModel, feat: &str) -> Option<(GearSpec, Frame, String)> {
    let path = format!("{}.{feat}", pm.name);
    if let Some(r) = pm.mechs.iter().find(|r| r.feature == feat)
        && let MechSpec::Gear(g) = r.spec.as_ref()
    {
        return Some((g.clone(), r.frame, path));
    }
    let f = pm.features.iter().find(|f| f.name == feat)?;
    let g = spur_from_summary(&f.summary)?;
    let fr = pm.feats.iter().find(|x| x.name == feat)?.instances.first()?.frame;
    let h = f.extent.map(|(lo, hi)| (hi - lo).dot(fr.z).abs()).unwrap_or(0.0);
    Some((GearSpec { h, ..g }, fr, path))
}

/// How far the second of two gears is turned from sitting in the first's gaps, where
/// `check meshes` says a tooth meets a tooth (degrees to turn it).
/// A turn in tooth pitches: exactly half of one is the same either way, so said one way.
fn half_up(r: f64) -> f64 {
    if r < -0.499 { r + 1.0 } else { r }
}

pub(crate) fn phase_off(ev: &Ev, a: (usize, &str), b: (usize, &str)) -> Option<f64> {
    let (ok, why) = check_meshes(ev, a, b).ok()?;
    if ok || !why.contains("meets a tooth of") {
        return None;
    }
    why.split("(`spin ").nth(1)?.split('`').next()?.parse().ok()
}

/// `check meshes(a.g, b.g)`: the two gears named.
pub(crate) fn check_meshes_args(ev: &Ev, args: &[ploceus_lang::ast::Arg]) -> Result<(bool, String), String> {
    let pos: Vec<&ploceus_lang::ast::Arg> = args.iter().filter(|a| a.name.is_none()).collect();
    if pos.len() != 2 {
        return Err("`meshes` takes two gears: `meshes(a.gear, b.gear)`".into());
    }
    let mut got = Vec::new();
    for a in pos {
        match ev.eval(&a.value, None, false) {
            Ok(Value::Feature(crate::value::PartRef::Other(i), f)) | Ok(Value::Faces(crate::value::PartRef::Other(i), f, _)) => got.push((i, f)),
            Ok(v) => return Err(format!("`meshes` takes gears like `a.gear`, got {}", v.describe())),
            Err(_) => return Err("one of the gears did not build".into()),
        }
    }
    check_meshes(ev, (got[0].0, &got[0].1), (got[1].0, &got[1].1))
}

/// Whether two gears run together, and why not.
pub(crate) fn check_meshes(ev: &Ev, a: (usize, &str), b: (usize, &str)) -> Result<(bool, String), String> {
    let (g1, f1, p1) = gear_at(ev, a.0, a.1).ok_or_else(|| format!("`{}` is not a gear (gear, helical gear, bevel_gear, rack, worm or ring_gear)", a.1))?;
    let (g2, f2, p2) = gear_at(ev, b.0, b.1).ok_or_else(|| format!("`{}` is not a gear (gear, helical gear, bevel_gear, rack, worm or ring_gear)", b.1))?;
    use GearKind::*;
    // Order: a worm, rack or ring second.
    let swap = matches!(g1.kind, Worm | Rack | Ring) && !matches!(g2.kind, Worm | Rack | Ring);
    // Asked by a check, by the joints, by each of them that has gears: once for the same two.
    let bodies = [a.0, b.0].map(|i| ev.parts[i].body.is_some().then(|| ev.parts.body(i)));
    let key = || {
        let mut h = Fp::new("gears mesh");
        h.int((a.0 == b.0) as usize).str(a.1).str(b.1);
        for ((g, f, path), body) in [(&g1, &f1, &p1), (&g2, &f2, &p2)].into_iter().zip(bodies) {
            h.debug(g).of(f).str(path).key(body.unwrap_or_default());
        }
        h.end()
    };
    crate::cache::memo(key, || {
        let (one, two) = ((g1.clone(), f1, p1.clone()), (g2.clone(), f2, p2.clone()));
        let (one, two) = if swap { (two, one) } else { (one, two) };
        gears_mesh(ev, a, b, one, two, swap)
    })
}

/// [`check_meshes`] of two gears, each with its frame and its name; `swap`: the first is `b`'s.
fn gears_mesh(ev: &Ev, a: (usize, &str), b: (usize, &str), (g1, f1, p1): (GearSpec, Frame, String), (g2, f2, p2): (GearSpec, Frame, String), swap: bool) -> Result<(bool, String), String> {
    use GearKind::*;
    let mut bad: Vec<String> = Vec::new();
    let mut facts: Vec<String> = Vec::new();
    let par = f1.z.dot(f2.z).abs();
    let tol = 0.02 * g1.m.max(g2.m) + 0.01;
    // Whether the teeth's phase was worked out exactly (else it is found on the meshes).
    let mut analytic = false;
    match (&g1.kind, &g2.kind) {
        (Spur | Helical, Spur | Helical) | (Spur | Helical, Ring) => {
            let internal = g2.kind == Ring;
            if (g1.m - g2.m).abs() > 1e-6 {
                bad.push(format!("modules differ ({} and {}): give both `module: {}`", trim(g1.m), trim(g2.m), trim(g1.m)));
            }
            if (g1.alpha - g2.alpha).abs() > 1e-6 {
                bad.push(format!("pressure angles differ ({} and {} deg)", t1(g1.alpha.to_degrees()), t1(g2.alpha.to_degrees())));
            }
            let want_helix = if internal { g1.helix } else { -g1.helix };
            if (g2.helix - want_helix).abs() > 1e-6 {
                bad.push(if internal {
                    format!("a pinion inside a ring turns the same hand: give `{p2}` `helix: {} deg`", t1(want_helix.to_degrees()))
                } else {
                    format!("helical gears on parallel shafts have opposite hands and the same angle: give `{p2}` `helix: {} deg`", t1(want_helix.to_degrees()))
                });
            }
            if par < 0.9998 {
                bad.push(format!("their axes are {} deg apart; these gears run on parallel shafts", t1(par.clamp(-1.0, 1.0).dacos().to_degrees())));
            }
            let off = f2.origin - f1.origin;
            let a_got = (off - f1.z * off.dot(f1.z)).length();
            let a0 = if internal { g2.rp() - g1.rp() } else { g1.rp() + g2.rp() };
            let (mt, at) = g1.transverse();
            // How much looser than standard: further apart outside, closer together in a ring
            // (a pinion moved toward the ring's axis draws back from the ring's teeth).
            let loose = if internal { a0 - a_got } else { a_got - a0 };
            let (nearer, further) = if internal { ("further from the ring's axis", "closer to the ring's axis") } else { ("closer", "more") };
            if loose < -tol {
                bad.push(format!("their axes are {} mm apart, {} mm {nearer} than the {} mm they mesh at: the teeth jam", t2(a_got), t2(-loose), t2(a0)));
            } else if loose > 0.25 * g1.m {
                bad.push(format!("their axes are {} mm apart, {} mm {further} than the {} mm they mesh at: the teeth barely touch", t2(a_got), t2(loose), t2(a0)));
            }
            // Faces must overlap along the axis.
            let z1: (f64, f64) = (0.0, g1.h);
            let s = off.dot(f1.z) * f1.z.dot(f2.z).signum();
            let z2 = if f1.z.dot(f2.z) > 0.0 { (off.dot(f1.z), off.dot(f1.z) + g2.h) } else { (off.dot(f1.z) - g2.h, off.dot(f1.z)) };
            let _ = s;
            let overlap = z1.1.min(z2.1) - z1.0.max(z2.0);
            if overlap < 0.5 * g1.h.min(g2.h) {
                bad.push(format!("their faces overlap {} mm along the axis (of {} and {})", t2(overlap.max(0.0)), t2(g1.h), t2(g2.h)));
            }
            if bad.is_empty() || loose >= -tol {
                let e = gearing::contact_ratio(g1.ra(), g1.rb(), g2.ra(), g2.rb(), a_got.max(1e-9), at, mt, internal);
                let backlash = 2.0 * loose.max(0.0) * at.dtan() + g1.backlash + g2.backlash;
                facts.push(format!("centre distance {} mm (standard {}), contact ratio {}{}, backlash about {} mm{}, ratio {}:{}", t2(a_got), t2(a0), t2(e), if g1.helix != 0.0 { format!(" plus {} from the helix", t2(g1.h.min(g2.h) * g1.helix.dtan().abs() / (PI * g1.m))) } else { String::new() }, t2(backlash),
                    // Printed teeth are a little fat and rough: they want some play.
                    if backlash < 0.1 { " (printed teeth run freer with 0.1 to 0.2 mm: `backlash: 0.15` on one of the two gears thins its teeth that much)".to_string() } else { String::new() },
                    g2.teeth, g1.teeth));
                if e < 1.2 && g1.helix == 0.0 {
                    bad.push(format!("the contact ratio is {}: under 1.2 the teeth hand over roughly or not at all", t2(e)));
                }
            }
            // Tooth into space: rolling keeps f1 + f2 (outside) or f1 − f2 (in a ring) fixed,
            // where f is how far round from a tooth the mesh point is, in pitches.
            let flat = f1.z.dot(f2.z) > 0.9998 && (off.dot(f1.z).abs() < 1e-6 || (g1.helix == 0.0 && g2.helix == 0.0));
            if flat && (a_got - a0).abs() <= tol {
                analytic = true;
                let e2 = f1.z.cross(f1.x);
                let ang = |v: Vec3| v.dot(e2).datan2(v.dot(f1.x));
                let frac = |x: f64| x - x.floor();
                let th2 = ang(f2.x);
                let (z1, z2) = (g1.teeth as f64, g2.teeth as f64);
                let (phi1, phi2) = if internal { (ang(-off), ang(-off)) } else { (ang(off), ang(-off)) };
                let fa = frac(z1 * phi1 / (2.0 * PI));
                let fb = frac(z2 * (phi2 - th2) / (2.0 * PI));
                let r = if internal { frac(fa - fb + 0.5) - 0.5 } else { frac(fa + fb - 0.5 + 0.5) - 0.5 };
                if r.abs() > 0.05 {
                    // Turning the second by δ moves fb by −z2 δ / 2π.
                    let delta = half_up(if internal { -r } else { r }) * 360.0 / z2;
                    bad.push(format!("a tooth of `{p1}` meets a tooth of `{p2}` where they mesh: turn `{p2}` {} deg about its axis (`spin {}` on its line, added to any spin it has)", t2(delta), t2(delta)));
                }
            }
            if internal && g2.teeth < g1.teeth + 12 {
                bad.push(format!("a ring of {} teeth round a {}-tooth pinion: under 12 teeth apart their tips foul", g2.teeth, g1.teeth));
            }
        }
        (Spur, Rack) => {
            if (g1.m - g2.m).abs() > 1e-6 {
                bad.push(format!("modules differ ({} and {}): give both `module: {}`", trim(g1.m), trim(g2.m), trim(g1.m)));
            }
            if par < 0.9998 {
                bad.push("the gear's axis must run the way the rack's teeth are extruded (square to its face)".into());
            }
            // Distance from the gear's axis to the rack's pitch line (its frame's x axis).
            let off = f1.origin - f2.origin;
            let across = off.dot(f2.y);
            let want = g1.rp();
            // Tooth into space: the gear's tooth toward the rack where the rack has a gap.
            // Rolling keeps fa − fr fixed (fa: round from a gear tooth, fr: along from a
            // rack tooth, in pitches).
            if f1.z.dot(f2.z) > 0.9998 && (across - want).abs() <= tol {
                let e2 = f1.z.cross(f1.x);
                let ang = |v: Vec3| v.dot(e2).datan2(v.dot(f1.x));
                let frac = |x: f64| x - x.floor();
                let z1 = g1.teeth as f64;
                let p = PI * g2.m;
                let x0 = -(g2.teeth as f64) * p / 2.0;
                let fa = frac(z1 * ang(-f2.y) / TAU);
                let fr = frac((off.dot(f2.x) - x0) / p - 0.5);
                let r = frac(fa - fr) - 0.5;
                if r.abs() > 0.05 {
                    let delta = half_up(r) * 360.0 / z1;
                    bad.push(format!("a tooth of `{p1}` meets a tooth of `{p2}` where they mesh: turn `{p1}` {} deg about its axis (`spin {}` on its line, added to any spin it has)", t2(delta), t2(delta)));
                }
                analytic = true;
            }
            if (across - want).abs() > tol {
                bad.push(format!("the gear's axis is {} mm from the rack's pitch line, not its pitch radius {} mm (on the teeth side, +y of the rack)", t2(across), t2(want)));
            } else {
                facts.push(format!("pitch line {} mm from the axis (pitch radius {}), {} mm of travel per turn", t2(across), t2(want), t2(PI * g1.m * g1.teeth as f64)));
            }
        }
        (Bevel, Bevel) => {
            if (g1.m - g2.m).abs() > 1e-6 {
                bad.push(format!("modules differ ({} and {})", trim(g1.m), trim(g2.m)));
            }
            let apex1 = f1.origin + f1.z * (g1.rp() / g1.cone.dtan());
            let apex2 = f2.origin + f2.z * (g2.rp() / g2.cone.dtan());
            let shaft = f1.z.dot(f2.z).clamp(-1.0, 1.0).dacos();
            if (shaft - (g1.cone + g2.cone)).abs() > 0.2f64.to_radians() {
                bad.push(format!("their axes are {} deg apart but their pitch cones add to {} deg", t1(shaft.to_degrees()), t1((g1.cone + g2.cone).to_degrees())));
            }
            let miss = apex1.distance(apex2);
            if miss > tol {
                // Moving the second gear by the apexes' difference puts its apex on the first's.
                let mv = apex1 - apex2;
                let to = f2.origin + mv;
                bad.push(format!(
                    "their pitch cones' apexes are {} mm apart (at ({}, {}, {}) and ({}, {}, {})): move `{p2}` by ({}, {}, {}) mm, to `at {{x: {}, y: {}, z: {}}}` when it is placed with `at`",
                    t2(miss), t1(apex1.x), t1(apex1.y), t1(apex1.z), t1(apex2.x), t1(apex2.y), t1(apex2.z), t2(mv.x), t2(mv.y), t2(mv.z), t2(to.x), t2(to.y), t2(to.z)
                ));
            } else {
                facts.push(format!("apexes meet, shaft angle {} deg, ratio {}:{}", t1(shaft.to_degrees()), g2.teeth, g1.teeth));
            }
        }
        (Spur | Helical, Worm) => {
            let w = &g2;
            let gamma = w.lead_angle();
            let hand = if w.back < 0.0 { -1.0 } else { 1.0 };
            let want_m = w.m * gamma.dcos();
            if (g1.m - want_m).abs() > 2e-4 * w.m || (g1.helix - hand * gamma).abs() > 0.3f64.to_radians() {
                bad.push(format!("a wheel for this worm has normal module {} and helix {} deg (the worm's lead angle, same hand): `gear(teeth: {}, module: {}, h: {}, helix: {} deg)`", t2(want_m), t2(hand * gamma.to_degrees()), g1.teeth, t4(want_m), trim(g1.h), t2(hand * gamma.to_degrees())));
            }
            if par > 0.002 {
                bad.push(format!("the worm's axis must be square to the wheel's (now {} deg)", t1(90.0 - par.clamp(-1.0, 1.0).dacos().to_degrees().min(180.0 - par.dacos().to_degrees()))));
            }
            // Shortest distance between the axes.
            let n = f1.z.cross(f2.z);
            let a_got = if n.length() > 1e-9 { (f2.origin - f1.origin).dot(n.normalized()).abs() } else { 0.0 };
            let a0 = g1.rp() + w.rp();
            if (a_got - a0).abs() > tol {
                bad.push(format!("the axes are {} mm apart; they mesh at {} mm (half the wheel's {} plus half the worm's {})", t2(a_got), t2(a0), t2(2.0 * g1.rp()), t2(w.d)));
            } else {
                facts.push(format!("centre distance {} mm, ratio {}:{}, lead angle {} deg; {}", t2(a_got), g1.teeth, w.starts, t2(gamma.to_degrees()), if gamma < 5f64.to_radians() { "self-locking (the wheel cannot drive the worm)" } else { "the wheel can back-drive the worm" }));
            }
        }
        _ => return Err(format!("`{p1}` ({}) and `{p2}` ({}) do not run together", g1.name(), g2.name())),
    }
    // Placed right, the teeth must still go into spaces: two parts sharing space where they
    // mesh are tooth against tooth.
    if bad.is_empty()
        && !analytic
        && a.0 != b.0
        && let (Some(ba), Some(bb)) = (&ev.parts[a.0].body, &ev.parts[b.0].body)
        && let (Some((alo, ahi)), Some((blo, bhi))) = (ba.bounds(), bb.bounds())
    {
        let (lo, hi) = (alo.max(blo), ahi.min(bhi));
        if lo.x < hi.x && lo.y < hi.y && lo.z < hi.z {
            let mp = ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.2 };
            let ta = crate::checks::cached_bvh(ba, ev.parts.body(a.0), &mp);
            let tb = crate::checks::cached_bvh(bb, ev.parts.body(b.0), &mp);
            if crate::checks::meshes_may_overlap(&ta, &tb)
                && let Some((v, _, _)) = sampled_overlap(&ta, &tb, lo, hi)
                && v > 0.05
            {
                // Turn the round gear (a rack or worm second is not turned to phase it): try
                // turns through one pitch, on a coarser grid, and keep the one that clears.
                let (ia, fa) = if swap { (b.0, f1) } else { (a.0, f1) };
                let _ = ia;
                let pitch = TAU / g1.teeth.max(1) as f64;
                let steps = 12;
                let mut best = (f64::INFINITY, 0.0);
                let (ma, mb) = if swap { (&tb, &ta) } else { (&ta, &tb) };
                // (What stands still holds the same points at every turn.)
                let held = Held::new(mb, lo, hi, 28);
                let at = |angs: Vec<f64>| -> Vec<(f64, f64)> { ploceus_kernel::par::map(&angs, |&ang| (held.shared(ma, fa, ang), ang)) };
                for (got, ang) in std::iter::once((v, 0.0)).chain(at((1..steps).map(|k| pitch * k as f64 / steps as f64).collect())) {
                    if got < best.0 {
                        best = (got, ang);
                    }
                }
                // Then finer round the best: the middle of the turns that clear.
                let fine = pitch / steps as f64 / 6.0;
                let mut clear: Vec<f64> = Vec::new();
                for (got, ang) in at((-6i32..=6).map(|j| best.1 + fine * j as f64).collect()) {
                    if got < 0.05 {
                        clear.push(ang);
                    }
                    if got < best.0 {
                        best = (got, ang);
                    }
                }
                if !clear.is_empty() {
                    best = (0.0, clear.iter().sum::<f64>() / clear.len() as f64);
                }
                let mut deg = best.1.to_degrees().rem_euclid(pitch.to_degrees());
                if deg > 0.5 * pitch.to_degrees() {
                    deg -= pitch.to_degrees();
                }
                if best.0 < 0.05 {
                    bad.push(format!("tooth meets tooth: the two share about {} mm³ where they mesh; turn `{p1}` {} deg about its axis (`spin {}` on its line, added to any spin it has)", t1(v), t2(deg), t2(deg)));
                } else if let Some(what) = crate::motion::beside_teeth(ev, a, b) {
                    // Turning does not clear it because it is not the teeth that meet.
                    bad.push(format!("they run into each other beside their teeth, about {} mm³ however `{p1}` is turned: {what}; make that smaller or move it back, clear of the other's teeth", t1(v)));
                } else {
                    bad.push(format!("the teeth share about {} mm³ however `{p1}` is turned (at least {} mm³): check the centre distance and the face widths", t1(v), t1(best.0)));
                }
            }
        }
    }
    // The teeth as they are now, after every later feature: turned half a tooth on its own, a
    // gear in mesh runs into the other. One that does not has lost its teeth, or does not reach.
    if bad.is_empty()
        && a.0 != b.0
        && let (Some(ba), Some(bb)) = (&ev.parts[a.0].body, &ev.parts[b.0].body)
    {
        let mp = ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.2 };
        let bvh = |b: &ploceus_kernel::Body| crate::checks::cached_bvh(b, crate::reads::body_key(b), &mp);
        let (first, second) = if swap { (bb, ba) } else { (ba, bb) };
        let (ta, tb) = (bvh(first), bvh(second));
        let half = TAU / g1.teeth.max(1) as f64 / 2.0;
        let turned = |ang: f64| {
            let (s, c) = ang.dsin_cos();
            let turn = Frame { x: f1.x * c + f1.y * s, y: f1.y * c - f1.x * s, ..f1 };
            // Where a point of the part goes when `f1` turns to `turn`.
            let to = |d: Vec3| turn.x * d.dot(f1.x) + turn.y * d.dot(f1.y) + turn.z * d.dot(f1.z);
            Frame { origin: turn.origin - to(f1.origin), x: to(Vec3::X), y: to(Vec3::Y), z: to(Vec3::Z) }
        };
        if ![half, half / 2.0, -half / 2.0].iter().any(|&k| crate::checks::meshes_may_overlap_posed(&ta, &turned(k), &tb, &Frame::WORLD)) {
            bad.push(format!("they are placed right, but in the finished parts the teeth do not reach each other: `{p1}` turns half a tooth without touching `{p2}`; look for a later cut or `intersect` that takes the teeth off one of them"));
        }
    }
    let pass = bad.is_empty();
    let mut d = if pass { format!("`{p1}` meshes with `{p2}`: ") } else { format!("`{p1}` does not mesh with `{p2}`: ") };
    d += &bad.into_iter().chain(facts).collect::<Vec<_>>().join("; ");
    Ok((pass, d))
}

/// Whether a part carries swept or lofted teeth or coils (helical, bevel, worm and ring gears,
/// springs): exact booleans between two of those are slow, so their overlap is measured on
/// their meshes instead.
pub(crate) fn curved_teeth(pm: &PartModel) -> bool {
    pm.mechs.iter().any(|r| match r.spec.as_ref() {
        MechSpec::Gear(g) => g.kind != GearKind::Spur && g.kind != GearKind::Rack,
        MechSpec::Spring(_) => true,
        _ => false,
    })
}

/// The space two meshed solids share, sampled on a grid over the box `lo..hi` where both
/// are: its volume (mm³) and the box of the samples inside both. `None` when no sample is.
pub(crate) fn sampled_overlap(ta: &crate::checks::Bvh, tb: &crate::checks::Bvh, lo: Vec3, hi: Vec3) -> Option<(f64, Vec3, Vec3)> {
    sampled_overlap_where(ta, tb, lo, hi, 56, |p| p, |p| p)
}

/// The points of an `n`³ grid over a box that are inside a mesh.
struct Held {
    points: Vec<Vec3>,
    /// The volume each stands for.
    each: f64,
}

impl Held {
    fn new(t: &crate::checks::Bvh, lo: Vec3, hi: Vec3, n: usize) -> Held {
        let step = (hi - lo) / n as f64;
        let layers: Vec<usize> = (0..n).collect();
        let points = ploceus_kernel::par::map(&layers, |&i| {
            let at = |j: usize, k: usize| lo + v3((i as f64 + 0.5) * step.x, (j as f64 + 0.5) * step.y, (k as f64 + 0.5) * step.z);
            (0..n * n).map(|c| at(c / n, c % n)).filter(|&p| t.holds(p)).collect::<Vec<Vec3>>()
        });
        Held { points: points.concat(), each: step.x * step.y * step.z }
    }
    /// How much a second mesh shares with it, turned by `angle` radians about the z of `about`.
    fn shared(&self, t: &crate::checks::Bvh, about: Frame, angle: f64) -> f64 {
        let (s, c) = (-angle).dsin_cos();
        let back = |p: Vec3| {
            let q = about.to_local(p);
            about.to_world(v3(c * q.x - s * q.y, s * q.x + c * q.y, q.z))
        };
        let count = self.points.iter().filter(|&&p| t.holds(back(p))).count();
        // (As few as in `sampled_overlap_where`.)
        if count > 2 { (count as f64 * self.each * 10.0).round() / 10.0 } else { 0.0 }
    }
}

/// As `sampled_overlap` on an `n`³ grid; `back_a` and `back_b` take a point of the box to where
/// it is in each mesh as it was made.
pub(crate) fn sampled_overlap_where(ta: &crate::checks::Bvh, tb: &crate::checks::Bvh, lo: Vec3, hi: Vec3, n: usize, back_a: impl Fn(Vec3) -> Vec3 + Sync, back_b: impl Fn(Vec3) -> Vec3 + Sync) -> Option<(f64, Vec3, Vec3)> {
    sampled_in_both(lo, hi, n, |p| tb.holds(back_b(p)) && ta.holds(back_a(p)))
}

/// As `sampled_overlap_where`, of whatever `both` says is in the one and in the other.
pub(crate) fn sampled_in_both(lo: Vec3, hi: Vec3, n: usize, both: impl Fn(Vec3) -> bool + Sync) -> Option<(f64, Vec3, Vec3)> {
    let size = hi - lo;
    let step = v3(size.x / n as f64, size.y / n as f64, size.z / n as f64);
    // Layer by layer, the layers shared out: each sample stands alone, and a count and a box
    // come out the same in whatever order they are put together.
    let none = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
    let layers: Vec<usize> = (0..n).collect();
    let found = ploceus_kernel::par::map(&layers, |&i| {
        let mut count = 0usize;
        let (mut blo, mut bhi) = none;
        for j in 0..n {
            for k in 0..n {
                let p = lo + v3((i as f64 + 0.5) * step.x, (j as f64 + 0.5) * step.y, (k as f64 + 0.5) * step.z);
                if both(p) {
                    count += 1;
                    blo = v3(blo.x.min(p.x), blo.y.min(p.y), blo.z.min(p.z));
                    bhi = v3(bhi.x.max(p.x), bhi.y.max(p.y), bhi.z.max(p.z));
                }
            }
        }
        (count, blo, bhi)
    });
    let mut count = 0usize;
    let (mut blo, mut bhi) = none;
    for (c, l, h) in found {
        count += c;
        blo = v3(blo.x.min(l.x), blo.y.min(l.y), blo.z.min(l.z));
        bhi = v3(bhi.x.max(h.x), bhi.y.max(h.y), bhi.z.max(h.z));
    }
    // A sample or two is the mesh's chord error at teeth in contact, not an overlap.
    let r = |v: Vec3| v3((v.x * 10.0).round() / 10.0, (v.y * 10.0).round() / 10.0, (v.z * 10.0).round() / 10.0);
    (count > 2).then(|| ((count as f64 * step.x * step.y * step.z * 10.0).round() / 10.0, r(blo - step * 0.5), r(bhi + step * 0.5)))
}

/// What two solids share where the kernel cannot work it out: about how much, and where.
pub(crate) struct Measured {
    pub volume: f64,
    pub lo: Vec3,
    pub hi: Vec3,
    /// A ring round nothing shared: a screw drawn at its full width in its tapped hole.
    pub ring: bool,
}

/// As [`Measured`], by points of a grid over the box both are in; `None` where they share nothing.
/// Each solid with its mesh and where it stands. The meshes find the points, the solids have the
/// say: by its mesh alone a snug pin is a hair into the wall of its hole.
pub(crate) fn measured((a, ta, pa): (&Body, &crate::checks::Bvh, &Frame), (b, tb, pb): (&Body, &crate::checks::Bvh, &Frame)) -> Option<Measured> {
    const N: usize = 48;
    const ASKED: usize = 200;
    let ((alo, ahi), (blo, bhi)) = (a.placed(pa).bounds()?, b.placed(pb).bounds()?);
    let (lo, hi) = (alo.max(blo), ahi.min(bhi));
    if hi.x <= lo.x || hi.y <= lo.y || hi.z <= lo.z {
        return None;
    }
    let step = (hi - lo) / N as f64;
    let layers: Vec<usize> = (0..N).collect();
    let points = ploceus_kernel::par::map(&layers, |&i| {
        let at = |c: usize| lo + v3((i as f64 + 0.5) * step.x, ((c / N) as f64 + 0.5) * step.y, ((c % N) as f64 + 0.5) * step.z);
        (0..N * N).map(at).filter(|&p| ta.holds(pa.to_local(p)) && tb.holds(pb.to_local(p))).collect::<Vec<Vec3>>()
    })
    .concat();
    let asked: Vec<Vec3> = points.iter().copied().step_by(points.len().div_ceil(ASKED).max(1)).collect();
    let inside: Vec<Vec3> = ploceus_kernel::par::map(&asked, |&p| (crate::inside_body(a, pa.to_local(p)) && crate::inside_body(b, pb.to_local(p))).then_some(p)).into_iter().flatten().collect();
    if inside.len() < 3 {
        return None;
    }
    let volume = points.len() as f64 * step.x * step.y * step.z * inside.len() as f64 / asked.len() as f64;
    let of = if inside.len() == asked.len() { &points } else { &inside };
    let (lo, hi) = of.iter().fold((of[0], of[0]), |(l, h), p| (l.min(*p), h.max(*p)));
    let (mid, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5 + step * 0.5);
    let ring = (0..3).any(|k| {
        let (u, v) = ((k + 1) % 3, (k + 2) % 3);
        of.iter().all(|p| ((p[u] - mid[u]) / half[u]).dhypot((p[v] - mid[v]) / half[v]) > 0.6)
    });
    Some(Measured { volume, lo: lo - step * 0.5, hi: hi + step * 0.5, ring })
}

/// Features thin by design: living hinge strips and flexure blades.
pub(crate) fn thin_on_purpose(pm: &PartModel) -> Vec<String> {
    pm.mechs.iter().filter(|r| matches!(r.spec.as_ref(), MechSpec::Hinge(_) | MechSpec::Flexure(_))).map(|r| r.feature.clone()).collect()
}
