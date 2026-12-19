//! Evaluates a Panda program into exact B-rep parts and a text digest.
//!
//! Evaluation is partial: a feature that fails is reported where it is written and skipped,
//! features that depend on it are marked as skipped, and everything else is still built.
//! One build therefore reports every problem, and the agent fixes them in one edit.
// Diagnostics are the error type everywhere; they are built rarely and returned by value.
#![allow(clippy::result_large_err)]

mod checks;
mod digest;
mod expr;
mod freeform;
mod part;
pub mod material;
mod sketch;
pub mod hardware;
pub mod motion;
pub mod value;

use panda_geom::{Frame, Vec3};
use panda_kernel::{Body, FacePlace};
use panda_lang::ast::{File, Item};
use panda_lang::{Diag, Severity};
use std::collections::HashMap;
use std::time::Instant;
pub use value::Value;

pub use digest::{digest, json};

pub struct Model {
    pub design: Option<(String, Option<String>)>,
    pub params: Vec<ParamReport>,
    pub parts: Vec<PartModel>,
    pub checks: Vec<CheckReport>,
    pub notes: Vec<String>,
    pub diags: Vec<Diag>,
    pub elapsed_ms: f64,
    /// Joints from `assembly` blocks: how parts move.
    pub joints: Vec<motion::Joint>,
    /// Parts made, hardware bought, reference parts.
    pub bom: Vec<hardware::BomLine>,
}

impl Model {
    pub fn errors(&self) -> usize {
        self.diags.iter().filter(|d| d.severity == Severity::Error).count()
    }
}

pub struct ParamReport {
    pub name: String,
    pub value: String,
    pub source: Option<String>,
}

pub struct PartModel {
    pub name: String,
    pub reference: bool,
    pub material: Option<String>,
    pub body: Option<Body>,
    pub features: Vec<FeatureReport>,
    pub(crate) feats: Vec<FeatInfo>,
    pub(crate) failed: Vec<String>,
    /// Holes a screw passes through (clearance, countersunk, counterbored): feature, screw
    /// size, nominal diameter, and each entry frame (the screw runs along -z).
    pub(crate) screws: Vec<(String, String, f64, Vec<Frame>)>,
    /// Where the last shape feature landed in the world (for a cut: the part of the cutter
    /// inside the part before the cut).
    pub(crate) last_extent: Option<(Vec3, Vec3)>,
    /// Volume of the body the last feature made, if it measured it.
    pub(crate) last_volume: Option<f64>,
    /// Features that added material (the first one included).
    pub(crate) added: Vec<String>,
    /// Thread features, where they are (for checking that mating threads fit).
    pub(crate) threads: Vec<checks::ThreadRec>,
}

pub struct FeatureReport {
    pub name: String,
    pub summary: String,
    pub status: Status,
    /// Volume of the part after this feature, mm³.
    pub volume: Option<f64>,
    pub ms: f64,
    /// World box the feature occupies: lo, hi.
    pub extent: Option<(Vec3, Vec3)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Ok,
    Failed,
    /// Not built because a feature it uses failed.
    Skipped(String),
    /// Not built: the language accepts it, the kernel does not do it yet.
    Unsupported,
}

#[derive(Debug)]
pub struct CheckReport {
    pub text: String,
    pub pass: Option<bool>,
    pub detail: String,
}

/// What a feature made: one instance per placement, with the faces it created.
#[derive(Clone, Debug)]
pub(crate) struct FeatInfo {
    pub name: String,
    pub instances: Vec<Inst>,
}

#[derive(Clone, Debug)]
pub(crate) struct Inst {
    pub frame: Frame,
    /// Faces the feature created, by role, as placement targets (flat faces only).
    pub faces: Vec<(String, Option<FacePlace>)>,
    pub centroid: Vec3,
    /// Instance number in face names (0 when the feature has one instance).
    pub number: u32,
    /// The plane the feature was placed on (a point and its normal): where its rim is, even
    /// when the feature leans (`tilt`).
    pub entry: (Vec3, Vec3),
}

pub(crate) struct Ev {
    pub vars: HashMap<String, Value>,
    pub parts: Vec<PartModel>,
    pub part_index: HashMap<String, usize>,
    pub diags: Vec<Diag>,
    /// `component` items by name, and bodies already built for a set of arguments.
    pub components: HashMap<String, panda_lang::ast::Component>,
    pub comp_cache: HashMap<String, Result<panda_kernel::Body, String>>,
    pub building: Vec<String>,
    /// The design file's folder, for `use "…"`.
    pub base_dir: Option<std::path::PathBuf>,
    /// Components from other files: the file's name, its text and the `use` line.
    pub comp_origin: HashMap<String, (String, String, panda_lang::diag::Span)>,
}

pub fn evaluate(src: &str) -> Model {
    evaluate_in(src, None)
}

/// Evaluate a design whose file is in `dir` (where `use "…"` finds other files).
pub fn evaluate_in(src: &str, dir: Option<&std::path::Path>) -> Model {
    let t0 = Instant::now();
    let (file, diags) = panda_lang::check(src);
    let syntax_errors = diags.iter().any(|d| d.code.starts_with("E01"));
    let mut ev = Ev { vars: HashMap::new(), parts: Vec::new(), part_index: HashMap::new(), diags, components: HashMap::new(), comp_cache: HashMap::new(), building: Vec::new(), base_dir: dir.map(|d| d.to_path_buf()), comp_origin: HashMap::new() };
    let mut model = Model {
        design: None,
        params: Vec::new(),
        parts: Vec::new(),
        checks: Vec::new(),
        notes: Vec::new(),
        diags: Vec::new(),
        elapsed_ms: 0.0,
        joints: Vec::new(),
        bom: Vec::new(),
    };
    if !syntax_errors {
        run(&mut ev, &file, &mut model);
    }
    // One report per location and code.
    let mut seen = Vec::new();
    ev.diags.retain(|d| {
        let k = (d.code, d.span);
        if seen.contains(&k) {
            false
        } else {
            seen.push(k);
            true
        }
    });
    ev.diags.sort_by_key(|d| d.span.start);
    model.diags = ev.diags;
    model.parts = ev.parts;
    model.elapsed_ms = t0.elapsed().as_secs_f64() * 1e3;
    model
}

