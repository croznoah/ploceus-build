//! The printing side of the design (no slicing): how each part lies on the bed (`print: -y`,
//! or `print: auto` to have it picked for supports, strength along the load path and bed
//! contact), what it needs there (overhangs, bridges, islands, named by face), fits sized for
//! the printer and material (`hole(d: 8, fit: slide)`), first-layer problems (elephant foot on
//! fits, a small foot on the bed), its mass and filament, and the poses and plates export
//! writes.
//!
//! Every part's pose is a note (N0604) and its mass a note (N0602). Printability problems are
//! warnings (W0750–W0755) once the design says it is being printed: a `printer { }` block, or
//! `print:` on any of its parts (then every made part, a part without `print:` lying as
//! modelled, and N0610 names those); until then they are in the note. A fit hole opening on the bed
//! (W0756) is always a warning: a fit says the part is printed.

pub mod analyse;
mod fixes;
pub mod fits;
pub mod layout;
pub mod mass;
pub mod pose;

use crate::loads::LoadCase;
use crate::printer::Printer;
use crate::reads::{Fp, Key, body_key};
use crate::{CheckReport, Ev, Model, PartModel};
use analyse::{Analysis, Kind, Prepared, Settings};
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::{Mesh, MeshParams};
use ploceus_lang::ast::{Expr, ExprKind, File, Item};
use ploceus_lang::diag::{Diag, Span};
use ploceus_lang::units::trim;
use pose::{Rot, SIDES};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// The mesh the analysis works on (the same as the other per-part checks).
pub const MESH: MeshParams = MeshParams { chord_tol: 0.05, max_angle: 0.3 };

/// How a part's side down was decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// No `print:`: as modelled, its -z side down.
    Modelled,
    /// `print: -y` written.
    Written,
    /// `print: auto`: picked.
    Auto,
}

/// One made part as it prints.
#[derive(Clone, Debug)]
pub struct PartPrint {
    pub part: String,
    /// How its first line starts, for a fix that writes it anew ([`PartModel::opening`]).
    pub(crate) opening: String,
    pub how: How,
    /// The side down.
    pub side: String,
    /// The side it is laid on for printing: `side`, unless nothing says how it prints and it lies
    /// clearly better on another ([`laid`]).
    pub lay: String,
    /// What it needs lying that way.
    pub analysis: Analysis,
    /// Each side's support area and islands, in [`SIDES`] order (for the digest and tests).
    pub sides: Vec<(String, f64, usize, bool)>,
    /// The sides it would stand on too small a foot for its height (W0754), in [`SIDES`] order.
    pub small_feet: Vec<String>,
    /// What the load path does across the layers, if the part carries a load.
    pub strength: Option<String>,
    /// When the part carries a load: the sides it can lie on with the load path along the
    /// layers (empty when it carries none, so any side will do).
    pub along: Vec<String>,
    pub material: String,
    pub estimate: Option<mass::Estimate>,
    /// The first of the parts it prints together with, already assembled (N0302): all of them lie
    /// as that one does, where they stand to each other.
    pub together: Option<String>,
}

impl PartPrint {
    /// The rotation into print pose.
    pub fn rot(&self) -> Rot {
        Rot::for_side(&self.lay)
    }
}

thread_local! {
    /// By the body and what limits its printing ([`print_key`]): a part moved or changed after a
    /// check looked at it is looked at again.
    static CACHE: RefCell<HashMap<Key, Kept>> = RefCell::new(HashMap::new());
    /// The load cases, once read (checks run before then see none).
    static LOADS: RefCell<Vec<LoadCase>> = const { RefCell::new(Vec::new()) };
}

/// The load cases known so far in this build.
pub(crate) fn loads() -> Vec<LoadCase> {
    LOADS.with(|l| l.borrow().clone())
}

/// The load cases of the build this thread works for.
pub(crate) fn set_loads(l: Vec<LoadCase>) {
    LOADS.with(|x| *x.borrow_mut() = l);
}

/// Forget the parts of the last build (called as a build starts).
pub(crate) fn reset() {
    CACHE.with(|c| c.borrow_mut().clear());
    LOADS.with(|l| l.borrow_mut().clear());
}

/// The material a made part prints in: its own, else the printer's (empty when neither says).
pub fn material_of(pm: &PartModel, p: &Printer) -> String {
    pm.material.clone().or_else(|| p.material.clone()).unwrap_or_default()
}

/// The printer and material's limits for the analysis.
pub fn settings(p: &Printer, material: &str) -> Settings {
    let name = crate::material::lookup(material).map_or("", |m| m.name);
    // (Spans that come out clean enough to leave as they are, sagging by a layer or so: the top of
    // an opening for a plug is one.)
    let max_bridge = match name {
        "PLA" => 20.0,
        "PETG" | "ABS" | "ASA" | "HIPS" => 15.0,
        "Polycarbonate" | "Nylon PA12" | "Nylon PA6" => 10.0,
        "TPU" | "Polypropylene" => 6.0,
        _ => 15.0,
    };
    let max_hole = if matches!(name, "TPU" | "Polypropylene") { 6.0 } else { 10.0 };
    Settings { nozzle: p.nozzle, layer: p.layer, max_bridge, max_hole }
}

/// What one body was worked out as in this build: its mesh with its neighbours (made when
/// first needed), and lying on each of [`SIDES`].
#[derive(Default)]
struct Kept {
    prepared: OnceLock<Arc<Prepared>>,
    sides: [Option<Analysis>; 6],
    /// Lying on a face at a slant (`print: tie.bottom`).
    slant: HashMap<String, Analysis>,
}

/// The key of everything an analysis reads: the body, and the printer's and material's limits.
fn print_key(pm: &PartModel) -> Option<Key> {
    let p = crate::printer::current();
    Some(Fp::new("lying").key(body_key(pm.body.as_ref()?)).debug(&settings(&p, &material_of(pm, &p))).end())
}

/// What every side's analysis starts from, for the body with this [`print_key`].
fn prepare(key: Key, body: &ploceus_kernel::Body, seed: Option<&Mesh>) -> Arc<Prepared> {
    static KEPT: crate::kept::Kept<Prepared> = crate::kept::Kept::new(48);
    let mut k = crate::kept::Key::new(0x7072_696e);
    k.word(key.0);
    k.word(key.1);
    KEPT.get(k, || Prepared::new(body, seed.cloned().unwrap_or_else(|| ploceus_kernel::tessellate(body, &MESH))), |_| true)
}

/// The analysis of `pm` lying on `side`, worked out once per build. `seed`: its mesh, when the
/// caller has it.
fn analysis(pm: &PartModel, side: &str, seed: Option<&Mesh>) -> Option<Analysis> {
    let key = print_key(pm)?;
    analyses(pm, key, &[side], seed);
    known(key, side)
}

/// The analysis `analyses` has made.
fn known(key: Key, side: &str) -> Option<Analysis> {
    CACHE.with(|c| {
        let c = c.borrow();
        let kept = c.get(&key)?;
        match SIDES.iter().position(|s| *s == side) {
            Some(k) => kept.sides[k].clone(),
            None => kept.slant.get(side).cloned(),
        }
    })
}

/// Makes the analyses of `pm` lying on `sides` that are not made yet, on all cores.
fn analyses(pm: &PartModel, key: Key, sides: &[&str], seed: Option<&Mesh>) {
    let Some(body) = pm.body.as_ref() else { return };
    let p = crate::printer::current();
    let s = settings(&p, &material_of(pm, &p));
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let Kept { prepared, sides: done, slant } = c.entry(key).or_default();
        for side in sides.iter().filter(|s| !SIDES.contains(s)) {
            if !slant.contains_key(*side) {
                slant.insert(side.to_string(), analyse::analyse(prepared.get_or_init(|| prepare(key, body, seed)), side, &s));
            }
        }
        let todo: Vec<usize> = (0..SIDES.len()).filter(|&k| sides.contains(&SIDES[k]) && done[k].is_none()).collect();
        let made = crate::cache::memo_all(
            &todo,
            |&k| Fp::new("side").key(key).int(k).end(),
            |&k| analyse::analyse(prepared.get_or_init(|| prepare(key, body, seed)), SIDES[k], &s),
        );
        for (k, a) in todo.into_iter().zip(made) {
            done[k] = Some(a);
        }
    })
}

/// The part's mesh with its neighbours, as its analyses use it.
fn prepared(pm: &PartModel, seed: Option<&Mesh>) -> Option<Arc<Prepared>> {
    let (key, body) = (print_key(pm)?, pm.body.as_ref()?);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let kept = c.entry(key).or_default();
        Some(kept.prepared.get_or_init(|| prepare(key, body, seed)).clone())
    })
}

/// The load paths through `part`: from each thing that holds it to where each load acts, unit
/// vectors. Each support is its own path: a beam held at both ends carries its load out to
/// each end (along the beam), not to the middle of the two ends.
fn paths(part: &str, loads: &[LoadCase]) -> Vec<(Vec3, String, String)> {
    let mut out = Vec::new();
    for case in loads {
        for s in case.supports.iter().filter(|s| s.part == part && s.faces.area > 0.0) {
            for l in case.loads.iter().filter(|l| l.part == part && l.kind != crate::loads::LoadKind::Torque) {
                // (Where the load acts close over a wide held face, on a finger standing on a held
                // floor, it goes straight down to what is under it, not across to the middle.)
                let under = s.faces.nearest(l.point);
                let near = l.point.distance(under);
                let from = if near >= 5.0 && near < 0.5 * l.point.distance(s.faces.centroid) { under } else { s.faces.centroid };
                if let Some(d) = (l.point - from).try_normalized() {
                    // (Pressed straight onto what holds it, the layers are squeezed together.)
                    let mid = l.faces.as_ref().filter(|_| l.spread).map_or(l.point, |f| f.centroid);
                    let away = (mid - from).try_normalized().unwrap_or(d);
                    if l.resultant().try_normalized().is_some_and(|f| f.dot(away) < -0.95) {
                        continue;
                    }
                    out.push((d, format!("`{}`", s.what), l.what.clone()));
                }
            }
        }
    }
    out
}

/// How badly the load paths cross the layers lying on `side`: 0 along them, 1 straight across.
fn across(paths: &[(Vec3, String, String)], side: &str) -> f64 {
    let up = Rot::for_side(side).up();
    paths.iter().map(|(d, _, _)| d.dot(up).powi(2)).fold(0.0, f64::max)
}

/// Whether lying this way it stands too tall on too little bed to stay stuck down (W0754).
pub fn small_foot(a: &Analysis) -> bool {
    a.size[2] > 0.0 && (a.foot < 20.0 || a.size[2] / a.foot.max(1e-9).sqrt() > 8.0)
}

/// The cost of lying on a side: support, islands, load paths across layers, not fitting the
/// bed, height, and (a little) bed contact.
fn score(a: &Analysis, paths: &[(Vec3, String, String)], bed: &[f64; 3]) -> f64 {
    let fits = crate::printer::fits(&a.size, bed);
    // A part that comes off the bed part way up fails outright: worse than a lot of support. One
    // with nothing on the bed at all stands on support alone: only when every side is so.
    let foot = if a.contact < 1.0 && a.foot < 20.0 { 1e5 } else if small_foot(a) { 1000.0 } else { 0.0 };
    foot + a.support + 300.0 * a.islands as f64 + if paths.is_empty() { 0.0 } else { (200.0 + 0.1 * a.area) * across(paths, &a.side) } + if fits { 0.0 } else { 1e7 } + 0.2 * a.size[2]
        - 0.02 * a.contact.min(2000.0)
}

/// The side `pm` prints on: as written, picked (`print: auto`), or as modelled; and how.
pub(crate) fn side_for(pm: &PartModel, loads: &[LoadCase], seed: Option<&Mesh>) -> (String, How) {
    let p = crate::printer::current();
    let declared = p.sides.iter().find(|(n, _)| *n == pm.name).map(|(_, s)| s.clone());
    match declared.as_deref() {
        None => ("-z".into(), How::Modelled),
        Some("auto") => {
            let ps = paths(&pm.name, loads);
            let key = print_key(pm);
            if let Some(k) = key {
                analyses(pm, k, &SIDES, seed);
            }
            let best = SIDES
                .iter()
                .filter_map(|s| known(key?, s).map(|a| (s.to_string(), score(&a, &ps, &p.bed))))
                // As modelled wins a near tie, so the part is not turned for nothing.
                .min_by(|x, y| (x.1 - if x.0 == "-z" { 5.0 } else { 0.0 }).total_cmp(&(y.1 - if y.0 == "-z" { 5.0 } else { 0.0 })));
            (best.map_or("-z".into(), |b| b.0), How::Auto)
        }
        // `print: tie.bottom`: the way that face looks.
        Some(s) if pose::names_face(s) => (pose::on_face(pm, s).unwrap_or_else(|| "-z".into()), How::Written),
        Some(s) => (s.to_string(), How::Written),
    }
}

