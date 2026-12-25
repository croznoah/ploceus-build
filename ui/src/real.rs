//! The kernel bridge: real `.weave` files evaluated off the UI thread.
//!
//! A [`Doc`] is one open file. Each build runs `ploceus_eval::evaluate_in` on a
//! worker thread, tessellates every part, samples the exact B-rep edges and
//! names every face the way the language does (`part.feature.role`). A finished
//! build is registered under its project and a generation number; the project's
//! `ModelKind::File { id, rev }` then points the renderer, the parts list and
//! picking at it. A build with errors is kept for its diagnostics while the
//! last good one stays on screen.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Instant, SystemTime};

use glam::{Vec3, vec3};

use crate::data::ModelKind;

/// One B-rep face: its Ploceus name and what the face cards show.
#[derive(Clone)]
pub struct Face {
    pub feature: String,
    pub role: String,
    /// Pattern instance (0 when the feature has one instance).
    pub instance: u32,
    /// Faces merged into this one by a boolean, as `feature.role`.
    pub merged: Vec<String>,
    pub area: f64,
    /// Planar faces: the area centroid and the outward normal.
    pub plane: Option<(Vec3, Vec3)>,
    /// "plane", "cylinder", ...
    pub surface: &'static str,
    pub radius: Option<f64>,
}

#[derive(Clone)]
pub struct Feature {
    pub name: String,
    /// "" when built, else why not ("failed", "skipped: ...", "not built yet").
    pub status: String,
}

#[derive(Clone)]
pub struct Part {
    pub name: &'static str,
    pub reference: bool,
    /// It is made here, so it has a material: not a reference, nor a fixed desk or wall.
    pub ours: bool,
    /// What it is made of and how, and which of the two its first line says.
    pub of: Option<ploceus_eval::material::Of>,
    pub material: Option<String>,
    pub made: Option<ploceus_eval::material::Made>,
    /// `color "#e8823a"` in the source; none is drawn in the default blue.
    pub color: Option<egui::Color32>,
    /// A colour for each face, for a bought part made of several things (none: all of one).
    pub look: Vec<egui::Color32>,
    /// Triangles grouped by face (see `face_ranges`), with smooth per-face normals.
    pub tris: Vec<[Vec3; 3]>,
    pub normals: Vec<[Vec3; 3]>,
    pub tri_face: Vec<u32>,
    /// (face, first triangle, triangle count).
    pub face_ranges: Vec<(u32, u32, u32)>,
    pub faces: Vec<Face>,
    /// Exact B-rep edges, sampled; seams between faces of one surface are left out.
    pub edges: Vec<[Vec3; 2]>,
    /// The two faces each of `edges` lies between (the same one twice, for an open edge).
    pub edge_faces: Vec<[u32; 2]>,
    pub lo: Vec3,
    pub hi: Vec3,
    /// mm³
    pub volume: f64,
    pub features: Vec<Feature>,
}

impl Part {
    /// Its weight solid, in what it is made of.
    pub fn grams(&self) -> Option<f64> {
        self.of.map(|o| self.volume * o.row.density / 1000.0)
    }

    /// How the language refers to a face: `part.feature.role`.
    pub fn face_name(&self, face: u32) -> String {
        match self.faces.get(face as usize) {
            Some(f) if !f.feature.is_empty() => format!("{}.{}.{}", self.name, f.feature, f.role),
            Some(f) => format!("{}.{}", self.name, f.role),
            None => self.name.to_string(),
        }
    }

    pub fn feature(&self, name: &str) -> Option<&Feature> {
        self.features.iter().find(|f| f.name == name)
    }
}

pub struct Diag {
    pub error: bool,
    pub code: String,
    pub path: Option<String>,
    pub message: String,
    pub fix: Option<String>,
    /// 1-based line and column of the span start.
    pub line: usize,
    pub col: usize,
    /// Byte offset of the span start.
    pub start: usize,
    /// The file it is in, as an index into `Build::files` (`None`: the design's own file);
    /// `line`, `col` and `start` are in that file.
    pub file: Option<usize>,
}

pub struct Check {
    pub text: String,
    pub pass: Option<bool>,
    pub detail: String,
    /// How it is to look: for eyes to judge, not for the build.
    pub look: bool,
}

/// A `hardware` line, or a reference part from the catalogue, as written and as checked.
pub struct Hardware {
    /// What the build says of it: its words, sizes, source and the design that draws it.
    pub line: ploceus_eval::hardware::Line,
    /// The problems on this line, as indices into `Build::diags`.
    pub diags: Vec<usize>,
}

/// One build of an open file, for the Simulation tab's list: what it changed.
#[derive(Clone)]
pub struct BuildLog {
    pub n: u32,
    /// What it did to the model, in a few words.
    pub change: String,
    /// Checks passed / checks that ran (`None`: the design has none).
    pub checks: Option<(u32, u32)>,
}