/// Components of a file named by `use`, and of the files it uses in turn.
fn load_use(ev: &mut Ev, dir: Option<std::path::PathBuf>, path: &str, at: panda_lang::diag::Span, seen: &mut Vec<std::path::PathBuf>) {
    let full = match &dir {
        Some(d) => d.join(path),
        None => std::path::PathBuf::from(path),
    };
    if seen.contains(&full) {
        return;
    }
    seen.push(full.clone());
    let text = match std::fs::read_to_string(&full) {
        Ok(t) => t,
        Err(e) => {
            ev.diags.push(Diag::error("E0563", format!("cannot read `{path}`: {e}"), at).fix("the path is relative to this design's file"));
            return;
        }
    };
    let (lib, diags) = panda_lang::check(&text);
    if let Some(d) = diags.iter().find(|d| d.severity == Severity::Error) {
        let line = text[..d.span.start as usize].matches('\n').count() + 1;
        let mut e = Diag::error("E0563", format!("`{path}` has errors: {} (its line {line})", d.message), at);
        if let Some(f) = &d.fix {
            e = e.fix(f.clone());
        }
        ev.diags.push(e);
        return;
    }
    let here = full.parent().map(|p| p.to_path_buf());
    let mut n = 0;
    for it in &lib.items {
        match it {
            Item::Use { path: p2, .. } => load_use(ev, here.clone(), p2, at, seen),
            Item::Component(c) => {
                ev.components.insert(c.name.name.clone(), c.clone());
                ev.comp_origin.insert(c.name.name.clone(), (path.to_string(), text.clone(), at));
                n += 1;
            }
            _ => {}
        }
    }
    if n == 0 {
        ev.diags.push(Diag::warning("W0563", format!("`{path}` has no components to use"), at).fix("`use` brings in a file's `component` blocks; parts in it are not built here"));
    }
}