/// Everything about one part as it prints.
pub(crate) fn part_print(pm: &PartModel, loads: &[LoadCase], seed: Option<&Mesh>) -> Option<PartPrint> {
    pm.body.as_ref()?;
    let p = crate::printer::current();
    let key = print_key(pm)?;
    analyses(pm, key, &SIDES, seed);
    let (side, how) = side_for(pm, loads, seed);
    analyses(pm, key, &[&side], seed);
    let analysis = known(key, &side)?;
    let mut sides = Vec::new();
    let mut small_feet = Vec::new();
    for s in SIDES {
        if let Some(a) = known(key, s) {
            if small_foot(&a) {
                small_feet.push(s.to_string());
            }
            sides.push((s.to_string(), a.support, a.islands, crate::printer::fits(&a.size, &p.bed)));
        }
    }
    let material = material_of(pm, &p);
    let ps = paths(&pm.name, loads);
    let strength = (!ps.is_empty()).then(|| {
        let x = across(&ps, &side);
        // Named by the path that crosses the layers most.
        let up = Rot::for_side(&side).up();
        let (_, from, to) = ps.iter().max_by(|a, b| a.0.dot(up).powi(2).total_cmp(&b.0.dot(up).powi(2))).unwrap_or(&ps[0]);
        if x < 0.25 {
            let mut froms: Vec<&str> = Vec::new();
            for (_, f, _) in &ps {
                if !froms.contains(&f.as_str()) {
                    froms.push(f);
                }
            }
            let paths = if ps.len() == 1 { "path" } else { "paths" };
            let runs = if ps.len() == 1 { "runs" } else { "run" };
            format!("the load {paths} from {} to `{to}` {runs} along the layers (the strong way for what pulls or bends it that way, not for what pulls them apart)", froms.join(", "))
        } else {
            // (Not a side that costs more in support, or stands on less, than it saves.)
            let cost = |s: &str| known(key, s).map_or(f64::MAX, |a| score(&a, &ps, &p.bed));
            let better = SIDES.iter().filter(|s| across(&ps, s) < 0.25 && cost(s) < cost(&side)).min_by(|a, b| {
                let sa = sides.iter().find(|x| x.0 == **a).map_or(f64::MAX, |x| x.1);
                let sb = sides.iter().find(|x| x.0 == **b).map_or(f64::MAX, |x| x.1);
                sa.total_cmp(&sb)
            });
            format!(
                "the load path from {from} to `{to}` crosses the layers, {}{}",
                crate::material::lookup(&material).filter(|m| m.tensile_z > 0.0 && m.tensile_xy > 0.0).map_or("where a printed part is weaker".into(), |m| {
                    format!("where {} breaks at {} MPa and not the {} it does along them", m.name, trim(m.tensile_z), trim(m.tensile_xy))
                }),
                better.map_or(String::new(), |b| format!(": lying on its {b} side (`print: {b}`) the layers run along it"))
            )
        }
    });
    let estimate = crate::material::lookup(&material).zip(pm.mass_props()).map(|(m, mp)| {
        let r = recipe(&p.for_part(pm));
        let flat = analysis.flat_area.min(mp.area);
        // (A core of its own is what is inside it: the walls and infill of the printer are not.)
        if let Some(c) = crate::infill::core_of(pm) {
            let r = mass::Recipe { infill: 1.0, ..r };
            let e = mass::estimate(mp.volume - c.void_volume, 0.0, 0.0, p.nozzle, p.layer, m.density, &r);
            return mass::Estimate { solid: mp.volume / 1000.0 * m.density, ..e };
        }
        mass::estimate(mp.volume, flat, (mp.area - flat).max(0.0), p.nozzle, p.layer, m.density, &r)
    });
    let along = if ps.is_empty() { Vec::new() } else { SIDES.iter().filter(|s| across(&ps, s) < 0.25).map(|s| s.to_string()).collect() };
    let mut pp = PartPrint { part: pm.name.clone(), opening: pm.opening(), how, lay: side.clone(), side, analysis, sides, small_feet, strength, along, material, estimate, together: None };
    let loaded = loads.iter().any(|c| c.supports.iter().any(|s| s.part == pm.name) || c.loads.iter().any(|l| l.part == pm.name));
    if how == How::Modelled && !loaded && !holes_know_up(pm) {
        pp.lay = laid(pm, key, &pp, &p);
    }
    Some(pp)
}

/// Whether the part has holes sized or pointed for the way it is modelled, which another side
/// down would spoil (W0757, W0758).
fn holes_know_up(pm: &PartModel) -> bool {
    pm.features.iter().any(|f| [" fit on a d", " print teardrop", " print diamond", " print auto"].iter().any(|k| f.summary.contains(k)))
}

/// The side to lay a part on that nothing says how to print and that carries no load. A design
/// drawn (or imported) as it goes together has nuts on their edges and bolts on their tips: such a
/// part lies on the side `print: auto` would pick. One that prints well as modelled stays so.
fn laid(pm: &PartModel, key: Key, pp: &PartPrint, p: &Printer) -> String {
    let a = &pp.analysis;
    let holds = |a: &Analysis| !small_foot(a) && crate::printer::fits(&a.size, &p.bed);
    let sound = |a: &Analysis| a.issues.is_empty() && holds(a);
    let cost = |a: &Analysis| (score(a, &[], &p.bed) * 10.0).round() / 10.0;
    let mut ways: Vec<(String, Analysis)> = SIDES.iter().filter(|s| **s != pp.side).filter_map(|s| Some((s.to_string(), known(key, s)?))).collect();
    if sound(a) {
        // Nothing wrong with it: only a plate stood on its edge is laid flat.
        if a.size[2] < 4.0 * a.size[0].min(a.size[1]) {
            return pp.side.clone();
        }
        ways.retain(|(_, b)| sound(b) && b.contact > 2.5 * a.contact && b.size[2] < 0.5 * a.size[2]);
    } else {
        ways.extend(flat_of_its_own(pm, pp).and_then(|f| pose::on_face(pm, &f)).and_then(|s| Some((s.clone(), analysis(pm, &s, None)?))));
        ways.retain(|(_, b)| holds(b) && cost(b) < cost(a) - 5.0);
    }
    ways.into_iter().min_by(|x, y| cost(&x.1).total_cmp(&cost(&y.1))).map_or(pp.side.clone(), |w| w.0)
}

/// The infill inside a printed part's walls; `None` for one that is solid (metal, 100% infill, or
/// with a gyroid or lattice core of its own).
pub(crate) fn core_of(pm: &PartModel) -> Option<ploceus_sim::infill::Core> {
    let p = crate::printer::current();
    let (side, how) = side_for(pm, &loads(), None);
    crate::sim::mat::of(pm, &p, &side, how).ok()?.core
}

/// How much of a solid part its walls and infill are, by weight, and where that weighs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shell {
    pub share: f64,
    pub at: Vec3,
}

/// The [`Shell`] of a part the way it prints, from how much of its surface is level and how much
/// upright; `None` for one that prints solid. Kept by the body's shape.
pub(crate) fn shell_of(pm: &PartModel) -> Option<Shell> {
    use crate::kept::{Kept, Key as Shape};
    /// Area, area by middle, and area by normal, of the upright and the level faces.
    type Faces = [(f64, Vec3, Vec3); 2];
    static KEPT: Kept<Faces> = Kept::new(64);
    let p = crate::printer::current();
    let i = crate::sim::mat::Inside::of(&p.for_part(pm));
    if i.infill > 0.999 {
        return None;
    }
    let (body, mp) = (pm.body.as_ref()?, pm.mass_props()?);
    let up = -pose::side_dir(&side_for(pm, &loads(), None).0);
    let mut k = Shape::new(0x7368_656c);
    let b = body_key(body);
    k.word(b.0);
    k.word(b.1);
    [up.x, up.y, up.z].iter().for_each(|x| k.word(x.to_bits()));
    let faces = KEPT.get(
        k,
        || {
            let m = ploceus_kernel::tessellate(body, &MESH);
            let mut out: Faces = [(0.0, Vec3::ZERO, Vec3::ZERO); 2];
            for t in &m.triangles {
                let [a, b, c] = t.map(|k| m.positions[k as usize]);
                let n = (b - a).cross(c - a) * 0.5;
                let area = n.length();
                let o = &mut out[usize::from(n.dot(up).abs() > std::f64::consts::FRAC_1_SQRT_2 * area)];
                *o = (o.0 + area, o.1 + (a + b + c) * (area / 3.0), o.2 + n);
            }
            out
        },
        |_| true,
    );
    let (mut skin, mut at) = (0.0, Vec3::ZERO);
    for (f, t) in faces.iter().zip([i.sides, i.flats]) {
        skin += f.0 * t;
        // (Its middle is half its thickness in from the surface.)
        at += (f.1 - f.2 * (t / 2.0)) * t;
    }
    if skin >= mp.volume {
        return None;
    }
    let v = i.infill * mp.volume + (1.0 - i.infill) * skin;
    Some(Shell { share: v / mp.volume, at: (mp.centroid * (i.infill * mp.volume) + at * (1.0 - i.infill)) / v })
}

/// What a part says of its own inside, for a note: " (infill 100%, 4 walls)".
fn own_inside(pm: &PartModel) -> String {
    let said: Vec<String> = pm.infill.map(|x| format!("infill {}%", trim((x * 1000.0).round() / 10.0))).into_iter().chain(pm.walls.map(|x| format!("{} walls", trim(x)))).collect();
    if said.is_empty() { String::new() } else { format!(" ({})", said.join(", ")) }
}

/// The print-mass recipe the printer gives (or the defaults).
pub fn recipe(p: &Printer) -> mass::Recipe {
    mass::Recipe { infill: p.infill, walls: p.walls, filament: p.filament, ..mass::Recipe::default() }
}

fn r1(x: f64) -> String {
    trim((x * 10.0).round() / 10.0)
}

fn at(lo: Vec3, hi: Vec3) -> String {
    let sp = |a: f64, b: f64| if (a - b).abs() < 0.05 { r1(a) } else { format!("{}..{}", r1(a), r1(b)) };
    format!("[x {}, y {}, z {}]", sp(lo.x, hi.x), sp(lo.y, hi.y), sp(lo.z, hi.z))
}

/// The feature an island is of and the cut it hangs in, where that was made before it: a knob or a
/// spot put on a lid that is hollow already, which comes through its ceiling.
fn pokes_into(pm: &crate::PartModel, x: &analyse::Issue) -> Option<(String, String)> {
    let f = crate::value::split_copy(x.face.split('.').next()?).0.to_string();
    let at = pm.features.iter().position(|r| r.name == f)?;
    let c = (x.lo + x.hi) * 0.5;
    let within = |(lo, hi): (Vec3, Vec3)| c.x > lo.x && c.x < hi.x && c.y > lo.y && c.y < hi.y && c.z > lo.z && c.z < hi.z + 1e-6;
    let own = pm.features[at].extent?;
    // (One that stands wholly in the hollow was meant to be in it.)
    pm.features[..at].iter().rev().find(|r| pm.cuts.contains(&r.name) && r.extent.is_some_and(|e| within(e) && own.1.z > e.1.z + 0.05)).map(|r| (f.clone(), r.name.clone()))
}

fn issue_text(i: &analyse::Issue, s: &Settings) -> String {
    let what = match &i.kind {
        Kind::Overhang { deg } => format!("overhangs at {} deg from upright (50 prints)", if *deg > 50.0 && *deg < 50.5 { "just over 50".into() } else { trim(*deg) }),
        Kind::Ledge { reach } => format!("a flat underside sticking out {} mm over nothing (held at one end only, or cut through on the way across, so it is no bridge)", trim(*reach)),
        Kind::Bridge { span } => format!("a flat underside bridging {} mm, more than the {} mm the material spans{}", trim(*span), trim(s.max_bridge), i.widest.map_or(String::new(), |p| format!(" (widest near ({}, {}, {}))", r1(p.x), r1(p.y), r1(p.z)))),
        Kind::Island => "starts in mid-air: nothing under it and no wall to grow from".to_string(),
        Kind::Hole { d } => format!("a d{} hole lying level: its top arc sags past {} mm", trim(*d), trim(s.max_hole)),
    };
    format!("`{}` {what}, {} mm² at {}", i.face, r1(i.area), at(i.lo, i.hi))
}

/// The side, among those that fit the bed, with the least support (if it is much less than
/// lying on `side`).
/// What a part stands on where a feature sticks a little out of the flat face it was meant to lie
/// on: the feature, how far, and the face.
fn pokes_out(p: &crate::PartModel, pp: &PartPrint, over: &[&analyse::Issue]) -> Option<(String, f64, String)> {
    let x = over.iter().max_by(|a, b| a.area.total_cmp(&b.area))?;
    if !(x.height > 1e-3 && x.height <= 3.0 && x.area > 50.0 && x.area > 10.0 * pp.analysis.contact) {
        return None;
    }
    let axis = "xyz".find(pp.side.chars().nth(1)?)?;
    let up = pp.side.starts_with('+');
    let on = |v: ploceus_geom::Vec3| [v.x, v.y, v.z][axis] * if up { 1.0 } else { -1.0 };
    if (on(x.hi) - on(x.lo)).abs() > 1e-6 {
        return None;
    }
    let of = crate::value::split_copy(x.face.split('.').next().unwrap_or("")).0;
    let far: Vec<&str> = p.features.iter().filter(|f| f.name != of && !p.cuts.contains(&f.name)).filter(|f| f.extent.is_some_and(|(lo, hi)| (on(lo).max(on(hi)) - on(x.lo) - x.height).abs() < 0.02)).map(|f| f.name.as_str()).collect();
    (far.len() == 1).then(|| (far[0].to_string(), x.height, x.face.clone()))
}