pub struct Build {
    /// `design name "description"`.
    pub design: Option<(String, Option<String>)>,
    pub parts: Vec<Part>,
    pub diags: Vec<Diag>,
    pub checks: Vec<Check>,
    pub notes: Vec<String>,
    pub digest: String,
    pub total_ms: f64,
    pub errors: usize,
    pub warnings: usize,
    /// The other files the design reads (`use`, `include`): as shown, and where they are.
    pub files: Vec<(String, PathBuf)>,
    /// Joints from `assembly` blocks, and what the motion check found them running into.
    pub joints: Vec<ploceus_eval::motion::Joint>,
    pub collisions: Vec<ploceus_eval::motion::Collision>,
    /// The design's `hardware` lines, in its own file and the files it reads.
    pub hardware: Vec<Hardware>,
    /// The printer the build checked against (its `printer` block, or the defaults).
    pub machine: ploceus_eval::printer::Printer,
    /// Each made part as it prints: the side down, what needs support there, its mass.
    pub prints: Vec<ploceus_eval::printing::PartPrint>,
    /// Each part that is not printed, looked over for how it is made.
    pub makings: Vec<ploceus_eval::making::Making>,
    /// Each loaded part's strength in each load case, as numbers.
    pub strength: Vec<ploceus_eval::sim::Strength>,
    /// Load cases (`load`, `fixed`, `gravity`, `loadcase`), as the digest's `loads` block says
    /// them, with each load's point, direction and size for the 3D view.
    pub loads: Vec<LoadCase>,
    /// Retained for on-demand field solves, shared with the motion card.
    pub analysis: Option<Arc<ploceus_eval::Model>>,
    /// The build itself, for the Assembly tab: its guide and what it exports.
    pub model: Option<Arc<ploceus_eval::Model>>,
    /// Fingerprint of all sources read by this build for simulation history.
    pub revision: String,
    /// What there is to move by hand, and each closed loop solved over its motion: the motion
    /// card poses the parts from these (`ploceus_eval::drive`).
    pub inputs: Vec<ploceus_eval::drive::Input>,
    pub cycles: Vec<ploceus_eval::drive::Cycle>,
}

/// One load case: its digest head line (`case main: 1 load, 1 support; …`), its lines, and
/// an arrow per load (point, direction, label).
pub struct LoadCase {
    pub name: String,
    pub head: String,
    pub lines: Vec<String>,
    pub arrows: Vec<(Vec3, Vec3, String)>,
}

impl Build {
    /// What it all weighs solid, but for what is only there for reference.
    pub fn grams(&self) -> f64 {
        // (From 0: the sum of no numbers is -0.)
        self.parts.iter().filter(|p| !p.reference).filter_map(Part::grams).fold(0.0, |a, g| a + g)
    }

    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.name == name)
    }

    pub(crate) fn crashed(msg: String) -> Build {
        Build {
            errors: 1,
            diags: vec![Diag {
                error: true,
                code: "PANIC".into(),
                path: None,
                message: format!("the evaluator crashed: {msg}"),
                fix: None,
                line: 1,
                col: 1,
                start: 0,
                file: None,
            }],
            ..Build::empty()
        }
    }

    pub(crate) fn empty() -> Build {
        Build {
            design: None,
            parts: vec![],
            diags: vec![],
            checks: vec![],
            notes: vec![],
            digest: String::new(),
            total_ms: 0.0,
            errors: 0,
            warnings: 0,
            files: vec![],
            joints: vec![],
            collisions: vec![],
            hardware: vec![],
            machine: Default::default(),
            makings: vec![],
            prints: vec![],
            strength: vec![],
            loads: vec![],
            analysis: None,
            model: None,
            revision: String::new(),
            inputs: vec![],
            cycles: vec![],
        }
    }
}

fn v(p: ploceus_geom::Vec3) -> Vec3 {
    vec3(p.x as f32, p.y as f32, p.z as f32)
}

/// Part names live as long as the app (the views key parts by `&'static str`).
pub fn intern(s: &str) -> &'static str {
    static NAMES: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut set = NAMES.get_or_init(Default::default).lock().unwrap();
    if let Some(n) = set.get(s) {
        return n;
    }
    let n: &'static str = Box::leak(s.to_string().into_boxed_str());
    set.insert(n);
    n
}