fn run(ev: &mut Ev, file: &File, model: &mut Model) {
    let mut seen = Vec::new();
    for it in &file.items {
        if let Item::Use { path, span } = it {
            let dir = ev.base_dir.clone();
            load_use(ev, dir, path, *span, &mut seen);
        }
    }
    for it in &file.items {
        if let Item::Component(c) = it {
            ev.components.insert(c.name.name.clone(), c.clone());
        }
    }
    run_items(ev, file, model);
    let (pairs, clashes) = overlaps(ev, file);
    let joints = motion::joints(ev, file);
    let moving = motion::check(ev, file, model, &joints);
    motion::locked(ev, file);
    checks::thin_walls(ev, file);
    model.notes.extend(checks::thread_pairs(ev, file));
    model.joints = joints;
    screw_paths(ev, file, model);
    let bom = hardware::check(ev, file, model);
    if let Some(n) = hardware::note(&bom) {
        model.notes.push(n);
    }
    model.bom = bom;
    // Say what was checked, so a clean build is not read as "the design works".
    let has_ref = ev.parts.iter().any(|p| p.reference);
    let mut checked = vec!["the solids are valid and closed".to_string()];
    if pairs > 0 {
        checked.push(format!("{pairs} pair{} of parts for overlap ({clashes} overlap)", if pairs == 1 { "" } else { "s" }));
    }
    if moving > 0 {
        checked.push(format!("{moving} joint{} through {} range of motion", if moving == 1 { "" } else { "s" }, if moving == 1 { "its" } else { "their" }));
    }
    checked.push("walls at least 0.8 mm thick".to_string());
    let mut not = vec!["strength", "overhangs and supports (the slicer's job)", "whether it does its job (write measurable needs as `check` lines; render it and look)"];
    if !has_ref {
        not.insert(0, "fit to anything not modelled (add the phone, board or shaft as a `reference` part)");
    }
    // A part someone rounded: which outside edges are still sharp, so a missed corner shows.
    for pm in ev.parts.iter().filter(|p| !p.reference) {
        let rounded = pm.features.iter().any(|f| matches!(f.status, Status::Ok) && (f.summary.starts_with("fillet") || f.summary.starts_with("chamfer")));
        let Some(b) = &pm.body else { continue };
        if !rounded {
            continue;
        }
        // Only edges that run into a round or bevel: a corner left sharp where a rounded
        // outline stops is the usual miss; hole rims and vents elsewhere are not.
        let blends: Vec<&str> = pm.features.iter().filter(|f| f.summary.starts_with("fillet") || f.summary.starts_with("chamfer")).map(|f| f.name.as_str()).collect();
        let mut touched = std::collections::HashSet::new();
        for (i, e) in b.edges.iter().enumerate() {
            if b.edge_faces(panda_kernel::EdgeId(i as u32)).iter().any(|f| blends.contains(&b.faces[f.ix()].tag.feature.as_str())) {
                touched.insert(e.start);
                touched.insert(e.end);
            }
        }
        let mut groups: Vec<(String, Vec<(Vec3, Vec3)>)> = Vec::new();
        for (i, e) in b.edges.iter().enumerate() {
            let id = panda_kernel::EdgeId(i as u32);
            if !(touched.contains(&e.start) || touched.contains(&e.end)) || !panda_kernel::edge_is_sharp_outside(b, id) {
                continue;
            }
            if b.edge_faces(id).iter().any(|f| blends.contains(&b.faces[f.ix()].tag.feature.as_str())) {
                continue;
            }
            let key = match e.curve {
                panda_geom::Curve::Line { dir, .. } => {
                    let d = dir.normalized();
                    if d.x.abs() > 1.0 - 1e-6 { "along x" } else if d.y.abs() > 1.0 - 1e-6 { "along y" } else if d.z.abs() > 1.0 - 1e-6 { "along z" } else { "slanted" }
                }
                _ => "curved",
            }
            .to_string();
            let (lo, hi) = e.curve.bounds(e.t0, e.t1);
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, v)) => v.push((lo, hi)),
                None => groups.push((key, vec![(lo, hi)])),
            }
        }
        if groups.is_empty() {
            continue;
        }
        let sp = |a: f64, b: f64| {
            let (a, b) = (panda_lang::units::trim((a * 10.0).round() / 10.0), panda_lang::units::trim((b * 10.0).round() / 10.0));
            if a == b { a } else { format!("{a}..{b}") }
        };
        let total: usize = groups.iter().map(|(_, v)| v.len()).sum();
        let text: Vec<String> = groups
            .iter()
            .map(|(k, v)| {
                if v.len() <= 4 {
                    let each: Vec<String> = v.iter().map(|(lo, hi)| format!("[x {}, y {}, z {}]", sp(lo.x, hi.x), sp(lo.y, hi.y), sp(lo.z, hi.z))).collect();
                    format!("{} {k} {}", v.len(), each.join(" "))
                } else {
                    let (lo, hi) = v.iter().fold((v[0].0, v[0].1), |(l, h), (a, b)| (l.min(*a), h.max(*b)));
                    format!("{} {k} within [x {}, y {}, z {}]", v.len(), sp(lo.x, hi.x), sp(lo.y, hi.y), sp(lo.z, hi.z))
                }
            })
            .collect();
        model.notes.push(format!("sharp outside edges running into the rounds on `{}`: {total} ({})", pm.name, text.join("; ")));
    }
    let near = gaps(ev);
    if !near.is_empty() {
        model.notes.push(format!("gaps between parts: {}", near.join("; ")));
    }
    // Hollows made to hold something (a slot, a pocket, a cup's cavity) with nothing modelled
    // in them: their fit is unchecked. Listed with their sizes, to compare with what goes in.
    let refs: Vec<(Vec3, Vec3)> = ev.parts.iter().filter(|p| p.reference).filter_map(|p| p.body.as_ref()?.bounds()).collect();
    let mut empty: Vec<String> = Vec::new();
    for pm in ev.parts.iter().filter(|p| !p.reference) {
        let mut prev: Option<f64> = None;
        for f in &pm.features {
            let v = f.volume;
            let removed = match (prev, v) {
                (Some(a), Some(b)) => a - b,
                _ => 0.0,
            };
            prev = v.or(prev);
            let Some((lo, hi)) = f.extent else { continue };
            let blind = !f.summary.contains("through") && !f.summary.starts_with("hole") && !f.summary.starts_with("shell");
            if f.status != Status::Ok || removed < 300.0 || !blind {
                continue;
            }
            let held = refs.iter().any(|(rl, rh)| rl.x < hi.x && rh.x > lo.x && rl.y < hi.y && rh.y > lo.y && rl.z < hi.z && rh.z > lo.z);
            if !held {
                let d = hi - lo;
                empty.push(format!("`{}.{}` {} x {} x {} mm", pm.name, f.name, panda_lang::units::trim((d.x * 10.0).round() / 10.0), panda_lang::units::trim((d.y * 10.0).round() / 10.0), panda_lang::units::trim((d.z * 10.0).round() / 10.0)));
            }
        }
    }
    if !empty.is_empty() {
        let n = empty.len();
        empty.truncate(6);
        model.notes.push(format!(
            "hollows with nothing modelled in them: {}{}. If one holds something (a card, a phone, a pen, a board), compare its real size with these, or add it as a `reference` part there so the build checks the fit",
            empty.join(", "),
            if n > 6 { format!(" and {} more", n - 6) } else { String::new() }
        ));
    }
    if ev.parts.iter().any(|p| p.body.is_some()) {
        model.notes.push(format!("checked: {}. Not checked: {}", checked.join("; "), not.join(", ")));
    }
}

/// How close each pair of parts comes, for pairs within `REACH` of each other that do not
/// overlap: touching, or the gap and where it is smallest. Fits, rests-on and clearances
/// become numbers instead of guesses from a picture.
fn gaps(ev: &Ev) -> Vec<String> {
    const REACH: f64 = 10.0;
    let params = panda_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.1 };
    let meshes: Vec<Option<panda_kernel::Mesh>> =
        ev.parts.iter().map(|p| p.body.as_ref().map(|b| panda_kernel::tessellate(b, &params))).collect();
    let mut out = Vec::new();
    let mut far = 0;
    let n = ev.parts.len();
    for i in 0..n {
        for j in i + 1..n {
            if ev.parts[i].reference && ev.parts[j].reference {
                continue;
            }
            let (Some(a), Some(b)) = (&meshes[i], &meshes[j]) else { continue };
            let (Some(ba), Some(bb)) = (mesh_box(a), mesh_box(b)) else { continue };
            if box_gap(&ba, &bb) > REACH {
                far += 1;
                continue;
            }
            // Pairs that overlap are reported as W0520 already.
            let inside = ev.diags.iter().any(|g| {
                g.code == "W0520"
                    && g.message.contains(&format!("`{}`", ev.parts[i].name))
                    && g.message.contains(&format!("`{}`", ev.parts[j].name))
            });
            if inside {
                continue;
            }
            let mut touch: Vec<Vec3> = Vec::new();
            let (d1, p1) = nearest(a, b, REACH, &mut touch);
            let (d2, p2) = nearest(b, a, REACH, &mut touch);
            let (d, p) = if d1 <= d2 { (d1, p1) } else { (d2, p2) };
            if !d.is_finite() {
                far += 1;
                continue;
            }
            let at = format!("({}, {}, {})", trim1(p.x), trim1(p.y), trim1(p.z));
            let (na, nb) = (&ev.parts[i].name, &ev.parts[j].name);
            if d < TOUCH {
                out.push(format!("`{na}` touches `{nb}` {}", contact_areas(&touch)));
            } else {
                out.push(format!("`{na}` to `{nb}` {} mm at the closest, near {at}", trim2(d)));
            }
        }
    }
    if far > 0 && !out.is_empty() {
        out.push(format!("{far} other pair{} more than {REACH} mm apart", if far == 1 { "" } else { "s" }));
    }
    out
}