fn better_side(pp: &PartPrint) -> Option<(String, f64)> {
    let cur = pp.sides.iter().find(|x| x.0 == pp.side)?;
    // A part that carries a load turns only to sides where its load path runs along the layers.
    // Nor to a side it would not stay stuck down on.
    let best = pp.sides.iter().filter(|x| x.3 && x.0 != pp.side && !pp.small_feet.contains(&x.0) && (pp.along.is_empty() || pp.along.contains(&x.0))).min_by(|a, b| (a.1 + 300.0 * a.2 as f64).total_cmp(&(b.1 + 300.0 * b.2 as f64)))?;
    let (c, b) = (cur.1 + 300.0 * cur.2 as f64, best.1 + 300.0 * best.2 as f64);
    (c - b >= 20.0 && b <= 0.5 * c).then(|| (best.0.clone(), best.1))
}

/// The side with far less support that [`better_side`] passes over, with what lying on it costs:
/// said, not offered, since which matters more is the designer's to weigh.
fn side_at_a_price(pp: &PartPrint) -> Option<String> {
    let cur = pp.sides.iter().find(|x| x.0 == pp.side)?;
    let need = |x: &(String, f64, usize, bool)| x.1 + 300.0 * x.2 as f64;
    let best = pp.sides.iter().filter(|x| x.3 && x.0 != pp.side).min_by(|a, b| need(a).total_cmp(&need(b)).then((pp.small_feet.contains(&a.0)).cmp(&pp.small_feet.contains(&b.0))))?;
    if need(cur) - need(best) < 100.0 || need(best) > 0.1 * need(cur) {
        return None;
    }
    let mut costs = Vec::new();
    if !pp.along.is_empty() && !pp.along.contains(&best.0) {
        costs.push("the load crosses the layers there, the weak way");
    }
    if pp.small_feet.contains(&best.0) {
        costs.push("its foot is small there, so it wants a brim");
    }
    (!costs.is_empty()).then(|| format!("; lying on its {0} side it needs {1} mm² of support (`print: {0}`), but {2}", best.0, r1(best.1), costs.join(", and ")))
}

/// The note for one part (N0604).
fn note(pp: &PartPrint, p: &Printer) -> String {
    let a = &pp.analysis;
    let s = settings(p, &pp.material);
    let how = match pp.how {
        How::Modelled => "as modelled".to_string(),
        How::Written => "(as `print:` says)".to_string(),
        How::Auto => {
            let modelled = pp.sides.iter().find(|x| x.0 == "-z").map_or(0.0, |x| x.1);
            format!("(picked by `print: auto`; as modelled it would need {} mm² of support)", r1(modelled))
        }
    };
    let mut t = format!(
        "print: `{}` lies on its {} side {how}: {} x {} x {} mm, {} mm² on the bed",
        pp.part,
        pp.side,
        r1(a.size[0]),
        r1(a.size[1]),
        r1(a.size[2]),
        r1(a.contact)
    );
    if a.issues.is_empty() {
        t += "; needs no support";
    } else {
        let list: Vec<String> = a.issues.iter().take(3).map(|i| issue_text(i, &s)).collect();
        t += &format!("; needs support under {} face{} ({} mm²): {}{}", a.issues.len(), if a.issues.len() == 1 { "" } else { "s" }, r1(a.support), list.join("; "), if a.issues.len() > 3 { format!("; and {} more", a.issues.len() - 3) } else { String::new() });
    }
    if !a.bridges.is_empty() {
        let b: Vec<String> = a.bridges.iter().take(3).map(|b| format!("`{}` {} mm", b.face, if let Kind::Bridge { span } = b.kind { trim(span) } else { String::new() })).collect();
        t += &format!("; bridges {} (within the {} mm it spans)", b.join(", "), trim(s.max_bridge));
    }
    if let Some(st) = &pp.strength {
        t += &format!("; {st}");
        // The stronger way up costs support, or does not: said, or it reads as advice.
        if let Some(side) = st.split("(`print: ").nth(1).and_then(|r| r.split('`').next())
            && better_side(pp).is_none_or(|b| b.0 != side)
            && let Some((_, sup, ..)) = pp.sides.iter().find(|x| x.0 == side)
        {
            t += &if *sup > 1.0 { format!(", but there it needs {} mm² of support", r1(*sup)) } else { ", and there it needs no support either".to_string() };
        }
    }
    if pp.how != How::Auto
        && let Some((side, sup)) = better_side(pp)
    {
        // Said once when the strong way and the side with less support are the same.
        let said = pp.strength.as_deref().is_some_and(|st| st.contains(&format!("(`print: {side}`)")));
        if said {
            t += &format!(", where it needs {} mm² of support", r1(sup));
        } else {
            t += &format!("; lying on its {side} side it needs {} mm² (`print: {side}`, or `print: auto` to pick)", r1(sup));
        }
    } else if pp.how == How::Written || pp.how == How::Modelled {
        t += &side_at_a_price(pp).unwrap_or_default();
    }
    if pp.lay != pp.side {
        t += &format!("; on the bed and in a 3MF it is laid on its {} side (`print: -z` keeps it as modelled)", pose::plain(&pp.lay));
    }
    t
}

/// A flat face at a slant that the part lies on with next to no support, where it is modelled
/// leaning: `tie.bottom`.
fn flat_of_its_own(pm: &PartModel, pp: &PartPrint) -> Option<String> {
    let b = pm.body.as_ref()?;
    let mut by: HashMap<String, f64> = HashMap::new();
    for (i, f) in b.faces.iter().enumerate() {
        let id = ploceus_kernel::FaceId(i as u32);
        if let ploceus_geom::Surface::Plane { .. } = b.surface_of(id)
            && SIDES.iter().all(|s| (pose::side_dir(s) - b.face_normal(id, 0.0, 0.0)).length() > 1e-6)
        {
            *by.entry(format!("{}.{}", f.tag.feature, f.tag.role)).or_default() += ploceus_kernel::face_area_centroid(b, id).0;
        }
    }
    let mut faces: Vec<(String, f64)> = by.into_iter().filter(|x| x.1 > 50.0 && x.1 > 2.0 * pp.analysis.contact).collect();
    faces.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    faces.truncate(4);
    faces.into_iter().map(|f| f.0).find(|f| {
        pose::on_face(pm, f).and_then(|s| analysis(pm, &s, None)).is_some_and(|a| a.islands == 0 && a.support < 0.1 * pp.analysis.support && !small_foot(&a))
    })
}

/// The fix for a part's printability warning: turn it where that helps, else the shape fix.
fn fix_for(pp: &PartPrint, shape: &str) -> String {
    // (A side whose only price is the way the load runs is told of as well: which matters more is not
    // known here. One it would not stay stuck down on is not.)
    let price = side_at_a_price(pp).filter(|t| !t.contains("its foot is small")).map_or(String::new(), |t| t.replacen("; lying", ". Lying", 1));
    let or = |with: &str| if shape.is_empty() { String::new() } else { format!("{with}{shape}") };
    match better_side(pp) {
        // (A slope that still needs a good deal of support there: its shape is what to look at first.)
        Some((side, sup)) if !shape.is_empty() && sup > 20.0 && sup > 0.25 * pp.analysis.support && pp.analysis.issues.iter().all(|x| matches!(x.kind, Kind::Overhang { .. })) => format!("{shape}; or print it on its {side} side, which needs less, `{} print: {side} {{` ({} mm² of support there){price}", pp.opening, r1(sup)),
        Some((side, sup)) => format!("print it on its {side} side, `{} print: {side} {{` ({} mm² of support there){}{price}", pp.opening, r1(sup), or(", or ")),
        None if shape.is_empty() => price.trim_start_matches(['.', ' ']).to_string(),
        None => format!("{shape}{price}"),
    }
}

/// A brace for a ledge: `arm_brace = chamfer edges(arm.bottom, stem) 15`, the chamfer of the
/// inside edge where the ledge meets the wall under it, as wide as the ledge reaches, so the
/// underside becomes a 45 degree slope. Offered only when it is built on a copy of the part
/// and the ledge is gone lying the same way (a chamfer that does not fit is not offered).
fn brace(ev: &mut Ev, i: usize, pp: &PartPrint, issue: &analyse::Issue, s: &Settings, taken: &mut Vec<String>) -> Option<String> {
    let Kind::Ledge { reach } = issue.kind else { return None };
    let wall = issue.wall.as_deref()?;
    let feature = issue.face.split(['.', '[']).next()?;
    if wall == feature || issue.face.contains('[') {
        return None;
    }
    let size = trim((reach * 10.0).ceil() / 10.0);
    let mut name = format!("{feature}_brace");
    let mut k = 2;
    while taken.contains(&name) {
        name = format!("{feature}_brace{k}");
        k += 1;
    }
    let line = format!("{name} = chamfer edges({}, {wall}) {size}", issue.face);
    let (f, d) = ploceus_lang::parser::parse(&format!("part {} material PLA {{\n  {line}\n}}\n", pp.part));
    if !d.is_empty() {
        return None;
    }
    let feat = f.items.iter().find_map(|it| if let Item::Part(q) = it { q.features.first().cloned() } else { None })?;
    let mut copy = ev.parts[i].clone();
    let before = ev.diags.len();
    let built = ev.feature(&mut copy, &feat).is_ok();
    ev.diags.truncate(before);
    let body = copy.body.as_ref().filter(|_| built)?;
    if !ploceus_kernel::validate(body).is_valid() {
        return None;
    }
    let prep = Prepared::new(body, ploceus_kernel::tessellate(body, &MESH));
    let after = analyse::analyse(&prep, &pp.side, s);
    // The ledge is gone, and nothing new needs support in its place.
    let still = after.issues.iter().any(|x| x.face == issue.face && matches!(x.kind, Kind::Ledge { .. }));
    if still || after.support > pp.analysis.support - issue.area + 1e-6 {
        return None;
    }
    taken.push(name);
    Some(line)
}

