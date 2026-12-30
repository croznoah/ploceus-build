//! The kernel bridge: real `.weave` files evaluated off the UI thread.
//!
//! A [`Doc`] is one open file. Each build runs `ploceus_eval::evaluate_in` on a
//! worker thread, tessellates every part, samples the exact B-rep edges and
//! names every face the way the language does (`part.feature.role`). A finished
//! build is registered under its project and a generation number; the project's
//! `ModelKind::File { id, rev }` then points the renderer, the parts list and
//! picking at it. A build with errors is kept for its diagnostics while the
//! last good one stays on screen.

use ploceus_eval::asked;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Instant, SystemTime};

use glam::{Mat3, Quat, Vec3, vec3};

use crate::american::american_but;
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
    /// How much it added or took away, mm³ (as `check volume(part.feature)` has it).
    pub volume: Option<f64>,
    /// It took away.
    pub cuts: bool,
}

#[derive(Clone)]
pub struct Part {
    pub name: &'static str,
    /// Not part of the design: what it goes on or is for (a table, the phone in its stand).
    pub reference: bool,
    /// Part of the design, and bought.
    pub bought: bool,
    /// It is made here, so it has a material: not bought, nor a reference or a fixed desk or wall.
    pub ours: bool,
    /// What a bought part weighs, grams, where its line or the catalogue has it.
    pub said: Option<f64>,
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
    /// The walls of its foam or lattice, seen only where it is cut open.
    pub core: crate::models::Mesh,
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
    /// What it weighs standing there, grams (printed: with its infill), and where that weight is.
    pub weighs: Option<(f64, Vec3)>,
    pub features: Vec<Feature>,
    /// Where it stands in the design: what its own lines say (`at {x: 5}`) is before that.
    pub stands: (Quat, Vec3),
}

impl Part {
    /// The same as a thing that is there, not see-through as a reference: in its own colour, or
    /// that of what it is made of.
    pub fn solid(&self) -> Part {
        let mut p = Part { reference: false, ..self.clone() };
        if p.color.is_none() && p.look.is_empty() {
            p.color = Some(crate::hardware::shelf::color_of("", &[(String::new(), self.material.clone().unwrap_or_else(|| "steel".into()))]));
        }
        p
    }

    /// These as one part, solid and each in its own colour: a bought thing drawn in pieces.
    pub fn joined<'a>(parts: impl Iterator<Item = &'a Part>) -> Option<Part> {
        parts.map(Part::solid).map(|mut p| {
            if p.look.is_empty() {
                p.look = vec![p.color.unwrap_or_default(); p.faces.len()];
            }
            p
        }).reduce(|mut a, b| {
            let (tris, faces) = (a.tris.len() as u32, a.faces.len() as u32);
            a.tris.extend(b.tris);
            a.normals.extend(b.normals);
            a.tri_face.extend(b.tri_face.iter().map(|f| f + faces));
            a.face_ranges.extend(b.face_ranges.iter().map(|(f, t, n)| (f + faces, t + tris, *n)));
            a.faces.extend(b.faces);
            a.look.extend(b.look);
            a.edges.extend(b.edges);
            a.edge_faces.extend(b.edge_faces.iter().map(|e| e.map(|f| f + faces)));
            (a.lo, a.hi) = (a.lo.min(b.lo), a.hi.max(b.hi));
            a.volume += b.volume;
            a
        })
    }

    /// It is part of the design, and made here.
    pub fn made_here(&self) -> bool {
        !self.reference && !self.bought
    }

    /// Its weight solid, in what it is made of.
    pub fn grams(&self) -> Option<f64> {
        self.said.or(self.of.map(|o| self.volume * o.row.density / 1000.0))
    }

    /// What to measure for the side `face`, where that has no size of its own: the side of a cone or a
    /// ball is as large as all of it is. (What is beveled or rounded is not.)
    pub fn sized_as(&self, face: u32) -> Option<&str> {
        self.faces.get(face as usize).filter(|f| matches!(f.surface, "cone" | "sphere") && f.role.starts_with("side")).map(|f| f.feature.as_str())
    }

    pub fn feature(&self, name: &str) -> Option<&Feature> {
        self.features.iter().find(|f| f.name == name)
    }
}

pub struct Diag {
    pub error: bool,
    pub code: String,
    pub message: String,
    pub fix: Option<String>,
    /// 1-based line of the span start.
    pub line: usize,
    /// Byte offset of the span start, and of its end.
    pub start: usize,
    pub end: usize,
    /// The file it is in, as an index into `Build::files` (`None`: the design's own file);
    /// `line` and `start` are in that file.
    pub file: Option<usize>,
}

pub struct Check {
    pub text: String,
    pub pass: Option<bool>,
    pub detail: String,
    /// It is simulated, and that was not done for the design as it is.
    pub waits: bool,
    /// The parts of a list in it (`with: [arm, lid]`), which the build says as "…".
    pub with: Vec<String>,
}

/// The names in the lists of the design's own `check` lines, each with that line as the build says it.
fn withs(src: &str) -> Vec<(String, Vec<String>)> {
    let line = |l: &str| {
        let l = l.trim().strip_prefix("check ")?.split("//").next()?.trim();
        let (mut said, mut names, mut depth) = (String::new(), None, 0);
        for c in l.chars() {
            match c {
                '[' | '{' => {
                    if depth == 0 {
                        if c == '[' && said.trim_end().ends_with("with:") {
                            names = Some(String::new());
                        }
                        said.push('…');
                    }
                    depth += 1;
                }
                ']' | '}' => depth -= 1,
                c if depth == 0 => said.push(c),
                c => if let Some(n) = names.as_mut().filter(|_| depth == 1) { n.push(c) },
            }
        }
        Some((unspaced(&said), names?.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect()))
    };
    src.lines().filter_map(line).collect()
}

fn unspaced(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// A `hardware` line, or a reference part from the catalogue, as written and as checked.
pub struct Hardware {
    /// What the build says of it: its words, sizes, source and the design that draws it.
    pub line: ploceus_eval::hardware::Line,
    /// The problems on this line, as indices into `Build::diags`.
    pub diags: Vec<usize>,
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
    /// When it was made (Unix time; 0: it is no build of a file).
    pub at: i64,
    /// The text it was made from (the design's own file), which its problems are places in.
    pub text: String,
    pub errors: usize,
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
    /// The shapes alone, shown while the rest (checks, motion, what to buy) is worked out.
    pub partial: bool,
}

/// One load case: an arrow per load (point, direction, label).
pub struct LoadCase {
    pub name: String,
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
                message: format!("the evaluator crashed: {msg}"),
                fix: None,
                line: 1,
                start: 0,
                end: 0,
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
            at: 0,
            text: String::new(),
            errors: 0,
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
            partial: false,
        }
    }
}

fn v(p: ploceus_geom::Vec3) -> Vec3 {
    vec3(p.x as f32, p.y as f32, p.z as f32)
}