const TOUCH: f64 = 0.03;

/// Where two parts touch, from the mesh points that lie on the other part: the separate
/// patches (points within 3 mm of each other) and each one's extent.
fn contact_areas(pts: &[Vec3]) -> String {
    const LINK: f64 = 3.0;
    let n = pts.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let cell = |p: Vec3| ((p.x / LINK).floor() as i64, (p.y / LINK).floor() as i64, (p.z / LINK).floor() as i64);
    let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, &p) in pts.iter().enumerate() {
        grid.entry(cell(p)).or_default().push(i);
    }
    for (i, &p) in pts.iter().enumerate() {
        let c = cell(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(v) = grid.get(&(c.0 + dx, c.1 + dy, c.2 + dz)) {
                        for &j in v {
                            if j > i && pts[j].distance(p) < LINK {
                                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                                if a != b {
                                    parent[a] = b;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let mut by: HashMap<usize, (Vec3, Vec3)> = HashMap::new();
    for (i, &p) in pts.iter().enumerate() {
        let r = root(&mut parent, i);
        let e = by.entry(r).or_insert((p, p));
        e.0 = e.0.min(p);
        e.1 = e.1.max(p);
    }
    let mut groups: Vec<(Vec3, Vec3, ())> = by.into_values().map(|(a, b)| (a, b, ())).collect();
    groups.sort_by(|a, b| (a.0.x, a.0.y, a.0.z).partial_cmp(&(b.0.x, b.0.y, b.0.z)).unwrap_or(std::cmp::Ordering::Equal));
    let span = |a: f64, b: f64| if trim1(a) == trim1(b) { trim1(a) } else { format!("{}..{}", trim1(a), trim1(b)) };
    let area = |lo: Vec3, hi: Vec3| format!("x {}, y {}, z {}", span(lo.x, hi.x), span(lo.y, hi.y), span(lo.z, hi.z));
    match groups.len() {
        0 => String::new(),
        1 => format!("over {}", area(groups[0].0, groups[0].1)),
        n if n <= 6 => format!(
            "in {n} places: {}",
            groups.iter().map(|g| format!("[{}]", area(g.0, g.1))).collect::<Vec<_>>().join(", ")
        ),
        n => {
            let (lo, hi) = groups.iter().fold((groups[0].0, groups[0].1), |(l, h), g| (l.min(g.0), h.max(g.1)));
            format!("in {n} places within {}", area(lo, hi))
        }
    }
}

fn trim1(x: f64) -> String {
    panda_lang::units::trim((x * 10.0).round() / 10.0)
}

fn trim2(x: f64) -> String {
    panda_lang::units::trim((x * 100.0).round() / 100.0)
}

fn mesh_box(m: &panda_kernel::Mesh) -> Option<(Vec3, Vec3)> {
    let mut it = m.positions.iter();
    let f = *it.next()?;
    Some(it.fold((f, f), |(lo, hi), &p| (lo.min(p), hi.max(p))))
}

fn box_gap(a: &(Vec3, Vec3), b: &(Vec3, Vec3)) -> f64 {
    let dx = (a.0.x - b.1.x).max(b.0.x - a.1.x).max(0.0);
    let dy = (a.0.y - b.1.y).max(b.0.y - a.1.y).max(0.0);
    let dz = (a.0.z - b.1.z).max(b.0.z - a.1.z).max(0.0);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// The triangles of a mesh whose faces pass `keep`, as a mesh of their own.
fn sub_mesh(m: &panda_kernel::Mesh, keep: impl Fn(panda_kernel::FaceId) -> bool) -> panda_kernel::Mesh {
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut out = panda_kernel::Mesh { positions: Vec::new(), triangles: Vec::new(), tri_face: Vec::new() };
    for (t, f) in m.triangles.iter().zip(&m.tri_face) {
        if !keep(*f) {
            continue;
        }
        let mut tri = [0u32; 3];
        for k in 0..3 {
            tri[k] = *map.entry(t[k]).or_insert_with(|| {
                out.positions.push(m.positions[t[k] as usize]);
                out.positions.len() as u32 - 1
            });
        }
        out.triangles.push(tri);
        out.tri_face.push(*f);
    }
    out
}

/// How close an added feature's faces come to each other feature's (within `reach`): those it
/// touches (distance 0) and those it nearly meets, with the nearest point.
pub(crate) fn feature_gaps(body: &Body, name: &str, others: &[String], reach: f64) -> Vec<(String, f64, Vec3)> {
    let m = panda_kernel::tessellate(body, &panda_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.2 });
    let mine = sub_mesh(&m, |f| body.faces[f.ix()].tag.feature == name);
    if mine.triangles.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for o in others.iter().filter(|o| o.as_str() != name) {
        let theirs = sub_mesh(&m, |f| body.faces[f.ix()].tag.feature == *o);
        if theirs.triangles.is_empty() {
            continue;
        }
        let mut touch = Vec::new();
        let (d1, p1) = nearest(&mine, &theirs, reach, &mut touch);
        let (d2, p2) = nearest(&theirs, &mine, reach, &mut touch);
        let (d, p) = if d1 <= d2 { (d1, p1) } else { (d2, p2) };
        if d < reach {
            out.push((o.clone(), d, p));
        }
    }
    out
}

/// The thinnest material between a cut feature's faces and the rest of the part, leaving out
/// the faces it was cut through (they meet it): the web left around a hole. Only material
/// counts, so the gap's middle must be inside the part.
pub(crate) fn web_around(body: &Body, name: &str, axis: Vec3, reach: f64) -> Option<(f64, Vec3)> {
    let mine_ids: Vec<usize> = (0..body.faces.len()).filter(|&i| body.faces[i].tag.feature == name).collect();
    if mine_ids.is_empty() {
        return None;
    }
    let mut skip: std::collections::HashSet<usize> = mine_ids.iter().copied().collect();
    for &i in &mine_ids {
        for &l in &body.faces[i].loops {
            for c in &body.loops[l.ix()].coedges {
                for f in body.edge_faces(body.coedges[c.ix()].edge) {
                    skip.insert(f.ix());
                }
            }
        }
    }
    let m = panda_kernel::tessellate(body, &panda_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.2 });
    // From the hole's walls (its bore, countersink, counterbore), not the floor of a blind hole.
    let mine = sub_mesh(&m, |f| body.faces[f.ix()].tag.feature == name && body.faces[f.ix()].tag.role != "floor");
    // Sideways material only: faces square to the hole's axis (the floor under a blind hole,
    // the part's top and bottom) are not the web around it.
    let square = |f: panda_kernel::FaceId| matches!(body.surface_of(f), panda_geom::Surface::Plane { frame } if frame.z.cross(axis).length() < 1e-6);
    let rest = sub_mesh(&m, |f| !skip.contains(&f.ix()) && !square(f));
    if rest.triangles.is_empty() {
        return None;
    }
    let mut touch = Vec::new();
    let (d1, p1) = nearest(&mine, &rest, reach, &mut touch);
    let (d2, p2) = nearest(&rest, &mine, reach, &mut touch);
    let (d, p) = if d1 <= d2 { (d1, p1) } else { (d2, p2) };
    // The thinnest point is often on the part's top or bottom face: there some rays start
    // into the material and some out of it. Material if any says inside.
    let solid = [(0.31, 0.52, 0.795), (0.31, 0.52, -0.795), (-0.62, 0.41, 0.3), (0.57, -0.44, -0.2)]
        .iter()
        .any(|&(x, y, z)| panda_kernel::ray_hits(body, p, panda_geom::v3(x, y, z).normalized()).len() % 2 == 1);
    (d < reach && d > 1e-3 && solid).then_some((d, p))
}

/// The smallest distance from a vertex of `a` to a triangle of `b` (within `reach`), and the
/// midpoint of that shortest segment.
fn nearest(a: &panda_kernel::Mesh, b: &panda_kernel::Mesh, reach: f64, touch: &mut Vec<Vec3>) -> (f64, Vec3) {
    let Some(bb) = mesh_box(b) else { return (f64::INFINITY, Vec3::default()) };
    let pad = panda_geom::v3(reach, reach, reach);
    let (lo, hi) = (bb.0 - pad, bb.1 + pad);
    let tree = TriTree::new(b);
    let mut best = (reach, Vec3::default(), false);
    // Vertices, and points every millimetre along edges: a straight edge has vertices only at
    // its ends, and a lid on a rim or a phone on a lip touches along it.
    let mut samples: Vec<Vec3> = a.positions.clone();
    let mut seen = std::collections::HashSet::new();
    for t in &a.triangles {
        for k in 0..3 {
            let (i, j) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
            if !seen.insert((i, j)) {
                continue;
            }
            let (p, q) = (a.positions[i as usize], a.positions[j as usize]);
            let n = (p.distance(q) / 1.0).floor() as usize;
            for s in 1..=n {
                samples.push(p + (q - p) * (s as f64 / (n + 1) as f64));
            }
        }
    }
    for &p in &samples {
        if p.x < lo.x || p.y < lo.y || p.z < lo.z || p.x > hi.x || p.y > hi.y || p.z > hi.z {
            continue;
        }
        if let Some((d, q)) = tree.nearest(p, best.0.max(TOUCH)) {
            if d < TOUCH {
                touch.push(p);
            }
            if d < best.0 {
                best = (d, (p + q) * 0.5, true);
            }
        }
    }
    if best.2 { (best.0, best.1) } else { (f64::INFINITY, Vec3::default()) }
}

/// A bounding-volume tree over a mesh's triangles, for nearest-point queries.
struct TriTree {
    tris: Vec<[Vec3; 3]>,
    /// (lo, hi, first child or -(first triangle) - 1, count): leaves hold a run of `order`.
    nodes: Vec<(Vec3, Vec3, i64, usize)>,
    /// Each inner node's right child.
    right: Vec<usize>,
    order: Vec<usize>,
}

impl TriTree {
    fn new(m: &panda_kernel::Mesh) -> TriTree {
        let tris: Vec<[Vec3; 3]> = m
            .triangles
            .iter()
            .map(|t| [m.positions[t[0] as usize], m.positions[t[1] as usize], m.positions[t[2] as usize]])
            .collect();
        let mut t = TriTree { tris, nodes: Vec::new(), right: Vec::new(), order: (0..m.triangles.len()).collect() };
        if !t.order.is_empty() {
            t.build(0, t.order.len());
        }
        t
    }

    fn bounds(&self, a: usize, b: usize) -> (Vec3, Vec3) {
        let v = &self.tris[self.order[a]];
        let mut lo = v[0].min(v[1]).min(v[2]);
        let mut hi = v[0].max(v[1]).max(v[2]);
        for &k in &self.order[a + 1..b] {
            let v = &self.tris[k];
            lo = lo.min(v[0]).min(v[1]).min(v[2]);
            hi = hi.max(v[0]).max(v[1]).max(v[2]);
        }
        (lo, hi)
    }

    fn build(&mut self, a: usize, b: usize) -> usize {
        let (lo, hi) = self.bounds(a, b);
        let me = self.nodes.len();
        self.nodes.push((lo, hi, 0, 0));
        self.right.push(0);
        if b - a <= 8 {
            self.nodes[me].2 = -(a as i64) - 1;
            self.nodes[me].3 = b - a;
            return me;
        }
        let ext = hi - lo;
        let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
        let key = |v: &[Vec3; 3]| {
            let c = v[0] + v[1] + v[2];
            [c.x, c.y, c.z][axis]
        };
        let tris = &self.tris;
        let mid = (a + b) / 2;
        self.order[a..b].select_nth_unstable_by(mid - a, |&i, &j| key(&tris[i]).partial_cmp(&key(&tris[j])).unwrap_or(std::cmp::Ordering::Equal));
        let l = self.build(a, mid);
        let r = self.build(mid, b);
        self.nodes[me].2 = l as i64;
        self.right[me] = r;
        me
    }

    /// The nearest point of the mesh to `p`, if closer than `limit`.
    fn nearest(&self, p: Vec3, limit: f64) -> Option<(f64, Vec3)> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best: Option<(f64, Vec3)> = None;
        let mut lim = limit;
        let mut stack = vec![0usize];
        while let Some(n) = stack.pop() {
            let (lo, hi, c, cnt) = self.nodes[n];
            let dx = (lo.x - p.x).max(p.x - hi.x).max(0.0);
            let dy = (lo.y - p.y).max(p.y - hi.y).max(0.0);
            let dz = (lo.z - p.z).max(p.z - hi.z).max(0.0);
            if dx * dx + dy * dy + dz * dz >= lim * lim {
                continue;
            }
            if c < 0 {
                let a = (-c - 1) as usize;
                for &k in &self.order[a..a + cnt] {
                    let v = &self.tris[k];
                    let q = closest_on_triangle(p, v[0], v[1], v[2]);
                    let d = p.distance(q);
                    if d < lim {
                        lim = d.max(1e-9);
                        best = Some((d, q));
                    }
                }
            } else {
                stack.push(self.right[n]);
                stack.push(c as usize);
            }
        }
        best
    }
}

/// Closest point to `p` on triangle abc (Ericson, Real-Time Collision Detection 5.1.5).
fn closest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// Where each screw through a clearance hole first bites: follow its path past the hole and
/// find the first material, in any part. A screw that meets nothing holds nothing.
fn screw_paths(ev: &mut Ev, file: &File, model: &mut Model) {
    const REACH: f64 = 40.0;
    let span_of = |n: &str| file.items.iter().find_map(|i| if let Item::Part(p) = i && p.name.name == n { Some(p.name.span) } else { None }).unwrap_or_default();
    let mut warns: Vec<Diag> = Vec::new();
    for pm in ev.parts.iter() {
        for (feat, size, d, frames0) in &pm.screws {
          // A bought part's through hole takes a screw from either end (a drawer front's holes,
          // screwed from behind into the pull): try both, keep the end that bites into the design.
          let mut cands: Vec<(Vec<Frame>, &str)> = vec![(frames0.clone(), "")];
          if pm.reference {
              let back: Vec<Frame> = frames0
                  .iter()
                  .filter_map(|fr| {
                      let b = pm.body.as_ref()?;
                      let o = fr.origin + fr.x * (1.6 * d) - fr.z * 1e-3;
                      let th = panda_kernel::ray_hits(b, o, -fr.z).into_iter().map(|(t, _)| t + 1e-3).filter(|t| *t > 2e-3).fold(f64::INFINITY, f64::min);
                      th.is_finite().then(|| Frame { origin: fr.origin - fr.z * th, x: fr.x, y: -fr.y, z: -fr.z })
                  })
                  .collect();
              if back.len() == frames0.len() {
                  cands.push((back, " (from the far side)"));
              }
          }
          for (frames, side) in &cands {
            let frames = frames;
            // Per hole: the nearest material along the thread's outside (just inside the
            // screw's radius, so a pilot hole does not hide the boss around it).
            let mut found: Vec<(f64, String)> = Vec::new();
            for fr in frames {
                let dir = -fr.z;
                let mut best: Option<(f64, String)> = None;
                for k in 0..4 {
                    let a = std::f64::consts::FRAC_PI_2 * k as f64 + 0.3;
                    let o = fr.origin + (fr.x * a.cos() + fr.y * a.sin()) * (0.45 * d);
                    let mut first: Option<(f64, String)> = None;
                    for q in ev.parts.iter() {
                        let Some(b) = &q.body else { continue };
                        for (t, _) in panda_kernel::ray_hits(b, o, dir) {
                            if t > 0.05 && t <= REACH && first.as_ref().is_none_or(|(ft, _)| t < *ft) {
                                first = Some((t, q.name.clone()));
                            }
                        }
                    }
                    // The screw bites where all of its sides have met material.
                    match (&best, first) {
                        (_, None) => {
                            best = None;
                            break;
                        }
                        (None, Some(f)) if k == 0 => best = Some(f),
                        (Some((bt, _)), Some((t, n))) if t > *bt => best = Some((t, n)),
                        _ => {}
                    }
                }
                found.push(best.unwrap_or((f64::INFINITY, String::new())));
            }
            let n = frames.len();
            let misses = found.iter().filter(|(t, _)| !t.is_finite()).count();
            let hits: Vec<&(f64, String)> = found.iter().filter(|(t, _)| t.is_finite()).collect();
            // The hole's own material: from the face to where the part ends, just outside the hole.
            let own = pm.body.as_ref().and_then(|b| {
                let fr = frames.first()?;
                let o = fr.origin + fr.x * (1.6 * d) - fr.z * 1e-3;
                let ts: Vec<f64> = panda_kernel::ray_hits(b, o, -fr.z).into_iter().map(|(t, _)| t + 1e-3).filter(|t| *t > 2e-3).collect();
                ts.into_iter().fold(None, |m: Option<f64>, t| Some(m.map_or(t, |m| m.min(t))))
            });
            // A bought part's holes matter only where a screw through them reaches the design.
            if pm.reference && hits.iter().all(|(_, p)| ev.parts.iter().any(|q| q.name == *p && q.reference)) {
                continue;
            }
            let t = |x: f64| panda_lang::units::trim(x);
            let what = if hits.is_empty() {
                // Into something not modelled (a wall, a panel): that surface lies flat against
                // the face the screws come out of. If the part itself reaches past that face,
                // a flat surface there would run into it, so the heads are on the wrong side.
                let headed = pm.features.iter().any(|f| f.name == *feat && (f.summary.contains("countersunk") || f.summary.contains("counterbore")));
                let fr = frames.first();
                let past = match (headed, fr, own, pm.body.as_ref().and_then(|b| b.bounds())) {
                    (true, Some(fr), Some(th), Some((lo, hi))) => {
                        let dir = -fr.z;
                        let exit = fr.origin + dir * th;
                        let corners = (0..8).map(|i| Vec3 { x: if i & 1 == 0 { lo.x } else { hi.x }, y: if i & 2 == 0 { lo.y } else { hi.y }, z: if i & 4 == 0 { lo.z } else { hi.z } });
                        let reach = corners.map(|c| (c - exit).dot(dir)).fold(f64::NEG_INFINITY, f64::max);
                        (reach > 1.0).then_some((reach, exit, dir))
                    }
                    _ => None,
                };
                if let Some((reach, exit, dir)) = past {
                    let way = crate::part::lean_name(dir);
                    let axis = way.trim_start_matches(['+', '-']);
                    let at = match axis {
                        "x" => format!(" at x = {}", t(exit.x)),
                        "y" => format!(" at y = {}", t(exit.y)),
                        "z" => format!(" at z = {}", t(exit.z)),
                        _ => String::new(),
                    };
                    warns.push(
                        Diag::warning("W0525", format!("the {size} screws through `{}.{feat}` point {way} and come out of the part{at}, but `{}` reaches {} mm past that: a wall or panel they screw into would run into the part itself", pm.name, pm.name, t(reach)), span_of(&pm.name))
                            .path(format!("{}.{feat}", pm.name))
                            .fix("the heads are on the side that goes against the surface: put the countersinks or counterbores on the other face (the one a screwdriver reaches), so the screws point into the wall"),
                    );
                }
                format!("go into nothing in the design (as screws into a wall should)")
            } else {
                let (lo, hi) = hits.iter().fold((f64::INFINITY, 0.0f64), |(l, h), (t, _)| (l.min(*t), h.max(*t)));
                let mut parts: Vec<&str> = hits.iter().map(|(_, p)| p.as_str()).collect();
                parts.dedup();
                let at = if (hi - lo).abs() < 0.05 { t(lo) } else { format!("{}..{}", t(lo), t(hi)) };
                let gap = match own {
                    Some(th) if lo - th > 0.05 => format!(" (through {} mm of `{}`, then a {} mm gap)", t(th), pm.name, t(lo - th)),
                    _ => String::new(),
                };
                // A screw joining parts that must cross air before it bites: the parts are not
                // held together (no standard screw is long enough to be sure of it).
                if let Some(th) = own
                    && lo - th >= 2.0
                {
                    warns.push(
                        Diag::warning("W0521", format!("the {size} screws through `{}.{feat}` cross a {} mm gap before they reach `{}`: nothing holds them there", pm.name, t(lo - th), parts.join("`, `")), span_of(&pm.name))
                            .path(format!("{}.{feat}", pm.name))
                            .fix("bring the material the screw threads into up to the hole: a post or boss under each hole reaching the part's underside, with a tap hole in it"),
                    );
                }
                let miss = if misses > 0 { format!("; {misses} of {n} meet nothing within {REACH} mm") } else { String::new() };
                format!("first bite into `{}` {at} mm below the hole's face{gap}{miss}", parts.join("`, `"))
            };
            // The driver's path: straight out of the hole's face, as wide as the screw head.
            let head = 0.85 * d; // a socket or pan head's radius
            let mut blocked: Vec<(usize, f64, String)> = Vec::new();
            for (i, fr) in frames.iter().enumerate() {
                let mut first: Option<(f64, String)> = None;
                for k in 0..5 {
                    let o = if k == 0 { fr.origin } else {
                        let a = std::f64::consts::FRAC_PI_2 * k as f64;
                        fr.origin + (fr.x * a.cos() + fr.y * a.sin()) * head
                    } + fr.z * 0.05;
                    for q in ev.parts.iter() {
                        let Some(b) = &q.body else { continue };
                        for (t, _) in panda_kernel::ray_hits(b, o, fr.z) {
                            if t > 0.5 && t <= 150.0 && first.as_ref().is_none_or(|(ft, _)| t < *ft) {
                                first = Some((t, q.name.clone()));
                            }
                        }
                    }
                }
                if let Some((t, q)) = first {
                    blocked.push((i + 1, t, q));
                }
            }
            let reach = if blocked.is_empty() {
                String::new()
            } else {
                let (_, t0, q0) = &blocked[0];
                format!("; DRIVER BLOCKED for {} of {n}: straight out of the hole, `{q0}` is in the way {} mm out", blocked.len(), t(*t0))
            };
            model.notes.push(format!("screws: {size} through `{}.{feat}`{side} x{n} {what}{reach}", pm.name));
            // Blocked by its own part: no assembly order gets a screwdriver in.
            if let Some((i, t0, _)) = blocked.iter().find(|(_, _, q)| *q == pm.name) {
                warns.push(
                    Diag::warning("W0522", format!("no straight screwdriver path to `{}.{feat}` (copy {i}): `{}` itself is in the way {} mm out from the hole", pm.name, pm.name, t(*t0)), span_of(&pm.name))
                        .path(format!("{}.{feat}", pm.name))
                        .fix("move the hole where a driver can reach it straight on, or cut an access hole in front of it"),
                );
            }
          }
        }
    }
    ev.diags.extend(warns);
}

/// Parts share one coordinate system and are placed where they are assembled, so two parts
/// filling the same space is almost always a mistake: say where, and how much.
fn overlaps(ev: &mut Ev, file: &File) -> (usize, usize) {
    let (mut pairs, mut clashes) = (0, 0);
    let spans: Vec<panda_lang::Span> = file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(p.name.span) } else { None }).collect();
    let n = ev.parts.len().min(spans.len());
    let mut meshes: Vec<Option<checks::Bvh>> = (0..n).map(|_| None).collect();
    for i in 0..n {
        for j in i + 1..n {
            // Bought objects touching each other are not this design's business.
            if ev.parts[i].reference && ev.parts[j].reference {
                continue;
            }
            pairs += 1;
            let (Some(a), Some(b)) = (&ev.parts[i].body, &ev.parts[j].body) else { continue };
            let (Some((alo, ahi)), Some((blo, bhi))) = (a.bounds(), b.bounds()) else { continue };
            let gap = 1e-6;
            if alo.x >= bhi.x - gap || blo.x >= ahi.x - gap || alo.y >= bhi.y - gap || blo.y >= ahi.y - gap || alo.z >= bhi.z - gap || blo.z >= ahi.z - gap {
                continue;
            }
            // Apart or only touching by their meshes: no exact intersection to compute.
            let mesh = |k: usize, m: &mut Vec<Option<checks::Bvh>>| {
                if m[k].is_none() {
                    m[k] = ev.parts[k].body.as_ref().map(|b| checks::Bvh::new(panda_kernel::tessellate(b, &panda_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.2 })));
                }
            };
            mesh(i, &mut meshes);
            mesh(j, &mut meshes);
            if let (Some(ma), Some(mb)) = (&meshes[i], &meshes[j])
                && !checks::meshes_may_overlap(ma, mb)
            {
                continue;
            }
            let Ok(common) = panda_kernel::boolean(a, b, panda_kernel::BoolOp::Intersect) else { continue };
            let mp = panda_kernel::mass_props(&common);
            // Below a hundredth of a cubic millimetre: tangent contact or rounding (meshed
            // gear teeth), far under any printing clearance.
            if mp.volume <= 1e-2 {
                continue;
            }
            let (lo, hi) = common.bounds().unwrap_or_default();
            let (na, nb) = (ev.parts[i].name.clone(), ev.parts[j].name.clone());
            clashes += 1;
            ev.diags.push(
                Diag::warning(
                    "W0520",
                    format!(
                        "parts `{na}` and `{nb}` overlap: {} mm³ of both, within x {}..{}, y {}..{}, z {}..{}",
                        panda_lang::units::trim(mp.volume),
                        panda_lang::units::trim(lo.x),
                        panda_lang::units::trim(hi.x),
                        panda_lang::units::trim(lo.y),
                        panda_lang::units::trim(hi.y),
                        panda_lang::units::trim(lo.z),
                        panda_lang::units::trim(hi.z)
                    ),
                    spans[j],
                )
                .fix("parts are placed where they are assembled: move one, or make room for the other (clearance, a pocket, turning it with `spin`)"),
            );
        }
    }
    (pairs, clashes)
}