/// The printing notes and warnings, once every part is built and the loads are read. `meshes`
/// are the parts' meshes (as `checks::use_notes` made them), in `ev.parts` order.
pub(crate) fn finish(ev: &mut Ev, file: &File, model: &mut Model, meshes: &[Option<Mesh>]) {
    let p = model.printer.clone();
    let printed: Vec<usize> = (0..ev.parts.len()).filter(|&i| !ev.parts[i].given && !ev.parts[i].fixed && ev.parts[i].body.is_some() && crate::material::is_printed(&ev.parts[i])).collect();
    // (One after another: the analyses are kept on this thread, for the checks that read them.)
    let prints: Vec<(usize, PartPrint)> = printed.into_iter().filter_map(|i| Some((i, part_print(&ev.parts[i], &model.loads, meshes.get(i).and_then(|m| m.as_ref()))?))).collect();
    // A problem kept with an `accept` line is not read for its fix: none is tried out.
    let kept = |code: &str, part: &str| file.items.iter().any(|it| matches!(it, Item::Accept { code: c, path: Some(p), .. } if c.name == code && p.name.split('.').any(|s| s == part)));
    let span_of = |name: &str| file.items.iter().find_map(|it| if let Item::Part(q) = it && q.name.name == name { Some(q.name.span) } else { None }).unwrap_or_default();
    let mut diags = Vec::new();
    let mut tight: Vec<Tight> = Vec::new();
    // Printing problems are warnings once the design says it is printed: a `printer { }` block,
    // or `print:` on any of its parts (then every made part is printed, the ones without it
    // lying as modelled).
    let strict = p.written || prints.iter().any(|(_, pp)| pp.how != How::Modelled);
    // The parts that need support lying as modelled with no word on how they print: said where
    // that is not plain from a `printer { }` block (other parts' `print:` made them judged, or
    // nothing says the design prints, so they are only notes).
    let unsaid: Vec<String> = prints.iter().filter(|(_, pp)| pp.how == How::Modelled && !pp.analysis.issues.is_empty()).map(|(_, pp)| format!("`{}` ({} mm²)", pp.part, r1(pp.analysis.support))).collect();
    if !unsaid.is_empty() && !p.written {
        let n = unsaid.len();
        let names = if n > 6 { format!("{}; and {} more", unsaid[..6].join(", "), n - 6) } else { unsaid.join(", ") };
        let (them, have) = if n == 1 { ("it", "has") } else { ("each", "have") };
        model.notes.push(crate::Note::new("N0610", if strict {
            format!("print: {names} {have} no `print:`, so {} judged lying as modelled (-z down), where {} support: add `print: auto` to {them} to have a side picked, or `print: <side>`", if n == 1 { "it is" } else { "they are" }, if n == 1 { "it needs" } else { "they need" })
        } else {
            format!("print: {names} need{} support lying as modelled; nothing says how the design prints yet, so these are notes, not warnings: add `print: auto` to {them} (or a `printer {{ }}` block) to have the printing checked", if n == 1 { "s" } else { "" })
        }));
    }
    for (i, pp) in &prints {
        model.notes.push(crate::Note::new("N0604", note(pp, &p)));
        let span = span_of(&pp.part);
        let s = settings(&p, &pp.material);
        let a = &pp.analysis;
        // (A part with a feature missing is judged once it is whole.)
        if strict && ev.parts[*i].failed.is_empty() {
            let pick = |f: &dyn Fn(&Kind) -> bool| a.issues.iter().filter(|x| f(&x.kind)).collect::<Vec<_>>();
            let islands = pick(&|k| matches!(k, Kind::Island));
            let mut over = pick(&|k| matches!(k, Kind::Overhang { .. } | Kind::Ledge { .. }));
            // (The roof of a nut's side slot, a few mm from wall to wall with the screw's hole in it.)
            over.retain(|x| {
                let trap = |f: &str| ev.parts[*i].features.iter().any(|r| r.name == f && r.summary.starts_with("nut trap"));
                !(matches!(x.kind, Kind::Ledge { reach } if reach < s.max_bridge) && x.face.ends_with(".roof") && trap(crate::value::split_copy(x.face.split('.').next().unwrap_or("")).0))
            });
            let long = pick(&|k| matches!(k, Kind::Bridge { .. }));
            let holes = pick(&|k| matches!(k, Kind::Hole { .. }));
            let list = |v: &[&analyse::Issue]| v.iter().take(3).map(|i| issue_text(i, &s)).collect::<Vec<_>>().join("; ") + &if v.len() > 3 { format!("; and {} more", v.len() - 3) } else { String::new() };
            // (A scrap a cut left behind is told of as that, W0511: nobody holds it up with a post.)
            let scrap = ev.diags.iter().any(|d| d.code == "W0511" && d.message.contains("` cuts `") && d.path.as_deref().is_some_and(|q| q.split('.').next() == Some(pp.part.as_str())));
            if !islands.is_empty() && !scrap {
                diags.push(
                    Diag::warning("W0750", format!("`{}` lying on its {} side has {} that {} in mid-air and {} without support: {}", pp.part, pp.side, if islands.len() == 1 { "an island".to_string() } else { format!("{} islands", islands.len()) }, if islands.len() == 1 { "starts" } else { "start" }, if islands.len() == 1 { "fails" } else { "fail" }, list(&islands)), span)
                        .path(pp.part.clone())
                        .fix(fix_for(pp, &if islands.iter().all(|x| x.area < 5.0) && ev.diags.iter().any(|d| d.code == "W0603" && d.path.as_deref().is_some_and(|q| q.split('.').next() == Some(pp.part.as_str()))) {
                            // (What is left of a wall where letters run off it.)
                            "it is most likely what the lettering that runs off its face leaves (W0603): put that right first".to_string()
                        } else if let Some((f, cut)) = islands.iter().find_map(|x| pokes_into(&ev.parts[*i], x)) {
                            format!("`{f}` was added after `{cut}` was cut, so what of it reaches into that hollow hangs there: write `{f}` above `{cut}`, and the cut takes it off (or start it further out)")
                        } else {
                            let mut taken: Vec<String> = ev.parts[*i].features.iter().map(|f| f.name.clone()).collect();
                            let posts: Vec<String> = islands.iter().take(3).filter_map(|x| fixes::island_post(ev, *i, pp, x, &s, &mut taken)).collect();
                            if posts.len() == islands.len().min(3) && !posts.is_empty() {
                                let first = "start the feature itself further in or lower, so that it grows out of the wall or floor (an arm whose low corner stands just outside a wall: its end a mm or two further into it)";
                                // (A corner of a mm or two is seldom worth a post.)
                                if islands.iter().all(|x| x.area < 5.0) {
                                    format!("{first}; or hold it up from below: {} as the part's last line (built and checked: it prints; it stays on the part, so not where something else goes)", posts.iter().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", "))
                                } else { format!("hold {} up with a post from below: {} as the part's last line{} (built and checked: it prints; it stays on the part, so not where something else goes); or, where a post would show, start the feature itself lower or further in, so it grows out of the wall or floor", if posts.len() == 1 { "it" } else { "them" }, posts.iter().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", "), if posts.len() == 1 { "" } else { "s" }) }
                            } else {
                                "join it to the part below (a rib or post under it), or give it a 45 degree slope down to a wall".to_string()
                            }
                        })),
                );
            }
            if !over.is_empty() {
                let area: f64 = over.iter().map(|x| x.area).sum();
                // Ledges: a 45 degree brace under each, as a line that was built and checked.
                let mut taken: Vec<String> = ev.parts[*i].features.iter().map(|f| f.name.clone()).collect();
                let braces: Vec<String> = over.iter().take(if kept("W0751", &pp.part) { 0 } else { 3 }).filter_map(|x| brace(ev, *i, pp, x, &s, &mut taken).or_else(|| fixes::rib_brace(ev, *i, pp, x, &s, &mut taken))).collect();
                // A round underside that lies on the bed: there is no edge to chamfer.
                let rests = over.iter().all(|x| matches!(x.kind, Kind::Overhang { .. })) && a.foot < 0.25 * area && over.iter().any(|x| x.height < 1.0);
                let pokes = pokes_out(&ev.parts[*i], pp, &over);
                let own = if pokes.is_some() { None } else { flat_of_its_own(&ev.parts[*i], pp) };
                let leans = own.is_some() || pokes.is_some();
                let shape = if let Some((f, by, face)) = &pokes {
                    format!("`{f}` sticks out {} mm past `{face}`, so the part stands on that alone: end `{f}` inside the part, level with that face or short of it (the round end of a stroke reaches half its width past its last point)", trim((by * 100.0).round() / 100.0))
                } else if let Some(f) = own {
                    format!("it is only modelled leaning: `{} print: {f} {{` lays that flat face on the bed, where it needs no support", pp.opening)
                } else if braces.is_empty() && rests {
                    format!("it lies on a round: cut a flat across its {} side, deep enough that the slope beside the flat is 45 degrees or steeper (0.15 of the round's diameter), which also gives it a foot on the bed", pp.side)
                } else if braces.is_empty() && over.iter().all(|x| matches!(x.kind, Kind::Overhang { deg } if deg > 70.0) && x.height < 0.3)
                    && let Some(f) = over.iter().map(|x| x.face.split('.').next().unwrap_or("")).find(|n| ev.parts[*i].features.iter().any(|f| f.name == *n && f.summary.starts_with("fillet")))
                {
                    format!("`{f}` rounds an edge that lies on the bed: leave that edge out of it, or give it a `chamfer` in its place")
                } else if braces.is_empty() && over.iter().all(|x| matches!(x.kind, Kind::Overhang { deg } if deg > 70.0) && x.height < 0.3 && x.face.contains(".round(")) {
                    // A rounded corner of an outline or a stroke, not a bar lying down.
                    "it is a corner's `r:` that starts out level on the bed: write a 45 degree slope there, two sharp points where the round one is, or leave that point's `r:` out".to_string()
                } else if braces.is_empty() && over.iter().all(|x| matches!(x.kind, Kind::Overhang { deg } if deg > 70.0) && x.height < 0.3) {
                    // (A round bar of a part that stands well enough on the rest of it.)
                    format!("it is a round lying on the bed: sink it, or cut a flat across its {} side, by 0.15 of its diameter: from there its sides climb at 45 degrees or steeper", pp.side)
                } else if braces.is_empty() && over.iter().all(|x| x.face.contains(".flank(")) {
                    "it is a thread too coarse to print in the air: a finer pitch (4 mm or less), or stand the part so that the thread's axis is upright".to_string()
                } else if braces.is_empty() && over.iter().all(|x| matches!(x.kind, Kind::Overhang { .. }) && {
                    let feat = crate::value::split_copy(x.face.split('.').next().unwrap_or("")).0.to_string();
                    ev.parts[*i].features.iter().any(|f| f.name == feat && ev.parts[*i].cuts.contains(&feat) && (f.summary.starts_with("hole") || f.summary.starts_with("cylinder")))
                }) {
                    "bore these holes level (along the bed), where a small round hole prints without support, or make them teardrops; a slanting round hole hangs over at its upper side".to_string()
                } else if braces.is_empty() && over.iter().all(|x| matches!(x.kind, Kind::Overhang { .. }) && x.face.contains(".round(")) {
                    // The rounded bend or corner of an outline or a stroke: it has no edge below it.
                    "it is a rounded corner, which starts out level: put a slope at 45 degrees in its place, two sharp corners (points without `r:`) where the round one is, or turn the part so that the outline lies flat (a `stroke`'s bend is `r:` plus half its width round on the outside, and sharp without `r:`)".to_string()
                } else if braces.is_empty() && over.iter().any(|x| matches!(x.kind, Kind::Ledge { .. })) && over.iter().all(|x| x.face.ends_with(".start") || x.face.ends_with(".end")) {
                    "a round or a cut stops there and leaves a corner standing out over it: round those upright edges before the features that cross them are added, or let the round run the whole height".to_string()
                } else if braces.is_empty() && over.iter().all(|x| matches!(x.kind, Kind::Overhang { .. }) && (x.face.contains(".side(") || x.face.contains(".corner(")) && ev.parts[*i].cuts.iter().any(|c| c == crate::value::split_copy(x.face.split('.').next().unwrap_or("")).0)) {
                    "it is the upper side of a cutout: let that side climb at 45 degrees or steeper (the outline taller and narrower, turned nearer to upright, or running up to a point); a small one, a few mm across, bridges as it is".to_string()
                } else if braces.is_empty() && over.iter().all(|x| {
                    let feat = crate::value::split_copy(x.face.split('.').next().unwrap_or("")).0;
                    ev.parts[*i].features.iter().any(|f| f.name == feat && f.summary.starts_with("chamfer"))
                }) {
                    "it is the bevel itself, cut where the wall above it already leans out: leave that edge out of the chamfer, or make the wall above upright there".to_string()
                } else if braces.is_empty() && over.iter().all(|x| {
                    let feat = crate::value::split_copy(x.face.split('.').next().unwrap_or("")).0;
                    matches!(x.kind, Kind::Overhang { .. }) && ev.parts[*i].features.iter().any(|f| f.name == feat && ["revolve", "loft"].iter().any(|k| f.summary.starts_with(k)))
                }) {
                    // A wall drawn by its outline: there is no edge under it to chamfer.
                    "it is a wall that goes sideways faster than it climbs there (outward on the outside, inward on an inside): between those two points of its outline let it climb at least as far as it goes sideways, by raising the upper one or bringing them nearer to one line".to_string()
                } else if braces.is_empty() {
                    // (That it needs a slope of 45 degrees there is what the warning says.)
                    String::new()
                } else {
                    let them = if braces.len() == 1 { "it" } else { "them" };
                    // A brace may be two lines (a rib each side of a T's stem).
                    let lines = if braces.len() == 1 && !braces[0].contains("`, `") { "line" } else { "lines" };
                    format!("brace {them} with a 45 degree slope down to the wall: {} as the part's last {lines} (built and checked: the slope prints without support)", braces.iter().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", "))
                };
                let mut d = Diag::warning("W0751", format!("`{}` lying on its {} side needs support under {} mm²: {}", pp.part, pp.side, r1(area), list(&over)), span).path(pp.part.clone());
                d.fix = Some(if leans { shape } else { fix_for(pp, &shape) }).filter(|f| !f.is_empty());
                diags.push(d);
            }
            if !long.is_empty() {
                // A bridge over a slot a sliding part runs along: narrowing it or a rib across it
                // would stop the part, so those get their own advice.
                // A loop's closing lines (`pin slide +x … on platform`) are joints too.
                let joints: Vec<crate::motion::Joint> = model.joints.iter().chain(model.loop_joints.iter()).cloned().collect();
                let (slots, plain): (Vec<&analyse::Issue>, Vec<&analyse::Issue>) = long.iter().partition(|x| slid_through(ev, *i, x, &joints, meshes).is_some());
                let mut said: Vec<String> = slots.iter().take(3).map(|x| slot_bridge_fix(ev, *i, pp, x, &joints, meshes, &s)).collect();
                if !plain.is_empty() {
                    let mut taken: Vec<String> = ev.parts[*i].features.iter().map(|f| f.name.clone()).collect();
                    let rest = if slots.is_empty() { "" } else { "for the other bridges: " };
                    // (The round end of a hole, or a recess a mm or two deep: a rib would fill what
                    // the hole is for.)
                    let ends: Vec<Option<String>> = plain.iter().take(3).map(|x| fixes::cone_end(ev, *i, pp, x, &s, &mut taken).or_else(|| fixes::sloped_ledge(ev, *i, pp, x, &s, &mut taken))).collect();
                    let done = ends.iter().all(Option::is_some);
                    let ribs: Vec<String> = if done { Vec::new() } else { plain.iter().take(3).filter_map(|x| if fixes::round_end(&ev.parts[*i], x) { None } else { fixes::bridge_ribs(ev, *i, pp, x, &s, &mut taken) }).collect() };
                    // (The way it is that wide: making it lower does not help.)
                    let narrow = |over: &[&analyse::Issue]| {
                        let way = |x: &analyse::Issue| {
                            let Kind::Bridge { span, .. } = x.kind else { return None };
                            let along: Vec<&str> = ["x", "y", "z"].into_iter().enumerate().filter(|(k, _)| (x.hi[*k] - x.lo[*k] - span).abs() < 0.1).map(|(_, n)| n).collect();
                            (along.len() == 1).then(|| along[0])
                        };
                        match over.first().and_then(|x| way(x)).filter(|w| over.iter().all(|x| way(x) == Some(*w))) {
                            Some(w) => format!("narrow the opening in {w}"),
                            None => "narrow the opening".to_string(),
                        }
                    };
                    said.push(if done {
                        format!("{rest}let it close at 45 degrees and not flat: {} as the part's last line{} (built and checked: it prints)", ends.iter().flatten().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", "), if ends.len() == 1 { "" } else { "s" })
                    } else if ribs.len() == plain.len().min(3) && !ribs.is_empty() {
                        format!("{rest}{} to {} mm or less, or split the span with ribs under it: {} as the part's last line{} (built and checked: the shorter bridges hold)", narrow(&plain), trim(s.max_bridge), ribs.iter().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", "), if ribs.len() == 1 { "" } else { "s" })
                    } else {
                        format!("{rest}{} to {} mm or less, or close it with a slope of 45 degrees and not flat (a cone at the end of a round hole, a chamfer at the edge of a shallow recess), or add a rib across it", narrow(&plain), trim(s.max_bridge))
                    });
                }
                diags.push(
                    Diag::warning("W0752", format!("`{}` lying on its {} side bridges too far: {}", pp.part, pp.side, list(&long)), span)
                        .path(pp.part.clone())
                        .fix(fix_for(pp, &said.join("; "))),
                );
            }
            if !holes.is_empty() {
                diags.push(
                    Diag::warning("W0753", format!("`{}` lying on its {} side has round holes lying level that are too big to bridge: {}", pp.part, pp.side, list(&holes)), span)
                        .path(pp.part.clone())
                        .fix(fix_for(pp, &{
                            let drops: Vec<String> = holes.iter().filter_map(|x| fixes::teardrop(ev, *i, x)).collect();
                            if drops.len() == holes.len() {
                                let mut names = drops.clone();
                                names.dedup();
                                format!("give {} a 45 degree point on top: add `print: teardrop` inside the brackets of {} (no support under its roof), or turn the part so the hole stands upright", if names.len() == 1 { "the hole" } else { "the holes" }, names.iter().map(|n| format!("`{n} = cut hole(…, print: teardrop)`")).collect::<Vec<_>>().join(", "))
                            } else {
                                format!("turn the part so the hole stands upright, make it {} mm or less, or cut it as `hole(d: …, print: teardrop)` in place of a cylinder, which gives it a 45 degree point on top that needs no support (a shaft still turns in it: the round part keeps its size); an outline with rounded top corners takes a gable of 45 degree slopes in their place, its peak sharp or rounded to {} mm or less", trim(s.max_hole), trim(s.max_hole / 2.0))
                            }
                        })),
                );
            }
            // A small foot for its height: it comes off the bed part way up.
            if small_foot(a) {
                let wide = pp.sides.iter().filter(|x| x.3 && x.0 != pp.side && !pp.small_feet.contains(&x.0) && (pp.along.is_empty() || pp.along.contains(&x.0))).filter_map(|x| analysis(&ev.parts[*i], &x.0, None).map(|b| (x.0.clone(), b.foot, b.support))).filter(|b| b.1 >= 3.0 * a.foot.max(1.0) && b.2 <= a.support + 20.0)
                    // On a tie the side earlier in `SIDES` (as modelled first): `max_by` keeps the last.
                    .collect::<Vec<_>>().into_iter().rev().max_by(|x, y| x.1.total_cmp(&y.1));
                // (The side its overhangs are told to turn it to, where that has the foot: one answer to both.)
                let wide = better_side(pp).and_then(|b| analysis(&ev.parts[*i], &b.0, None).map(|a| (b.0, a.foot, a.support))).filter(|b| b.1 >= 3.0 * a.foot.max(1.0)).or(wide);
                let fix = match wide {
                    Some((side, c, _)) => format!("print it on its {side} side, `{} print: {side} {{` ({} mm² on the bed), or widen its foot; a brim in the slicer also helps", pp.opening, r1(c)),
                    None => format!("widen its foot (a flange or a flat on the bottom); or print it with a brim, and write that down: `accept W0754 {} \"printed with a brim\"`", pp.part),
                };
                // (A stub left standing out by mistake is all that touches: say which.)
                let on = match &a.contact_faces[..] {
                    [] => String::new(),
                    [f] => format!(" (`{f}` alone touches it)"),
                    f if f.len() <= 3 => format!(" (only {} touch it)", f.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ")),
                    _ => String::new(),
                };
                diags.push(
                    // (A flat foot's own area, as its note has it: a chamfer's first layer beside it is little.)
                    Diag::warning("W0754", format!("`{}` lying on its {} side stands {} mm tall on {} mm² of bed{on}: too small a foot to stay stuck down", pp.part, pp.side, r1(a.size[2]), r1(if a.contact > 0.8 * a.foot { a.contact } else { a.foot })), span)
                        .path(pp.part.clone())
                        .fix(fix),
                );
            }
        }
        diags.extend(elephant_foot(ev, *i, pp, meshes, span, &p, strict, &mut tight, &model.loads, file.items.iter().find_map(|it| if let Item::Part(q) = it && q.name.name == pp.part { Some(q) } else { None })));
        // Fit holes in a part whose side is picked were sized lying as modelled: where the
        // picked side turns a hole from upright to level (or back), it prints the wrong size.
        if pp.how == How::Auto && pp.side != "-z" {
            let pm = &ev.parts[*i];
            let up = pp.rot().up();
            for f in pm.features.iter().filter(|f| f.summary.contains(" fit on a d")) {
                let Some(axis) = pm.feats.iter().find(|x| x.name == f.name).and_then(|x| x.instances.first()).map(|x| x.frame.z) else { continue };
                let (was, now) = (axis.dot(Vec3::Z).abs() >= 0.9, axis.dot(up).abs() >= 0.9);
                if was != now {
                    let word = |u: bool| if u { "upright" } else { "lying level" };
                    diags.push(
                        Diag::warning("W0757", format!("fit hole `{}.{}` was sized {} (as modelled), but `print: auto` lays `{}` on its {} side, where it prints {}: it comes out the wrong size", pm.name, f.name, word(was), pm.name, pp.side, word(now)), span)
                            .path(format!("{}.{}", pm.name, f.name))
                            .fix(format!("write the side it picked, `{} print: {} {{`, so the hole is sized for the way it prints", pp.opening, pp.side)),
                    );
                }
            }
            // Teardrop and diamond holes were pointed up (+z) as modelled: where the picked
            // side turns which way is up across a hole, its point is no longer on top.
            for f in pm.features.iter().filter(|f| [" print teardrop", " print diamond", " print auto"].iter().any(|k| f.summary.contains(k))) {
                let Some(axis) = pm.feats.iter().find(|x| x.name == f.name).and_then(|x| x.instances.first()).map(|x| x.frame.z) else { continue };
                let across = |u: Vec3| u - axis * axis.dot(u);
                let (was, now) = (across(Vec3::Z), across(up));
                // Lying within 45 degrees of level: the part of `up` across it is the larger.
                let lying = |p: Vec3| p.length() > std::f64::consts::FRAC_1_SQRT_2;
                let turned = match (lying(was), lying(now)) {
                    (true, true) => was.normalized().dot(now.normalized()) < 0.98,
                    (a, b) => a != b,
                };
                if turned {
                    diags.push(
                        Diag::warning("W0758", format!("hole `{}.{}` was pointed for printing as modelled (+z up), but `print: auto` lays `{}` on its {} side: as it prints its point is not on top", pm.name, f.name, pm.name, pp.side), span)
                            .path(format!("{}.{}", pm.name, f.name))
                            .fix(format!("write the side it picked, `{} print: {} {{`, so the hole is pointed up as it prints", pp.opening, pp.side)),
                    );
                }
            }
        }
    }
    one_for_all_feet(&mut diags, tight, p.layer.max(0.1) / 2.0 + 0.1);
    ev.diags.extend(diags);
    // Mass and filament, all parts in one note.
    let mut lines = Vec::new();
    let mut by_mat: Vec<(String, f64, f64)> = Vec::new();
    for (i, pp) in &prints {
        let Some(e) = pp.estimate else { continue };
        let own = own_inside(&ev.parts[*i]);
        let name = crate::material::lookup(&pp.material).map_or(pp.material.clone(), |m| m.name.to_string());
        lines.push(format!("`{}` {name}{own} {} g solid, about {} g printed, {} m of filament", pp.part, r1(e.solid), r1(e.printed), trim((e.length * 100.0).round() / 100.0)));
        match by_mat.iter_mut().find(|x| x.0 == name) {
            Some(x) => {
                x.1 += e.printed;
                x.2 += e.length;
            }
            None => by_mat.push((name, e.printed, e.length)),
        }
    }
    if !lines.is_empty() {
        let r = recipe(&p);
        let n = lines.len();
        lines.truncate(8);
        let more = if n > 8 { format!("; and {} more", n - 8) } else { String::new() };
        let total = if n > 1 { format!("; in all {}", by_mat.iter().map(|(m, g, l)| format!("{m} {} g, {} m", r1(*g), trim((l * 100.0).round() / 100.0))).collect::<Vec<_>>().join(", ")) } else { String::new() };
        // (Where every part says its own, the printer's says nothing of them.)
        let all_own = prints.iter().filter(|(_, pp)| pp.estimate.is_some()).all(|(i, _)| ev.parts[*i].infill.is_some() && ev.parts[*i].walls.is_some());
        let made = if all_own {
            format!("{} top and bottom layers, {} mm filament", trim(r.skins), trim(r.filament))
        } else if r.infill > 0.999 {
            format!("printed solid, {} mm filament: `printer {{ infill: 20, walls: 3 }}` for a sparse inside", trim(r.filament))
        } else {
            format!("printed with {} walls, {} top and bottom layers and {}% infill, {} mm filament: `printer {{ infill: 20, walls: 3 }}` to change", trim(r.walls), trim(r.skins), trim(r.infill * 100.0), trim(r.filament))
        };
        model.notes.push(crate::Note::new("N0602", format!("material: {}{more}{total} ({made}; no print time, that needs a slicer)", lines.join("; "))));
    }
    // Plates, when they take more than one.
    let (at, mut pps): (Vec<usize>, Vec<PartPrint>) = prints.into_iter().unzip();
    join(&mut pps, &model.in_place);
    let sets = sets(&pps.iter().map(Some).collect::<Vec<_>>());
    let outlines: Vec<Vec<[f64; 2]>> = sets
        .iter()
        .map(|set| {
            layout::outline(set.iter().flat_map(|&k| {
                let (x, r) = (&pps[k], pps[k].rot());
                match meshes.get(at[k]).and_then(|m| m.as_ref()) {
                    Some(m) => m.positions.iter().map(|v| r.apply(*v)).map(|v| [v.x, v.y]).collect::<Vec<_>>(),
                    None => vec![[0.0, 0.0], [x.analysis.size[0], 0.0], [0.0, x.analysis.size[1]], [x.analysis.size[0], x.analysis.size[1]]],
                }
            }))
        })
        .collect();
    let spots = layout::pack(&outlines, [p.bed[0], p.bed[1]]);
    let plates = spots.iter().map(|s| s.plate + 1).max().unwrap_or(0);
    if plates > 1 {
        let each: Vec<String> = (0..plates).map(|k| format!("plate {}: {}", k + 1, spots.iter().filter(|s| s.plate == k).map(|s| sets[s.item].iter().map(|&i| format!("`{}`", pps[i].part)).collect::<Vec<_>>().join(" with ")).collect::<Vec<_>>().join(", "))).collect();
        model.notes.push(crate::Note::new("N0603", format!("plates: the parts take {plates} plates of the {} bed, each in its print pose ({}); export writes one 3MF per plate", p.bed_text(), each.join("; "))));
    }
    model.prints = pps;
    recheck(ev, file, model);
}