/// The largest body of a part made of several that are far apart for their size: two nuts across a
/// box, of which a picture of both would show next to nothing. None for any other part.
pub fn closeup(tris: &[[Vec3; 3]]) -> Option<Vec<[Vec3; 3]>> {
    let span = |t: &mut dyn Iterator<Item = &[Vec3; 3]>| t.flatten().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    // Triangles that share a corner are of one body.
    let mut at: std::collections::HashMap<[i32; 3], usize> = std::collections::HashMap::new();
    let mut up: Vec<usize> = (0..tris.len()).collect();
    fn top(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    for (i, t) in tris.iter().enumerate() {
        for p in t {
            let j = *at.entry((*p * 500.0).round().as_ivec3().to_array()).or_insert(i);
            let (a, b) = (top(&mut up, i), top(&mut up, j));
            up[a] = b;
        }
    }
    let mut bodies: std::collections::BTreeMap<usize, Vec<[Vec3; 3]>> = std::collections::BTreeMap::new();
    for (i, t) in tris.iter().enumerate() {
        bodies.entry(top(&mut up, i)).or_default().push(*t);
    }
    if bodies.len() < 2 {
        return None;
    }
    let size = |t: &[[Vec3; 3]]| {
        let (lo, hi) = span(&mut t.iter());
        (hi - lo).length()
    };
    let whole = size(tris);
    // (The first of those as large: which one it is does not change from build to build.)
    let (most, body) = bodies.into_values().map(|b| (size(&b), b)).reduce(|a, b| if b.0 > a.0 * 1.01 { b } else { a })?;
    (most < 0.3 * whole).then_some(body)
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

/// Evaluate `src` (the file at `path`) and prepare everything the views need. Nothing is simulated:
/// of those checks it has what is known from before ([`test`] solves them).
pub fn build(src: &str, path: &Path) -> Build {
    build_showing(src, path, asked::Run::known(), |_| ())
}

/// The parts of a design alone, with nothing of it solved: to write out, or to try something on.
pub fn parts_of(src: &str, dir: Option<&Path>) -> ploceus_eval::Model {
    asked::with(asked::Run::known(), || ploceus_eval::evaluate_in(src, dir))
}

/// The same with its simulated checks solved here and now, so that it has what they are shown with:
/// those named, or all of them.
pub fn test(src: &str, path: &Path, named: &[String]) -> Build {
    let t0 = Instant::now();
    prepared(asked::with(asked::Run::again(named), || ploceus_eval::evaluate_in(src, path.parent())), src, Some(path), t0)
}

/// [`build`], with the shapes handed over once they are there: a build is mostly checks after that.
fn build_showing(src: &str, path: &Path, run: asked::Run, shapes: impl FnOnce(Build) + 'static) -> Build {
    let t0 = Instant::now();
    let text = src.to_string();
    let model = asked::with(run, || ploceus_eval::progress::evaluate_showing(src, path.parent(), move |m| shapes(prepared(m, &text, None, t0))));
    prepared(model, src, Some(path), t0)
}

/// The parts of a design that is still being written, and nothing asked of them.
pub fn sketch(src: &str, folder: Option<&Path>) -> Build {
    let t0 = Instant::now();
    prepared(ploceus_eval::progress::shapes(src, folder), src, None, t0)
}

/// `path`: where the design is, of a build that is done (none: the shapes alone).
fn prepared(model: ploceus_eval::Model, src: &str, path: Option<&Path>, t0: Instant) -> Build {
    let file = path.and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "design.weave".into());
    let digest = if path.is_some() { ploceus_eval::digest(&model, src, &file) } else { String::new() };
    // The viewer fits the whole design, so a part's display quality follows the design's
    // size on screen: a small part in a big assembly is small on screen too.
    let scene = model.parts.iter().filter_map(|pm| pm.body.as_ref()?.bounds()).reduce(|(a, b), (c, d)| (a.min(c), b.max(d))).map_or(100.0, |(lo, hi)| (hi - lo).length());
    let parts = model.parts.iter().filter_map(|pm| pm.body.as_ref().map(|b| part(pm, b, scene))).collect::<Vec<_>>();
    let parts: Vec<Part> = parts.into_iter().map(|p| if p.bought { p } else { with_printer(p, &model.printer) }).collect();
    // (What the design itself calls things is as it wrote it.)
    let mut named: std::collections::HashSet<String> = model.loads.iter().map(|l| l.name.clone()).collect();
    for p in &model.parts {
        named.insert(p.name.clone());
        named.extend(p.features.iter().map(|f| f.name.clone()));
    }
    let said = |s: &str| american_but(s, |w| named.contains(w)).into_owned();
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
            Diag {
                error: d.severity == ploceus_lang::Severity::Error,
                code: d.code.to_string(),
                message: said(&d.message),
                fix: d.fix.as_deref().map(said),
                line,
                start,
                end: (d.span.end as usize).saturating_sub(base).clamp(start, src.len()),
                file,
            }
        })
        .collect();
    let errors = diags.iter().filter(|d| d.error).count();
    let mut texts: Vec<(Option<usize>, &str)> = vec![(None, src)];
    texts.extend(model.sources.files.iter().enumerate().map(|(i, f)| (Some(i), f.text.as_str())));
    let notes: Vec<String> = model.notes.iter().map(|n| said(&n.text)).collect();
    let hardware = hardware_lines(&model, src, &diags);
    let parts = as_bought(parts, &hardware);
    let mut revision = sha1_smol::Sha1::new();
    for (_, text) in texts {
        revision.update(&(text.len() as u64).to_le_bytes());
        revision.update(text.as_bytes());
    }
    let model = Arc::new(model);
    let mut b = Build {
        design: model.design.clone(),
        parts,
        errors,
        diags,
        checks: {
            let withs = withs(src);
            let with = |t: &str| withs.iter().find(|w| w.0 == unspaced(t)).map(|w| w.1.clone()).unwrap_or_default();
            // (How it is to look is the agent's to judge: nothing is measured.)
            model.checks.iter().filter(|c| c.look.is_none()).map(|c| Check { text: c.text.clone(), pass: c.pass, detail: said(&c.detail), waits: c.waits(), with: with(&c.text) }).collect()
        },
        notes,
        digest,
        total_ms: t0.elapsed().as_secs_f64() * 1000.0,
        at: crate::agent::unix_now(),
        text: src.to_string(),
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
        partial: path.is_none(),
    };
    crate::moving::sharpen(&mut b);
    b
}