/// Evaluate `src` (the file at `path`) and prepare everything the views need.
pub fn build(src: &str, path: &Path) -> Build {
    let t0 = Instant::now();
    let model = ploceus_eval::evaluate_in(src, path.parent());
    let file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "design.weave".into());
    let digest = ploceus_eval::digest(&model, src, &file);
    // The viewer fits the whole design, so a part's display quality follows the design's
    // size on screen: a small part in a big assembly is small on screen too.
    let scene = model.parts.iter().filter_map(|pm| pm.body.as_ref()?.bounds()).reduce(|(a, b), (c, d)| (a.min(c), b.max(d))).map_or(100.0, |(lo, hi)| (hi - lo).length());
    let parts = model.parts.iter().filter_map(|pm| pm.body.as_ref().map(|b| part(pm, b, scene))).collect::<Vec<_>>();
    let parts = parts.into_iter().map(|p| with_printer(p, &model.printer)).collect();
    let diags: Vec<Diag> = model
        .diags
        .iter()
        .map(|d| {
            // A problem in another file: at its line there.
            let (file, src, base) = match model.sources.files.iter().enumerate().rev().find(|(_, f)| d.span.start >= f.base) {
                Some((i, f)) => (Some(i), f.text.as_str(), f.base as usize),
                None => (None, src, 0),
            };
            let start = (d.span.start as usize - base).min(src.len());
            let before = &src[..floor_char(src, start)];
            let line = before.matches('\n').count() + 1;
            let col = before.rsplit('\n').next().map(|l| l.chars().count()).unwrap_or(0) + 1;
            Diag {
                error: d.severity == ploceus_lang::Severity::Error,
                code: d.code.to_string(),
                path: d.path.clone(),
                message: d.message.clone(),
                fix: d.fix.clone(),
                line,
                col,
                start,
                file,
            }
        })
        .collect();
    let errors = diags.iter().filter(|d| d.error).count();
    let mut texts: Vec<(Option<usize>, &str)> = vec![(None, src)];
    texts.extend(model.sources.files.iter().enumerate().map(|(i, f)| (Some(i), f.text.as_str())));
    let notes: Vec<String> = model.notes.iter().map(|n| n.text.clone()).collect();
    let hardware = hardware_lines(&model, src, &diags);
    let mut revision = sha1_smol::Sha1::new();
    for (_, text) in texts {
        revision.update(&(text.len() as u64).to_le_bytes());
        revision.update(text.as_bytes());
    }
    let model = Arc::new(model);
    Build {
        design: model.design.clone(),
        parts,
        warnings: diags.len() - errors,
        errors,
        diags,
        checks: model.checks.iter().map(|c| Check { text: c.text.clone(), pass: c.pass, detail: c.detail.clone(), look: c.look.is_some() }).collect(),
        notes,
        digest,
        total_ms: t0.elapsed().as_secs_f64() * 1000.0,
        files: model.sources.files.iter().map(|f| (f.path.clone(), f.full.clone())).collect(),
        joints: model.joints.clone(),
        collisions: model.collisions.clone(),
        hardware,
        machine: model.printer.clone(),
        prints: model.prints.clone(),
        makings: model.makings.clone(),
        strength: model.strength.clone(),
        loads: load_cases(&model),
        inputs: model.inputs.clone(),
        cycles: model.cycles.clone(),
        analysis: (!model.loads.is_empty() || !model.heat.is_empty()).then(|| model.clone()),
        model: Some(model),
        revision: revision.digest().to_string(),
    }
}

/// The design's load cases: the digest's `loads` block split by case, with the arrows.
fn load_cases(model: &ploceus_eval::Model) -> Vec<LoadCase> {
    let text = ploceus_eval::loads::digest_lines(model);
    let mut heads: Vec<(String, Vec<String>)> = vec![];
    for l in text.lines() {
        if let Some(h) = l.strip_prefix("  case ") {
            heads.push((h.to_string(), vec![]));
        } else if let (Some(t), Some(last)) = (l.strip_prefix("    "), heads.last_mut()) {
            last.1.push(t.to_string());
        }
    }
    model
        .loads
        .iter()
        .zip(heads)
        .map(|(c, (head, lines))| LoadCase {
            name: c.name.clone(),
            head,
            lines,
            arrows: c
                .loads
                .iter()
                .filter(|l| l.kind != ploceus_eval::loads::LoadKind::Torque)
                .map(|l| {
                    let r = l.resultant();
                    let d = if r.length() > 1e-9 { r.normalized() } else { l.direction };
                    let size = match l.kind {
                        ploceus_eval::loads::LoadKind::Pressure => format!("{} MPa", trim_num(l.magnitude)),
                        _ => format!("{} N", trim_num(l.magnitude)),
                    };
                    (v(l.point), v(d), size)
                })
                .collect(),
        })
        .collect()
}