/// Which of the parts print together, already assembled: each says the first of its set, and lies
/// as that one does.
fn join(pps: &mut [PartPrint], pairs: &[(String, String)]) {
    let mut first: Vec<usize> = (0..pps.len()).collect();
    let find = |n: &str| pps.iter().position(|p| p.part == n);
    for (a, b) in pairs.iter().filter_map(|(a, b)| Some((find(a)?, find(b)?))) {
        let (x, y) = (first[a].min(first[b]), first[a].max(first[b]));
        first.iter_mut().filter(|f| **f == y).for_each(|f| *f = x);
    }
    for i in 0..pps.len() {
        let k = first[i];
        if first.iter().filter(|f| **f == k).count() > 1 {
            (pps[i].together, pps[i].lay) = (Some(pps[k].part.clone()), pps[k].lay.clone());
        }
    }
}

/// The parts to lay on the bed in sets: those that print together as one, the others alone.
pub fn sets(pps: &[Option<&PartPrint>]) -> Vec<Vec<usize>> {
    let lead = |i: usize| pps[i].and_then(|p| p.together.as_deref());
    let mut out: Vec<Vec<usize>> = Vec::new();
    for i in 0..pps.len() {
        match out.iter_mut().find(|s| lead(i).is_some() && lead(s[0]) == lead(i)) {
            Some(s) => s.push(i),
            None => out.push(vec![i]),
        }
    }
    out
}