fn run_items(ev: &mut Ev, file: &File, model: &mut Model) {
    let mut n_parts = 0;
    for item in &file.items {
        if let Item::Part(p) = item {
            ev.part_index.insert(p.name.name.clone(), n_parts);
            n_parts += 1;
        }
    }
    for item in &file.items {
        match item {
            Item::Design { name, title, .. } => model.design = Some((name.name.clone(), title.clone())),
            Item::Param(p) => {
                if let Some(r) = ev.param(p) {
                    model.params.push(r);
                }
            }
            Item::Let { name, value, .. } => match ev.eval(value, None, false) {
                Ok(v) => {
                    ev.vars.insert(name.name.clone(), v);
                }
                Err(e) => ev.report(e, None),
            },
            Item::Part(p) => {
                let mark = ev.diags.len();
                let pm = ev.part(p);
                joined_later(ev, &pm, mark);
                ev.parts.push(pm);
            }
            // Registered before the items are run: built where they are used.
            Item::Component(_) | Item::Use { .. } => {}
            // Joints are read once every part is built (see `run`).
            Item::Assembly { .. } => {}
            // Checked once every part is built (see `run`).
            Item::Hardware { .. } => {}
            Item::Sketch { name, lines, .. } => sketch::solve(ev, name, lines, model),
            Item::Check { expr, .. } | Item::Require { expr, .. } => {
                let r = ev.check(expr);
                model.checks.push(r);
            }
        }
    }
}