/// The design's load cases: the digest's `loads` block split by case, with the arrows.
fn load_cases(model: &ploceus_eval::Model) -> Vec<LoadCase> {
    model
        .loads
        .iter()
        .map(|c| LoadCase {
            name: c.name.clone(),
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

/// Bought parts in their own colours: what the catalogue says each face is made of, or the
/// material of the part.
fn as_bought(parts: Vec<Part>, hardware: &[Hardware]) -> Vec<Part> {
    let own = |mut p: Part| {
        if let Some(h) = hardware.iter().find(|h| h.line.part.as_deref() == Some(p.name)) {
            if p.color.is_none() {
                p.look = p.faces.iter().map(|f| crate::hardware::shelf::color_of(&f.feature, &h.line.look)).collect();
            }
            if p.of.is_none() {
                p.said = p.said.or(Some(p.volume / 1000.0 * ploceus_eval::hardware::density(&h.line.kind)));
            }
        }
        p.solid()
    };
    parts.into_iter().map(|p| if p.bought { own(p) } else { p }).collect()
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

/// The shapes of a build wait this long for the rest of it before they are shown by themselves.
const SHAPES_AFTER: f64 = 0.15;

/// Builds that take longer than this (ms) are too slow to follow a hand: its shapes alone do.
const SLOW_MS: f64 = 100.0;

/// How long a hand rests before the design is looked over as it has it by then.
const RESTS: f64 = 0.5;

impl Build {
    /// Which of these checks are simulated and were not solved, by their text.
    pub fn waiting(&self, checks: &[usize]) -> Vec<String> {
        checks.iter().map(|&i| &self.checks[i]).filter(|c| c.waits).map(|c| c.text.clone()).collect()
    }

    /// What its checks are shown with, from the build before, where that was of the same design: each
    /// has it only for those it solved itself.
    fn shown_with(&mut self, was: &Build) {
        let (Some(own), Some(old)) = (&mut self.analysis, &was.analysis) else { return };
        if self.revision != was.revision {
            return;
        }
        let m = Arc::make_mut(own);
        let more: Vec<_> = old.studied.iter().filter(|s| !m.studied.iter().any(|x| x.check == s.check)).cloned().collect();
        m.studied.extend(more);
        if m.heat_waits && !old.heat_waits {
            (m.heat, m.heat_waits) = (old.heat.clone(), false);
        }
    }

    /// How many errors it has of each kind.
    fn kinds(&self) -> HashMap<&str, usize> {
        let mut out = HashMap::new();
        self.diags.iter().filter(|d| d.error).for_each(|d| *out.entry(d.code.as_str()).or_insert(0) += 1);
        out
    }

    /// An error that is new since `was`: there are more of its kind than there were.
    pub fn new_error(&self, was: Option<&Build>) -> Option<&Diag> {
        let (now, before) = (self.kinds(), was.map(Build::kinds).unwrap_or_default());
        self.diags.iter().find(|d| d.error && now[d.code.as_str()] > before.get(d.code.as_str()).copied().unwrap_or(0))
    }

    /// What the shapes alone do not say stays as it was in the build before, where they are the
    /// same parts: how they move, how they are made, and what is bought.
    fn keep_from(&mut self, was: &Build) {
        if self.parts.len() != was.parts.len() || self.parts.iter().zip(&was.parts).any(|(a, b)| a.name != b.name) {
            return;
        }
        (self.joints, self.inputs, self.cycles) = (was.joints.clone(), was.inputs.clone(), was.cycles.clone());
        (self.prints, self.makings) = (was.prints.clone(), was.makings.clone());
        self.collisions = was.collisions.clone();
        self.hardware = was.hardware.iter().map(|h| Hardware { line: h.line.clone(), diags: vec![] }).collect();
        self.analysis = was.analysis.clone();
    }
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
    let features = pm
        .features
        .iter()
        .enumerate()
        .map(|(i, f)| (f, f.volume.map(|v| v - pm.features[..i].iter().rev().find_map(|f| f.volume).unwrap_or(0.0))))
        .map(|(f, more)| Feature {
            name: f.name.clone(),
            volume: more.map(f64::abs),
            cuts: more.is_some_and(|v| v < 0.0),
            status: match &f.status {
                ploceus_eval::Status::Ok => String::new(),
                ploceus_eval::Status::Failed => "failed".into(),
                ploceus_eval::Status::Skipped(why) => format!("skipped: {why}"),
                ploceus_eval::Status::Unsupported => "not built yet".into(),
            },
        })
        .collect();
    Part {
        reference: pm.outside(),
        bought: pm.bought,
        ours: !pm.given && !pm.fixed,
        said: pm.weighs.filter(|_| pm.bought),
        of: pm.of,
        material: pm.material.clone(),
        made: pm.made,
        volume: ploceus_kernel::mass_props(body).volume,
        weighs: ploceus_eval::material::weight_of(pm).map(|w| (w.grams, v(w.at))),
        features,
        core: core(pm),
        stands: {
            let f = pm.stands();
            (Quat::from_mat3(&Mat3::from_cols(v(f.x), v(f.y), v(f.z))), v(f.origin))
        },
        ..shape(&pm.name, pm.color.as_deref(), body, scene_mm)
    }
}

/// The walls inside a part that is foam or lattice within.
fn core(pm: &ploceus_eval::PartModel) -> crate::models::Mesh {
    // (Fine enough for a wall to be seen as one, and quick enough to go along with a drag.)
    const POINTS: usize = 160_000;
    let Some(m) = ploceus_eval::infill::walls(pm, POINTS) else { return Default::default() };
    let pos: Vec<Vec3> = m.positions.iter().map(|p| v(*p)).collect();
    let mut acc = vec![Vec3::ZERO; pos.len()];
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| pos[i as usize]);
        let n = (b - a).cross(c - a);
        t.iter().for_each(|i| acc[*i as usize] += n);
    }
    crate::models::Mesh {
        tris: m.triangles.iter().map(|t| t.map(|i| pos[i as usize])).collect(),
        normals: m.triangles.iter().map(|t| t.map(|i| acc[i as usize].normalize_or_zero())).collect(),
    }
}

/// What a body looks like, in a design `scene_mm` across, and nothing else known of it.
pub fn shape(name: &str, color: Option<&str>, body: &ploceus_kernel::Body, scene_mm: f64) -> Part {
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
    Part {
        name: intern(name),
        reference: false,
        bought: false,
        ours: true,
        said: None,
        of: None,
        material: None,
        made: None,
        color: color.and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok()).map(crate::theme::hex),
        look: vec![],
        tris,
        normals,
        tri_face,
        core: Default::default(),
        face_ranges,
        faces,
        edges,
        edge_faces,
        lo,
        hi,
        volume: 0.0,
        weighs: None,
        features: vec![],
        stands: (Quat::IDENTITY, Vec3::ZERO),
    }
}

/// What only its triangles are known of, as a part to look at. Those that go on into each other
/// without a sharp turn are one face, and the turns are its edges.
pub fn loose(name: &str, color: Option<egui::Color32>, points: &[Vec3], tris: &[[u32; 3]]) -> Part {
    const SHARP: f32 = 0.9; // the cosine of 26 degrees
    // One number for each place, whoever wrote it down again for the next triangle.
    let mut places: HashMap<[i64; 3], u32> = HashMap::new();
    let mut at: Vec<Vec3> = vec![];
    let num: Vec<u32> = points
        .iter()
        .map(|p| {
            *places.entry(p.to_array().map(|v| (v as f64 * 1e4).round() as i64)).or_insert_with(|| {
                at.push(*p);
                at.len() as u32 - 1
            })
        })
        .collect();
    let tris: Vec<[u32; 3]> = tris.iter().filter_map(|t| t.iter().all(|i| (*i as usize) < num.len()).then(|| t.map(|i| num[i as usize]))).filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).collect();
    let normal: Vec<Vec3> = tris.iter().map(|t| (at[t[1] as usize] - at[t[0] as usize]).cross(at[t[2] as usize] - at[t[0] as usize])).collect();
    let mut sides: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            sides.entry((a.min(b), a.max(b))).or_default().push(i as u32);
        }
    }
    let goes_on = |s: &[u32]| s.len() == 2 && normal[s[0] as usize].normalize_or_zero().dot(normal[s[1] as usize].normalize_or_zero()) > SHARP;
    let mut face = vec![u32::MAX; tris.len()];
    let mut order = vec![];
    let mut face_ranges = vec![];
    for i in 0..tris.len() {
        if face[i] != u32::MAX {
            continue;
        }
        let (f, from) = (face_ranges.len() as u32, order.len() as u32);
        face[i] = f;
        let mut next = vec![i];
        while let Some(j) = next.pop() {
            order.push(j);
            let t = tris[j];
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let s = &sides[&(a.min(b), a.max(b))];
                if goes_on(s) {
                    let o = if s[0] as usize == j { s[1] } else { s[0] } as usize;
                    if face[o] == u32::MAX {
                        face[o] = f;
                        next.push(o);
                    }
                }
            }
        }
        face_ranges.push((f, from, order.len() as u32 - from));
    }
    let mut smooth: HashMap<(u32, u32), Vec3> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        t.iter().for_each(|v| *smooth.entry((face[i], *v)).or_insert(Vec3::ZERO) += normal[i]);
    }
    let mut edges = vec![];
    let mut edge_faces = vec![];
    for ((a, b), s) in &sides {
        if !goes_on(s) {
            edges.push([at[*a as usize], at[*b as usize]]);
            edge_faces.push([face[s[0] as usize], face[*s.last().unwrap() as usize]]);
        }
    }
    let (lo, hi) = at.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let plain = || Face { feature: String::new(), role: String::new(), instance: 0, merged: vec![], area: 0.0, plane: None, surface: "mesh", radius: None };
    Part {
        tris: order.iter().map(|&i| tris[i].map(|v| at[v as usize])).collect(),
        normals: order.iter().map(|&i| tris[i].map(|v| smooth[&(face[i], v)].normalize_or(Vec3::Z))).collect(),
        tri_face: order.iter().map(|&i| face[i]).collect(),
        faces: face_ranges.iter().map(|_| plain()).collect(),
        face_ranges,
        edges,
        edge_faces,
        lo,
        hi,
        color,
        ..shape(name, None, &Default::default(), 1.0)
    }
}

// ---------------------------------------------------------------- bought parts