/// A slot (the cut whose roof `issue` is) that a slide joint runs another part along: a pin
/// carried through a slot, or the part with the slot carried along a fixed rail or rod through
/// it. The cut feature, the part that runs in the slot, and the part the joint moves. The other
/// part's box, swept over the joint's travel relative to this one, passes through the cut's.
fn slid_through(ev: &Ev, i: usize, issue: &analyse::Issue, joints: &[crate::motion::Joint], meshes: &[Option<Mesh>]) -> Option<(String, String, String)> {
    let feature = issue.face.split(['.', '[']).next()?;
    let pm = &ev.parts[i];
    let f = pm.features.iter().find(|f| f.name == feature)?;
    let (lo, hi) = f.extent?;
    for j in joints.iter().filter(|j| j.kind == crate::motion::JointKind::Slide) {
        // What the joint moves: its part, what it carries, and what is jointed on those.
        let mut moving: Vec<&str> = std::iter::once(j.part.as_str()).chain(j.carries.iter().map(|c| c.as_str())).collect();
        loop {
            let more: Vec<&str> = joints.iter().filter(|x| x.parent.as_deref().is_some_and(|p| moving.contains(&p))).flat_map(|x| std::iter::once(x.part.as_str()).chain(x.carries.iter().map(|c| c.as_str()))).filter(|n| !moving.contains(n)).collect();
            if more.is_empty() {
                break;
            }
            moving.extend(more);
        }
        // Seen from this part, the others travel the other way when it is the one moved.
        let moved = moving.contains(&pm.name.as_str());
        let (r0, r1) = if moved { (-j.range.1, -j.range.0) } else { j.range };
        for (k, other) in ev.parts.iter().enumerate() {
            if k == i || moving.contains(&other.name.as_str()) == moved {
                continue;
            }
            let Some(m) = meshes.get(k).and_then(|m| m.as_ref()) else { continue };
            let Some(first) = m.positions.first() else { continue };
            let (clo, chi) = m.positions.iter().fold((*first, *first), |(a, b), p| (a.min(*p), b.max(*p)));
            let ends = [j.axis * r0, j.axis * r1];
            let (slo, shi) = (clo + ends[0].min(ends[1]), chi + ends[0].max(ends[1]));
            // (Across the travel it fills the opening at least one way: a rod that only passes
            // through a wide one does not run in it.)
            let fills = (0..3).any(|a| j.axis[a].abs() < 0.5 && clo[a] < lo[a] + 3.0 && chi[a] > hi[a] - 3.0);
            if fills && (0..3).all(|a| slo[a] < hi[a] - 0.05 && lo[a] + 0.05 < shi[a]) && (0..3).all(|a| clo[a] < hi[a] + 0.5 && lo[a] - 0.5 < chi[a]) {
                return Some((feature.to_string(), other.name.clone(), j.part.clone()));
            }
        }
    }
    None
}

/// What to do about a bridge over a slot a part slides along: keep the slot and print it so
/// its roof is not a bridge (a side where the slot stands upright, or its wall as a part of
/// its own lying that way), or give it a pointed roof; never narrow it or rib it.
#[allow(clippy::too_many_arguments)]
fn slot_bridge_fix(ev: &Ev, i: usize, pp: &PartPrint, issue: &analyse::Issue, joints: &[crate::motion::Joint], meshes: &[Option<Mesh>], s: &Settings) -> String {
    let Some((feature, carried, mover)) = slid_through(ev, i, issue, joints, meshes) else { return String::new() };
    let pm = &ev.parts[i];
    let span = if let Kind::Bridge { span } = issue.kind { span } else { 0.0 };
    // The sides the part could lie on where this roof is no bridge (and that need no more
    // support, and keep it stuck down), least support first.
    let gone = |side: &str| analysis(pm, side, None).filter(|a| !a.issues.iter().any(|x| x.face == issue.face && matches!(x.kind, Kind::Bridge { .. }))).map(|a| a.support);
    let side = SIDES.iter().filter(|x| **x != pp.side && !pp.small_feet.iter().any(|f| f == **x)).filter_map(|x| gone(x).map(|sup| (*x, sup))).filter(|x| x.1 <= pp.analysis.support + 1e-6).min_by(|a, b| a.1.total_cmp(&b.1));
    let turn = match side {
        // Said already by the fix's start.
        Some((x, _)) if better_side(pp).is_some_and(|b| b.0 == x) => format!("print the part on its {x} side as above, where `{feature}` stands upright; or "),
        Some((x, sup)) => format!("print the part on its {x} side, where `{feature}` stands upright (`{} print: {x} {{`, {} mm² of support there); or ", pp.opening, r1(sup)),
        None => String::new(),
    };
    // The wall the slot is cut in, and the side that stands the slot upright through it.
    let (ilo, ihi) = (issue.lo, issue.hi);
    let wall = pm.features.iter().find(|f| f.name != feature && !f.summary.starts_with("cut") && !f.summary.contains(" cut ") && f.extent.is_some_and(|(lo, hi)| (0..3).all(|k| lo[k] <= ihi[k] + 0.5 && ilo[k] <= hi[k] + 0.5))).map(|f| f.name.clone());
    let through = pm.feats.iter().find(|x| x.name == feature).and_then(|x| x.instances.first()).map(|x| x.frame.z);
    // Not where the wall is the part's own first shape (the part itself, so turning it is the
    // split), or where the slot already stands upright through it lying as it does.
    let base = pm.features.first().map(|f| f.name.clone());
    let split = match (wall, through) {
        (Some(w), _) if Some(&w) == base.as_ref() => String::new(),
        (Some(_), Some(z)) if { let k = (0..3).max_by(|a, b| z[*a].abs().total_cmp(&z[*b].abs())).unwrap_or(2); pp.side.ends_with(["x", "y", "z"][k]) } => String::new(),
        (Some(w), Some(z)) => {
            let k = (0..3).max_by(|a, b| z[*a].abs().total_cmp(&z[*b].abs())).unwrap_or(2);
            let side = format!("-{}", ["x", "y", "z"][k]);
            format!("split `{w}` (with `{feature}`) into a part of its own lying on its {side} side, so `{feature}` is a vertical through-cut (`{} print: {side} {{ … }}`, and `{}_{w} with {}` in the assembly); or ", pp.opening.replacen(&pm.name, &format!("{}_{w}", pm.name), 1), pm.name, pm.name)
        }
        _ => "split the wall it is cut in into a part of its own lying so the slot is a vertical through-cut; or ".to_string(),
    };
    format!(
        "`{feature}` is the slot `{carried}` {} (its slide joint), so narrowing it or a rib across it would stop it: keep the slot and {turn}{split}give its roof a 45 degree point, which over {} mm rises {} mm; else support it in the slicer and clear the slot out for `{carried}` (the material spans {} mm)",
        if mover == pm.name || mover != carried { format!("runs along as `{mover}` slides") } else { "slides along".to_string() },
        r1(span),
        r1(span / 2.0),
        trim(s.max_bridge)
    )
}

/// The edges of a body's bed outline lying `rot` where the face beside rises steeply: its
/// normal's height under `steep` (0.5: steeper than 60 degrees, a sharp edge; 0.8: a 45 degree
/// chamfer too, whose bed edge still flares, only further in). Each as (end, end, the bed face,
/// the feature of the face beside).
fn sharp_bed_edges(body: &ploceus_kernel::Body, m: &Mesh, rot: Rot, steep: f64) -> Vec<BedEdge> {
    let q: Vec<Vec3> = m.positions.iter().map(|&x| rot.apply(x)).collect();
    let bed = q.iter().map(|v| v.z).fold(f64::MAX, f64::min);
    let on_bed = |t: &[u32; 3]| t.iter().all(|&v| q[v as usize].z < bed + 1e-3);
    let normal = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|v| q[v as usize]);
        (b - a).cross(c - a).try_normalized().unwrap_or_default()
    };
    let mut edge_tri: HashMap<(u32, u32), usize> = HashMap::new();
    for (k, t) in m.triangles.iter().enumerate() {
        for e in 0..3 {
            edge_tri.insert((t[e], t[(e + 1) % 3]), k);
        }
    }
    let mut sharp = Vec::new();
    for (k, t) in m.triangles.iter().enumerate() {
        if !on_bed(t) || normal(t).z > -0.999 {
            continue;
        }
        for e in 0..3 {
            let (a, b) = (t[e], t[(e + 1) % 3]);
            let Some(&o) = edge_tri.get(&(b, a)) else { continue };
            let to = &m.triangles[o];
            if on_bed(to) && normal(to).z < -0.999 {
                continue;
            }
            let rise = normal(to).z.abs();
            if rise < steep {
                let fa = &body.faces[m.tri_face[k].ix()].tag;
                let fb = &body.faces[m.tri_face[o].ix()].tag;
                sharp.push((m.positions[a as usize], m.positions[b as usize], fa.to_string(), fb.feature.clone(), rise));
            }
        }
    }
    sharp
}

/// A mesh edge where the bed face ends: its ends, the bed face, the feature beside it, and how
/// level the face beside it is (0: a wall).
type BedEdge = (Vec3, Vec3, String, String, f64);

/// The bed edges W0755 measures from: the face beside rises steeper than about 37 degrees (a
/// wall, or a chamfer, which moves the edge in but leaves it flaring).
const FLARES: f64 = 0.8;

/// One sharp bed edge with another part close beside it (W0755).
#[derive(Clone, Debug)]
struct FootHit {
    /// The bed face, as an edge selector takes it (`seat.side(-x)`, no `[n]`).
    face: String,
    /// The feature whose side meets the bed face there.
    feat: String,
    /// The gap to the other part (mm), the nearest point on the edge, and which part.
    d: f64,
    pt: Vec3,
    j: usize,
}

/// The sharp bed edges with another part (one of `trees`) closer beside them than `reach`, the
/// nearest point for each bed face and feature beside it, in the order first met.
fn foot_hits(sharp: &[BedEdge], trees: &[(usize, std::sync::Arc<crate::KeptTree>)], reach: f64, up: Vec3, skip: &[String]) -> Vec<FootHit> {
    let mut out: Vec<FootHit> = Vec::new();
    for (a, b, face, feat, _) in sharp {
        if skip.contains(feat) {
            continue;
        }
        let name = face.split('[').next().unwrap_or(face);
        let len = (*b - *a).length();
        let n = ((len / 1.0).ceil() as usize).clamp(1, 50);
        for (j, tree) in trees {
            for s in 0..=n {
                let pt = *a + (*b - *a) * (s as f64 / n as f64);
                let Some((d, qn, _)) = tree.nearest_tri(pt, reach) else { continue };
                let dv = qn - pt;
                let side = (dv - up * dv.dot(up)).length();
                if !(side > 0.7 * d.max(1e-9) && d > 1e-4) {
                    continue;
                }
                // Beside the edge, not just under it: a fan lying flat on the face that was on
                // the bed does not bind on its rim.
                // (What it stands on ends level with the edge, however near its rim is.)
                if tree.nearest_tri(pt + up * 0.25, d + 0.15).is_none_or(|(_, q, _)| (q - pt).dot(up) < 0.02) {
                    continue;
                }
                match out.iter_mut().find(|h| h.face == name && h.feat == *feat) {
                    Some(h) if d < h.d - 1e-9 => {
                        h.d = d;
                        h.pt = pt;
                        h.j = *j;
                    }
                    Some(_) => {}
                    None => out.push(FootHit { face: name.to_string(), feat: feat.clone(), d, pt, j: *j }),
                }
            }
        }
    }
    out
}

/// How a chamfered copy of a part does for W0755 on bed face(s) `faces`.
enum Judged {
    /// No sharp edge binds on a neighbour any more, and it needs no more support.
    Clears,
    /// Its side is picked (`print: auto`), and the chamfer turned it onto another side where
    /// these edges bind.
    Turned(Vec<FootHit>),
    No,
}

/// Judge a chamfered copy (`body`) of part `pp`: lying as before (or, for `print: auto`, on the
/// side picked again for the copy), its support, islands and binding edges.
fn judge(pm: &PartModel, pp: &PartPrint, body: &ploceus_kernel::Body, trees: &[(usize, std::sync::Arc<crate::KeptTree>)], reach: f64, faces: &[String], before: &[FootHit], loads: &[LoadCase]) -> Judged {
    let p = crate::printer::current();
    let s = settings(&p, &pp.material);
    let prep = Prepared::new(body, ploceus_kernel::tessellate(body, &MESH));
    let (side, a) = if pp.how == How::Auto {
        let ps = paths(&pp.part, loads);
        let bias = |x: &(&str, Analysis)| score(&x.1, &ps, &p.bed) - if x.0 == "-z" { 5.0 } else { 0.0 };
        // Only the sides that came close for the part as it was: a chamfer this small moves
        // a side's cost by its contact and a little support, not more.
        let was: Vec<(&str, f64)> = SIDES.iter().filter_map(|x| analysis(pm, x, None).map(|a| (*x, bias(&(*x, a))))).collect();
        let best = was.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
        match was.iter().filter(|x| x.1 <= best + 20.0).map(|x| (x.0, analyse::analyse(&prep, x.0, &s))).min_by(|x, y| bias(x).total_cmp(&bias(y))) {
            Some(b) => (b.0.to_string(), b.1),
            None => return Judged::No,
        }
    } else {
        (pp.side.clone(), analyse::analyse(&prep, &pp.side, &s))
    };
    if a.support > pp.analysis.support + 1e-6 || a.islands > pp.analysis.islands {
        return Judged::No;
    }
    let rot = Rot::for_side(&side);
    let after = foot_hits(&sharp_bed_edges(body, &prep.mesh, rot, FLARES), trees, reach, rot.up(), &[]);
    if after.is_empty() {
        return Judged::Clears;
    }
    if side != pp.side {
        return Judged::Turned(after);
    }
    // Other bed faces may still bind (their own warnings): none new, none on these faces.
    let new = after.iter().any(|h| !before.iter().any(|b| b.face == h.face && b.feat == h.feat));
    if !new && !after.iter().any(|h| faces.contains(&h.face)) { Judged::Clears } else { Judged::No }
}

/// A feature line parsed as part `part`'s.
fn feature_line(part: &str, line: &str) -> Option<ploceus_lang::ast::Feature> {
    let (f, d) = ploceus_lang::parser::parse(&format!("part {part} material PLA {{\n  {line}\n}}\n"));
    if !d.is_empty() {
        return None;
    }
    f.items.iter().find_map(|it| if let Item::Part(q) = it { q.features.first().cloned() } else { None })
}

/// What the search for a chamfer that clears W0755 found.
enum Foot {
    /// The line, and whether it replaces the line of that name (an earlier chamfer).
    Line(String, bool),
    /// An earlier chamfer made bigger (the line in its place, and its size as written): its
    /// own bed edge is left too close.
    Bigger(String, String),
    /// Every candidate was tried and none clears it.
    None,
    /// So many were tried, and there are more.
    Late,
}