fn trim_num(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The design's bought things, where their lines are and the problems reported on them.
fn hardware_lines(model: &ploceus_eval::Model, src: &str, diags: &[Diag]) -> Vec<Hardware> {
    model
        .hardware
        .iter()
        .map(|l| {
            let (file, text, base) = match model.sources.files.iter().enumerate().rev().find(|(_, f)| l.span.start >= f.base) {
                Some((i, f)) => (Some(i), f.text.as_str(), f.base as usize),
                None => (None, src, 0),
            };
            let a = floor_char(text, (l.span.start as usize - base).min(text.len()));
            let z = floor_char(text, (l.span.end as usize - base).min(text.len()));
            Hardware {
                line: l.clone(),
                diags: diags.iter().enumerate().filter(|(_, d)| l.part.is_none() && d.file == file && d.start >= a && d.start <= z).map(|(i, _)| i).collect(),
            }
        })
        .collect()
}

impl Build {
    /// Checks passed and checks that ran (`None`: no check ran).
    pub fn check_tally(&self) -> Option<(u32, u32)> {
        let ran = self.checks.iter().filter(|c| c.pass.is_some()).count() as u32;
        let passed = self.checks.iter().filter(|c| c.pass == Some(true)).count() as u32;
        (ran > 0).then_some((passed, ran))
    }
}

/// What a build changed against the one before it (the last good one).
fn log_entry(n: u32, prev: Option<&Build>, b: &Build) -> BuildLog {
    let plural = |k: usize, w: &str| format!("{k} {w}{}", if k == 1 { "" } else { "s" });
    let (mut changed, mut resized) = (false, false);
    if let Some(prev) = prev {
        for p in &b.parts {
            match prev.part(p.name) {
                Some(q) if ((p.hi - p.lo) - (q.hi - q.lo)).abs().max_element() <= 1e-3 => {
                    changed |= (p.volume - q.volume).abs() > 1e-6 * q.volume.abs().max(1.0) || p.faces.len() != q.faces.len() || (p.lo - q.lo).abs().max_element() > 1e-3;
                }
                // A new part, or one of another size.
                _ => resized = true,
            }
        }
    }
    let removed: Vec<&str> = prev.map(|q| q.parts.iter().filter(|p| b.part(p.name).is_none()).map(|p| p.name).collect()).unwrap_or_default();
    let change = if b.errors > 0 && prev.is_some() {
        format!("{}: the last good build stays shown", plural(b.errors, "error"))
    } else if b.errors > 0 {
        format!("{}: what failed is missing", plural(b.errors, "error"))
    } else if prev.is_none() {
        plural(b.parts.len(), "part")
    } else if !changed && !resized && removed.is_empty() {
        "No change to the model".to_string()
    } else if resized || !removed.is_empty() {
        let mut s = "Sizes changed".to_string();
        if !removed.is_empty() {
            s = format!("Removed {}", removed.join(", "));
        }
        s
    } else {
        "Same sizes, details changed".to_string()
    };
    BuildLog { n, change, checks: b.check_tally() }
}

fn floor_char(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// A part that names no material is of the printer's, if the design gives one.
fn with_printer(mut p: Part, printer: &ploceus_eval::printer::Printer) -> Part {
    use ploceus_eval::material::{Made, Of};
    if p.of.is_none()
        && p.material.is_none()
        && let Some(name) = &printer.material
        && let Some(row) = own(printer, name).or_else(|| ploceus_eval::material::lookup(name))
    {
        p.of = Some(Of { row, made: p.made.unwrap_or(Made::Printed), assumed: false });
    }
    p
}

/// A material the design gives itself.
fn own(printer: &ploceus_eval::printer::Printer, name: &str) -> Option<&'static ploceus_eval::material::Material> {
    printer.own.iter().copied().find(|m| m.name == name)
}

fn part(pm: &ploceus_eval::PartModel, body: &ploceus_kernel::Body, scene_mm: f64) -> Part {
    use ploceus_kernel::{EdgeId, FaceId};
    // Display quality follows how big the design is on screen (half a pixel of chord error
    // with the whole design filling a 2400 px view), never coarser than 0.05 mm so zooming
    // in holds up. Export and the checks mesh at their own fixed tolerances.
    let mut params = ploceus_kernel::display::params_for_pixel(ploceus_kernel::display::pixel_mm(scene_mm, 2400.0));
    params.chord_tol = params.chord_tol.min(0.05);
    params.max_angle = params.max_angle.min(0.2);
    let mesh = ploceus_kernel::tessellate(body, &params);
    let pos: Vec<Vec3> = mesh.positions.iter().map(|p| v(*p)).collect();
    // Group the triangles by face, so each face is one contiguous range.
    let mut order: Vec<usize> = (0..mesh.triangles.len()).collect();
    order.sort_by_key(|&i| mesh.tri_face[i].ix());
    // Smooth normals inside a face: area-weighted triangle normals per (face, vertex).
    let mut acc: HashMap<(u32, u32), Vec3> = HashMap::new();
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let n = (pos[t[1] as usize] - pos[t[0] as usize]).cross(pos[t[2] as usize] - pos[t[0] as usize]);
        for &i in t {
            *acc.entry((f.ix() as u32, i)).or_insert(Vec3::ZERO) += n;
        }
    }
    let mut tris = Vec::with_capacity(order.len());
    let mut normals = Vec::with_capacity(order.len());
    let mut tri_face = Vec::with_capacity(order.len());
    let mut face_ranges: Vec<(u32, u32, u32)> = vec![];
    for &i in &order {
        let t = mesh.triangles[i];
        let f = mesh.tri_face[i].ix() as u32;
        let p = t.map(|k| pos[k as usize]);
        let flat = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        normals.push(t.map(|k| acc.get(&(f, k)).map(|n| n.normalize_or_zero()).filter(|n| *n != Vec3::ZERO).unwrap_or(flat)));
        tris.push(p);
        match face_ranges.last_mut() {
            Some(r) if r.0 == f => r.2 += 1,
            _ => face_ranges.push((f, tri_face.len() as u32, 1)),
        }
        tri_face.push(f);
    }
    let faces = (0..body.faces.len())
        .map(|i| {
            let fid = FaceId(i as u32);
            let face = &body.faces[i];
            let (area, c) = ploceus_kernel::face_area_centroid(body, fid);
            use ploceus_geom::Surface as S;
            let (surface, radius, plane) = match *body.surface_of(fid) {
                S::Plane { frame } => ("plane", None, Some((v(c), v(if face.sense { frame.z } else { -frame.z })))),
                S::Cylinder { radius, .. } => ("cylinder", Some(radius), None),
                S::Cone { radius, .. } => ("cone", Some(radius), None),
                S::Sphere { radius, .. } => ("sphere", Some(radius), None),
                S::Torus { minor, .. } => ("torus", Some(minor), None),
                S::Spline(_) => ("spline", None, None),
            };
            Face {
                feature: face.tag.feature.clone(),
                role: face.tag.role.clone(),
                instance: face.tag.instance,
                merged: face.merged.iter().map(|t| format!("{}.{}", t.feature, t.role)).collect(),
                area,
                plane,
                surface,
                radius,
            }
        })
        .collect();
    let (mut edges, mut edge_faces) = (vec![], vec![]);
    for (i, e) in body.edges.iter().enumerate() {
        let fs = body.edge_faces(EdgeId(i as u32));
        if fs.len() == 2 && body.surface_of(fs[0]).same_domain(body.surface_of(fs[1]), 1e-6) {
            continue;
        }
        let Some(&a) = fs.first() else { continue };
        let sides = [a.0, fs.get(1).unwrap_or(&a).0];
        let n = e.curve.segments_for(e.t1 - e.t0, 0.02, 0.08).max(1);
        let pt = |j: usize| v(e.curve.eval(e.t0 + (e.t1 - e.t0) * j as f64 / n as f64));
        for j in 1..=n {
            edges.push([pt(j - 1), pt(j)]);
            edge_faces.push(sides);
        }
    }
    let (lo, hi) = body.bounds().map(|(a, b)| (v(a), v(b))).unwrap_or((Vec3::ZERO, Vec3::ZERO));
    let features = pm
        .features
        .iter()
        .map(|f| Feature {
            name: f.name.clone(),
            status: match &f.status {
                ploceus_eval::Status::Ok => String::new(),
                ploceus_eval::Status::Failed => "failed".into(),
                ploceus_eval::Status::Skipped(why) => format!("skipped: {why}"),
                ploceus_eval::Status::Unsupported => "not built yet".into(),
            },
        })
        .collect();
    Part {
        name: intern(&pm.name),
        reference: pm.reference,
        ours: !pm.reference && !pm.fixed,
        of: pm.of,
        material: pm.material.clone(),
        made: pm.made,
        color: pm.color.as_deref().and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok()).map(crate::theme::hex),
        look: vec![],
        tris,
        normals,
        tri_face,
        face_ranges,
        faces,
        edges,
        edge_faces,
        lo,
        hi,
        volume: ploceus_kernel::mass_props(body).volume,
        features,
    }
}