/// An evaluation failure: a diagnostic to report, or a dependency on a feature that failed.
pub(crate) enum Fail {
    D(Diag),
    Cascade(String),
}

impl From<Diag> for Fail {
    fn from(d: Diag) -> Fail {
        Fail::D(d)
    }
}

impl Ev {
    pub fn report(&mut self, f: Fail, path: Option<&str>) {
        if let Fail::D(mut d) = f {
            if let (Some(p), None) = (path, &d.path) {
                d.path = Some(p.to_string());
            }
            self.diags.push(d);
        }
    }
}

/// "Not connected" is said when a feature is added; a later feature (an arm to a hinge knuckle,
/// a rib to a boss) may join it to the part. Drop it for features that end up in the same solid
/// as the part's first feature. (A near miss stays: joined elsewhere, the gap is still there.)
fn joined_later(ev: &mut Ev, pm: &PartModel, mark: usize) {
    let Some(b) = &pm.body else { return };
    let Some(first) = pm.added.first() else { return };
    let shell_of = |feat: &str| -> Vec<usize> {
        b.shells.iter().enumerate().filter(|(_, sh)| sh.faces.iter().any(|f| b.faces[f.0 as usize].tag.feature == feat)).map(|(i, _)| i).collect()
    };
    let main = shell_of(first);
    let tail = ev.diags.split_off(mark);
    for d in tail {
        let feat = d.path.as_deref().and_then(|p| p.strip_prefix(&format!("{}.", pm.name)));
        if d.code == "W0511"
            && let Some(f) = feat
            && shell_of(f).iter().any(|s| main.contains(s))
        {
            continue;
        }
        ev.diags.push(d);
    }
}