/// The first chamfer line that, built on a copy of part `i`, leaves no sharp edge of bed face
/// `face` binding on a neighbour, brings no new binding edge and needs no more support. Where
/// an earlier `x = chamfer edges(<this face>, …)` is there (a second chamfer on the face would
/// meet it at the corners), first that chamfer taking these edges too, in its place; then
/// `name = chamfer edges(<face>, <features>) <size>`, then all the face's edges, each at the
/// sizes. A part whose side is picked (`print: auto`) is picked again on the copy: where the
/// chamfer turns it onto a side whose edges bind, those edges are chamfered with it.
#[allow(clippy::too_many_arguments)]
fn foot_chamfer(ev: &mut Ev, i: usize, pp: &PartPrint, ast: Option<&ploceus_lang::ast::Part>, name: &str, face: &str, names: &[String], feats: &[String], sizes: &[f64], trees: &[(usize, std::sync::Arc<crate::KeptTree>)], reach: f64, before: &[FootHit], loads: &[LoadCase]) -> Foot {
    let list = |v: &[String]| if v.len() == 1 { v[0].clone() } else { format!("[{}]", v.join(", ")) };
    // Trials are a chamfer on a copy and a fresh mesh, a few tens of ms each: so many and no more.
    let mut left = 40;
    let mut late = || {
        left -= 1;
        left < 0
    };
    let flat = |t: String| t.replace(' ', "");
    // Chamfers already in the part: their bed edges are among `feats` where too small.
    let chamfers: Vec<String> = ast.map(|ast| ast.features.iter().filter(|f| matches!(&f.op, ploceus_lang::ast::FeatureOp::Dress { kind, .. } if kind.name == "chamfer")).map(|f| f.name.name.clone()).collect()).unwrap_or_default();
    let earlier = ast.and_then(|ast| {
        ast.features.iter().enumerate().find_map(|(idx, f)| {
            let ploceus_lang::ast::FeatureOp::Dress { kind, edges, size, .. } = &f.op else { return None };
            if kind.name != "chamfer" {
                return None;
            }
            let on_face = match &edges.kind {
                ExprKind::Call { callee, args } => crate::expr::render(callee) == "edges" && args.len() == 2 && flat(crate::expr::render(&args[0].value)) == flat(face.to_string()),
                _ => false,
            };
            let own = feats.contains(&f.name.name);
            if !on_face && !own {
                return None;
            }
            let pick = match &edges.kind {
                ExprKind::Call { args, .. } if on_face => {
                    let mut sel: Vec<String> = match &args[1].value.kind {
                        ExprKind::List(v) => v.iter().map(crate::expr::render).collect(),
                        _ => vec![crate::expr::render(&args[1].value)],
                    };
                    for x in feats {
                        if !sel.contains(x) && !chamfers.contains(x) {
                            sel.push(x.clone());
                        }
                    }
                    format!("edges({face}, {})", list(&sel))
                }
                _ => crate::expr::render(edges),
            };
            let size = crate::expr::render(size);
            Some((idx, f.name.name.clone(), pick, size.parse::<f64>().ok(), size, own))
        })
    });
    if let (Some(ast), Some((idx, was, pick, at, size, own))) = (ast, earlier) {
        // That line as it is taking the new edges, then (where its own edge is what binds, or
        // that is not enough) bigger.
        let mut tries: Vec<String> = Vec::new();
        if !own {
            tries.push(size.clone());
        }
        for x in sizes {
            if at.is_none_or(|a| *x > a + 1e-9) {
                tries.push(trim(*x));
            }
        }
        for t in &tries {
            if late() {
                return Foot::Late;
            }
            let line = format!("{was} = chamfer {pick} {t}");
            let Some(feat) = feature_line(&pp.part, &line) else { continue };
            // The whole part rebuilt with that line in place of the earlier one.
            let mut whole = ast.clone();
            whole.features[idx] = feat;
            let n = ev.diags.len();
            let copy = ev.again(&whole, i);
            ev.diags.truncate(n);
            if let Some(body) = copy.body.as_ref().filter(|_| copy.failed.is_empty())
                && ploceus_kernel::validate(body).is_valid()
                && matches!(judge(&ev.parts[i], pp, body, trees, reach, names, before, loads), Judged::Clears)
            {
                return if *t == size { Foot::Line(line, true) } else { Foot::Bigger(line, size) };
            }
        }
    }
    let mut picks: Vec<(Vec<String>, String)> = vec![(names.to_vec(), format!("edges({face}, {})", list(feats)))];
    if names.len() == 1 {
        picks.push((names.to_vec(), format!("{face}.edges")));
    }
    let mut k = 0;
    while k < picks.len() {
        let (faces, pick) = picks[k].clone();
        k += 1;
        for size in sizes {
            if late() {
                return Foot::Late;
            }
            let line = format!("{name} = chamfer {pick} {}", trim(*size));
            let Some(feat) = feature_line(&pp.part, &line) else { continue };
            let mut copy = ev.parts[i].clone();
            let n = ev.diags.len();
            let built = ev.feature(&mut copy, &feat).is_ok();
            ev.diags.truncate(n);
            let Some(body) = copy.body.as_ref().filter(|_| built) else { continue };
            if !ploceus_kernel::validate(body).is_valid() {
                continue;
            }
            match judge(&ev.parts[i], pp, body, trees, reach, &faces, before, loads) {
                Judged::Clears => return Foot::Line(line, false),
                // Turned onto another side whose edges bind: chamfer those too (once).
                Judged::Turned(after) if faces.len() == names.len() => {
                    let mut fs = faces.clone();
                    let mut ft: Vec<String> = feats.to_vec();
                    for h in &after {
                        if !fs.contains(&h.face) {
                            fs.push(h.face.clone());
                        }
                        if !ft.contains(&h.feat) {
                            ft.push(h.feat.clone());
                        }
                    }
                    let pick = format!("edges({}, {})", list(&fs), list(&ft));
                    if !picks.iter().any(|x| x.1 == pick) {
                        picks.insert(k, (fs, pick));
                    }
                    break;
                }
                _ => {}
            }
        }
    }
    Foot::None
}

/// A part whose bed edges bind on another (W0755): how close, on which, and what clears it.
struct Tight {
    part: String,
    gap: f64,
    other: String,
    change: String,
}

/// Three parts or more that all bind in the first layer have one cause and one answer: one
/// warning, naming each and what to change in it, not the same one again for every part.
fn one_for_all_feet(diags: &mut Vec<Diag>, tight: Vec<Tight>, squash: f64) {
    if tight.len() < 3 {
        return;
    }
    let Some(at) = diags.iter().position(|d| d.code == "W0755") else { return };
    let span = diags[at].span;
    diags.retain(|d| d.code != "W0755");
    let mm = |x: f64| trim((x * 100.0).round() / 100.0);
    let (n, shown) = (tight.len(), 12);
    let rest = |what: &str| if n > shown { format!(", and {} more {what}", n - shown) } else { String::new() };
    let who: Vec<String> = tight.iter().take(shown).map(|t| format!("`{}` ({} mm from `{}`)", t.part, mm(t.gap), t.other)).collect();
    // The same change in several parts said once.
    let mut same: Vec<(&str, Vec<&str>)> = Vec::new();
    for t in tight.iter() {
        match same.iter_mut().find(|x| x.0 == t.change) {
            Some(x) => x.1.push(&t.part),
            None => same.push((&t.change, vec![&t.part])),
        }
    }
    let what: Vec<String> = same.iter().take(shown).map(|(c, on)| format!("{c} in {}", on.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(", "))).collect();
    diags.insert(
        at,
        Diag::warning("W0755", format!("{n} parts have a sharp bottom edge in a close fit, where the first layer flares out about {} mm (elephant foot) and binds: {}{}", mm(squash), who.join(", "), rest("parts")), span).fix(format!(
            "nothing is wrong with the fits themselves. Either set the slicer's elephant foot compensation to {} mm, which clears all of them, and keep this with `accept W0755 \"slicer compensates the first layer\"`; or chamfer each bottom edge: {}{}",
            mm(squash),
            what.join("; "),
            if same.len() > shown { "; and the rest in the same way" } else { "" }
        )),
    );
}

/// W0755 and W0756: a sharp edge on the bed flares out by the first layer's squash (elephant
/// foot); where it meets a fit (another part closer beside it than the flare and a working
/// gap, or a fit hole) the fit binds.
fn elephant_foot(ev: &mut Ev, i: usize, pp: &PartPrint, meshes: &[Option<Mesh>], span: Span, p: &Printer, strict: bool, tight: &mut Vec<Tight>, loads: &[LoadCase], ast: Option<&ploceus_lang::ast::Part>) -> Vec<Diag> {
    let mut out = Vec::new();
    let Some(prep) = prepared(&ev.parts[i], meshes.get(i).and_then(|m| m.as_ref())) else { return out };
    let m = &prep.mesh;
    let rot = pp.rot();
    let up = rot.up();
    // Beside another part, a chamfered bed edge flares too, from where the chamfer leaves it:
    // the gap is measured from there, so a chamfer too small to clear it still warns.
    let flares = sharp_bed_edges(ev.parts[i].body.as_ref().unwrap(), m, rot, FLARES);
    if flares.is_empty() {
        return out;
    }
    let sharp: Vec<&BedEdge> = flares.iter().filter(|s| s.4 < 0.5).collect();
    let size = (2.0 * p.layer).max(0.4);
    // Fit holes whose bore meets the bed.
    let pm = ev.parts[i].clone();
    let mut done: Vec<String> = Vec::new();
    let squash = p.layer.max(0.1) / 2.0 + 0.1;
    for f in pm.features.iter().filter(|f| f.summary.contains(" fit on a d")) {
        // A fit with more clearance a side than the first layer squashes out keeps working.
        let class = f.summary.split(" for a ").nth(1).and_then(|r| r.split(" fit on a d").next()).and_then(fits::class);
        if class.is_some_and(|c| c * p.nozzle / 0.4 > squash + 1e-9) {
            done.push(f.name.clone());
            continue;
        }
        if let Some((_, _, face, _, _)) = sharp.iter().find(|s| s.3 == f.name)
            && !done.contains(&f.name)
        {
            done.push(f.name.clone());
            out.push(
                Diag::warning("W0756", format!("fit hole `{}.{}` opens on the bed (`{face}`), where the first layer squashes out about {} mm into it (elephant foot): the fit binds at its mouth", pm.name, f.name, trim(p.layer.max(0.1) / 2.0 + 0.1)), span)
                    .path(format!("{}.{}", pm.name, f.name))
                    .fix(format!("chamfer its mouth: `{}_mouth = chamfer edges({face}, {}) {}`", f.name, f.name, trim(size))),
            );
        }
    }
    // Another part close beside the bed outline: only once the design says how it prints (the
    // side on the bed as modelled is a guess for a part drawn in its assembled place).
    if !strict {
        return out;
    }
    // A gap wider than the flare plus a working clearance (0.1 mm at a 0.4 mm nozzle, between
    // a snug and a sliding fit) still works once the first layer flares into it.
    let margin = 0.1 * p.nozzle / 0.4;
    // Only a gap the flare closes: slicers take most of it off by default (elephant foot
    // compensation), so a fit it only comes near is no problem.
    let reach = squash + 1e-3;
    let mut trees: Vec<(usize, std::sync::Arc<crate::KeptTree>)> = Vec::new();
    // Boxes from the meshes: a B-rep's exact box is slow on curved faces (a gear's flanks, a
    // spring's coil), and the 1 mm margin below covers the meshes' sag.
    let mesh_box = |m: &Mesh| -> Option<(Vec3, Vec3)> {
        let first = *m.positions.first()?;
        Some(m.positions.iter().fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p))))
    };
    let bi = mesh_box(m);
    for (j, mj) in meshes.iter().enumerate() {
        if j == i {
            continue;
        }
        // (Two that are in each other, on purpose or not: no gap there to keep open.)
        let (a, b) = (format!("`{}`", ev.parts[i].name), format!("`{}`", ev.parts[j].name));
        if ev.diags.iter().any(|d| d.code == "W0520" && d.message.contains(&a) && d.message.contains(&b)) {
            continue;
        }
        let (Some(mj), Some(bi)) = (mj.as_ref(), bi) else { continue };
        let Some(bj) = mesh_box(mj) else { continue };
        if (0..3).any(|k| bj.0[k] > bi.1[k] + 1.0 || bi.0[k] > bj.1[k] + 1.0) {
            continue;
        }
        trees.push((j, crate::tree_of(mj)));
    }
    let hits = foot_hits(&flares, &trees, reach, up, &done);
    // Its own chamfer there was refused: that error is what to see to, and once it is right the
    // gap may be too.
    if ev.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error && d.message.contains("chamfer of") && d.path.as_deref().is_some_and(|x| x.starts_with(&format!("{}.", pm.name)))) {
        return out;
    }
    let mut faces: Vec<String> = Vec::new();
    for h in &hits {
        if !faces.contains(&h.face) {
            faces.push(h.face.clone());
        }
    }
    // (Nor a param's or a `let`'s: a feature of that name would hide it.)
    let mut taken: Vec<String> = pm.features.iter().map(|f| f.name.clone()).chain(ev.vars.keys().cloned()).collect();
    let mm = |x: f64| trim((x * 100.0).round() / 100.0);
    let at = |pt: Vec3| format!("({}, {}, {})", r1(pt.x), r1(pt.y), r1(pt.z));
    // One warning for the part (one report per code and place): every bed face's binding
    // edges, and one chamfer line for them all, so the fix tried clears the warning.
    if !faces.is_empty() {
        let name = &if faces.len() == 1 { faces[0].clone() } else { format!("[{}]", faces.join(", ")) };
        let shown = faces.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", ");
        let several = faces.len() > 1;
        let here: Vec<&FootHit> = hits.iter().collect();
        let mut feats: Vec<String> = Vec::new();
        for h in &here {
            if !feats.contains(&h.feat) {
                feats.push(h.feat.clone());
            }
        }
        let worst = here.iter().copied().min_by(|a, b| a.d.total_cmp(&b.d)).unwrap();
        let left = |d: f64| if d > squash + 1e-3 { format!("the gap closes to about {} mm", mm(d - squash)) } else { "the flare closes the gap".to_string() };
        let (whom, edges) = if here.len() == 1 {
            (format!("and `{}` is {} mm beside it at {}: {} there, so the fit binds", ev.parts[worst.j].name, mm(worst.d), at(worst.pt), left(worst.d)), "edge")
        } else {
            let each: Vec<String> = here.iter().map(|h| format!("`{}` edge{} {} mm from `{}` at {}", h.feat, if several { format!(" on `{}`", h.face) } else { String::new() }, mm(h.d), ev.parts[h.j].name, at(h.pt))).collect();
            (format!("and {} edges have another part beside them closer than {} mm: {}; at the nearest {}, so the fit binds", here.len(), mm(squash + margin), each.join(", "), left(worst.d)), "edges")
        };
        // A gear's outline is chamfered by the gear itself (`chamfer:`), far faster than edge
        // by edge round every tooth.
        let gear = pm.features.iter().find(|f| feats.contains(&f.name) && (f.summary.starts_with("gear ") || f.summary.starts_with("helical gear ")) && !f.summary.contains("bottom chamfered"));
        let fix = match gear {
            Some(g) => format!("chamfer the gear's bottom outline: add `chamfer: {}` to `{} = gear(…)`", trim(crate::gear_chamfer::fitting(g, size)), g.name),
            None => {
                let foot = fixes::fresh("foot", &taken);
                let mut sizes = vec![size];
                for s in [0.5, 0.6] {
                    if s > size + 1e-9 {
                        sizes.push(s);
                    }
                }
                match foot_chamfer(ev, i, pp, ast, &foot, name, &faces, &feats, &sizes, &trees, reach, &hits, loads) {
                    Foot::Line(line, false) => {
                        taken.push(foot);
                        format!("chamfer the bottom {edges}: `{line}` as the part's last line")
                    }
                    Foot::Line(line, true) => {
                        let was = line.split(" =").next().unwrap_or("");
                        format!("chamfer the bottom {edges} with the earlier chamfer on {shown}, in one line (a second chamfer meets it at the corners): `{line}` in place of `{was}`'s line")
                    }
                    Foot::Bigger(line, size) => {
                        let was = line.split(" =").next().unwrap_or("");
                        format!("the earlier chamfer `{was}` ({size} mm) moves the bed edge in too little for this gap: make it bigger, `{line}` in place of `{was}`'s line")
                    }
                    Foot::Late => format!("chamfer the bottom {edges}, e.g. `{foot} = chamfer edges({name}, {}) {}` as the part's last line, or widen the gap to {} mm or more", if feats.len() == 1 { feats[0].clone() } else { format!("[{}]", feats.join(", ")) }, trim(size), mm(squash + margin)),
                    Foot::None => {
                        let more = squash + margin - worst.d;
                        format!(
                            "a {} to {} mm chamfer on these edges does not clear it (checked on a copy); widen the gap to {} mm or more: move `{}` about {} mm further off, or where it sits in a hole, open the hole by about {} mm across",
                            trim(size),
                            trim(*sizes.last().unwrap()),
                            mm(squash + margin),
                            ev.parts[worst.j].name,
                            mm(more.max(0.05)),
                            mm((2.0 * more).max(2.0 * squash))
                        )
                    }
                }
            }
        };
        // What to change, as short as it can be said, for one warning over many parts.
        let change = match gear {
            Some(g) => format!("`chamfer: {}` in `{} = gear(…)`", trim(crate::gear_chamfer::fitting(g, size)), g.name),
            None => fix.split('`').find(|l| l.contains(" = chamfer ")).map_or_else(|| format!("widen the gap to {} mm", mm(squash + margin)), |l| format!("`{l}`")),
        };
        tight.push(Tight { part: pm.name.clone(), gap: worst.d, other: ev.parts[worst.j].name.clone(), change });
        out.push(
            Diag::warning("W0755", format!("the sharp bottom {edges} of `{}` on the bed ({shown}) flare{} out about {} mm in the first layer (elephant foot), {whom}", pm.name, if here.len() == 1 { "s" } else { "" }, trim(squash)), span)
                .path(pm.name.clone())
                .fix(fix),
        );
    }
    let _ = v3;
    out
}