// ---------------------------------------------------------------- bought parts

/// An edge as one picks it: a circle whole, though the solid has it in pieces.
pub struct Curve {
    /// Sampled, for drawing and picking.
    pub points: Vec<[Vec3; 2]>,
    pub length: f64,
    /// The way a straight one runs.
    pub line: Option<Vec3>,
    /// A round one's centre, axis and radius.
    pub circle: Option<(Vec3, Vec3, f64)>,
    /// All the way round.
    pub closed: bool,
}

/// A bought part by itself, as its own design (`catalog::Item::design`) builds it, each face in
/// the colour of what it is made of.
pub fn bought(design: &str, look: &[(String, String)]) -> Option<(Build, Vec<Curve>)> {
    let model = ploceus_eval::evaluate_in(design, None);
    if model.errors() > 0 {
        return None;
    }
    let pm = model.parts.first()?;
    let body = pm.body.as_ref()?;
    let (lo, hi) = body.bounds()?;
    let mut p = part(pm, body, (hi - lo).length());
    // (The catalogue's designs are references, which are drawn see-through.)
    p.reference = false;
    p.look = p.faces.iter().map(|f| crate::hardware::shelf::color_of(&f.feature, look)).collect();
    Some((Build { parts: vec![p], ..Build::empty() }, curves(body)))
}