/// A bought part by itself, as its own design (`catalog::Item::design`) builds it, each face in
/// the colour of what it is made of.
pub fn bought(design: &str, look: &[(String, String)]) -> Option<Build> {
    let model = parts_of(design, None);
    if model.errors() > 0 {
        return None;
    }
    let pm = model.parts.first()?;
    let body = pm.body.as_ref()?;
    let (lo, hi) = body.bounds()?;
    let mut p = part(pm, body, (hi - lo).length());
    p.look = p.faces.iter().map(|f| crate::hardware::shelf::color_of(&f.feature, look)).collect();
    Some(Build { parts: vec![p], ..Build::empty() })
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

/// Simulated checks being solved, beside the builds: the design can be changed meanwhile.
struct Testing {
    /// Those asked for (none: all).
    named: Vec<String>,
    /// The text they are solved for.
    of: String,
    done: mpsc::Receiver<Build>,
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
    /// Its shapes, and when they came: shown when the rest takes longer than a moment.
    shapes: Option<(Build, f64)>,
    /// The last good build, while the shapes of the next are on screen.
    good: Option<(Arc<Build>, String)>,
    /// The shapes alone of a newer text, built beside that: what is on screen follows a hand however
    /// long the checks take. And the text they are of.
    quick: Option<(mpsc::Receiver<Build>, String)>,
    /// What came of the last of those, and of which text.
    tried: Option<(Arc<Build>, String)>,
    /// Shapes are on screen that are newer than what the running build is of.
    ahead: bool,
    /// Only the shapes of the last text were built: the rest of it is still to do.
    owes: bool,
    /// How long a whole build takes here, ms.
    takes: f64,
    testing: Option<Testing>,
    /// Its builds solve its simulated checks too (a small design of the tour, about just that).
    pub solves: bool,
    /// When the editor text last changed (edits rebuild after a short pause).
    edited_at: Option<f64>,
    /// The text of the last build started, and of the one on screen.
    built: String,
    on_screen: String,
    /// Disk changed under unsaved edits (shown until saved or reverted).
    pub conflict: bool,
    pub builds_done: u32,
    /// The files the last build read besides this one, and when each last changed: a change
    /// to any of them builds the design again.
    deps: Vec<(PathBuf, Option<SystemTime>)>,
    by_hand: ByHand,
    /// It is saved nowhere yet: its file is one of Ploceus's own, and is written as it changes.
    pub nowhere: bool,
    /// Someone else works in its file (an agent, or the tour): what is done by hand is written at
    /// once, so that both have the same.
    pub shared: bool,
    /// The design as it was saved last, where its file holds more than that.
    saved: Option<Saved>,
    /// Text that is being typed, in Code.
    pub typing: bool,
}

/// A design as it was saved last.
struct Saved {
    text: String,
    rest: Vec<Beside>,
    /// Its other files were known then: one that comes later is new.
    known: bool,
}

/// Another file of the design: as it was saved (none: there was no such file), and as it is.
struct Beside {
    path: PathBuf,
    was: Option<String>,
    now: String,
}

impl Beside {
    fn moved(&self) -> bool {
        self.was.as_ref() != Some(&self.now)
    }
}

/// What was changed by hand on the model, to go back to and forth again.
#[derive(Default)]
struct ByHand {
    /// The text before each change, and what the change was; and after each that was undone.
    past: Vec<(String, String)>,
    ahead: Vec<(String, String)>,
    /// The text as the last of them left it: another one is somebody else's, and what was before
    /// that is no longer theirs to bring back.
    last: String,
    /// The text before a change that is still being made: a side in mid pull.
    held: Option<String>,
    /// The build before it: what was wrong already is not for the change to answer for.
    from: Option<Arc<Build>>,
    /// When it last changed, and whether it is let go of.
    moved: f64,
    done: bool,
}

/// How many changes can be taken back.
const PAST: usize = 200;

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
            shapes: None,
            good: None,
            quick: None,
            tried: None,
            ahead: false,
            owes: false,
            takes: 0.0,
            testing: None,
            solves: false,
            edited_at: None,
            built: String::new(),
            conflict: false,
            builds_done: 0,
            deps: Vec::new(),
            by_hand: ByHand::default(),
            on_screen: String::new(),
            nowhere: false,
            shared: false,
            saved: None,
            typing: false,
        })
    }

    pub fn file_name(&self) -> String {
        self.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()
    }

    /// Look at the file on disk at the next poll (the agent just wrote or built it).
    pub fn touch(&mut self) {
        self.last_poll = f64::NEG_INFINITY;
    }

    /// Simulated checks were solved elsewhere (the agent's `ploceus test`): build again, which tells
    /// what they say, where any waits.
    pub fn answered(&mut self, now: f64) {
        if self.edited_at.is_none() && self.pending.is_none() && self.latest.as_ref().is_some_and(|b| b.checks.iter().any(|c| c.waits)) {
            self.built.clear();
            self.edited_at = Some(now - 1.0);
        }
    }

    /// The text is not what is in the file.
    pub fn dirty(&self) -> bool {
        self.text != self.disk
    }

    /// Something is not saved: it is not in the file, or the file is not as it was saved.
    pub fn unsaved(&self) -> bool {
        self.saved.as_ref().map_or(self.dirty(), |s| self.text != s.text || s.rest.iter().any(Beside::moved))
    }

    /// Its files that are not as they were saved, its own first: each as it was, and as it is.
    pub fn changed_texts(&self) -> Vec<(PathBuf, &str, &str)> {
        let own = (self.path.clone(), self.saved.as_ref().map_or(&*self.disk, |s| &*s.text), &*self.text);
        let rest = self.saved.iter().flat_map(|s| &s.rest).filter(|b| b.moved()).map(|b| (b.path.clone(), b.was.as_deref().unwrap_or(""), &*b.now));
        std::iter::once(own).filter(|o| o.1 != o.2).chain(rest).collect()
    }

    /// A new design, saved nowhere: `text` is all it began with.
    pub fn begin(&mut self, text: String) {
        self.nowhere = true;
        self.saved = Some(Saved { known: !text.is_empty(), text, rest: vec![] });
    }

    /// An agent starts on it, from its text as it is now, which was written to the file for it. What
    /// was saved last is kept, to go back to.
    pub fn hand_over(&mut self) {
        self.saved.get_or_insert_with(|| {
            let beside = |p: &PathBuf| std::fs::read_to_string(p).ok().map(|now| Beside { path: p.clone(), was: Some(now.clone()), now });
            Saved { text: self.disk.clone(), rest: self.deps.iter().filter(|d| d.0 != self.path).filter_map(|d| beside(&d.0)).collect(), known: self.builds_done > 0 }
        });
        if let Ok(t) = std::fs::read_to_string(&self.path)
            && t == self.text
        {
            self.disk = t;
            self.mtime = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
            (self.conflict, self.typing) = (false, false);
        }
    }

    /// Edits are not to be saved: the text, and the files, are as they were saved last.
    pub fn back_to_saved(&mut self, now: f64) -> std::io::Result<()> {
        if self.nowhere {
            return Ok(());
        }
        self.by_hand = ByHand::default();
        let Some(s) = self.saved.take() else {
            self.revert(now);
            return Ok(());
        };
        let folder = self.path.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut wrote = vec![];
        // (One that is new stays, and is no part of the design any more.)
        for (p, text) in s.rest.iter().filter_map(|b| Some((&b.path, b.was.as_ref()?))).chain([(&self.path, &s.text)]) {
            if std::fs::read_to_string(p).ok().as_ref() != Some(text) {
                std::fs::write(p, text)?;
                wrote.extend(p.strip_prefix(&folder).ok().map(|p| p.to_string_lossy().replace('\\', "/")));
            }
        }
        // (The versions made since stay in its history.)
        if !wrote.is_empty() && crate::vcs::status(&folder) == crate::vcs::Repo::Own {
            let _ = crate::vcs::commit_files(&folder, &crate::vcs::message("Go back to what was saved", "", &[]), &wrote);
        }
        self.revert(now);
        Ok(())
    }

    /// Its file is `path` from now on, with what it has now.
    pub fn moved(&mut self, path: PathBuf, now: f64) {
        self.path = path;
        (self.nowhere, self.saved) = (false, None);
        self.deps.clear();
        self.built.clear();
        self.edited_at = Some(now - 1.0);
    }

    /// A build is running; with when it started.
    pub fn building(&self) -> Option<f64> {
        self.pending.as_ref().map(|p| p.1)
    }

    /// Solve simulated checks: those named by their text, or all. One lot at a time.
    pub fn test(&mut self, ctx: &egui::Context, named: Vec<String>) {
        if self.testing.is_some() {
            return;
        }
        let (tx, done) = mpsc::channel();
        let (src, path, asked, c) = (self.text.clone(), self.path.clone(), named.clone(), ctx.clone());
        self.testing = Some(Testing { named, of: src.clone(), done });
        std::thread::Builder::new()
            .name("ploceus-test".into())
            .spawn(move || {
                // (One that stops short leaves the design as it was, its checks not run.)
                if let Ok(b) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(&src, &path, &asked))) {
                    let _ = tx.send(b);
                }
                drop(tx);
                c.request_repaint();
            })
            .expect("spawn test thread");
    }

    /// Whether this check is being solved now; without one, whether any is.
    pub fn testing(&self, check: Option<&str>) -> bool {
        self.testing.as_ref().is_some_and(|t| check.is_none_or(|c| t.named.is_empty() || t.named.iter().any(|n| n == c)))
    }

    pub fn kind(&self) -> ModelKind {
        ModelKind::File { id: self.id, rev: self.shown.unwrap_or(0) }
    }

    /// The editor changed the text: rebuild once typing pauses.
    pub fn edited(&mut self, now: f64) {
        self.edited_at = Some(now);
    }

    /// The same, by typing in Code: it is not done with yet.
    pub fn typed(&mut self, now: f64) {
        self.typing = true;
        self.edited(now);
    }

    /// A small edit made from a panel (a value, a name): replace `range` of the text with `new`,
    /// and rebuild. It is saved when the user saves.
    pub fn apply_edit(&mut self, range: std::ops::Range<usize>, new: &str, now: f64) -> std::io::Result<()> {
        let clean = !self.dirty();
        self.text.replace_range(range, new);
        self.edited(now);
        self.pass_on(clean)
    }

    /// What was just done by hand, for whoever else works in the file; `clean`: it had all there
    /// was before.
    fn pass_on(&mut self, clean: bool) -> std::io::Result<()> {
        if self.nowhere || self.shared && clean { self.write() } else { Ok(()) }
    }

    /// The design as it would be with a change that is still being made: it is built at once, and
    /// written only when that is done ([`Doc::keep`]).
    pub fn hold(&mut self, text: String, now: f64) {
        if self.by_hand.held.is_none() {
            (self.by_hand.held, self.by_hand.from) = (Some(self.text.clone()), self.latest.clone().or_else(|| get(self.kind())));
            self.tried = None;
        }
        self.by_hand.done = false;
        if self.text != text {
            self.text = text;
            self.by_hand.moved = now;
            self.edited_at = Some(now - 1.0);
        }
    }

    /// What is wrong with the change that is being made, as far as it is built: an error that was
    /// not there before it.
    pub fn failing(&self) -> Option<&Diag> {
        let last = self.tried.as_ref().map(|t| &t.0).or(self.latest.as_ref());
        last.filter(|_| self.holding() && !self.shows_text())?.new_error(self.by_hand.from.as_deref())
    }

    /// The text as it is now was built, and is not what is on screen.
    pub fn turned_down(&self) -> bool {
        !self.shows_text() && (self.settled() || self.edited_at.is_none() && self.tried.as_ref().is_some_and(|t| t.1 == self.text))
    }

    /// All of it takes so long to build that nobody waits for that.
    pub fn takes_long(&self) -> bool {
        self.takes > 600.0
    }

    /// The change that is being made will not go on: all of it is built now.
    pub fn let_go(&mut self) {
        self.by_hand.done = true;
    }

    /// Why it cannot be, as it is now.
    pub fn refused(&self) -> Option<&Diag> {
        self.failing().filter(|_| self.turned_down())
    }

    /// A change is being made by hand.
    pub fn holding(&self) -> bool {
        self.by_hand.held.is_some()
    }

    /// The change is made, and can be undone. `said`: what it was ("Hole moved").
    pub fn keep(&mut self, said: &str) -> std::io::Result<()> {
        let Some(was) = self.by_hand.held.take() else { return Ok(()) };
        if was == self.text {
            return Ok(());
        }
        let clean = was == self.disk;
        let h = &mut self.by_hand;
        if h.last != was {
            h.past.clear();
        }
        h.ahead.clear();
        h.past.push((was, said.into()));
        let over = h.past.len().saturating_sub(PAST);
        h.past.drain(..over);
        h.last = self.text.clone();
        self.typing = false;
        self.pass_on(clean)
    }

    /// The change is not to be: all is as it was before it.
    pub fn drop_held(&mut self, now: f64) {
        if let Some(was) = self.by_hand.held.take()
            && was != self.text
        {
            self.text = was;
            self.edited_at = Some(now - 1.0);
        }
    }

    /// What Undo and Redo would bring back, in words.
    pub fn can_undo(&self) -> Option<&str> {
        let h = &self.by_hand;
        // (What is only held so far can always go.)
        h.past.last().filter(|_| h.held.is_some() || h.last == self.text).map(|p| p.1.as_str()).or(h.held.as_ref().map(|_| "this"))
    }

    pub fn can_redo(&self) -> Option<&str> {
        let h = &self.by_hand;
        h.ahead.last().filter(|_| h.held.is_none() && h.last == self.text).map(|p| p.1.as_str())
    }

    /// Take the last change made by hand back (or, `forth`, make it again). What it was comes back.
    pub fn step_back(&mut self, forth: bool, now: f64) -> Option<String> {
        if self.holding() || (if forth { self.can_redo() } else { self.can_undo() }).is_none() {
            return None;
        }
        let clean = !self.dirty();
        let h = &mut self.by_hand;
        let (from, to) = if forth { (&mut h.ahead, &mut h.past) } else { (&mut h.past, &mut h.ahead) };
        let (text, said) = from.pop()?;
        to.push((std::mem::replace(&mut self.text, text), said.clone()));
        h.last = self.text.clone();
        self.edited_at = Some(now - 1.0);
        let _ = self.pass_on(clean);
        Some(said)
    }

    /// A title typed in the app (Rename): written as the quoted description of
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

    /// The text as it is now goes to the file.
    pub fn write(&mut self) -> std::io::Result<()> {
        if self.dirty() || self.conflict {
            std::fs::write(&self.path, &self.text)?;
            crate::vcs::edited(&self.path);
            self.disk = self.text.clone();
            self.mtime = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        }
        (self.conflict, self.typing) = (false, false);
        Ok(())
    }

    /// The design as it is now is what is saved.
    pub fn save(&mut self) -> std::io::Result<()> {
        self.write()?;
        self.saved = None;
        // (An agent that works on it goes on from here.)
        if self.shared {
            self.hand_over();
        }
        Ok(())
    }

    /// Drop unsaved edits and take the file on disk.
    pub fn revert(&mut self, now: f64) {
        if let Ok(t) = std::fs::read_to_string(&self.path) {
            self.disk = t;
        }
        self.text = self.disk.clone();
        (self.conflict, self.typing) = (false, false);
        self.edited_at = Some(now - 1.0);
    }

    fn start(&mut self, ctx: &egui::Context, now: f64) {
        let (tx, rx) = mpsc::channel();
        let src = self.text.clone();
        let path = self.path.clone();
        let c = ctx.clone();
        let run = if self.solves { asked::Run::named(&[]) } else { asked::Run::known() };
        self.built = src.clone();
        (self.owes, self.ahead) = (false, false);
        self.pending = Some((rx, now));
        std::thread::Builder::new()
            .name("ploceus-build".into())
            .spawn(move || {
                let (early, ctx) = (tx.clone(), c.clone());
                let shapes = move |b| {
                    let _ = early.send(b);
                    ctx.request_repaint();
                };
                let b = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build_showing(&src, &path, run, shapes))).unwrap_or_else(|e| {
                    let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into());
                    Build::crashed(msg)
                });
                let _ = tx.send(b);
                c.request_repaint();
            })
            .expect("spawn build thread");
    }

    /// Build the shapes alone, beside whatever else is built.
    fn start_quick(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let (src, folder, ctx) = (self.text.clone(), self.path.parent().map(Path::to_path_buf), ctx.clone());
        self.quick = Some((rx, src.clone()));
        std::thread::Builder::new()
            .name("ploceus-shapes".into())
            .spawn(move || {
                let b = std::panic::catch_unwind(|| sketch(&src, folder.as_deref())).unwrap_or_else(|_| Build::crashed("the shapes could not be built".into()));
                let _ = tx.send(b);
                ctx.request_repaint();
            })
            .expect("spawn build thread");
    }

    /// Show those that are there.
    fn take_quick(&mut self) -> Option<Event> {
        let got = match self.quick.as_ref()?.0.try_recv() {
            Ok(b) => Some(b),
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        let (_, of) = self.quick.take()?;
        let mut b = got?;
        let was = get(self.kind());
        if let Some(a) = &was {
            b.keep_from(a);
        }
        let b = Arc::new(b);
        self.tried = Some((b.clone(), of.clone()));
        // (The whole of it was there first.)
        if b.parts.is_empty() || !self.stands(&b) || of == self.on_screen {
            return None;
        }
        if self.good.is_none() {
            self.good = was.map(|w| (w, self.on_screen.clone()));
        }
        self.ahead = self.pending.is_some() && self.built != of;
        Some(self.swap(b, of))
    }

    /// What is on screen is the design as its text is now.
    pub fn shows_text(&self) -> bool {
        self.on_screen == self.text
    }

    /// The text of what is on screen.
    pub fn on_screen(&self) -> &str {
        &self.on_screen
    }

    /// The text as it is now was built, whatever came of it.
    pub fn settled(&self) -> bool {
        self.pending.is_none() && self.edited_at.is_none() && self.built == self.text
    }

    /// `b` can take the place of what is on screen: it has no error, or only what that has too. (A
    /// design that was wrong to begin with is still seen to change.)
    fn stands(&self, b: &Build) -> bool {
        let on = self.good.as_ref().map(|g| g.0.clone()).or_else(|| get(self.kind()));
        b.errors == 0 || self.shown.is_none() || !b.parts.is_empty() && on.is_some_and(|on| b.new_error(Some(&on)).is_none())
    }

    /// Put the build of `text` on screen.
    fn swap(&mut self, b: Arc<Build>, text: String) -> Event {
        self.on_screen = text;
        self.rev += 1;
        let old = self.kind();
        put(self.id, self.rev, b);
        self.shown = Some(self.rev);
        Event::Swapped { id: self.id, old, new: self.kind() }
    }

    /// Collect a finished build, watch the file, and start builds that are due.
    pub fn poll(&mut self, ctx: &egui::Context, now: f64) -> Vec<Event> {
        let mut out = vec![];
        out.extend(self.take_quick());
        // (Under a hand on the model, they are to follow it.)
        let shapes_after = if self.holding() { 0.04 } else { SHAPES_AFTER };
        if let Some((rx, _)) = &self.pending {
            let done = loop {
                match rx.try_recv() {
                    Ok(b) if b.partial => {
                        ctx.request_repaint_after(std::time::Duration::from_secs_f64(shapes_after));
                        self.shapes = Some((b, now));
                    }
                    Ok(b) => break Some(b),
                    Err(mpsc::TryRecvError::Empty) => break None,
                    Err(mpsc::TryRecvError::Disconnected) => break Some(Build::crashed("the build thread stopped".into())),
                }
            };
            if let Some(b) = done {
                self.shapes = None;
                self.pending = None;
                self.builds_done += 1;
                // (The same text again is there at once: that says nothing of the next.)
                self.takes = b.total_ms.max(self.takes / 2.0);
                // Watch the files it read (an assembly's part files, its shared params).
                self.deps = b.files.iter().map(|(_, p)| (p.clone(), std::fs::metadata(p).and_then(|m| m.modified()).ok())).collect();
                if let Some(s) = self.saved.as_mut().filter(|s| s.known) {
                    for (p, _) in &self.deps {
                        if *p != self.path && !s.rest.iter().any(|b| b.path == *p) && let Ok(now) = std::fs::read_to_string(p) {
                            s.rest.push(Beside { path: p.clone(), was: None, now });
                        }
                    }
                }
                let mut b = b;
                if let Some(was) = &self.latest {
                    b.shown_with(was);
                }
                let b = Arc::new(b);
                self.latest = Some(b.clone());
                // New errors keep the last good model on screen (the first build shows anyway).
                let partial = get(self.kind()).is_some_and(|b| b.partial);
                let stands = self.stands(&b);
                if std::mem::take(&mut self.ahead) && self.built != self.text {
                    // (What is on screen is newer: it does not go back to this.)
                    if stands {
                        self.good = Some((b, self.built.clone()));
                    }
                    return self.next(ctx, now, out);
                }
                self.tried = None;
                let good = self.good.take();
                if stands || partial && good.is_none() {
                    out.push(self.swap(b, self.built.clone()));
                } else {
                    // (Its shapes had no error, what came after them does.)
                    if let Some((g, of)) = good {
                        out.push(self.swap(g, of));
                    }
                    out.push(Event::Failed);
                }
            }
            // The rest takes a while: the shapes are shown until it is there.
            if self.shapes.as_ref().is_some_and(|s| now - s.1 >= shapes_after - 0.01)
                && let Some((mut b, _)) = self.shapes.take()
                && !self.ahead
                && !(self.on_screen == self.built && get(self.kind()).is_some_and(|b| b.partial))
                && !b.parts.is_empty()
                && self.stands(&b)
            {
                let was = get(self.kind());
                if let Some(a) = &was {
                    b.keep_from(a);
                }
                if self.good.is_none() {
                    self.good = was.map(|w| (w, self.on_screen.clone()));
                }
                out.push(self.swap(Arc::new(b), self.built.clone()));
            }
        }
        // What was solved for the text as it still is goes on screen; else a build tells what of it holds.
        if self.pending.is_none()
            && let Some(t) = &self.testing
        {
            let got = t.done.try_recv();
            if !matches!(got, Err(mpsc::TryRecvError::Empty)) {
                let same = t.of == self.text && t.of == self.built;
                let t_of = t.of.clone();
                self.testing = None;
                match got {
                    Ok(mut b) if same => {
                        if let Some(was) = &self.latest {
                            b.shown_with(was);
                        }
                        self.builds_done += 1;
                        let b = Arc::new(b);
                        self.latest = Some(b.clone());
                        out.push(self.swap(b, t_of));
                    }
                    Ok(_) if self.edited_at.is_none() => {
                        self.built.clear();
                        self.edited_at = Some(now - 1.0);
                    }
                    _ => {}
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
                    // (A change in the making is of what was there: it goes.)
                    if self.by_hand.held.take_if(|h| *h == self.disk).is_some() {
                        self.text = self.disk.clone();
                    }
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
            if stale && let Some(s) = &mut self.saved {
                for b in &mut s.rest {
                    b.now = std::fs::read_to_string(&b.path).unwrap_or_default();
                }
            }
            if stale && self.edited_at.is_none() {
                self.built.clear();
                self.edited_at = Some(now - 1.0);
            }
        }
        // (What is typed in one that is saved nowhere is kept all the same, as it pauses.)
        if self.nowhere && self.typing && !self.shared && !self.holding() && self.edited_at.is_none_or(|at| now - at >= 0.3) {
            let _ = self.write();
        }
        self.next(ctx, now, out)
    }

    /// Start the build that is due, if one is.
    fn next(&mut self, ctx: &egui::Context, now: f64, out: Vec<Event>) -> Vec<Event> {
        let due = self.latest.is_none() && self.built.is_empty() || self.edited_at.is_some_and(|at| now - at >= 0.3);
        let slow = self.holding() && self.takes > SLOW_MS;
        // (The first build, and one of a design that is built in no time, are of all of it.)
        if due && self.latest.is_some() && (slow || self.pending.is_some()) {
            // (One at a time: the next is of the text as it is by then.)
            if self.quick.is_none() {
                self.edited_at = None;
                self.owes = true;
                if self.text != self.on_screen {
                    self.start_quick(ctx);
                }
            }
        } else if self.pending.is_none() && due {
            self.edited_at = None;
            if self.text != self.built || self.latest.is_none() {
                self.start(ctx, now);
            }
        }
        // The rest of it, once the hand rests or is done.
        if self.owes && self.pending.is_none() && self.edited_at.is_none() {
            let left = if self.holding() && !self.by_hand.done { self.by_hand.moved + RESTS - now } else { 0.0 };
            if left > 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            } else if self.text != self.built || !self.shows_text() || get(self.kind()).is_some_and(|b| b.partial) {
                self.start(ctx, now);
            } else {
                self.owes = false;
            }
        }
        if self.edited_at.is_some() {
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
    fn the_names_in_a_checks_list_are_kept() {
        let of = super::withs("check tip_angle(base, with: [arm, lid], case: phone) >= 10 deg // both\ncheck stays_put(tray, slope: 5 deg)\n  check stays_upright(a, at: {x: 1}, with: [b])\n");
        assert_eq!(of.iter().map(|w| w.1.join(" ")).collect::<Vec<_>>(), ["arm lid", "b"]);
        assert_eq!(of[0].0, super::unspaced("tip_angle(base, with: …, case: phone) >= 10 deg"));
    }

    #[test]
    fn what_is_done_by_hand_can_be_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("design.weave");
        let on_disk = || std::fs::read_to_string(dir.path().join("design.weave")).unwrap();
        std::fs::write(&path, "a").unwrap();
        let mut d = super::Doc::open(1, path.clone()).unwrap();
        assert!(d.can_undo().is_none());
        // A pull goes through many sizes, and is one change.
        for t in ["b", "c", "d"] {
            d.hold(t.into(), 1.0);
        }
        d.keep("Pulled").unwrap();
        assert_eq!((d.text.as_str(), d.can_undo()), ("d", Some("Pulled")));
        d.hold("e".into(), 2.0);
        d.keep("Hole").unwrap();
        // One that is dropped leaves nothing.
        d.hold("f".into(), 3.0);
        d.drop_held(3.0);
        assert_eq!((d.text.as_str(), d.can_undo()), ("e", Some("Hole")));
        assert_eq!(d.step_back(false, 4.0).as_deref(), Some("Hole"));
        assert!(d.unsaved());
        assert_eq!(d.step_back(false, 4.0).as_deref(), Some("Pulled"));
        assert_eq!((d.unsaved(), d.can_undo(), d.can_redo()), (false, None, Some("Pulled")));
        d.step_back(true, 5.0);
        // None of it is in the file until it is saved.
        assert_eq!((on_disk().as_str(), d.unsaved()), ("a", true));
        d.save().unwrap();
        assert_eq!((on_disk().as_str(), d.unsaved(), d.can_undo()), ("d", false, Some("Pulled")));
        // Somebody else's text is not gone back over.
        d.text = "other".into();
        assert_eq!((d.can_undo(), d.can_redo()), (None, None));
        assert_eq!(d.step_back(false, 6.0), None);
        d.save().unwrap();
        d.hold("other 2".into(), 7.0);
        d.keep("New").unwrap();
        d.step_back(false, 8.0);
        assert_eq!((d.text.as_str(), d.can_undo()), ("other", None));
    }

    #[test]
    fn what_an_agent_does_is_not_saved_until_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("design.weave");
        let disk = || std::fs::read_to_string(dir.path().join("design.weave")).unwrap();
        std::fs::write(&path, "a").unwrap();
        let ctx = egui::Context::default();
        // It starts from what was done by hand, and what the hand does meanwhile is there for it.
        let started = || {
            let mut d = super::Doc::open(1, path.clone()).unwrap();
            d.hold("b".into(), 1.0);
            d.keep("Pulled").unwrap();
            std::fs::write(&path, &d.text).unwrap();
            d.hand_over();
            d.shared = true;
            assert!(d.unsaved() && !d.dirty());
            d.hold("c".into(), 2.0);
            d.keep("Pulled").unwrap();
            assert_eq!(disk(), "c");
            std::fs::write(&path, "agent").unwrap();
            d.touch();
            d.poll(&ctx, 3.0);
            d.shared = false;
            assert!(d.unsaved() && !d.conflict && d.text == "agent");
            d
        };
        let mut d = started();
        d.back_to_saved(4.0).unwrap();
        assert_eq!((d.text.as_str(), disk().as_str(), d.unsaved()), ("a", "a", false));
        let mut d = started();
        d.save().unwrap();
        assert_eq!((disk().as_str(), d.unsaved()), ("agent", false));
        d.back_to_saved(5.0).unwrap();
        assert_eq!(disk(), "agent");
    }

    #[test]
    fn what_changed_is_told_file_by_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("design.weave");
        let part = |name: &str, side: u32| format!("part {name} material PLA {{\n  plate = box({side}, 40, h: 5)\n}}\n");
        let (old, new) = (dir.path().join("old.weave"), dir.path().join("new.weave"));
        std::fs::write(&old, part("old", 20)).unwrap();
        std::fs::write(&path, "include \"old.weave\"\n").unwrap();
        let ctx = egui::Context::default();
        let mut now = 0.0;
        let mut build = |d: &mut super::Doc| {
            for _ in 0..3000 {
                now += 0.6;
                d.poll(&ctx, now);
                if d.settled() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("it did not build");
        };
        let mut d = super::Doc::open(1, path.clone()).unwrap();
        build(&mut d);
        d.hand_over();
        assert!(d.changed_texts().is_empty());
        // An agent changes a file, and adds one.
        let all = "include \"old.weave\"\ninclude \"new.weave\"\n";
        std::fs::write(&old, part("old", 30)).unwrap();
        std::fs::write(&new, part("new", 10)).unwrap();
        std::fs::write(&path, all).unwrap();
        d.touch();
        build(&mut d);
        let got = d.changed_texts();
        let of = |p: &std::path::Path| got.iter().find(|c| c.0.file_name() == p.file_name()).map(|c| (c.1.to_string(), c.2.to_string()));
        assert_eq!(of(&path).unwrap().1, all);
        assert_eq!(of(&old).unwrap(), (part("old", 20), part("old", 30)));
        assert_eq!(of(&new).unwrap(), (String::new(), part("new", 10)));
        // Not saved, what was there is as it was; what is new stays, and is no part of it.
        d.back_to_saved(1e4).unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), part("old", 20));
        assert!(new.exists() && !d.unsaved() && d.changed_texts().is_empty());
    }

    #[test]
    fn a_change_answers_only_for_the_errors_it_makes() {
        // (The bevel is of an edge that is gone once the bore does not come through the plate.)
        let of = |plate: f64, wide: f64| format!("part a material PLA {{\n  plate = box({wide}, 40, h: {plate})\n  bore = cut cylinder(d: 16, h: 11) at {{z: -1}}\n  lead = chamfer edges(plate.top, bore) 0.5\n}}\n");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("design.weave");
        let ctx = egui::Context::default();
        let mut now = 0.0;
        let mut build = |d: &mut super::Doc| {
            for _ in 0..3000 {
                now += 0.02;
                d.poll(&ctx, now);
                if d.settled() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("it does not get there");
        };
        // From one that is right, what breaks it is refused, however many sizes it goes through.
        std::fs::write(&path, of(5.0, 40.0)).unwrap();
        let mut d = super::Doc::open(9101, path.clone()).unwrap();
        build(&mut d);
        assert_eq!(d.latest.as_ref().unwrap().errors, 0);
        for plate in [15.0, 14.0] {
            d.hold(of(plate, 40.0), 0.0);
            build(&mut d);
            assert!(d.refused().is_some() && !d.shows_text(), "{plate}");
        }
        d.hold(of(6.0, 40.0), 0.0);
        build(&mut d);
        assert!(d.refused().is_none() && d.shows_text());
        // One that is wrong already is seen to change all the same.
        std::fs::write(&path, of(15.0, 40.0)).unwrap();
        let mut d = super::Doc::open(9102, path).unwrap();
        build(&mut d);
        assert_eq!(d.latest.as_ref().unwrap().errors, 1);
        for wide in [44.0, 48.0] {
            d.hold(of(15.0, wide), 0.0);
            build(&mut d);
            assert!(d.refused().is_none() && d.shows_text(), "{wide}");
        }
        // (But not for another thing wrong with it.)
        d.hold(of(15.0, 48.0).replace("40, h", "oops, h"), 0.0);
        build(&mut d);
        assert!(d.refused().is_some() && !d.shows_text());
    }

    #[test]
    fn the_side_of_a_cone_is_sized_as_the_whole_of_it() {
        let b = super::sketch("part a material PLA {\n  c = cone(42, 34, h: 90)\n  hole = cut cylinder(d: 10, h: 92) at {z: -1}\n  soft = chamfer edges(c.top, hole) 0.5\n}\npart b material PLA { s = sphere(d: 9) }\n", None);
        assert_eq!(b.errors, 0);
        let of = |part: &str| {
            let p = b.part(part).unwrap();
            let mut all: Vec<_> = (0..p.faces.len() as u32).filter_map(|f| p.sized_as(f)).collect();
            all.dedup();
            all
        };
        assert_eq!((of("a"), of("b")), (vec!["c"], vec!["s"]), "{:?}", b.parts.iter().flat_map(|p| &p.faces).map(|f| (&f.feature, &f.role, f.surface)).collect::<Vec<_>>());
    }

    #[test]
    fn only_small_bodies_far_apart_are_pictured_from_close_by() {
        let of = |body: &str| {
            let b = super::build(&format!("design d \"d\"\npart a {{ {body} }}"), std::path::Path::new("design.weave"));
            let p = &b.parts[0];
            super::closeup(&p.tris).map(|t| (t.len(), p.tris.len()))
        };
        let (one, all) = of("p = cylinder(d: 6, h: 3) at [{x: 0, y: 0}, {x: 80, y: 0}]").unwrap();
        assert_eq!(one * 2, all);
        assert_eq!(of("p = cylinder(d: 6, h: 3)"), None);
        assert_eq!(of("p = box(60, 60, h: 5)\nq = cylinder(d: 6, h: 3) at [{x: 80, y: 0}]"), None);
    }

    #[test]
    fn the_shapes_come_before_the_checks() {
        let src = "design d \"d\"\npart a material PLA { p = box(40, 20, h: 5) }\npart b material PLA { p = box(20, 20, h: 5) at {z: 5} }\nhardware \"felt pad\" x4\ncheck height(a) == 5\ncheck min_wall(a, b) >= 2\n";
        let (tx, rx) = std::sync::mpsc::channel();
        let whole = super::build_showing(src, std::path::Path::new("design.weave"), super::asked::Run::known(), move |b| tx.send(b).unwrap());
        let mut early = rx.try_recv().unwrap();
        assert!(early.partial && early.parts.len() == 2 && early.checks.is_empty() && early.hardware.is_empty() && early.prints.is_empty());
        assert!(!whole.partial && whole.checks.iter().all(|c| c.pass == Some(true)) && whole.hardware.len() == 1);
        // What an edit does not change is not gone while the rest is worked out.
        early.keep_from(&whole);
        assert_eq!((early.hardware.len(), early.prints.len()), (1, 2));
        // An error in it is known, and the shapes of what did build are there.
        let (tx, rx) = std::sync::mpsc::channel();
        super::build_showing(&src.replace("h: 5) at", "h: oops) at"), std::path::Path::new("design.weave"), super::asked::Run::known(), move |b| tx.send(b).unwrap());
        assert_eq!(rx.try_recv().map(|b| (b.errors > 0, b.parts.len())), Ok((true, 1)));
    }

    #[test]
    fn a_design_is_shown_before_its_strength_is_solved_and_can_change_meanwhile() {
        let arm = "part arm material PETG { body = box(60, 20, h: 8) }\nfixed arm.body.side(-x)\nload 10 N on arm.body.side(+x) toward -z\ncheck height(arm) == 8\ncheck safety_factor(arm) >= 1.5\n";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("arm.weave");
        std::fs::write(&path, arm).unwrap();
        let mut doc = super::Doc::open(9001, path).unwrap();
        let ctx = egui::Context::default();
        let mut now = 0.0;
        let mut until = |doc: &mut super::Doc, done: &dyn Fn(&super::Doc) -> bool| {
            for _ in 0..6000 {
                now += 0.02;
                doc.poll(&ctx, now);
                if done(doc) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("it does not get there");
        };
        // (Another run of this test may have left its answers: a size of its own.)
        let wide = 20.0 + (std::process::id() % 1000) as f64 * 0.001;
        doc.text = arm.replace("20, h", &format!("{wide}, h"));
        until(&mut doc, &|d| d.latest.is_some() && d.building().is_none());
        let of = |d: &super::Doc| d.latest.as_ref().unwrap().checks.iter().map(|c| (c.pass, c.waits)).collect::<Vec<_>>();
        assert_eq!(of(&doc), [(Some(true), false), (None, true)]);
        // Solved by itself, and what it says is of the design as it is.
        doc.test(&ctx, vec!["safety_factor(arm) >= 1.5".into()]);
        assert!(doc.testing(None) && doc.testing(Some("safety_factor(arm) >= 1.5")) && !doc.testing(Some("height(arm) == 8")));
        until(&mut doc, &|d| !d.testing(None));
        assert_eq!(of(&doc), [(Some(true), false), (Some(true), false)]);
        // Changed while it is solved again: the new one is built at once, and not told the old one's answer.
        doc.text = doc.text.replace("h: 8)", "h: 7)");
        doc.test(&ctx, vec![]);
        doc.text = doc.text.replace("h: 7)", "h: 6)");
        until(&mut doc, &|d| !d.testing(None) && d.edited_at.is_none() && d.building().is_none() && d.built == d.text);
        assert_eq!(of(&doc), [(Some(false), false), (None, true)]);
    }

    #[test]
    fn what_is_dragged_is_shown_however_long_the_checks_take() {
        let of = |h: u32| format!("part a material PLA {{ body = box(60, 20, h: {h}) }}\ncheck height(a) >= 3\n");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.weave");
        std::fs::write(&path, of(8)).unwrap();
        let mut doc = super::Doc::open(9002, path.clone()).unwrap();
        let ctx = egui::Context::default();
        let mut now = 0.0;
        let mut until = |doc: &mut super::Doc, done: &dyn Fn(&super::Doc) -> bool| {
            for _ in 0..3000 {
                now += 0.01;
                doc.poll(&ctx, now);
                if done(doc) {
                    return now;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("it does not get there");
        };
        let tall = |d: &super::Doc| super::get(d.kind()).unwrap().parts[0].hi.z;
        let mut at = until(&mut doc, &|d| d.settled());
        // A build of it that takes for ever: what is dragged goes on beside that.
        let (tx, rx) = std::sync::mpsc::channel();
        doc.takes = 5000.0;
        (doc.pending, doc.built) = (Some((rx, at)), of(9));
        for h in [10, 11, 12] {
            doc.hold(of(h), at);
            at = until(&mut doc, &|d| d.shows_text());
            assert_eq!((tall(&doc), doc.building().is_some()), (h as f32, true));
        }
        // What cannot be is known as soon.
        doc.hold(of(12).replace("60", "oops"), at);
        at = until(&mut doc, &|d| d.turned_down());
        assert!(doc.refused().is_some() && tall(&doc) == 12.0);
        doc.hold(of(12), at);
        until(&mut doc, &|d| d.quick.is_none() && d.edited_at.is_none());
        assert!(doc.failing().is_none());
        // When that build is done, what is on screen does not go back to it.
        tx.send(super::build(&of(9), &path)).unwrap();
        until(&mut doc, &|d| d.latest.as_ref().is_some_and(|b| b.text == of(9)));
        assert_eq!(tall(&doc), 12.0);
        // Let go of, all of it is built.
        doc.let_go();
        doc.keep("Pulled").unwrap();
        at = until(&mut doc, &|d| d.settled() && !super::get(d.kind()).unwrap().partial);
        assert_eq!((tall(&doc), doc.latest.as_ref().unwrap().checks.len(), doc.owes), (12.0, 1, false));
        // Dragged and put back, it is all there as it was.
        doc.takes = 5000.0;
        doc.hold(of(15), at);
        at = until(&mut doc, &|d| d.shows_text());
        doc.drop_held(at);
        until(&mut doc, &|d| d.settled() && !super::get(d.kind()).unwrap().partial);
        assert_eq!(tall(&doc), 12.0);
    }

    #[test]
    fn what_checks_are_shown_with_is_kept_as_others_are_solved() {
        let src = "part post material PETG {\n  base = box(40, 20, h: 5)\n  arm = add box(5, 14, h: 50) on base.top at {x: -12}\n}\nfixed post.base.bottom\nload 30 g on post.arm.top\nheat 1 W in post\ncheck natural_frequency(post) >= 5\ncheck safety_factor(post) >= 2\n";
        let path = std::path::Path::new("post.weave");
        let has = |b: &super::Build| (b.analysis.as_ref().unwrap().studied.len(), b.analysis.as_ref().unwrap().heat.len(), b.checks.iter().filter(|c| c.pass.is_some()).count());
        let rings = super::test(src, path, &["natural_frequency(post) >= 5".into()]);
        assert_eq!((has(&rings).0, has(&rings).1), (1, 0));
        let mut warm = super::test(src, path, &[super::asked::HEAT.into()]);
        assert_eq!((has(&warm).0, has(&warm).1), (0, 1));
        warm.shown_with(&rings);
        let mut strong = super::test(src, path, &["safety_factor(post) >= 2".into()]);
        strong.shown_with(&warm);
        assert_eq!(has(&strong), (1, 1, 2), "{:?}", strong.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
        // Of another design it is not.
        let mut other = super::build(&src.replace("h: 50", "h: 51"), path);
        other.shown_with(&strong);
        assert_eq!((has(&other).0, has(&other).1), (0, 0));
    }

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
            // (In the file once it is saved.)
            assert_eq!(std::fs::read_to_string(&p).unwrap(), src);
            d.write().unwrap();
            assert_eq!(std::fs::read_to_string(&p).unwrap(), want);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
