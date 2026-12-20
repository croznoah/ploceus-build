//! The printing side of the design (no slicing): how each part lies on the bed (`print: -y`,
//! or `print: auto` to have it picked for supports, strength along the load path and bed
//! contact), what it needs there (overhangs, bridges, islands, named by face), fits sized for
//! the printer and material (`hole(d: 8, fit: slide)`), first-layer problems (elephant foot on
//! fits, a small foot on the bed), its mass and filament, and the poses and plates export
//! writes.
//!
//! Every part's pose is a note (N0604) and its mass a note (N0602). Printability problems are
//! warnings (W0750–W0755) once the design says it is being printed: a `printer { }` block, or
//! `print:` on the part; until then they are in the note. A fit hole opening on the bed
//! (W0756) is always a warning: a fit says the part is printed.

pub mod analyse;
mod fixes;
pub mod fits;
pub mod layout;
pub mod mass;
pub mod pose;

use crate::loads::LoadCase;
use crate::printer::Printer;
use crate::{CheckReport, Ev, Model, PartModel};
use analyse::{Analysis, Kind, Prepared, Settings};
use panda_geom::{Vec3, v3};
use panda_kernel::{Mesh, MeshParams};
use panda_lang::ast::{Expr, ExprKind, File, Item};
use panda_lang::diag::{Diag, Span};
use panda_lang::units::trim;
use pose::{Rot, SIDES};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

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
    pub how: How,
    /// The side down.
    pub side: String,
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
}

impl PartPrint {
    /// The rotation into print pose.
    pub fn rot(&self) -> Rot {
        Rot::for_side(&self.side)
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<String, (Rc<Prepared>, Vec<Option<Analysis>>)>> = RefCell::new(HashMap::new());
    /// The load cases, once read (checks run before then see none).
    static LOADS: RefCell<Vec<LoadCase>> = const { RefCell::new(Vec::new()) };
}

/// The load cases known so far in this build.
pub(crate) fn loads() -> Vec<LoadCase> {
    LOADS.with(|l| l.borrow().clone())
}

/// Forget the parts of the last build (called as a build starts).
pub(crate) fn reset() {
    CACHE.with(|c| c.borrow_mut().clear());
    LOADS.with(|l| l.borrow_mut().clear());
}

/// The material a made part prints in: its own, else the printer's.
pub fn material_of(pm: &PartModel, p: &Printer) -> String {
    pm.material.clone().unwrap_or_else(|| p.material.clone())
}

/// The printer and material's limits for the analysis.
pub fn settings(p: &Printer, material: &str) -> Settings {
    let name = crate::material::lookup(material).map_or("", |m| m.name);
    let max_bridge = match name {
        "PLA" => 15.0,
        "PETG" | "ABS" | "ASA" | "HIPS" => 10.0,
        "Polycarbonate" | "Nylon PA12" | "Nylon PA6" => 8.0,
        "TPU" | "Polypropylene" => 5.0,
        _ => 10.0,
    };
    let max_hole = if matches!(name, "TPU" | "Polypropylene") { 6.0 } else { 10.0 };
    Settings { nozzle: p.nozzle, layer: p.layer, max_bridge, max_hole }
}

/// The analysis of `pm` lying on `side`, worked out once per build.
fn analysis(pm: &PartModel, side: &str, seed: Option<&Mesh>) -> Option<Analysis> {
    let body = pm.body.as_ref()?;
    let k = SIDES.iter().position(|s| *s == side)?;
    let p = crate::printer::current();
    let s = settings(&p, &material_of(pm, &p));
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let entry = c.entry(pm.name.clone()).or_insert_with(|| {
            let mesh = seed.cloned().unwrap_or_else(|| panda_kernel::tessellate(body, &MESH));
            (Rc::new(Prepared::new(body, mesh)), vec![None; SIDES.len()])
        });
        if entry.1[k].is_none() {
            entry.1[k] = Some(analyse::analyse(&entry.0, side, &s));
        }
        entry.1[k].clone()
    })
}