fn curves(body: &ploceus_kernel::Body) -> Vec<Curve> {
    use ploceus_geom::Curve as C;
    let mut out: Vec<Curve> = vec![];
    // Which curves end at a vertex, to join the pieces of a circle.
    let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
    let mut into: Vec<usize> = vec![];
    for (i, e) in body.edges.iter().enumerate() {
        let fs = body.edge_faces(ploceus_kernel::EdgeId(i as u32));
        if fs.is_empty() || fs.len() == 2 && body.surface_of(fs[0]).same_domain(body.surface_of(fs[1]), 1e-6) {
            continue;
        }
        let n = e.curve.segments_for(e.t1 - e.t0, 0.02, 0.08).max(1);
        let pt = |j: usize| v(e.curve.eval(e.t0 + (e.t1 - e.t0) * j as f64 / n as f64));
        let circle = match &e.curve {
            C::Circle { frame, radius } => Some((v(frame.origin), v(frame.z), *radius)),
            _ => None,
        };
        let line = if let C::Line { dir, .. } = &e.curve { Some(v(*dir)) } else { None };
        let one = Curve { points: (1..=n).map(|j| [pt(j - 1), pt(j)]).collect(), length: e.curve.length(e.t0, e.t1), line, circle, closed: e.start == e.end };
        let ends = [e.start.0, e.end.0];
        let same = |k: &usize| matches!((&out[*k].circle, &one.circle), (Some(a), Some(b)) if a.0.distance(b.0) < 1e-4 && (a.2 - b.2).abs() < 1e-6 && a.1.dot(b.1).abs() > 0.99999);
        let mut joins: Vec<usize> = ends.iter().filter_map(|x| at.get(x)).flatten().map(|&k| root(&into, k)).filter(same).collect();
        joins.sort_unstable();
        joins.dedup();
        let k = out.len();
        out.push(one);
        into.push(k);
        for x in ends {
            at.entry(x).or_default().push(k);
        }
        // (The last piece of a circle can join two that did not meet.)
        for j in joins {
            into[j] = k;
            let gone = std::mem::take(&mut out[j].points);
            let c = out[j].length;
            out[k].points.extend(gone);
            out[k].length += c;
        }
    }
    for c in &mut out {
        c.closed |= c.circle.is_some_and(|(_, _, r)| (c.length - std::f64::consts::TAU * r).abs() < 1e-6 * r.max(1.0));
    }
    out.retain(|c| !c.points.is_empty());
    out
}

fn root(into: &[usize], mut k: usize) -> usize {
    while into[k] != k {
        k = into[k];
    }
    k
}

// ---------------------------------------------------------------- registry

fn registry() -> &'static Mutex<HashMap<(u32, u32), Arc<Build>>> {
    static REG: OnceLock<Mutex<HashMap<(u32, u32), Arc<Build>>>> = OnceLock::new();
    REG.get_or_init(Default::default)
}

/// The build a `ModelKind::File` points at.
pub fn get(kind: ModelKind) -> Option<Arc<Build>> {
    match kind {
        ModelKind::File { id, rev } => registry().lock().unwrap().get(&(id, rev)).cloned(),
        _ => None,
    }
}

/// A build of something other than an open file (an old version of a design):
/// registered under ids of its own, for the views to draw.
pub fn register(b: Build) -> ModelKind {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x4000_0000);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    put(id, 1, Arc::new(b));
    ModelKind::File { id, rev: 1 }
}

fn put(id: u32, rev: u32, b: Arc<Build>) {
    registry().lock().unwrap().insert((id, rev), b);
}

fn remove(id: u32, rev: u32) {
    registry().lock().unwrap().remove(&(id, rev));
}

// ---------------------------------------------------------------- documents

/// Something a poll changed, for the app to act on.
pub enum Event {
    /// A good build is ready: show `ModelKind::File { id, rev }` instead of `old`.
    Swapped { id: u32, old: ModelKind, new: ModelKind },
    /// A build finished with errors; the last good one stays shown.
    Failed,
    /// The file changed on disk while the editor had unsaved edits.
    Conflict { id: u32 },
}