// ---------------------------------------------------------------------------------------
// Checks

/// The measures this module answers for `check`.
pub(crate) const MEASURES: &[&str] = &["overhang_area", "printed_mass", "filament"];

/// `check printable(a, b)`: each part prints lying as it is told (or as modelled, or as
/// picked) without support, islands or bridges too long, and fits the bed.
pub(crate) fn check_printable(parts: &[&PartModel], loads: &[LoadCase]) -> (bool, String) {
    let p = crate::printer::current();
    let mut bad = Vec::new();
    let mut good = Vec::new();
    for pm in parts {
        if let Some(why) = not_printed(pm) {
            bad.push(why);
            continue;
        }
        let Some(pp) = part_print(pm, loads, None) else {
            bad.push(format!("`{}` did not build", pm.name));
            continue;
        };
        let a = &pp.analysis;
        let s = settings(&p, &pp.material);
        if let Some(why) = crate::checks::too_thin_to_print(pm, &p, pose::side_dir(&pp.side)) {
            bad.push(why);
            continue;
        }
        let fits = crate::printer::lies_on(pm, &pp.side, &p.bed);
        if a.issues.is_empty() && fits {
            good.push(format!("`{}` on its {} side needs no support", pm.name, pp.side));
            continue;
        }
        let mut why: Vec<String> = a.issues.iter().take(2).map(|i| issue_text(i, &s)).collect();
        if !fits {
            why.push(format!("{} x {} x {} mm does not fit the {} bed", r1(a.size[0]), r1(a.size[1]), r1(a.size[2]), p.bed_text()));
        }
        let turn = better_side(&pp).map_or(String::new(), |(side, sup)| format!(" (on its {side} side: {} mm², `print: {side}`)", r1(sup)));
        bad.push(format!("`{}` on its {} side needs {} mm² of support: {}{turn}", pm.name, pp.side, r1(a.support), why.join("; ")));
    }
    if bad.is_empty() { (true, good.join(", ")) } else { (false, bad.join("; ")) }
}

/// What to say of a part that is not printed where printing is asked about.
fn not_printed(pm: &PartModel) -> Option<String> {
    let o = crate::material::of(pm).filter(|o| o.made != crate::material::Made::Printed)?;
    Some(format!("`{}` is {} ({}), not printed: ask `makeable({})`, or say `made: printed` on it if it is", pm.name, o.made.word(), o.row.name, pm.name))
}

/// A measure for `check`: `overhang_area(part)` (mm² needing support), `printed_mass(part)`
/// and `filament(part)` (mm).
pub(crate) fn measure(name: &str, pm: &PartModel, loads: &[LoadCase]) -> Result<(f64, ploceus_lang::units::Dim), String> {
    use ploceus_lang::units::Dim;
    if let Some(why) = not_printed(pm) {
        return Err(why);
    }
    let pp = part_print(pm, loads, None).ok_or_else(|| format!("`{}` did not build", pm.name))?;
    match name {
        "overhang_area" => Ok((pp.analysis.support, Dim::AREA)),
        "printed_mass" | "filament" => {
            let e = pp.estimate.ok_or_else(|| crate::material::untold(pm))?;
            Ok(if name == "printed_mass" { (e.printed * 1e-6, Dim::MASS) } else { (e.length * 1000.0, Dim::LENGTH) })
        }
        _ => Err(format!("`{name}` is not a printing measure")),
    }
}

/// The words a printing measure's result adds.
pub(crate) fn measure_note(name: &str, pm: &PartModel) -> String {
    let Some(pp) = part_print(pm, &loads(), None) else { return String::new() };
    match name {
        "overhang_area" => format!(" (lying on its {} side)", pp.side),
        _ => {
            let r = recipe(&crate::printer::current().for_part(pm));
            let inside = if crate::infill::has_core(pm) { "with its core".to_string() } else if r.infill > 0.999 { "solid: 100% infill".to_string() } else { format!("{} walls, {}% infill", trim(r.walls), trim(r.infill * 100.0)) };
            format!(" ({}, {inside})", crate::material::lookup(&pp.material).map_or(pp.material.as_str(), |m| m.name))
        }
    }
}

fn uses_printing(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Call { callee, args } => {
            matches!(&callee.kind, ExprKind::Name(n) if n == "printable" || n == "fits_bed" || n == "stackup" || n == "stackup_rss" || n == "makeable" || MEASURES.contains(&n.as_str())) || args.iter().any(|a| uses_printing(&a.value))
        }
        ExprKind::Binary { lhs, rhs, .. } => uses_printing(lhs) || uses_printing(rhs),
        _ => false,
    }
}

/// Checks that use the printing measures were run as their lines came, before the loads were
/// read: run them again now, so an automatic orientation weighs the load paths the same way
/// as the note does. So were those that read how exact a part is made (`tolerance …`).
fn recheck(ev: &mut Ev, file: &File, model: &mut Model) {
    if model.loads.iter().all(|c| c.loads.is_empty()) && ev.precise.is_empty() {
        return;
    }
    LOADS.with(|l| *l.borrow_mut() = model.loads.clone());
    for it in &file.items {
        if let Item::Check { expr, .. } | Item::Require { expr, .. } = it
            && uses_printing(expr)
        {
            let r: CheckReport = ev.check(expr);
            if let Some(slot) = model.checks.iter_mut().find(|c| c.text == r.text) {
                *slot = r;
            }
        }
    }
}

/// `ploceus docs printing`.
pub const DOC: &str = "\
PRINTING (the design side; slicing and print time are the slicer's)
  part bracket print: -y { … }     // the side on the bed: +x -x +y -y +z -z, or flipped (+z)
  part bracket print: auto { … }   // picked: least support, load paths along the layers, bed contact
  // Nothing said: judged as modelled (-z), but laid on the bed and in a 3MF on a side it prints
  // clearly better on, unless it carries a load or has holes sized for the way it is modelled.
  printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG,
            infill: 15, walls: 2, filament: 1.75 mm }   // infill and walls: for strength, weight and heat; 15 and 2 without
  Without `infill` a print counts as 15% filled, as slicers print it: its walls carry nearly all
  of the load. `infill: 100` for a solid one. Give the figures it is really printed with.
  One part otherwise than the rest: `part hook infill: 100 walls: 4 {`. (Set it in the slicer too: exports leave it out.)
  Every build: a `print:` note per made part (side, size, bed contact, each face that needs support
  with where it is, bridges, islands, a side that needs less) and a `material:` note (mass solid and
  as printed, filament). With a `printer` block, or `print:` on the part, they are warnings:
  W0750 island, W0751 overhang or ledge, W0752 bridge too long, W0753 level hole too big to bridge,
  W0754 too small a foot. Their fix turns the part where that helps, and keeps a loaded part's
  load path along the layers. A ledge's fix also gives a brace where one fits, built and checked
  before it is offered: `cap_brace = chamfer edges(cap.bottom, shaft) 11` (a 45 degree slope),
  or where no chamfer fits a rib, `arm_rib = add rib(size: 25, t: 10) between stem.side(+x) and
  arm.bottom` (a sloped underside too). An island's fix gives a post under it, a long bridge's
  ribs splitting it, a level plain hole's `print: teardrop`; each line built and checked.
FITS
  bore = cut hole(d: 8, fit: slide) on body.top through   // a hole an 8 mm shaft slides in
  fit classes: press, snug, slide, loose. The cut is larger by the class's clearance (scaled with
  the nozzle), by what a printed hole loses (more lying level than standing upright, as the part
  prints), and by the material's shrink; the feature line says each.
  clearance(slide)   // the gap a side for that fit: check gap(lid, box) >= clearance(slide)
FIRST LAYER
  W0755 a sharp bottom edge on the bed beside another part flares into it (elephant foot);
  W0756 a fit hole opening on the bed is squeezed at its mouth. The fix line is the chamfer.
CHECKS
  check printable(bracket, lid)          // no support, islands or long bridges; fits the bed
  check overhang_area(bracket) <= 50     // mm² that needs support, lying as it prints
  check printed_mass(bracket) <= 20 g    // with walls and infill
  check filament(bracket) <= 5000        // mm of filament
EXPORT
  ploceus build d.weave --3mf out.3mf      // each part in its print pose, laid out on the bed, one file
                                         // per plate (out-plate2.3mf, …), material and colour per part
  --stl <dir> writes each part in its print pose too; --as-modelled keeps assembly positions.
  Parts too long for the bed lie corner to corner on it, turned as far as they need.
  A part that is not one solid, or whose mesh is not closed and manifold, is not exported.
";