fn prepared(pm: &PartModel) -> Option<Rc<Prepared>> {
    CACHE.with(|c| c.borrow().get(&pm.name).map(|e| e.0.clone()))
}

/// The load paths through `part`: from each thing that holds it to where each load acts, unit
/// vectors. Each support is its own path: a beam held at both ends carries its load out to
/// each end (along the beam), not to the middle of the two ends.
fn paths(part: &str, loads: &[LoadCase]) -> Vec<(Vec3, String, String)> {
    let mut out = Vec::new();
    for case in loads {
        for s in case.supports.iter().filter(|s| s.part == part && s.faces.area > 0.0) {
            for l in case.loads.iter().filter(|l| l.part == part && l.kind != crate::loads::LoadKind::Torque) {
                if let Some(d) = (l.point - s.faces.centroid).try_normalized() {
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

/// The cost of lying on a side: support, islands, load paths across layers, not fitting the
/// bed, height, and (a little) bed contact.
/// Whether lying this way it stands too tall on too little bed to stay stuck down (W0754).
pub fn small_foot(a: &Analysis) -> bool {
    a.size[2] > 0.0 && (a.foot < 20.0 || a.size[2] / a.foot.max(1e-9).sqrt() > 8.0)
}

fn score(a: &Analysis, paths: &[(Vec3, String, String)], bed: &[f64; 3]) -> f64 {
    let fits = crate::printer::fits(&a.size, bed);
    // A part that comes off the bed part way up fails outright: worse than a lot of support.
    let foot = if small_foot(a) { 1000.0 } else { 0.0 };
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
            let best = SIDES
                .iter()
                .filter_map(|s| analysis(pm, s, seed).map(|a| (s.to_string(), score(&a, &ps, &p.bed))))
                // As modelled wins a near tie, so the part is not turned for nothing.
                .min_by(|x, y| (x.1 - if x.0 == "-z" { 5.0 } else { 0.0 }).total_cmp(&(y.1 - if y.0 == "-z" { 5.0 } else { 0.0 })));
            (best.map_or("-z".into(), |b| b.0), How::Auto)
        }
        Some(s) => (s.to_string(), How::Written),
    }
}

/// Everything about one part as it prints.
pub(crate) fn part_print(pm: &PartModel, loads: &[LoadCase], seed: Option<&Mesh>) -> Option<PartPrint> {
    pm.body.as_ref()?;
    let p = crate::printer::current();
    let (side, how) = side_for(pm, loads, seed);
    let analysis = analysis(pm, &side, seed)?;
    let mut sides = Vec::new();
    let mut small_feet = Vec::new();
    for s in SIDES {
        if let Some(a) = self::analysis(pm, s, seed) {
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
            format!("the load {paths} from {} to `{to}` {runs} along the layers (the strong way)", froms.join(", "))
        } else {
            let better = SIDES.iter().filter(|s| across(&ps, s) < 0.25).min_by(|a, b| {
                let sa = sides.iter().find(|x| x.0 == **a).map_or(f64::MAX, |x| x.1);
                let sb = sides.iter().find(|x| x.0 == **b).map_or(f64::MAX, |x| x.1);
                sa.total_cmp(&sb)
            });
            format!(
                "the load path from {from} to `{to}` crosses the layers, where a printed part is about half as strong{}",
                better.map_or(String::new(), |b| format!(": lying on its {b} side (`print: {b}`) the layers run along it"))
            )
        }
    });
    let estimate = crate::material::lookup(&material).zip(pm.mass_props()).map(|(m, mp)| {
        let r = recipe(&p);
        let flat = analysis.flat_area.min(mp.area);
        mass::estimate(mp.volume, flat, (mp.area - flat).max(0.0), p.nozzle, p.layer, m.density, &r)
    });
    let along = if ps.is_empty() { Vec::new() } else { SIDES.iter().filter(|s| across(&ps, s) < 0.25).map(|s| s.to_string()).collect() };
    Some(PartPrint { part: pm.name.clone(), how, side, analysis, sides, small_feet, strength, along, material, estimate })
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

fn issue_text(i: &analyse::Issue, s: &Settings) -> String {
    let what = match &i.kind {
        Kind::Overhang { deg } => format!("overhangs at {} deg from upright (45 prints)", trim(*deg)),
        Kind::Ledge { reach } => format!("a flat underside sticking out {} mm over nothing", trim(*reach)),
        Kind::Bridge { span } => format!("a flat underside bridging {} mm, more than the {} mm the material spans", trim(*span), trim(s.max_bridge)),
        Kind::Island => "starts in mid-air: nothing under it and no wall to grow from".to_string(),
        Kind::Hole { d } => format!("a d{} hole lying level: its top arc sags past {} mm", trim(*d), trim(s.max_hole)),
    };
    format!("`{}` {what}, {} mm² at {}", i.face, r1(i.area), at(i.lo, i.hi))
}

/// The side, among those that fit the bed, with the least support (if it is much less than
/// lying on `side`).
fn better_side(pp: &PartPrint) -> Option<(String, f64)> {
    let cur = pp.sides.iter().find(|x| x.0 == pp.side)?;
    // A part that carries a load turns only to sides where its load path runs along the layers.
    // Nor to a side it would not stay stuck down on.
    let best = pp.sides.iter().filter(|x| x.3 && x.0 != pp.side && !pp.small_feet.contains(&x.0) && (pp.along.is_empty() || pp.along.contains(&x.0))).min_by(|a, b| (a.1 + 300.0 * a.2 as f64).total_cmp(&(b.1 + 300.0 * b.2 as f64)))?;
    let (c, b) = (cur.1 + 300.0 * cur.2 as f64, best.1 + 300.0 * best.2 as f64);
    (c - b >= 20.0 && b <= 0.5 * c).then(|| (best.0.clone(), best.1))
}

/// The note for one part (N0604).
fn note(pp: &PartPrint, p: &Printer) -> String {
    let a = &pp.analysis;
    let s = settings(p, &pp.material);
    let how = match pp.how {
        How::Modelled => "as modelled".to_string(),
        How::Written => format!("(`print: {}`)", pp.side),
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
    }
    t
}

/// The fix for a part's printability warning: turn it where that helps, else the shape fix.
fn fix_for(pp: &PartPrint, shape: &str) -> String {
    match better_side(pp) {
        Some((side, sup)) => format!("print it on its {side} side, `part {} print: {side} {{` ({} mm² of support there), or {shape}", pp.part, r1(sup)),
        None => shape.to_string(),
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
    let (f, d) = panda_lang::parser::parse(&format!("part {} {{\n  {line}\n}}\n", pp.part));
    if !d.is_empty() {
        return None;
    }
    let feat = f.items.iter().find_map(|it| if let Item::Part(q) = it { q.features.first().cloned() } else { None })?;
    let mut copy = ev.parts[i].clone();
    let before = ev.diags.len();
    let built = ev.feature(&mut copy, &feat).is_ok();
    ev.diags.truncate(before);
    let body = copy.body.as_ref().filter(|_| built)?;
    if !panda_kernel::validate(body).is_valid() {
        return None;
    }
    let prep = Prepared::new(body, panda_kernel::tessellate(body, &MESH));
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
    let mut prints = Vec::new();
    for (i, pm) in ev.parts.iter().enumerate() {
        if pm.reference || pm.fixed || pm.body.is_none() {
            continue;
        }
        if let Some(pp) = part_print(pm, &model.loads, meshes.get(i).and_then(|m| m.as_ref())) {
            prints.push((i, pp));
        }
    }
    let span_of = |name: &str| file.items.iter().find_map(|it| if let Item::Part(q) = it && q.name.name == name { Some(q.name.span) } else { None }).unwrap_or_default();
    let mut diags = Vec::new();
    for (i, pp) in &prints {
        let strict = p.written || pp.how != How::Modelled;
        model.notes.push(crate::Note::new("N0604", note(pp, &p)));
        let span = span_of(&pp.part);
        let s = settings(&p, &pp.material);
        let a = &pp.analysis;
        if strict {
            let pick = |f: &dyn Fn(&Kind) -> bool| a.issues.iter().filter(|x| f(&x.kind)).collect::<Vec<_>>();
            let islands = pick(&|k| matches!(k, Kind::Island));
            let over = pick(&|k| matches!(k, Kind::Overhang { .. } | Kind::Ledge { .. }));
            let long = pick(&|k| matches!(k, Kind::Bridge { .. }));
            let holes = pick(&|k| matches!(k, Kind::Hole { .. }));
            let list = |v: &[&analyse::Issue]| v.iter().take(3).map(|i| issue_text(i, &s)).collect::<Vec<_>>().join("; ");
            if !islands.is_empty() {
                diags.push(
                    Diag::warning("W0750", format!("`{}` lying on its {} side has {} that {} in mid-air and {} without support: {}", pp.part, pp.side, if islands.len() == 1 { "an island".to_string() } else { format!("{} islands", islands.len()) }, if islands.len() == 1 { "starts" } else { "start" }, if islands.len() == 1 { "fails" } else { "fail" }, list(&islands)), span)
                        .path(pp.part.clone())
                        .fix(fix_for(pp, &{
                            let mut taken: Vec<String> = ev.parts[*i].features.iter().map(|f| f.name.clone()).collect();
                            let posts: Vec<String> = islands.iter().take(3).filter_map(|x| fixes::island_post(ev, *i, pp, x, &s, &mut taken)).collect();
                            if posts.len() == islands.len().min(3) && !posts.is_empty() {
                                format!("hold {} up with a post from below: {} as the part's last line{} (built and checked: it prints)", if posts.len() == 1 { "it" } else { "them" }, posts.iter().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", "), if posts.len() == 1 { "" } else { "s" })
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
                let braces: Vec<String> = over.iter().take(3).filter_map(|x| brace(ev, *i, pp, x, &s, &mut taken).or_else(|| fixes::rib_brace(ev, *i, pp, x, &s, &mut taken))).collect();
                let shape = if braces.is_empty() {
                    "chamfer the edge under it at 45 degrees (`chamfer <edges> <size>`) or make the face slope 45 degrees or steeper".to_string()
                } else {
                    let them = if braces.len() == 1 { "it" } else { "them" };
                    // A brace may be two lines (a rib each side of a T's stem).
                    let lines = if braces.len() == 1 && !braces[0].contains("`, `") { "line" } else { "lines" };
                    format!("brace {them} with a 45 degree slope down to the wall: {} as the part's last {lines} (built and checked: the slope prints without support)", braces.iter().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", "))
                };
                diags.push(
                    Diag::warning("W0751", format!("`{}` lying on its {} side needs support under {} mm²: {}", pp.part, pp.side, r1(area), list(&over)), span)
                        .path(pp.part.clone())
                        .fix(fix_for(pp, &shape)),
                );
            }
            if !long.is_empty() {
                diags.push(
                    Diag::warning("W0752", format!("`{}` lying on its {} side bridges too far: {}", pp.part, pp.side, list(&long)), span)
                        .path(pp.part.clone())
                        .fix(fix_for(pp, &{
                            let mut taken: Vec<String> = ev.parts[*i].features.iter().map(|f| f.name.clone()).collect();
                            let ribs: Vec<String> = long.iter().take(3).filter_map(|x| fixes::bridge_ribs(ev, *i, pp, x, &s, &mut taken)).collect();
                            if ribs.len() == long.len().min(3) && !ribs.is_empty() {
                                format!("narrow the opening to {} mm or less, or split the span with ribs under it: {} as the part's last line{} (built and checked: the shorter bridges hold)", trim(s.max_bridge), ribs.iter().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", "), if ribs.len() == 1 { "" } else { "s" })
                            } else {
                                format!("narrow the opening to {} mm or less, or add a rib across it", trim(s.max_bridge))
                            }
                        })),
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
                                format!("give {} a 45 degree point on top: add `print: teardrop` to {} (no support under its roof), or turn the part so the hole stands upright", if names.len() == 1 { "the hole" } else { "the holes" }, names.iter().map(|n| format!("`{n} = cut hole(…)`")).collect::<Vec<_>>().join(", "))
                            } else {
                                format!("turn the part so the hole stands upright, or make it {} mm or less", trim(s.max_hole))
                            }
                        })),
                );
            }
            // A small foot for its height: it comes off the bed part way up.
            if small_foot(a) {
                let wide = pp.sides.iter().filter(|x| x.3 && x.0 != pp.side && !pp.small_feet.contains(&x.0) && (pp.along.is_empty() || pp.along.contains(&x.0))).filter_map(|x| analysis(&ev.parts[*i], &x.0, None).map(|b| (x.0.clone(), b.foot, b.support))).filter(|b| b.1 >= 3.0 * a.foot.max(1.0) && b.2 <= a.support + 20.0)
                    // On a tie the side earlier in `SIDES` (as modelled first): `max_by` keeps the last.
                    .collect::<Vec<_>>().into_iter().rev().max_by(|x, y| x.1.total_cmp(&y.1));
                let fix = match wide {
                    Some((side, c, _)) => format!("print it on its {side} side, `part {} print: {side} {{` ({} mm² on the bed), or widen its foot; a brim in the slicer also helps", pp.part, r1(c)),
                    None => "widen its foot (a flange or a flat on the bottom), or add a brim in the slicer".to_string(),
                };
                diags.push(
                    Diag::warning("W0754", format!("`{}` lying on its {} side stands {} mm tall on {} mm² of bed: too small a foot to stay stuck down", pp.part, pp.side, r1(a.size[2]), r1(a.foot)), span)
                        .path(pp.part.clone())
                        .fix(fix),
                );
            }
        }
        diags.extend(elephant_foot(ev, *i, pp, meshes, span, &p, strict));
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
                            .fix(format!("write the side it picked, `part {} print: {} {{`, so the hole is sized for the way it prints", pm.name, pp.side)),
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
                            .fix(format!("write the side it picked, `part {} print: {} {{`, so the hole is pointed up as it prints", pm.name, pp.side)),
                    );
                }
            }
        }
    }
    ev.diags.extend(diags);
    // Mass and filament, all parts in one note.
    let mut lines = Vec::new();
    let mut by_mat: Vec<(String, f64, f64)> = Vec::new();
    for (_, pp) in &prints {
        let Some(e) = pp.estimate else { continue };
        let name = crate::material::lookup(&pp.material).map_or(pp.material.clone(), |m| m.name.to_string());
        lines.push(format!("`{}` {name} {} g solid, about {} g printed, {} m of filament", pp.part, r1(e.solid), r1(e.printed), trim((e.length * 100.0).round() / 100.0)));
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
        model.notes.push(crate::Note::new("N0602", format!(
            "material: {}{more}{total} (printed with {} walls, {} top and bottom layers and {}% infill, {} mm filament: `printer {{ infill: 20, walls: 3 }}` to change; no print time, that needs a slicer)",
            lines.join("; "),
            trim(r.walls),
            trim(r.skins),
            trim(r.infill * 100.0),
            trim(r.filament)
        )));
    }
    // Plates, when they take more than one.
    let pps: Vec<PartPrint> = prints.into_iter().map(|x| x.1).collect();
    let spots = layout::pack(&pps.iter().map(|x| [x.analysis.size[0], x.analysis.size[1]]).collect::<Vec<_>>(), [p.bed[0], p.bed[1]]);
    let plates = spots.iter().map(|s| s.plate + 1).max().unwrap_or(0);
    if plates > 1 {
        let each: Vec<String> = (0..plates).map(|k| format!("plate {}: {}", k + 1, spots.iter().filter(|s| s.plate == k).map(|s| format!("`{}`", pps[s.item].part)).collect::<Vec<_>>().join(", "))).collect();
        model.notes.push(crate::Note::new("N0603", format!("plates: the parts take {plates} plates of the {} bed, each in its print pose ({}); export writes one 3MF per plate", p.bed_text(), each.join("; "))));
    }
    model.prints = pps;
    recheck(ev, file, model);
}