/// One open `.weave` file: the editor's text, the file on disk, and its builds.
pub struct Doc {
    pub id: u32,
    pub path: PathBuf,
    /// The code editor's text (live: edits rebuild without saving).
    pub text: String,
    /// The file's content as last read or saved.
    pub disk: String,
    mtime: Option<SystemTime>,
    last_poll: f64,
    rev: u32,
    /// The generation on screen (the last good build).
    pub shown: Option<u32>,
    /// The newest finished build (it may have errors).
    pub latest: Option<Arc<Build>>,
    /// A build running: its result channel and when it started.
    pending: Option<(mpsc::Receiver<Build>, f64)>,
    /// When the editor text last changed (edits rebuild after a short pause).
    edited_at: Option<f64>,
    /// The text of the last build started.
    built: String,
    /// Disk changed under unsaved edits (shown until saved or reverted).
    pub conflict: bool,
    pub builds_done: u32,
    /// The files the last build read besides this one, and when each last changed: a change
    /// to any of them builds the design again.
    deps: Vec<(PathBuf, Option<SystemTime>)>,
    /// Every build this session, oldest first.
    pub log: Vec<BuildLog>,
}

impl Doc {
    pub fn open(id: u32, path: PathBuf) -> std::io::Result<Doc> {
        let text = std::fs::read_to_string(&path)?;
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        Ok(Doc {
            id,
            path,
            disk: text.clone(),
            text,
            mtime,
            last_poll: 0.0,
            rev: 0,
            shown: None,
            latest: None,
            pending: None,
            edited_at: None,
            built: String::new(),
            conflict: false,
            builds_done: 0,
            deps: Vec::new(),
            log: Vec::new(),
        })
    }

    pub fn file_name(&self) -> String {
        self.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()
    }

    /// Look at the file on disk at the next poll (the agent just wrote or built it).
    pub fn touch(&mut self) {
        self.last_poll = f64::NEG_INFINITY;
    }

    pub fn dirty(&self) -> bool {
        self.text != self.disk
    }

    /// A build is running; with when it started.
    pub fn building(&self) -> Option<f64> {
        self.pending.as_ref().map(|p| p.1)
    }

    pub fn kind(&self) -> ModelKind {
        ModelKind::File { id: self.id, rev: self.shown.unwrap_or(0) }
    }

    /// The editor changed the text: rebuild once typing pauses.
    pub fn edited(&mut self, now: f64) {
        self.edited_at = Some(now);
    }

    /// Build what is there again: something in it ran out of time.
    pub fn build_again(&mut self, now: f64) {
        self.built.clear();
        self.edited_at = Some(now - 1.0);
    }

    /// A small edit made from a panel (a value, a printer size): replace `range` of the text
    /// with `new`, rebuild, and write the file when it had no other unsaved edits, so the
    /// file stays what the agent and the Code tab see.
    pub fn apply_edit(&mut self, range: std::ops::Range<usize>, new: &str, now: f64) -> std::io::Result<()> {
        let clean = !self.dirty();
        self.text.replace_range(range, new);
        self.edited(now);
        if clean { self.save() } else { Ok(()) }
    }

    /// A title typed in the app (Properties, Rename): written as the quoted description of
    /// the `design` line, so the file keeps it (`design name "Title"`; a file with no
    /// `design` line gets one at the top).
    pub fn set_description(&mut self, title: &str, now: f64) -> std::io::Result<()> {
        let q = format!("\"{}\"", title.replace('"', "'"));
        let mut at = 0;
        for line in self.text.split_inclusive('\n') {
            let body = line.trim_end_matches(['\n', '\r']);
            if let Some(rest) = body.strip_prefix("design ") {
                let start = at + "design ".len();
                let name_len = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
                let after = start + name_len;
                let tail = &self.text[after..at + body.len()];
                let range = match (tail.find('"'), tail.rfind('"')) {
                    (Some(a), Some(b)) if b > a => after + a..after + b + 1,
                    _ => after..after,
                };
                let new = if range.is_empty() { format!(" {q}") } else { q };
                return self.apply_edit(range, &new, now);
            }
            at += line.len();
        }
        let stem = self.path.file_stem().map(|s| s.to_string_lossy().replace(|c: char| !c.is_alphanumeric(), "_")).unwrap_or_else(|| "design".into());
        self.apply_edit(0..0, &format!("design {stem} {q}\n"), now)
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        std::fs::write(&self.path, &self.text)?;
        self.disk = self.text.clone();
        self.mtime = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        self.conflict = false;
        Ok(())
    }

    /// Drop unsaved edits and take the file on disk.
    pub fn revert(&mut self, now: f64) {
        if let Ok(t) = std::fs::read_to_string(&self.path) {
            self.disk = t;
        }
        self.text = self.disk.clone();
        self.conflict = false;
        self.edited_at = Some(now - 1.0);
    }

    fn start(&mut self, ctx: &egui::Context, now: f64) {
        let (tx, rx) = mpsc::channel();
        let src = self.text.clone();
        let path = self.path.clone();
        let c = ctx.clone();
        self.built = src.clone();
        self.pending = Some((rx, now));
        std::thread::Builder::new()
            .name("ploceus-build".into())
            .spawn(move || {
                let b = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(&src, &path))).unwrap_or_else(|e| {
                    let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into());
                    Build::crashed(msg)
                });
                let _ = tx.send(b);
                c.request_repaint();
            })
            .expect("spawn build thread");
    }

    /// Collect a finished build, watch the file, and start builds that are due.
    pub fn poll(&mut self, ctx: &egui::Context, now: f64) -> Vec<Event> {
        let mut out = vec![];
        if let Some((rx, _)) = &self.pending {
            let done = match rx.try_recv() {
                Ok(b) => Some(b),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Build::crashed("the build thread stopped".into())),
            };
            if let Some(b) = done {
                self.pending = None;
                self.builds_done += 1;
                // Watch the files it read (an assembly's part files, its shared params).
                self.deps = b.files.iter().map(|(_, p)| (p.clone(), std::fs::metadata(p).and_then(|m| m.modified()).ok())).collect();
                let prev = get(self.kind());
                let entry = log_entry(self.builds_done, prev.as_deref(), &b);
                self.log.push(entry);
                let b = Arc::new(b);
                self.latest = Some(b.clone());
                // Errors keep the last good model on screen (the first build shows anyway).
                if b.errors == 0 || self.shown.is_none() {
                    self.rev += 1;
                    let old = self.kind();
                    put(self.id, self.rev, b);
                    self.shown = Some(self.rev);
                    out.push(Event::Swapped { id: self.id, old, new: self.kind() });
                } else {
                    out.push(Event::Failed);
                }
            }
        }
        // Watch the file (twice a second).
        if now - self.last_poll >= 0.5 {
            self.last_poll = now;
            let m = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
            if m.is_some() && m != self.mtime {
                self.mtime = m;
                if let Ok(t) = std::fs::read_to_string(&self.path)
                    && t != self.disk
                {
                    if self.dirty() {
                        self.conflict = true;
                        out.push(Event::Conflict { id: self.id });
                    } else {
                        self.text = t.clone();
                        self.edited_at = Some(now - 1.0);
                    }
                    self.disk = t;
                }
            }
            // A file it uses or includes changed: build again (the text here is the same).
            let mut stale = false;
            for (p, at) in &mut self.deps {
                let m = std::fs::metadata(&*p).and_then(|m| m.modified()).ok();
                if m != *at {
                    *at = m;
                    stale = true;
                }
            }
            if stale && self.edited_at.is_none() {
                self.built.clear();
                self.edited_at = Some(now - 1.0);
            }
        }
        let due = self.latest.is_none() && self.built.is_empty() || self.edited_at.is_some_and(|at| now - at >= 0.3);
        if self.pending.is_none() && due {
            self.edited_at = None;
            if self.text != self.built || self.latest.is_none() {
                self.start(ctx, now);
            }
        } else if self.edited_at.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        out
    }

    /// Forget a generation that is no longer shown.
    pub fn forget(kind: ModelKind) {
        if let ModelKind::File { id, rev } = kind {
            remove(id, rev);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_typed_title_goes_into_the_design_line() {
        let dir = std::env::temp_dir().join(format!("ploceus-title-{}", crate::agent::uuid()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("hook.weave");
        let cases = [
            ("design hook \"Old\"\npart a material PLA { b = box(1, 1, h: 1) }\n", "design hook \"New 'one'\"\npart a material PLA { b = box(1, 1, h: 1) }\n"),
            ("design hook\npart a material PLA { b = box(1, 1, h: 1) }\n", "design hook \"New 'one'\"\npart a material PLA { b = box(1, 1, h: 1) }\n"),
            ("part a material PLA { b = box(1, 1, h: 1) }\n", "design hook \"New 'one'\"\npart a material PLA { b = box(1, 1, h: 1) }\n"),
        ];
        for (src, want) in cases {
            std::fs::write(&p, src).unwrap();
            let mut d = super::Doc::open(1, p.clone()).unwrap();
            d.set_description("New \"one\"", 0.0).unwrap();
            assert_eq!(d.text, want);
            assert_eq!(std::fs::read_to_string(&p).unwrap(), want);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