/// W0755 and W0756: a sharp edge on the bed flares out by the first layer's squash (elephant
/// foot); where it meets a fit (another part close beside it, or a fit hole) the fit binds.
fn elephant_foot(ev: &Ev, i: usize, pp: &PartPrint, meshes: &[Option<Mesh>], span: Span, p: &Printer, strict: bool) -> Vec<Diag> {
    let mut out = Vec::new();
    let Some(prep) = prepared(&ev.parts[i]) else { return out };
    let m = &prep.mesh;
    let rot = pp.rot();
    let up = rot.up();
    let q: Vec<Vec3> = m.positions.iter().map(|&x| rot.apply(x)).collect();
    let bed = q.iter().map(|v| v.z).fold(f64::MAX, f64::min);
    let on_bed = |t: &[u32; 3]| t.iter().all(|&v| q[v as usize].z < bed + 1e-3);
    let normal = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|v| q[v as usize]);
        (b - a).cross(c - a).try_normalized().unwrap_or_default()
    };
    // Sharp edges of the bed outline: the face beside rises steeper than 60 degrees.
    let mut edge_tri: HashMap<(u32, u32), usize> = HashMap::new();
    for (k, t) in m.triangles.iter().enumerate() {
        for e in 0..3 {
            edge_tri.insert((t[e], t[(e + 1) % 3]), k);
        }
    }
    let body = ev.parts[i].body.as_ref().unwrap();
    let mut sharp: Vec<(Vec3, Vec3, String, String)> = Vec::new();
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
            if normal(to).z.abs() < 0.5 {
                let fa = &body.faces[m.tri_face[k].ix()].tag;
                let fb = &body.faces[m.tri_face[o].ix()].tag;
                sharp.push((m.positions[a as usize], m.positions[b as usize], fa.to_string(), fb.feature.clone()));
            }
        }
    }
    if sharp.is_empty() {
        return out;
    }
    let size = (2.0 * p.layer).max(0.4);
    // Fit holes whose bore meets the bed.
    let pm = &ev.parts[i];
    let mut done: Vec<String> = Vec::new();
    let squash = p.layer.max(0.1) / 2.0 + 0.1;
    for f in pm.features.iter().filter(|f| f.summary.contains(" fit on a d")) {
        // A fit with more clearance a side than the first layer squashes out keeps working.
        let class = f.summary.split(" for a ").nth(1).and_then(|r| r.split(" fit on a d").next()).and_then(fits::class);
        if class.is_some_and(|c| c * p.nozzle / 0.4 > squash + 1e-9) {
            done.push(f.name.clone());
            continue;
        }
        if let Some((_, _, face, _)) = sharp.iter().find(|s| s.3 == f.name)
            && !done.contains(&f.name)
        {
            done.push(f.name.clone());
            let bottom_feature = face.split('.').next().unwrap_or("");
            let _ = bottom_feature;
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
    let mut trees: Vec<(usize, crate::TriTree)> = Vec::new();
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
        let (Some(mj), Some(bi)) = (mj.as_ref(), bi) else { continue };
        let Some(bj) = mesh_box(mj) else { continue };
        if (0..3).any(|k| bj.0[k] > bi.1[k] + 1.0 || bi.0[k] > bj.1[k] + 1.0) {
            continue;
        }
        trees.push((j, crate::TriTree::new(mj)));
    }
    let mut reported: Vec<String> = Vec::new();
    for (a, b, face, feat) in &sharp {
        if done.contains(feat) || reported.contains(face) {
            continue;
        }
        let len = (*b - *a).length();
        let n = ((len / 1.0).ceil() as usize).clamp(1, 50);
        for (j, tree) in &trees {
            let close = (0..=n).find_map(|s| {
                let pt = *a + (*b - *a) * (s as f64 / n as f64);
                let (d, qn, _) = tree.nearest_tri(pt, 0.6)?;
                let dv = qn - pt;
                let side = (dv - up * dv.dot(up)).length();
                (side > 0.7 * d.max(1e-9) && d > 1e-4).then_some((d, pt))
            });
            if let Some((d, pt)) = close {
                reported.push(face.clone());
                // The edge is between the bed face and a face of `feat` (the side beside it).
                let feature = feat.as_str();
                let name = face.split(['[']).next().unwrap_or(face);
                // A gear's outline is chamfered by the gear itself (`chamfer:`), far faster
                // than edge by edge round every tooth.
                let gear = pm.features.iter().find(|f| f.name == feature && (f.summary.starts_with("gear ") || f.summary.starts_with("helical gear ")) && !f.summary.contains("bottom chamfered"));
                let fix = match gear {
                    Some(g) => format!("chamfer the gear's bottom outline: add `chamfer: {}` to `{feature} = gear(…)`", trim(crate::gear_chamfer::fitting(g, size))),
                    None => format!("chamfer the bottom edge: `foot = chamfer edges({name}, {feature}) {}` as the part's last line", trim(size)),
                };
                out.push(
                    Diag::warning("W0755", format!("the sharp bottom edge of `{}` on the bed (`{name}`) flares out about {} mm in the first layer (elephant foot), and `{}` is {} mm beside it at ({}, {}, {}): the fit binds there", pm.name, trim(p.layer.max(0.1) / 2.0 + 0.1), ev.parts[*j].name, trim((d * 100.0).round() / 100.0), r1(pt.x), r1(pt.y), r1(pt.z)), span)
                        .path(pm.name.clone())
                        .fix(fix),
                );
                break;
            }
        }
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
        let Some(pp) = part_print(pm, loads, None) else {
            bad.push(format!("`{}` did not build", pm.name));
            continue;
        };
        let a = &pp.analysis;
        let s = settings(&p, &pp.material);
        let fits = crate::printer::fits(&a.size, &p.bed);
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

/// A measure for `check`: `overhang_area(part)` (mm² needing support), `printed_mass(part)`
/// and `filament(part)` (mm).
pub(crate) fn measure(name: &str, pm: &PartModel, loads: &[LoadCase]) -> Result<(f64, panda_lang::units::Dim), String> {
    use panda_lang::units::Dim;
    let pp = part_print(pm, loads, None).ok_or_else(|| format!("`{}` did not build", pm.name))?;
    match name {
        "overhang_area" => Ok((pp.analysis.support, Dim::AREA)),
        "printed_mass" | "filament" => {
            let e = pp.estimate.ok_or_else(|| format!("`{}` is made of `{}`, whose density Panda does not know", pm.name, pp.material))?;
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
            let r = recipe(&crate::printer::current());
            format!(" ({}, {} walls, {}% infill)", crate::material::lookup(&pp.material).map_or(pp.material.as_str(), |m| m.name), trim(r.walls), trim(r.infill * 100.0))
        }
    }
}

fn uses_printing(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Call { callee, args } => {
            matches!(&callee.kind, ExprKind::Name(n) if n == "printable" || n == "fits_bed" || MEASURES.contains(&n.as_str())) || args.iter().any(|a| uses_printing(&a.value))
        }
        ExprKind::Binary { lhs, rhs, .. } => uses_printing(lhs) || uses_printing(rhs),
        _ => false,
    }
}

/// Checks that use the printing measures were run as their lines came, before the loads were
/// read: run them again now, so an automatic orientation weighs the load paths the same way
/// as the note does.
fn recheck(ev: &mut Ev, file: &File, model: &mut Model) {
    if model.loads.iter().all(|c| c.loads.is_empty()) {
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

/// `panda docs printing`.
pub const DOC: &str = "\
PRINTING (the design side; slicing and print time are the slicer's)
  part bracket print: -y { … }     // the side on the bed: +x -x +y -y +z -z, or flipped (+z)
  part bracket print: auto { … }   // picked: least support, load paths along the layers, bed contact
  printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG,
            infill: 15, walls: 2, filament: 1.75 mm }   // the last three only for the mass estimate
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
  panda build d.panda --3mf out.3mf      // each part in its print pose, laid out on the bed, one file
                                         // per plate (out-plate2.3mf, …), material and colour per part
  --stl <dir> writes each part in its print pose too; --as-modelled keeps assembly positions.
  A part that is not one solid, or whose mesh is not closed and manifold, is not exported.
";
