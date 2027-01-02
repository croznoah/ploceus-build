//! Evaluates a Ploceus program into exact B-rep parts and a text digest.
//!
//! Evaluation is partial: a feature that fails is reported where it is written and skipped,
//! features that depend on it are marked as skipped, and everything else is still built.
//! One build therefore reports every problem, and the agent fixes them in one edit.
// Diagnostics are the error type everywhere; they are built rarely and returned by value.
#![allow(clippy::result_large_err)]

pub mod accept;
pub mod asked;
mod checks;
mod hollows;
mod holewall;
pub mod codes;
pub mod edit;
pub mod finding;
pub mod names;
mod recover;
mod round_budget;
mod boltstack;
mod seals;
mod blend_walls;
mod refs;
pub mod budget;
mod joint;
pub mod drive;
pub mod looks;
mod rigid;
mod settle;
mod cache;
mod ahead;
mod reads;
pub mod digest;
mod expr;
mod files;
mod freeform;
mod sculpt;
mod texture;
mod wrap;
pub mod import;
pub mod incoming;
mod part;
mod onfree;
mod blendto;
mod spine_loft;
pub mod material;
mod sketch;
mod text;
mod validate;
mod given;
pub mod guide;
pub mod hardware;
pub mod motion;
pub mod catalog;
pub mod stdparts;
pub mod value;
pub mod printer;
pub mod mech;
pub mod infill;
mod captive;
mod removal;
pub mod loads;
pub mod matprops;
pub mod variant;
pub mod making;
pub mod printing;
mod facing;
pub mod everyday;
mod mate;
mod kin;
mod plan;
mod order;
mod stackup;
mod stated;
pub mod glues;
// Assemblies: seats, screw pins, snap hooks, plugs turning corners.
mod seat;
mod gear_chamfer;
mod roots;
mod shell_law;
mod snaps;
mod screwpins;
mod hover;
mod plugturn;
mod sockets;
mod installs;
pub use sockets::device_by_name;
pub mod loops;
pub mod sim;
pub mod physics;
pub mod studies;
pub mod estimates;
pub mod welds;
pub mod precision;
mod kept;
mod walls;
mod neartree;
mod stroke;
mod swept;
mod nnls;
mod note;
pub mod fixes;
pub mod progress;
pub mod running;
pub use note::Note;

use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec3};
use ploceus_kernel::{Body, FacePlace};
use ploceus_lang::ast::{File, Item};
use ploceus_lang::{Diag, Severity};
use std::collections::HashMap;
use std::time::Instant;
pub use value::Value;

pub use digest::{digest, json, json_with};
pub use budget::{DigestOpts, digest_with};
pub use recover::{chains, recover};
pub use files::{SourceFile, Sources};
pub use cache::{last_built, uncached};

#[derive(Clone)]
pub struct Model {
    pub design: Option<(String, Option<String>)>,
    pub params: Vec<ParamReport>,
    pub parts: Vec<PartModel>,
    pub checks: Vec<CheckReport>,
    /// Facts the build found, each with the code it was given where it was found.
    pub notes: Vec<Note>,
    pub diags: Vec<Diag>,
    pub elapsed_ms: f64,
    /// Joints from `assembly` blocks: how parts move.
    pub joints: Vec<motion::Joint>,
    /// Joints that close kinematic loops: a part's second joint line (`coupler hinge +z at {…}
    /// on rocker`), joining it to a second part.
    pub loop_joints: Vec<motion::Joint>,
    /// Each closed loop solved over its driver's motion.
    pub cycles: Vec<drive::Cycle>,
    /// The joints nothing else moves, each with what it moves and how far it goes.
    pub inputs: Vec<drive::Input>,
    /// What the motion check found each moving part running into (the W0570 warnings), as
    /// ranges of the joint's value.
    pub collisions: Vec<motion::Collision>,
    /// Parts made, hardware bought, reference parts.
    pub bom: Vec<hardware::BomLine>,
    /// Each `hardware` line, and each reference part the catalogue has: what it is, where it
    /// sits and what was found along it.
    pub hardware: Vec<hardware::Line>,
    /// The files the design uses and includes besides its own: problems in them have spans
    /// in their own range (render them with [`Model::render`]).
    pub sources: Sources,
    /// For each part: the file it is from, as an index into `sources.files` (`None`: the
    /// design's own file).
    pub part_files: Vec<Option<usize>>,
    /// The printer the design is made on (`printer { … }`, or the defaults when absent).
    pub printer: printer::Printer,
    /// `drawing inch`: its drawings and flat patterns are in inches.
    pub inches: bool,
    /// Loads and supports, by load case (`load …`, `fixed …`, `loadcase name { … }`).
    pub loads: Vec<loads::LoadCase>,
    /// How parts are welded to each other (`weld arm to base fillet 4 mm`).
    pub welds: Vec<welds::Weld>,
    /// The parts it glues together (`glue shelf to wall 15 MPa`).
    pub glues: Vec<glues::Glue>,
    /// Where all it asks of parts solved together is how far a joint opens: between which.
    pub(crate) only_gaps: Vec<(String, String)>,
    /// See [`names::asks_together`].
    pub(crate) asks_together: bool,
    /// How exact its parts are to be made: datums, tolerances, surface finish.
    pub precise: Vec<precision::Precise>,
    /// Each `variant name { param: value }`, built and checked like the design.
    pub variants: Vec<variant::VariantReport>,
    /// Each made part as it prints: its side down, what it needs there, its mass.
    pub prints: Vec<printing::PartPrint>,
    /// Pairs of parts that print together, already assembled (N0302).
    pub in_place: Vec<(String, String)>,
    /// Each part made another way, looked over for that.
    pub makings: Vec<making::Making>,
    /// Each loaded, held part's strength, by load case (empty when nothing is loaded).
    pub strength: Vec<sim::Strength>,
    /// How hot each part gets, by load case (empty when nothing heats them).
    pub heat: Vec<physics::HeatMap>,
    /// Something heats them, and how hot they get was not worked out ([`asked::HEAT`]).
    pub heat_waits: bool,
    /// What each check on `studies` was asked and which load case was the worst, to show it again.
    pub studied: Vec<studies::Studied>,
    /// Warnings an `accept` line took out of the count, each with its reason (listed as notes).
    pub accepted: Vec<accept::Accepted>,
}

impl Model {
    pub fn errors(&self) -> usize {
        self.diags.iter().filter(|d| d.severity == Severity::Error).count()
    }

    /// The file a part comes from, as shown (`None`: the design's own file).
    pub fn part_file(&self, i: usize) -> Option<&str> {
        self.part_files.get(i).copied().flatten().map(|k| self.sources.files[k].path.as_str())
    }

    /// A problem as text, at its own file and line (`src` and `name`: the design's own file).
    pub fn render(&self, d: &Diag, src: &str, name: &str) -> String {
        self.sources.render(d, src, name)
    }
}

/// Parse and check a design and the files it uses and includes, without building it: the
/// problems found, and the files (to render them with).
pub fn check_in(src: &str, dir: Option<&std::path::Path>) -> (Vec<Diag>, Sources) {
    let (file, mut diags) = ploceus_lang::parser::parse_knowing(src, 0, &files::elsewhere(src, dir));
    if !diags.is_empty() {
        return (diags, Sources::default());
    }
    let mut plan = files::load(src, &file, dir);
    diags.append(&mut plan.diags);
    // (With a file not read, what is in it is missing too, and that says nothing new.)
    let mut calls = if diags.iter().any(|d| d.code == "E0563") { Vec::new() } else { names::unknown(&file, &plan) };
    plan.name_the_file(&mut calls);
    diags.append(&mut calls);
    (diags, plan.sources)
}

#[derive(Clone)]
pub struct ParamReport {
    pub name: String,
    pub value: String,
    pub source: Option<String>,
}

#[derive(Clone)]
pub struct PartModel {
    pub name: String,
    /// Not made here: `bought`, or there already (`reference`).
    pub given: bool,
    /// Gives way where something presses into it (`soft`).
    pub soft: bool,
    /// Bought, and part of the design: a wheel, a motor, a shock ([`PartModel::outside`]).
    pub bought: bool,
    pub fixed: bool,
    pub material: Option<String>,
    /// How the design says it is made (`made: machined`, or `print:`), and which way its grain
    /// runs (`grain: x`).
    pub made: Option<material::Made>,
    pub grain: Option<char>,
    /// What its material is, made so ([`material::of`]); `None` where it names none Ploceus knows.
    pub of: Option<material::Of>,
    /// `color "#e8823a"`: how the part is drawn, as `#rrggbb`; none draws it in the default.
    pub color: Option<String>,
    /// What the real one weighs, where the design says (`weighs 9 kg`), g.
    pub weighs: Option<f64>,
    /// Printed otherwise than the `printer` block has the rest (`part hook infill: 100 walls: 4`): infill as a
    /// fraction, and lines round the sides.
    pub infill: Option<f64>,
    pub walls: Option<f64>,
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
    /// Features that trim it to their shape (`intersect`): their walls are its own outside.
    pub(crate) trims: Vec<String>,
    /// Features that cut material away.
    pub(crate) cuts: Vec<String>,
    /// Thread features, where they are (for checking that mating threads fit).
    pub(crate) threads: Vec<checks::ThreadRec>,
    /// Water left standing on it after a rinse, as it sits: ml and deepest mm.
    pub(crate) water: Option<(f64, f64)>,
    /// Held up by another part, let go as modelled: what it stays on (`settle`).
    pub(crate) settles: Option<String>,
    /// Mass properties and topology of the finished body, worked out on first use (the
    /// digest, the bill of materials, the checks and the material all want them).
    pub(crate) measured: std::sync::OnceLock<(ploceus_kernel::MassProps, ploceus_kernel::Topology)>,
    /// Gears, springs, hinges, pins, nut traps and cores placed in it (`mech`).
    pub mechs: Vec<mech::MechRec>,
    /// Threads, lettering and textures inside the components it uses (`making`).
    pub(crate) marks: Vec<making::Mark>,
    /// Where it went once it was built: by its `include` line (true), or by a mate.
    pub(crate) moved: Vec<(bool, Frame)>,
    /// The body before the outside edges its last lines blended ([`Unblended`]).
    pub(crate) unblended: Option<std::sync::Arc<Unblended>>,
}

/// A part's body before the run of blends that ends with its last line: what a shell after them
/// follows inside, behind blends of outside edges smaller than its walls.
pub(crate) struct Unblended {
    pub body: Body,
    /// The edges of `body` the first of them blended that are not outside ones (their rounds are
    /// followed inside), how, and at what size.
    pub inner: Option<(Vec<ploceus_kernel::EdgeId>, ploceus_kernel::BlendKind, f64)>,
    /// The last of those blends, and the thinnest walls they all vanish behind.
    pub last: String,
    pub hidden_by: f64,
}

impl PartModel {
    /// Not part of the design, only what it is for or goes on: a table, a wall, the phone in its
    /// stand.
    pub fn outside(&self) -> bool {
        self.given && !self.bought
    }

    /// Where it stands: what is written of it in its own lines (`at {x: 5}`) is in its own
    /// coordinates, and this takes them to the assembled design's.
    pub fn stands(&self) -> ploceus_geom::Frame {
        self.moved.iter().fold(ploceus_geom::Frame::WORLD, |f, (_, m)| m.compose(&f))
    }

    /// The part before its first line.
    pub(crate) fn empty(p: &ploceus_lang::ast::Part) -> PartModel {
        let said = |w: &str| p.modifiers.iter().find(|(k, _)| k.name == w);
        let value = |w: &str| said(w).and_then(|(_, v)| v.as_ref().map(|v| v.name.clone()));
        let material = value("material");
        let (made, grain) = material::said(p);
        PartModel {
            name: p.name.name.clone(),
            given: said("reference").is_some() || said("bought").is_some(),
            soft: said("soft").is_some(),
            bought: said("bought").is_some(),
            fixed: said("fixed").is_some(),
            of: material.as_ref().and_then(|m| material::settle(m, made, false)),
            material,
            made,
            grain,
            color: value("color"),
            weighs: value("weighs").and_then(|g| g.parse().ok()),
            infill: value("infill").and_then(|x| x.parse().ok()).map(printer::filled),
            walls: value("walls").and_then(|x| x.parse().ok()),
            body: None,
            features: Vec::new(),
            feats: Vec::new(),
            failed: Vec::new(),
            screws: Vec::new(),
            last_extent: None,
            last_volume: None,
            added: Vec::new(), trims: Vec::new(), cuts: Vec::new(),
            threads: Vec::new(),
            water: None,
            settles: None,
            measured: std::sync::OnceLock::new(),
            mechs: Vec::new(),
            marks: Vec::new(),
            moved: Vec::new(),
            unblended: None,
        }
    }
    /// How its first line starts, for a fix that writes that line anew: "part lid material al6061"
    /// (without the material the printer gives every part).
    pub(crate) fn opening(&self) -> String {
        let own = self.material.as_ref().filter(|m| printer::current().material.as_ref() != Some(m));
        let material = own.map(|m| format!(" material {m}")).unwrap_or_default();
        format!("part {}{material}", self.name)
    }
    pub(crate) fn measured(&self) -> Option<&(ploceus_kernel::MassProps, ploceus_kernel::Topology)> {
        let b = self.body.as_ref()?;
        Some(self.measured.get_or_init(|| ploceus_kernel::mass_and_topology(b)))
    }
    /// Volume, area and centroid of the finished body (`None` if it did not build).
    pub fn mass_props(&self) -> Option<ploceus_kernel::MassProps> {
        self.measured().map(|m| m.0)
    }
    /// Solids, sealed hollows and holes through the finished body.
    pub fn topology(&self) -> Option<ploceus_kernel::Topology> {
        self.measured().map(|m| m.1)
    }
}

#[derive(Clone)]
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

#[derive(Clone, Debug)]
pub struct CheckReport {
    pub text: String,
    pub pass: Option<bool>,
    pub detail: String,
    /// A look goal (`check looks("…")`), judged in the picture, not measured.
    pub look: Option<String>,
}

/// What a feature made: one instance per placement, with the faces it created.
#[derive(Clone, Debug)]
pub(crate) struct FeatInfo {
    pub name: String,
    pub instances: Vec<Inst>,
    /// Of a flat outline pulled up: its box as it was drawn, about its own origin.
    pub drawn: Option<(ploceus_geom::Vec2, ploceus_geom::Vec2)>,
}

impl PartModel {
    /// Move the whole part (its body and everything placed on it) by `f`.
    pub(crate) fn place(&mut self, f: &Frame) {
        self.moved.push((false, *f));
        self.body = self.body.take().map(|b| b.placed(f));
        // Each feature's box in the digest, where it went (the box around its moved corners).
        for r in &mut self.features {
            if let Some((lo, hi)) = r.extent {
                let corners = (0..8).map(|k| f.to_world(ploceus_geom::v3(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z })));
                r.extent = Some(corners.fold((ploceus_geom::v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), ploceus_geom::v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, b), p| (a.min(p), b.max(p))));
            }
        }
        for fi in &mut self.feats {
            for i in &mut fi.instances {
                i.frame = f.compose(&i.frame);
                i.centroid = f.to_world(i.centroid);
                i.entry = (f.to_world(i.entry.0), f.dir_to_world(i.entry.1));
                i.extent = i.extent.map(|e| placed_box(f, e));
                for (_, fp) in &mut i.faces {
                    if let Some(fp) = fp {
                        fp.frame = f.compose(&fp.frame);
                    }
                }
            }
        }
        for (_, _, _, frames) in &mut self.screws {
            for fr in frames.iter_mut() {
                *fr = f.compose(fr);
            }
        }
        for t in &mut self.threads {
            t.origin = f.to_world(t.origin);
            t.ridge = f.to_world(t.ridge);
            t.dir = f.dir_to_world(t.dir);
        }
        self.last_extent = None;
        self.measured = std::sync::OnceLock::new();
    }
}

impl FeatInfo {
    /// Its instances, or only copy `k` of them.
    pub fn copies(&self, k: Option<u32>) -> impl Iterator<Item = &Inst> {
        self.instances.iter().filter(move |i| value::is_copy(i.number, k))
    }
    /// The first instance of copy `k` (the first of all, when none is picked).
    pub fn first(&self, k: Option<u32>) -> &Inst {
        self.copies(k).next().unwrap_or(&self.instances[0])
    }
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
    /// World box this copy occupies (for a cut: the cutter clipped to the part at that step),
    /// when it was measured.
    pub extent: Option<(Vec3, Vec3)>,
}

/// The middle of each copy of a feature.
pub fn copy_middles(pm: &PartModel, f: &FeatureReport) -> Vec<Vec3> {
    copy_boxes(pm, f).into_iter().map(|(_, (lo, hi))| (lo + hi) / 2.0).collect()
}

/// Each copy's world box of a feature (copy number, box): one per place it was made when it
/// was made several times and each copy was measured, else its own box (copy 0).
pub(crate) fn copy_boxes(pm: &PartModel, f: &FeatureReport) -> Vec<(u32, (Vec3, Vec3))> {
    if let Some(fi) = pm.feats.iter().find(|x| x.name == f.name)
        && fi.instances.len() > 1
        && let Some(v) = fi.instances.iter().map(|i| i.extent.map(|e| (i.number, e))).collect::<Option<Vec<_>>>()
    {
        return v;
    }
    f.extent.map(|e| vec![(0, e)]).unwrap_or_default()
}

/// The box round the eight corners of `lo..hi` moved by `f`.
pub(crate) fn placed_box(f: &Frame, (lo, hi): (Vec3, Vec3)) -> (Vec3, Vec3) {
    let corners = (0..8).map(|k| f.to_world(ploceus_geom::v3(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z })));
    corners.fold((ploceus_geom::v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), ploceus_geom::v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, b), p| (a.min(p), b.max(p)))
}

pub(crate) struct Ev {
    pub vars: reads::Vars,
    /// The `let`s and `param`s whose own line has an error, so they have no value.
    pub valueless: Vec<String>,
    pub parts: reads::Parts,
    pub part_index: reads::Names,
    pub diags: Vec<Diag>,
    /// What the step being built looks up in the four around this line (see `reads`).
    pub reads: std::sync::Arc<reads::Reads>,
    /// `component` items by name, and bodies already built for a set of arguments (each with
    /// what building it read).
    pub components: reads::Comps,
    pub comp_cache: HashMap<String, (Result<part::Built, String>, Vec<reads::Dep>)>,
    pub building: Vec<String>,
    /// The design file's folder, for `use "…"`.
    pub base_dir: Option<std::path::PathBuf>,
    /// Components from other files: the file's name, its text and the `use` line.
    pub comp_origin: HashMap<String, (String, String, ploceus_lang::diag::Span)>,
    /// The rebuild cache's key of what every step of the file being built may read (`None`: do
    /// not cache), and of all the design's text.
    pub around: Option<cache::Key>,
    pub text_key: cache::Key,
    /// The other files of the design (for naming a file and line in messages).
    pub sources: Sources,
    /// Each unit's values once its items are built (its assembly and hardware lines are read
    /// with them at the end).
    pub scopes: Vec<reads::Vars>,
    /// The unit that built each part.
    pub part_unit: Vec<usize>,
    /// The components, and the folder, each included unit was built with.
    pub homes: HashMap<usize, (reads::Comps, HashMap<String, (String, String, ploceus_lang::diag::Span)>, Option<std::path::PathBuf>)>,
    /// The values and placement each included unit was built with.
    pub unit_built: HashMap<usize, (Vec<String>, Option<Frame>)>,
    /// Where each unit that was moved went in the end (a file included by one that is itself
    /// placed goes with it), and where the unit whose lines are being read did.
    pub unit_at: HashMap<usize, Frame>,
    pub here: Option<Frame>,
    /// Structural checks waiting for the loads (`sim`).
    pub sim_checks: Vec<sim::Deferred>,
    /// Checks made of the design's own functions: which one, where it is written, its words
    /// there, and what it and its left side were read as and written.
    pub as_written: Vec<(usize, ploceus_lang::Span, [String; 4])>,
    /// How far the loft just built swells past its outlines, for its line in the digest.
    pub swell: Option<String>,
    /// The sweep being built is made of straight and turned pieces (`part::in_pieces`).
    pub in_pieces: bool,
    /// `mounted on wall`: the design stands on no table.
    pub mounted: bool,
    /// The warnings accepted on a part or a feature of it: code and path.
    pub(crate) accepts: Vec<(String, String)>,
    /// Building a variant: automatic FEA is the design's alone (its 2 s budget), variants read
    /// the reduced models and the FEA cache.
    pub sim_variant: bool,
    /// Which simulated checks are solved.
    pub run: asked::Run,
    /// Reference parts that go on past the model (`part cables reference endless: y`): the
    /// axis (0, 1, 2) along which they do not end.
    pub endless: HashMap<String, usize>,
    /// (part, load case): a part held up by another, let go with that case's loads on it.
    pub held_loads: Vec<(String, String)>,
    /// Pairs of parts screws join (a part with itself: screws into nothing).
    pub screwed: Vec<(String, String)>,
    /// Parts that are bought as one thing (`hardware … as [body, shaft]`).
    pub one_thing: Vec<Vec<String>>,
    /// What the bought things weigh, by the part each is in ([`hardware::weighed`]).
    pub(crate) bought: Vec<(String, material::Weight)>,
    /// The nuts the design's hardware lines put somewhere: the part each lies against, where (it stands along
    /// +z from there), and for what screw.
    pub(crate) nuts: Vec<(usize, Frame, f64)>,
    /// How exact the parts are made (`tolerance …`), once every part is built.
    pub precise: std::sync::Arc<Vec<precision::Precise>>,
}

pub fn evaluate(src: &str) -> Model {
    evaluate_in(src, None)
}

/// Evaluate a design whose file is in `dir` (where `use "…"` and `include "…"` find other files).
pub fn evaluate_in(src: &str, dir: Option<&std::path::Path>) -> Model {
    build(src, dir, None)
}

/// Whether `drawing inch` is in the design; what else it says is an error.
fn drawn_in(ev: &mut Ev, file: &File) -> bool {
    let mut said = None;
    for i in &file.items {
        let Item::Settings { kind, name: Some(unit), span, .. } = i else { continue };
        if kind.name != "drawing" {
            continue;
        }
        let is = match unit.name.as_str() {
            "inch" | "inches" => true,
            "mm" | "millimetres" | "millimeters" => false,
            other => {
                ev.diags.push(Diag::error("E0621", format!("a drawing is in `inch` or `mm`, not `{other}`"), unit.span).fix("write `drawing inch`"));
                continue;
            }
        };
        if said.replace(is).is_some_and(|was| was != is) {
            ev.diags.push(Diag::error("E0621", "the drawings of a design are all in one unit", *span).fix("keep one `drawing` line"));
        }
    }
    said.unwrap_or(false)
}

/// Build a design, or one of its variants (`variant`: its name and param values).
pub(crate) fn build(src: &str, dir: Option<&std::path::Path>, variant: Option<&variant::Given>) -> Model {
    let t0 = Instant::now();
    static SOLVING: ploceus_kernel::par::Doing = ploceus_kernel::par::Doing::new();
    ploceus_sim::pool::lend(
        |n, piece| {
            ploceus_kernel::par::map(&(0..n).collect::<Vec<_>>(), |&i| piece(i));
        },
        |key, there, make| SOLVING.once((key[0], key[1]), || there().then_some(()), make),
    );
    if variant.is_none() {
        cache::built_clear();
        if !progress::only_shapes() {
            sim::fea::begin();
        }
    }
    validate::reset();
    printing::reset();
    let (file, mut diags) = ploceus_lang::parser::parse_knowing(src, 0, &files::elsewhere(src, dir));
    let syntax_errors = diags.iter().any(|d| d.code.starts_with("E01"));
    // The other files are read (and every file checked) only when this one parses.
    let plan = if diags.is_empty() {
        let mut p = files::load(src, &file, dir);
        diags.append(&mut p.diags);
        p
    } else {
        files::Plan::alone(&file, dir)
    };
    // The same text and folder as a build earlier in this process: that build's model.
    let whole = if syntax_errors || progress::only_shapes() { None } else { cache::design_key(src, dir, &plan.sources, &plan.dirs()) };
    let whole = whole.map(|k| match variant {
        Some(v) => cache::mix(k, &[], v.key().as_bytes()),
        None => k,
    });
    // Screened on the reduced models only (`ploceus optimize`): not the same model as a full build.
    let whole = whole.map(|k| cache::mix(k, &[], asked::now().key().as_bytes()));
    let whole = whole.map(|k| if sim::reduced_only() { cache::mix(k, &[], b"reduced only") } else { k });
    if let Some(m) = whole.and_then(cache::get_model) {
        return Model { elapsed_ms: t0.elapsed().as_secs_f64() * 1e3, ..m };
    }
    let reads = reads::Reads::new();
    let mut ev = Ev {
        vars: reads::Vars::new(&reads),
        valueless: Vec::new(),
        parts: reads::Parts::new(&reads),
        part_index: reads::Names::new(&reads),
        diags,
        components: reads::Comps::new(&reads),
        reads,
        comp_cache: HashMap::new(),
        building: Vec::new(),
        base_dir: dir.map(|d| d.to_path_buf()),
        comp_origin: HashMap::new(),
        around: None,
        text_key: cache::mix(cache::text_key(src, &plan.sources), &[], variant.map(|v| v.key()).unwrap_or_default().as_bytes()),
        sources: plan.sources.clone(),
        scopes: Vec::new(),
        part_unit: Vec::new(),
        homes: HashMap::new(),
        unit_built: HashMap::new(),
        unit_at: HashMap::new(),
        here: None,
        sim_checks: Vec::new(),
        as_written: Vec::new(),
        swell: None,
        in_pieces: false,
        endless: HashMap::new(),
        held_loads: Vec::new(),
        screwed: Vec::new(),
        one_thing: Vec::new(),
        bought: Vec::new(),
        nuts: Vec::new(),
        precise: Default::default(),
        sim_variant: variant.is_some(),
        run: asked::now(),
        accepts: file.items.iter().filter_map(|i| if let Item::Accept { code, path: Some(p), .. } = i { Some((code.name.to_ascii_uppercase(), p.name.clone())) } else { None }).collect(),
        mounted: file.items.iter().any(|i| matches!(i, Item::Settings { kind, .. } if kind.name == "mounted") && stands_on(i, src).is_none()),
    };
    let mut model = Model {
        design: None,
        params: Vec::new(),
        parts: Vec::new(),
        checks: Vec::new(),
        notes: Vec::new(),
        diags: Vec::new(),
        elapsed_ms: 0.0,
        joints: Vec::new(),
        loop_joints: Vec::new(),
        cycles: Vec::new(),
        inputs: Vec::new(),
        collisions: Vec::new(),
        bom: Vec::new(),
        hardware: Vec::new(),
        sources: plan.sources.clone(),
        part_files: Vec::new(),
        printer: printer::Printer::default(),
        inches: drawn_in(&mut ev, &file),
        loads: Vec::new(),
        welds: Vec::new(),
        glues: Vec::new(),
        only_gaps: Vec::new(),
        asks_together: false,
        precise: Vec::new(),
        variants: Vec::new(),
        prints: Vec::new(),
        in_place: Vec::new(),
        makings: Vec::new(),
        strength: Vec::new(),
        heat: Vec::new(),
        heat_waits: false,
        studied: Vec::new(),
        accepted: Vec::new(),
    };
    // The printer is read first: the checks made while parts are built read it. Before it, the
    // materials the design gives itself, which it may name.
    let (own, md) = if syntax_errors { (Vec::new(), Vec::new()) } else { material::read(&ev, &std::iter::once(&file).chain(plan.others()).collect::<Vec<_>>()) };
    ev.diags.extend(md);
    let saved_printer = printer::set(printer::Printer { own: own.clone(), ..Default::default() });
    let (pr, pd) = if syntax_errors { (printer::Printer::default(), Vec::new()) } else { printer::read(&ev, &file) };
    let mut pr = printer::Printer { own, ..pr };
    ev.diags.extend(pd);
    if !plan.single() {
        let all = plan.merged().0;
        (pr.sides, pr.said) = (printer::sides(&all), printer::said(&all));
    }
    printer::set(pr.clone());
    model.printer = pr;
    let mut todo = Vec::new();
    if !syntax_errors {
        let over = variant.map(|v| v.overrides()).unwrap_or_default();
        run(&mut ev, src, &file, &plan, &mut model, over);
        if variant.is_none() && !progress::only_shapes() {
            todo = variant::read(&mut ev, &file);
        }
    }
    printer::set(saved_printer);
    // One report per location and code.
    let mut seen: Vec<((&str, ploceus_lang::Span), usize)> = Vec::new();
    ev.diags.retain(|d| {
        let k = (d.code, d.span);
        match seen.iter_mut().find(|x| x.0 == k) {
            Some(x) => {
                x.1 += 1;
                false
            }
            None => {
                seen.push((k, 1));
                true
            }
        }
    });
    // (Two parts that overlap, of which one is made in a `for`: how many more of it do.)
    for d in ev.diags.iter_mut().filter(|d| d.code == "W0520") {
        if let Some(&(_, n)) = seen.iter().find(|x| x.0 == (d.code, d.span)).filter(|x| x.1 > 1) {
            d.message.push_str(&format!("; so do {} more made by this line (an `accept` of this one is for them too)", n - 1));
        }
    }
    ev.only_the_cause();
    if plan.sources.files.is_empty() {
        ev.diags.sort_by_key(|d| d.span.start);
    } else {
        // In reading order: an included file's problems where its `include` line is.
        ev.diags.sort_by_cached_key(|d| plan.sources.order(d.span));
    }
    // `print: tie.bottom` is worked with as the way that face looks: said by its name.
    if model.printer.sides.iter().any(|(_, s)| printing::pose::names_face(s)) {
        let plain = printing::pose::plain;
        for d in &mut ev.diags {
            d.message = plain(&d.message);
            d.fix = d.fix.as_deref().map(plain);
        }
        for n in &mut model.notes {
            n.text = plain(&n.text);
        }
        for c in &mut model.checks {
            c.detail = plain(&c.detail);
        }
    }
    // A check made of the design's own functions is said as it was written, not as the formula
    // they stand for (of one in a `for`, that is all that tells its copies apart).
    let said = std::mem::take(&mut ev.as_written);
    for (k, at, [read, read_left, own, own_left]) in &said {
        if let Some(c) = model.checks.get_mut(*k)
            && c.text == *read
            && said.iter().filter(|x| x.1 == *at).count() == 1
        {
            c.text = own.clone();
            c.detail = c.detail.replace(read_left.as_str(), own_left);
        }
    }
    // A part's own `let` is said as it was written.
    if src.contains("let") {
        let plain = |s: &mut String| {
            if let std::borrow::Cow::Owned(p) = ploceus_lang::scope::plain(s) {
                *s = p;
            }
        };
        for d in &mut ev.diags {
            plain(&mut d.message);
            d.fix.iter_mut().for_each(plain);
        }
        model.notes.iter_mut().for_each(|n| plain(&mut n.text));
        for c in &mut model.checks {
            plain(&mut c.text);
            plain(&mut c.detail);
        }
        for p in ev.parts.iter_mut() {
            p.features.iter_mut().for_each(|f| plain(&mut f.summary));
        }
    }
    those(&mut ev.diags, src);
    model.diags = ev.diags;
    plan.name_the_file(&mut model.diags);
    model.part_files = ev.part_unit.iter().map(|&u| plan.units[u].file).collect();
    model.parts = ev.parts.into_vec();
    of_whole_parts(&mut model);
    // Every variant, built and checked like the design (each on its own thread).
    if !todo.is_empty() {
        model.variants = variant::build_all(src, dir, &todo, &model);
        // A variant's own lines that do not work (a name that is no param, a value outside its
        // range) are errors of the design, where they are written.
        for v in &model.variants {
            for d in v.diags.iter().filter(|d| d.severity == Severity::Error && d.span.start >= v.span.start && d.span.end <= v.span.end) {
                if !model.diags.iter().any(|x| x.code == d.code && x.span == d.span) {
                    model.diags.push(d.clone().path(format!("variant {}", v.name)));
                }
            }
        }
        model.diags.sort_by_key(|d| d.span.start);
    }
    // Warnings the designer accepted, with why: notes, out of the count (see `accept`).
    let accepts = plan.units.iter().filter(|u| !u.broken).flat_map(|u| u.ast.items.iter());
    // What holds a part is not known while a line that says so, or the screw hole in it, failed.
    if model.diags.iter().any(|d| d.code == "W0541") {
        let unread = model.diags.iter().any(|d| d.code == "E0641");
        // (Nor while part of it is missing: what hooked it on may be the piece that failed.)
        let part = |d: &Diag| d.message.split('`').nth(1).unwrap_or_default().to_string();
        let short: Vec<&str> = model.parts.iter().filter(|p| p.features.iter().any(|f| matches!(f.status, Status::Failed | Status::Skipped(_)))).map(|p| p.name.as_str()).collect();
        let after: Vec<bool> = model.diags.iter().map(|d| d.code == "W0541" && (unread || short.contains(&part(d).as_str()) || !recover::upstream_line(&model, d).is_empty())).collect();
        let mut k = after.into_iter();
        model.diags.retain(|_| !k.next().unwrap_or(false));
    }
    if accepts.clone().any(|i| matches!(i, Item::Accept { .. }) || accept::is_soft(i)) {
        // A variant reports only what the design does not: whether an `accept` matches anything
        // is judged once, on the design itself.
        accept::apply(accepts, &mut model, variant.is_none());
        if plan.sources.files.is_empty() {
            model.diags.sort_by_key(|d| d.span.start);
        } else {
            model.diags.sort_by_cached_key(|d| plan.sources.order(d.span));
        }
    }
    model.elapsed_ms = t0.elapsed().as_secs_f64() * 1e3;
    if let Some(k) = whole {
        cache::put_model(k, &model);
    }
    model
}

/// `mounted on floor` (not `mounted to floor`, as a screwed-down post is): what it stands on, where it is not mounted.
fn stands_on<'a>(i: &'a Item, src: &str) -> Option<(&'a str, ploceus_lang::Span)> {
    let Item::Settings { kind, name: Some(on), span, .. } = i else { return None };
    let said = src.get(span.start as usize..span.end as usize)?;
    (kind.name == "mounted" && matches!(on.name.as_str(), "floor" | "ground") && said.split_whitespace().nth(1) == Some("on")).then_some((on.name.as_str(), *span))
}

fn run(ev: &mut Ev, src: &str, file: &File, plan: &files::Plan, model: &mut Model, over: files::Overrides) {
    use ploceus_kernel::times::lap;
    lap("");
    for (i, (name, _)) in plan.part_order().into_iter().enumerate() {
        ev.part_index.insert(name, i);
    }
    ev.scopes = vec![reads::Vars::new(&ev.reads); plan.units.len()];
    let given = over.clone();
    let mut early = None;
    run_unit(ev, src, plan, 0, over, model, Some((file, &mut early)));
    lap("phase: parts and checks");
    progress::shaped(ev, model);
    progress::keep(ev, model, false);
    if progress::only_shapes() {
        return;
    }
    if !given.is_empty() {
        let d = variant::unused(&given, file, plan);
        ev.diags.extend(d);
    }
    for (on, at) in file.items.iter().filter_map(|i| stands_on(i, src)) {
        ev.diags.push(Diag::warning("W0655", format!("`mounted on {on}` is for what does not stand there, so this line is not used"), at).fix(format!("leave the line out: a design stands on the {on} unless it says otherwise; what is screwed down to it is held by its holes (`fixed <part>.<holes>`)")));
    }
    if plan.single() {
        ev.diags.extend(variant::idle(file, src));
    }
    printer_material(ev, model);
    // The checks after the build read every file's parts, assembly and hardware lines; each
    // line's values are those of its own file.
    let merged = (!plan.single()).then(|| plan.merged());
    let file = merged.as_ref().map_or(file, |m| &m.0);
    material::demand(ev, file);
    let units: Vec<usize> = merged.as_ref().map_or_else(Vec::new, |m| m.1.clone());
    let ahead = early.unwrap_or_else(|| ahead::Phases::new(ev, src, file, &units, model));
    after(ev, src, file, &units, model, &|p| ahead.at(p), None);
}

/// Whether a check is answered after the build, from the design's loads, heat and supports.
pub fn reads_loads(check: &ploceus_lang::ast::Expr) -> bool {
    sim::is_sim_check(check) || physics::defer(&expr::check_text(check), check).is_some()
}

/// Made parts that name no material are made of the printer's (`printer { material: … }`).
pub(crate) fn printer_material(ev: &mut Ev, model: &Model) {
    if let Some(m) = &model.printer.material {
        for p in ev.parts.iter_mut().filter(|p| !p.given && !p.fixed && p.material.is_none()) {
            p.of = material::settle(m, p.made, true);
            p.material = Some(m.clone());
        }
    }
}

/// The parts of [`after`] that take time, in the order they come.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Phase {
    Validate,
    Overlaps,
    Motion,
    Loops,
    Locked,
    Loads,
    Walls,
    Uses,
    Openings,
    Settle,
    Hardware,
    Gaps,
    Hollows,
    Printing,
    Simulations,
    Physics,
}

/// The phases that look at the finished parts. `go`: whether to do one, asked as it is
/// reached ([`ahead::Phases`] does some on their own, for what they leave remembered).
pub(crate) fn after(ev: &mut Ev, src: &str, file: &File, units: &[usize], model: &mut Model, go: &dyn Fn(Phase) -> bool, spare: Option<Phase>) {
    use ploceus_kernel::times::lap;
    if go(Phase::Validate) {
        validate::parts(ev, file);
    }
    lap("phase: validate");
    let (pairs, clashes) = if go(Phase::Overlaps) { overlaps(ev, file) } else { (0, 0) };
    model.notes.extend(import::mended(file, ev.base_dir.as_deref()));
    lap("phase: overlaps");
    progress::keep(ev, model, true);
    ev.one_thing = hardware::one_thing(ev, file);
    let joints = scoped(ev, file, units, motion::joints);
    // A part's second joint line closes a loop: the loop's parts are traced together.
    let (mut joints, closing) = loops::split(joints);
    drive::limit(ev, &mut joints);
    let mut found = loops::find(ev, file, &joints, closing);
    let cycles = drive::trace(ev, &joints, &mut found);
    motion::unranged(ev, &mut joints, &found, &cycles);
    let (moving, snapped) = if go(Phase::Motion) { motion::check(ev, file, model, &joints, &found, &cycles) } else { (0, Vec::new()) };
    lap("phase: motion");
    progress::keep(ev, model, true);
    let moving = moving + if go(Phase::Loops) { loops::check(ev, file, model, &joints, &found) } else { 0 };
    lap("phase: loops");
    progress::keep(ev, model, true);
    model.loop_joints = found.iter().flat_map(|l| l.closing.iter().cloned()).collect();
    model.inputs = drive::inputs(&joints, &found, &cycles);
    model.cycles = cycles;
    if go(Phase::Locked) {
        // A pair that screws together comes apart by unscrewing, and a soft one by stretching.
        let mut free = snapped.clone();
        free.extend(joints.iter().filter(|j| j.kind == motion::JointKind::Screw).flat_map(|j| {
            // (A screw line that names nothing it turns in: in whichever it stands.)
            let on: Vec<String> = j.parent.clone().map_or_else(|| ev.parts.iter().filter(|p| p.name != j.part).map(|p| p.name.clone()).collect(), |p| vec![p]);
            on.into_iter().map(|p| (j.part.clone(), p)).collect::<Vec<_>>()
        }));
        // (The way a joint moves a part is a way it comes off, and so for what goes with it.)
        let ways: Vec<(String, Vec3)> = joints.iter().filter(|j| j.kind == motion::JointKind::Slide).flat_map(|j| std::iter::once(&j.part).chain(&j.carries).map(|p| (p.clone(), j.axis))).collect();
        let (notes, together) = motion::locked(ev, file, &free, &ways);
        model.notes.extend(notes);
        model.in_place.extend(together);
    }
    lap("phase: locked");
    if matches!(spare, Some(Phase::Motion | Phase::Loops | Phase::Locked)) {
        return;
    }
    // The loads before what reads them: `print: auto` weighs the load paths (snap hooks, springs
    // and the printing pick the same side), and a part held up by another is let go with the
    // loads written on it.
    let (cases, load_diags) = if go(Phase::Loads) { loads::read(ev, file) } else { Default::default() };
    model.loads = cases;
    let (seams, weld_diags) = if go(Phase::Loads) { by_file(ev, file, units, welds::read) } else { Default::default() };
    model.welds = seams;
    let (glues, glue_diags) = if go(Phase::Loads) { by_file(ev, file, units, glues::read) } else { Default::default() };
    model.glues = glues;
    model.only_gaps = names::only_gaps(file);
    model.asks_together = names::asks_together(file);
    let (precise, precise_diags) = if go(Phase::Loads) { by_file(ev, file, units, precision::read) } else { Default::default() };
    model.precise = precise.clone();
    ev.precise = std::sync::Arc::new(precise);
    lap("phase: loads");
    if go(Phase::Walls) {
        let hooks = snaps::facts(ev, file, model);
        model.notes.extend(hooks);
        lap("phase: snap facts");
        checks::thin_walls(ev, file);
        lap("phase: thin walls");
        progress::keep(ev, model, true);
        model.notes.extend(checks::thread_pairs(ev, file));
    }
    let (uses, meshes) = if go(Phase::Uses) { checks::use_notes(ev) } else { (Vec::new(), ev.parts.iter().map(|_| None).collect()) };
    // (Welded to another, or held by a `fixed` line, it stands on more than its own footprint.)
    let stood = |n: &str| model.welds.iter().map(|w| &w.names).chain(model.glues.iter().map(|g| &g.names)).any(|w| w.0 == n || w.1 == n) || model.loads.iter().any(|c| c.supports.iter().any(|s| s.part == n));
    let uses: Vec<Note> = uses.into_iter().filter(|n| n.code != "N0305" || !n.text.split('`').nth(1).is_some_and(stood)).collect();
    model.notes.extend(uses);
    lap("phase: use notes");
    progress::keep(ev, model, true);
    given::unsaid(ev, file, &joints);
    model.joints = joints;
    let mut screwed = screw_paths(ev, file, model);
    // (Welded and glued parts stay together too.)
    screwed.extend(model.welds.iter().map(|w| w.names.clone()).chain(model.glues.iter().map(|g| g.names.clone())));
    // (And what a set screw holds on its shaft.)
    screwed.extend(scoped(ev, file, units, hardware::grips));
    lap("phase: screw paths");
    progress::keep(ev, model, true);
    if go(Phase::Openings) {
        blocked_openings(ev, file);
        floor_openings(ev, file, src);
        lift_out(ev, file);
        lap("phase: openings and lift out");
        model.notes.extend(port_reach(ev, file));
        ev.diags.extend(looks::unstated(src, model, file));
        model.notes.extend(looks::outline_notes(ev, model));
        model.notes.extend(on_the_table(ev, file));
        lap("phase: looks, table");
    }
    let let_go = if go(Phase::Settle) { settle::settle(ev, file, model, &meshes, &screwed) } else { 0 };
    lap("phase: settle");
    progress::keep(ev, model, true);
    ev.screwed = screwed.clone();
    let bom = if !go(Phase::Hardware) {
        Vec::new()
    } else if units.is_empty() {
        hardware::check(ev, file, model)
    } else {
        let mut bought = scoped(ev, file, units, |ev, f| hardware::check_lines(ev, f, model));
        let mut all = hardware::part_lines(ev);
        all.append(&mut bought);
        all
    };
    // A cut into the wall of a hole a bolt, screw or hinge goes through (W0731).
    if go(Phase::Hardware) {
        let bolts = scoped(ev, file, units, hardware::bolt_axes);
        holewall::check(ev, file, model, &bolts);
    }
    lap("phase: hardware");
    progress::keep(ev, model, true);
    if let Some(phase) = spare {
        if phase == Phase::Physics {
            physics::run(ev, file, units, model);
            solved_with(ev, file, model);
            lifted(ev, model);
        }
        return;
    }
    if let Some(n) = hardware::note(&bom) {
        model.notes.push(n);
    }
    hardware::said_once(ev, model);
    // What stands or turns weighs with what is bolted to it, and a bolt is only in the order things go together in
    // once its nut is known.
    ev.nuts = hardware::nuts(ev, model);
    if hardware::weight_asked(file) {
        ev.bought = hardware::weighed(model);
    }
    let again: Vec<&str> = [(!ev.bought.is_empty(), "tip_angle("), (!ev.nuts.is_empty(), "assembly_order(")].iter().filter(|a| a.0).map(|a| a.1).collect();
    for it in &file.items {
        if let Item::Check { expr, .. } | Item::Require { expr, .. } = it
            && again.iter().any(|a| expr::check_text(expr).contains(a))
        {
            let r = ev.check(expr);
            if let Some(slot) = model.checks.iter_mut().find(|c| c.text == r.text) {
                *slot = r;
            }
        }
    }
    model.bom = bom;
    // A check no design fails says nothing, and its `pass` reads as if it did.
    for it in &file.items {
        if let Item::Check { expr, .. } | Item::Require { expr, .. } = it
            && let Some((a, b)) = hollows::gap_of_nothing(ev, expr)
        {
            ev.diags.push(
                Diag::warning("W0557", format!("`{}` says only that the two do not overlap, which every build checks anyway: a gap is never below 0, and is 0 where they touch", expr::check_text(expr)), expr.span)
                    .fix(format!("write in its place what it is to show: `check seated({a}, {b})` where they are meant to touch, `check clearance({a}, {b}) >= 0.2` for the play where they are not, `check gap({a}, {b}) >= 0.2` if they are nowhere to touch")),
            );
        }
    }
    guessed_weights(ev, file);
    // Say what was checked, so a clean build is not read as "the design works".
    let has_ref = ev.parts.iter().any(|p| p.given);
    // Validation reported what it found (E0598, W0598): the note then says so, not "valid".
    let invalid = ev.diags.iter().any(|d| d.code == "E0598");
    let slivers = ev.diags.iter().any(|d| d.code == "W0598");
    let mut checked = vec![match (invalid, slivers) {
        (false, false) => "the solids are valid (closed, manifold, outward, no faces crossing, no slivers)".to_string(),
        (false, true) => "the solids are valid (closed, manifold, outward, no faces crossing); slivers found, see W0598".to_string(),
        _ => "whether the solids are valid (closed, manifold, outward, no faces crossing, no slivers): not all are, see E0598".to_string(),
    }];
    if pairs > 0 {
        checked.push(format!("{pairs} pair{} of parts for overlap ({clashes} overlap)", if pairs == 1 { "" } else { "s" }));
    }
    if moving > 0 {
        checked.push(format!("{moving} joint{} through {} range of motion", if moving == 1 { "" } else { "s" }, if moving == 1 { "its" } else { "their" }));
    }
    let thin = if ev.diags.iter().any(|d| d.code == "W0530") { ": not everywhere, see W0530" } else { "" };
    let made = |printed: bool| ev.parts.iter().any(|p| !p.given && !p.fixed && p.body.is_some() && material::is_printed(p) == printed);
    let (any_printed, any_made) = (made(true), made(false));
    if any_printed || !any_made {
        checked.push(format!("walls at least {} mm thick{thin}", ploceus_lang::units::trim(model.printer.min_wall())));
    }
    checked.push("standing water and tipping over, as modelled".to_string());
    if any_printed || !any_made {
        checked.push("how each part prints (overhangs, bridges, islands and bed contact, lying the way it prints)".to_string());
    }
    if any_made {
        checked.push("whether the parts that are not printed can be made the way they say (tool reach, inside corners, bends, draft, walls)".to_string());
    }
    if let_go > 0 {
        checked.push(format!("{let_go} part{} let go where modelled (held parts with what rests on them, dropped bought and reference parts)", if let_go == 1 { "" } else { "s" }));
    }
    // Strength: solved for the load cases written (`sim`), not for loads nobody wrote.
    let loaded = file.items.iter().any(|i| matches!(i, Item::Loads { .. }));
    let strength = if loaded { "strength beyond the load cases written" } else { "strength (write what pushes on it and what holds it, `load` and `fixed` lines: the build solves them)" };
    let mut not = vec![strength, if any_printed || !any_made { "slicing and print time (the slicer's job)" } else { "tool paths, cost and the shop's own limits" }, "whether it does its job (write measurable needs as `check` lines; render it and look)"];
    if !has_ref {
        not.insert(0, "fit to anything not modelled (add the board or shaft as a `bought` part, the phone or table as a `reference`)");
    }
    // A part someone rounded: which outside edges are still sharp, so a missed corner shows.
    for pm in ev.parts.iter().filter(|p| !p.given) {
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
            if b.edge_faces(ploceus_kernel::EdgeId(i as u32)).iter().any(|f| blends.contains(&b.faces[f.ix()].tag.feature.as_str())) {
                touched.insert(e.start);
                touched.insert(e.end);
            }
        }
        let mut groups: Vec<(String, Vec<(Vec3, Vec3, String)>)> = Vec::new();
        for (i, e) in b.edges.iter().enumerate() {
            let id = ploceus_kernel::EdgeId(i as u32);
            if !(touched.contains(&e.start) || touched.contains(&e.end)) || !ploceus_kernel::edge_is_sharp_outside(b, id) {
                continue;
            }
            if b.edge_faces(id).iter().any(|f| blends.contains(&b.faces[f.ix()].tag.feature.as_str())) {
                continue;
            }
            let key = match e.curve {
                ploceus_geom::Curve::Line { dir, .. } => {
                    let d = dir.normalized();
                    if d.x.abs() > 1.0 - 1e-6 { "along x" } else if d.y.abs() > 1.0 - 1e-6 { "along y" } else if d.z.abs() > 1.0 - 1e-6 { "along z" } else { "slanted" }
                }
                _ => "curved",
            }
            .to_string();
            let (lo, hi) = e.curve.bounds(e.t0, e.t1);
            // The two faces it lies between, as `edges(a, b)` takes them.
            let sides: Vec<String> = b.edge_faces(id).iter().map(|f| b.faces[f.ix()].tag.to_string()).collect();
            let one = (lo, hi, format!("`edges({})`", sides.join(", ")));
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, v)) => v.push(one),
                None => groups.push((key, vec![one])),
            }
        }
        if groups.is_empty() {
            continue;
        }
        let sp = |a: f64, b: f64| {
            let (a, b) = (ploceus_lang::units::trim((a * 10.0).round() / 10.0), ploceus_lang::units::trim((b * 10.0).round() / 10.0));
            if a == b { a } else { format!("{a}..{b}") }
        };
        // (Dozens alike are a knurl or a comb, meant to be sharp.)
        groups.retain(|g| g.1.len() <= 30);
        if groups.is_empty() {
            continue;
        }
        let total: usize = groups.iter().map(|(_, v)| v.len()).sum();
        let text: Vec<String> = groups
            .iter()
            .map(|(k, v)| {
                if v.len() <= 4 {
                    let each: Vec<String> = v.iter().map(|(lo, hi, of)| format!("{of} [x {}, y {}, z {}]", sp(lo.x, hi.x), sp(lo.y, hi.y), sp(lo.z, hi.z))).collect();
                    format!("{} {k} {}", v.len(), each.join(", "))
                } else {
                    let (lo, hi) = v.iter().fold((v[0].0, v[0].1), |(l, h), (a, b, _)| (l.min(*a), h.max(*b)));
                    format!("{} {k} within [x {}, y {}, z {}]", v.len(), sp(lo.x, hi.x), sp(lo.y, hi.y), sp(lo.z, hi.z))
                }
            })
            .collect();
        model.notes.push(Note::new("N0111", format!("sharp outside edges beside the rounds and bevels on `{}`: {total} ({})", pm.name, text.join("; "))));
    }
    let near = if go(Phase::Gaps) { gaps(ev) } else { Vec::new() };
    lap("phase: sharp edges, gaps");
    progress::keep(ev, model, true);
    if !near.is_empty() {
        model.notes.push(Note::new("N0110", format!("contacts and gaps between parts: {}", near.join("; "))));
    }
    // Hollows made to hold something (a slot, a pocket, a cup's cavity) with nothing modelled
    // in them: their fit is unchecked. Listed with their sizes, to compare with what goes in.
    // A part that moves on a joint is not modelled the way it is used (a lid printed open).
    let moving: Vec<String> = model.joints.iter().map(|j| j.part.clone()).collect();
    let mut empty = if go(Phase::Hollows) { hollows::find(ev, file, src, &moving) } else { Default::default() };
    // A held device (a phone in a stand) whose socket is not modelled: charging in place is
    // untested (`sockets`).
    let unported = sockets::unported(ev, file);
    ev.diags.extend(unported);
    lap("phase: hollows, sockets");
    progress::keep(ev, model, true);
    if !empty.is_empty() {
        let n = empty.len();
        empty.truncate(6);
        model.notes.push(Note::new("N0101", format!(
            "hollows open to the top with nothing modelled in them: {}{}. If one holds something, compare its real size with these, or model it there (`part it bought {{`, or `reference` where it is not part of the design) so the build checks the fit",
            empty.join(", "),
            if n > 6 { format!(" and {} more", n - 6) } else { String::new() }
        )));
    }
    mech::facts(ev, model);
    // The bed, the loads, and which way the faces named in problems point.
    let bed = printer::bed_fit(ev, file, &model.printer);
    ev.diags.extend(bed);
    ev.diags.extend(load_diags);
    ev.diags.extend(weld_diags);
    ev.diags.extend(glue_diags);
    ev.diags.extend(precise_diags);
    // Printing: how each part lies, what it needs, its mass; checks that read it, again with
    // the loads (before the simulations fill in the checks that waited for them).
    if go(Phase::Printing) {
        printing::finish(ev, file, model, &meshes);
        making::finish(ev, file, model);
    }
    lap("phase: printing");
    progress::keep(ev, model, true);
    // The structural simulations read the loads: the checks that waited for them, and facts.
    if go(Phase::Simulations) {
        sim::run(ev, file, model);
    }
    lap("phase: simulations");
    progress::keep(ev, model, true);
    // Heat, airflow, water, expansion, dynamics and mechanisms: deferred `check`s and facts.
    if go(Phase::Physics) {
        physics::run(ev, file, units, model);
        solved_with(ev, file, model);
        lifted(ev, model);
    }
    lap("phase: physics");
    if (any_printed || model.printer.written) && ev.parts.iter().any(|p| p.body.is_some() && !p.given) {
        // Parts that all name their own material: the printer's is not used.
        let mut own: Vec<&str> = Vec::new();
        let all = ev.parts.iter().filter(|p| p.body.is_some() && !p.given).all(|p| p.material.as_deref().inspect(|m| if !own.contains(m) { own.push(m) }).is_some());
        let text = if all && model.printer.material.is_none() { model.printer.summary_with(&own.join(", ")) } else { model.printer.summary() };
        model.notes.push(Note::new("N0103", text));
    }
    if ev.parts.iter().any(|p| p.body.is_some()) {
        model.notes.push(Note::new("N0100", format!("checked: {}. Not checked: {}", checked.join("; "), not.join(", "))));
    }
    same_motions(model);
    facing::annotate(ev, file);
    lap("phase: facing");
}

/// How close each pair of parts comes, for pairs within `REACH` of each other that do not
/// overlap: touching, or the gap and where it is smallest. Fits, rests-on and clearances
/// become numbers instead of guesses from a picture.
fn gaps(ev: &Ev) -> Vec<String> {
    const REACH: f64 = 10.0;
    let params = ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.1 };
    let n = ev.parts.len();
    // Each part's mesh, made when a question about it was not answered before.
    let meshes: Vec<std::sync::OnceLock<Option<ploceus_kernel::Mesh>>> = (0..n).map(|_| Default::default()).collect();
    let mesh = |k: usize| meshes[k].get_or_init(|| ev.parts[k].body.as_ref().map(|b| ploceus_kernel::tessellate(b, &params))).as_ref();
    // The box of every part in a pair (a part on its own, or with only other reference parts
    // when it is one, is not looked at).
    let paired: Vec<usize> = (0..n).filter(|&k| ev.parts[k].body.is_some() && (0..n).any(|j| j != k && !(ev.parts[k].given && ev.parts[j].given))).collect();
    let mut boxes: Vec<Option<(Vec3, Vec3)>> = vec![None; n];
    for (&k, b) in paired.iter().zip(cache::memo_all(&paired, |&k| reads::Fp::new("mesh box").key(ev.parts.body(k)).end(), |&k| mesh(k).and_then(mesh_box))) {
        boxes[k] = b;
    }
    let mut far = 0;
    // Pairs to measure, each with how far to look; measured on all cores, told in order.
    let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            if ev.parts[i].given && ev.parts[j].given {
                continue;
            }
            let (Some(ba), Some(bb)) = (boxes[i], boxes[j]) else { continue };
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
            // One inside the other's box (a bulb in its shade, a board in its case): how far
            // apart they are matters at any distance, so look as far as the inner one is wide.
            let within = |p: &(Vec3, Vec3), q: &(Vec3, Vec3)| (0..3).all(|k| p.0[k] >= q.0[k] && p.1[k] <= q.1[k]);
            let reach = if within(&ba, &bb) || within(&bb, &ba) {
                let inner = if within(&ba, &bb) { ba } else { bb };
                REACH.max((inner.1 - inner.0).length())
            } else {
                REACH
            };
            pairs.push((i, j, reach));
        }
    }
    let trees: Vec<std::sync::OnceLock<Option<std::sync::Arc<KeptTree>>>> = (0..n).map(|_| Default::default()).collect();
    let pts: Vec<std::sync::OnceLock<Vec<Vec3>>> = (0..n).map(|_| Default::default()).collect();
    let tree = |k: usize| trees[k].get_or_init(|| mesh(k).map(tree_of)).as_ref();
    let points = |k: usize| pts[k].get_or_init(|| mesh(k).map_or_else(Vec::new, edge_points)).as_slice();
    let key = |&(i, j, reach): &(usize, usize, f64)| reads::Fp::new("gap").key(ev.parts.body(i)).key(ev.parts.body(j)).num(reach).end();
    // The distance, where it is, and where they touch in words.
    let found = cache::memo_all(&pairs, key, |&(i, j, reach)| -> (f64, Vec3, String) {
        let (Some(ta), Some(tb), Some(ba), Some(bb)) = (tree(i), tree(j), boxes[i], boxes[j]) else {
            return (f64::INFINITY, Vec3::ZERO, String::new());
        };
        let mut touch: Vec<Vec3> = Vec::new();
        let (d1, p1) = nearest_with(points(i), tb, bb, reach, &mut touch);
        let (d2, p2) = nearest_with(points(j), ta, ba, reach, &mut touch);
        let (d, p) = if d1 <= d2 { (d1, p1) } else { (d2, p2) };
        // (As the checks measure it: on the faces, not their facets.)
        let d = match (d >= TOUCH, &ev.parts[i].body, &ev.parts[j].body, mesh(i), mesh(j)) {
            (true, Some(a), Some(b), Some(ma), Some(mb)) => exact_gap(a, ma, b, mb, p, d),
            _ => d,
        };
        (d, p, if d < TOUCH { contact_areas(&touch) } else { String::new() })
    });
    let mut out = Vec::new();
    for (&(i, j, _), (d, p, areas)) in pairs.iter().zip(&found) {
        let (d, p) = (*d, *p);
        if !d.is_finite() {
            far += 1;
            continue;
        }
        let at = format!("({}, {}, {})", trim1(p.x), trim1(p.y), trim1(p.z));
        let (na, nb) = (&ev.parts[i].name, &ev.parts[j].name);
        if d < TOUCH {
            // (More than the meshes' own error: a close fit, not faces that meet.)
            let play = if d > 0.02 { format!(" (a close fit: {} mm apart at the closest)", trim2(d)) } else { String::new() };
            out.push(format!("`{na}` touches `{nb}` {areas}{play}"));
        } else {
            out.push(format!("`{na}` to `{nb}` {} mm at the closest, near {at}", trim2(d)));
        }
    }
    if far > 0 && !out.is_empty() {
        out.push(format!("{far} other pair{} more than {REACH} mm apart", if far == 1 { "" } else { "s" }));
    }
    out
}

const TOUCH: f64 = 0.03;

/// Whether two parts come within `gap` mm of each other somewhere: what is on the one can lean on the other there.
pub(crate) fn near(ev: &Ev, i: usize, j: usize, gap: f64) -> bool {
    let key = |_: &()| reads::Fp::new("near").key(ev.parts.body(i)).key(ev.parts.body(j)).num(gap).end();
    cache::memo_all(&[()], key, |_| {
        let params = ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.1 };
        let of = |k: usize| ev.parts[k].body.as_ref().filter(|b| b.bounds().is_some()).map(|b| ploceus_kernel::tessellate(b, &params));
        let (Some(a), Some(b)) = (of(i), of(j)) else { return false };
        let (Some(ba), Some(bb)) = (mesh_box(&a), mesh_box(&b)) else { return false };
        if box_gap(&ba, &bb) > gap {
            return false;
        }
        let mut on = Vec::new();
        nearest_with(&edge_points(&a), &tree_of(&b), bb, gap, &mut on).0 <= gap || nearest_with(&edge_points(&b), &tree_of(&a), ba, gap, &mut on).0 <= gap
    })[0]
}

/// The corners and edges of two parts that lie on each other, within `gap`.
pub(crate) fn touching(ev: &Ev, i: usize, j: usize, gap: f64) -> Vec<Vec3> {
    let params = ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.1 };
    let of = |k: usize| ev.parts[k].body.as_ref().filter(|b| b.bounds().is_some()).map(|b| ploceus_kernel::tessellate(b, &params));
    let (Some(a), Some(b)) = (of(i), of(j)) else { return Vec::new() };
    let mut on = Vec::new();
    nearest(&a, &b, gap, &mut on);
    nearest(&b, &a, gap, &mut on);
    on
}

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
    // Cells small enough that all the points in one are linked: only cells two apart or less
    // can hold another point to link to, and only cells not joined yet are looked into.
    const CELL: f64 = LINK * 0.57;
    let cell = |p: Vec3| [(p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64, (p.z / CELL).floor() as i64];
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, &p) in pts.iter().enumerate() {
        grid.entry(cell(p)).or_default().push(i);
    }
    let mut cells: Vec<(&[i64; 3], &Vec<usize>)> = grid.iter().collect();
    cells.sort_unstable();
    for (_, v) in &cells {
        v.iter().for_each(|&i| parent[i] = v[0]);
    }
    for (c, v) in &cells {
        for (dx, dy, dz) in (0..125).map(|k| (k / 25 - 2, k / 5 % 5 - 2, k % 5 - 2)).filter(|d| *d > (0, 0, 0)) {
            let Some(w) = grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) else { continue };
            let (a, b) = (root(&mut parent, v[0]), root(&mut parent, w[0]));
            if a != b && v.iter().any(|&i| w.iter().any(|&j| pts[j].distance(pts[i]) < LINK)) {
                parent[a] = b;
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
    ploceus_lang::units::trim((x * 10.0).round() / 10.0)
}

fn trim2(x: f64) -> String {
    ploceus_lang::units::trim((x * 100.0).round() / 100.0)
}

fn mesh_box(m: &ploceus_kernel::Mesh) -> Option<(Vec3, Vec3)> {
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
fn sub_mesh(m: &ploceus_kernel::Mesh, keep: impl Fn(ploceus_kernel::FaceId) -> bool) -> ploceus_kernel::Mesh {
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut out = ploceus_kernel::Mesh { positions: Vec::new(), triangles: Vec::new(), tri_face: Vec::new() };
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
/// Each gap also says whether the two sides face each other across it (each nearest facet's
/// outward normal points at the other side): two faces offset side by side (a ridge's
/// underside beside a skirt's rim, both facing down) are not a gap anything stops short across.
pub(crate) fn feature_gaps(body: &Body, name: &str, others: &[String], reach: f64) -> Vec<(String, f64, Vec3, bool)> {
    let m = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.2 });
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
            // The facets nearest the gap's midpoint on each side, with their outward normals;
            // at an edge or corner several tie, and any of them may be the one facing across.
            let side = |mesh: &ploceus_kernel::Mesh| -> Vec<(Vec3, Vec3)> {
                let c: Vec<(f64, Vec3, Vec3)> = mesh
                    .triangles
                    .iter()
                    .map(|t| {
                        let [x, y, z] = t.map(|k| mesh.positions[k as usize]);
                        let q = closest_on_triangle(p, x, y, z);
                        (q.distance(p), q, (y - x).cross(z - x))
                    })
                    .filter(|c| c.2.length() > 1e-12)
                    .collect();
                let best = c.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
                c.into_iter().filter(|c| c.0 <= best + 1e-4).map(|c| (c.1, c.2.normalized())).collect()
            };
            let (sa, sb) = (side(&mine), side(&theirs));
            let facing = sa.is_empty()
                || sb.is_empty()
                || sa.iter().any(|&(qa, na)| {
                    sb.iter().any(|&(qb, nb)| {
                        let ab = qb - qa;
                        ab.length() < 1e-9 || (na.dot(ab) > 0.2 * ab.length() && nb.dot(-ab) > 0.2 * ab.length())
                    })
                });
            out.push((o.clone(), d, p, facing));
        }
    }
    out
}

/// The thinnest material between a cut feature's faces and the rest of the part, leaving out
/// the faces it was cut through (they meet it): the web left around a hole. Only material
/// counts, so the gap's middle must be inside the part.
pub(crate) fn web_around(body: &Body, name: &str, axis: Vec3, reach: f64, blends: &[&str]) -> Option<(f64, Vec3)> {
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
    let m = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.2 });
    // From the hole's walls (its bore, countersink, counterbore), not the floor of a blind hole.
    let mine = sub_mesh(&m, |f| body.faces[f.ix()].tag.feature == name && body.faces[f.ix()].tag.role != "floor");
    // Sideways material only: faces square to the hole's axis (the floor under a blind hole,
    // the part's top and bottom) are not the web around it.
    let square = |f: ploceus_kernel::FaceId| matches!(body.surface_of(f), ploceus_geom::Surface::Plane { frame } if frame.z.cross(axis).length() < 1e-6);
    // A pocket on the hole's own axis (room for its head, cut as a feature of its own) is part of
    // the same hole: the ledge between the two is no web beside it.
    let round = |f: usize| match body.surface_of(ploceus_kernel::FaceId(f as u32)) {
        ploceus_geom::Surface::Cylinder { frame, .. } | ploceus_geom::Surface::Cone { frame, .. } => Some((frame.origin, frame.z)),
        _ => None,
    };
    let bores: Vec<(Vec3, Vec3)> = mine_ids.iter().filter_map(|&i| round(i)).collect();
    // The round or bevel along the edge of the face the hole opens in starts nearer than the wall
    // under it: the web is measured to the wall.
    let eased: std::collections::HashSet<usize> = (0..body.edges.len())
        .filter_map(|e| {
            let fs = body.edge_faces(ploceus_kernel::EdgeId(e as u32));
            let [a, b] = fs[..] else { return None };
            let open = |f: ploceus_kernel::FaceId| skip.contains(&f.ix()) && square(f);
            let f = if open(a) { b } else if open(b) { a } else { return None };
            let tag = &body.faces[f.ix()].tag;
            (blends.contains(&tag.feature.as_str()) || tag.role.starts_with("round(")).then_some(f.ix())
        })
        .collect();
    let coaxial = |f: ploceus_kernel::FaceId| round(f.ix()).is_some_and(|(o, z)| bores.iter().any(|(p, a)| z.cross(*a).length() < 1e-6 && (o - *p).cross(*a).length() < 1e-3));
    let rest = sub_mesh(&m, |f| !skip.contains(&f.ix()) && !eased.contains(&f.ix()) && !square(f) && !coaxial(f));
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
        .any(|&(x, y, z)| ploceus_kernel::ray_hits(body, p, ploceus_geom::v3(x, y, z).normalized()).len() % 2 == 1);
    (d < reach && d > 1e-3 && solid).then_some((d, p))
}

/// The smallest distance from a vertex of `a` to a triangle of `b` (within `reach`), and the
/// midpoint of that shortest segment.
pub(crate) fn nearest(a: &ploceus_kernel::Mesh, b: &ploceus_kernel::Mesh, reach: f64, touch: &mut Vec<Vec3>) -> (f64, Vec3) {
    static FOUND: kept::Kept<(f64, Vec3, Vec<Vec3>)> = kept::Kept::new(512);
    let Some(bb) = mesh_box(b) else { return (f64::INFINITY, Vec3::default()) };
    let mut k = kept::Key::new(6);
    k.mesh(&a.positions, &a.triangles);
    k.mesh(&b.positions, &b.triangles);
    k.num(reach);
    let found = FOUND.get(
        k,
        || {
            let mut touch = Vec::new();
            let (d, m) = nearest_with(&edge_points(a), &tree_of(b), bb, reach, &mut touch);
            (d, m, touch)
        },
        |_| true,
    );
    touch.extend_from_slice(&found.2);
    (found.0, found.1)
}

fn nearest_with(pts: &[Vec3], tree: &TriTree, bb: (Vec3, Vec3), reach: f64, touch: &mut Vec<Vec3>) -> (f64, Vec3) {
    let pad = ploceus_geom::v3(reach, reach, reach);
    let (lo, hi) = (bb.0 - pad, bb.1 + pad);
    let mut best = (reach, Vec3::default(), false);
    let mut hint = usize::MAX;
    for &p in pts {
        if p.x < lo.x || p.y < lo.y || p.z < lo.z || p.x > hi.x || p.y > hi.y || p.z > hi.z {
            continue;
        }
        if let Some((d, q, t)) = tree.nearest_tri_hint(p, best.0.max(TOUCH), hint) {
            hint = t;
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

/// A mesh's vertices, and points every millimetre along its edges: a straight edge has vertices
/// only at its ends, and a lid on a rim or a phone on a lip touches along it.
fn edge_points(a: &ploceus_kernel::Mesh) -> Vec<Vec3> {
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
    samples
}

/// A bounding-volume tree over a mesh's triangles, for nearest-point queries.
/// Compact 60-byte BVH node (fits in one 64-byte cache line).
struct TriNode {
    lo: Vec3,
    hi: Vec3,
    /// >= 0: left child index (`b` is right child, `mid` is split index in `order`);
    /// < 0: leaf start `-a - 1` (`b` is count).
    a: i32,
    b: u32,
    mid: u32,
}

/// The tree of a mesh, kept by the mesh's content: the phases that look at the parts ask for the
/// same ones, and an edit leaves most parts as they were.
pub(crate) fn tree_of(m: &ploceus_kernel::Mesh) -> std::sync::Arc<KeptTree> {
    static TREES: kept::Kept<KeptTree> = kept::Kept::new(192);
    let mut k = kept::Key::new(4);
    k.mesh(&m.positions, &m.triangles);
    TREES.get(k, || KeptTree { tree: TriTree::new(m), near: Default::default() }, |_| true)
}

/// A `TriTree`, and the faster one for many questions (`neartree`) once someone needs it.
pub(crate) struct KeptTree {
    tree: TriTree,
    near: std::sync::OnceLock<neartree::NearTree>,
}

impl KeptTree {
    pub(crate) fn near(&self) -> &neartree::NearTree {
        self.near.get_or_init(|| neartree::NearTree::new(&self.tree.tris))
    }
}

impl std::ops::Deref for KeptTree {
    type Target = TriTree;
    fn deref(&self) -> &TriTree {
        &self.tree
    }
}

pub(crate) struct TriTree {
    tris: Vec<[Vec3; 3]>,
    nodes: Vec<TriNode>,
    order: Vec<usize>,
    /// The triangles as `order` has them, each with its box.
    placed: Vec<([Vec3; 3], Vec3, Vec3)>,
    /// Where each triangle is in `order`.
    place: Vec<u32>,
}

/// Branchless `max(x, 0.0)` without NaN checks (compiles to a single `maxsd` on x86_64).
#[inline(always)]
fn max0(x: f64) -> f64 {
    if x > 0.0 { x } else { 0.0 }
}

/// The squared distance from a point to a box (branchless `maxsd` per axis).
#[inline(always)]
pub(crate) fn box_d2(p: Vec3, lo: &Vec3, hi: &Vec3) -> f64 {
    let dx = max0(lo.x - p.x) + max0(p.x - hi.x);
    let dy = max0(lo.y - p.y) + max0(p.y - hi.y);
    let dz = max0(lo.z - p.z) + max0(p.z - hi.z);
    dx * dx + dy * dy + dz * dz
}

struct TriBuildItem {
    lo: Vec3,
    hi: Vec3,
    c: [f64; 3],
    idx: usize,
}

#[inline(always)]
fn half_area_v3(lo: Vec3, hi: Vec3) -> f64 {
    let d = hi - lo;
    d.x * (d.y + d.z) + d.y * d.z
}

impl TriTree {
    pub(crate) fn new(m: &ploceus_kernel::Mesh) -> TriTree {
        let tris: Vec<[Vec3; 3]> = m
            .triangles
            .iter()
            .map(|t| [m.positions[t[0] as usize], m.positions[t[1] as usize], m.positions[t[2] as usize]])
            .collect();
        let mut items: Vec<TriBuildItem> = tris
            .iter()
            .enumerate()
            .map(|(idx, v)| {
                let lo = v[0].min(v[1]).min(v[2]);
                let hi = v[0].max(v[1]).max(v[2]);
                let c = (lo + hi) * 0.5;
                TriBuildItem { lo, hi, c: [c.x, c.y, c.z], idx }
            })
            .collect();
        let mut nodes = Vec::with_capacity(items.len().saturating_mul(2).min(1 << 20));
        if !items.is_empty() {
            Self::build_sah(&mut items, 0, &mut nodes, 0);
        }
        let mut order = Vec::with_capacity(items.len());
        let mut placed = Vec::with_capacity(items.len());
        let mut place = vec![0u32; items.len()];
        for (at, it) in items.iter().enumerate() {
            order.push(it.idx);
            placed.push((tris[it.idx], it.lo, it.hi));
            place[it.idx] = at as u32;
        }
        TriTree { tris, nodes, order, placed, place }
    }

    fn build_sah(items: &mut [TriBuildItem], base: usize, nodes: &mut Vec<TriNode>, depth: usize) -> usize {
        let mut lo = items[0].lo;
        let mut hi = items[0].hi;
        let mut clo = items[0].c;
        let mut chi = items[0].c;
        for it in &items[1..] {
            lo = lo.min(it.lo);
            hi = hi.max(it.hi);
            for k in 0..3 {
                if it.c[k] < clo[k] { clo[k] = it.c[k]; }
                if it.c[k] > chi[k] { chi[k] = it.c[k]; }
            }
        }
        let me = nodes.len();
        let len = items.len();
        nodes.push(TriNode { lo, hi, a: -(base as i32) - 1, b: len as u32, mid: 0 });
        if len <= 8 || depth >= 60 {
            return me;
        }
        const BINS: usize = 8;
        let inf = ploceus_geom::v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let ninf = ploceus_geom::v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut best_cost = f64::INFINITY;
        let mut best_axis = 0usize;
        let mut best_split = 0.0f64;
        for axis in 0..3 {
            let ext = chi[axis] - clo[axis];
            if ext <= 1e-12 {
                continue;
            }
            let mut count = [0u32; BINS];
            let mut blo = [inf; BINS];
            let mut bhi = [ninf; BINS];
            let scale = BINS as f64 / ext;
            let origin = clo[axis];
            for it in items.iter() {
                let b = (((it.c[axis] - origin) * scale) as usize).min(BINS - 1);
                count[b] += 1;
                blo[b] = blo[b].min(it.lo);
                bhi[b] = bhi[b].max(it.hi);
            }
            let mut r_area = [0.0f64; BINS - 1];
            let mut r_cnt = [0u32; BINS - 1];
            let (mut rlo, mut rhi) = (inf, ninf);
            let mut rc = 0u32;
            for i in (1..BINS).rev() {
                rc += count[i];
                if count[i] > 0 {
                    rlo = rlo.min(blo[i]);
                    rhi = rhi.max(bhi[i]);
                }
                r_cnt[i - 1] = rc;
                r_area[i - 1] = if rc > 0 { half_area_v3(rlo, rhi) } else { 0.0 };
            }
            let (mut llo, mut lhi) = (inf, ninf);
            let mut lc = 0u32;
            for i in 0..BINS - 1 {
                lc += count[i];
                if count[i] > 0 {
                    llo = llo.min(blo[i]);
                    lhi = lhi.max(bhi[i]);
                }
                let rc = r_cnt[i];
                if lc > 0 && rc > 0 {
                    let cost = lc as f64 * half_area_v3(llo, lhi) + rc as f64 * r_area[i];
                    if cost < best_cost {
                        best_cost = cost;
                        best_axis = axis;
                        best_split = origin + ext * ((i + 1) as f64 / BINS as f64);
                    }
                }
            }
        }
        let mid_off = if best_cost.is_finite() {
            let mut i = 0usize;
            let mut j = len;
            while i < j {
                if items[i].c[best_axis] < best_split {
                    i += 1;
                } else {
                    j -= 1;
                    items.swap(i, j);
                }
            }
            if i == 0 || i == len { len / 2 } else { i }
        } else {
            let ext = hi - lo;
            let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
            let m = len / 2;
            items.select_nth_unstable_by(m, |p, q| p.c[axis].total_cmp(&q.c[axis]));
            m
        };
        let (left, right) = items.split_at_mut(mid_off);
        let l = Self::build_sah(left, base, nodes, depth + 1);
        let r = Self::build_sah(right, base + mid_off, nodes, depth + 1);
        nodes[me].a = l as i32;
        nodes[me].b = r as u32;
        nodes[me].mid = (base + mid_off) as u32;
        me
    }

    /// The nearest point of the mesh to `p`, if closer than `limit`, and its triangle.
    /// Of triangles equally near, the first in the tree's order; of those within 1e-9 (the
    /// point on the mesh), the last. Nearer children are searched first, so the bound
    /// tightens early.
    pub(crate) fn nearest_tri(&self, p: Vec3, limit: f64) -> Option<(f64, Vec3, usize)> {
        self.nearest_tri_hint(p, limit, usize::MAX)
    }

    /// As `nearest_tri`, testing triangle `hint` first to tighten the search radius before
    /// traversing the BVH (bit-exact with `nearest_tri`, including tie-breaking by `order`).
    pub(crate) fn nearest_tri_hint(&self, p: Vec3, limit: f64, hint: usize) -> Option<(f64, Vec3, usize)> {
        if self.nodes.is_empty() {
            return None;
        }
        let nodes = &self.nodes;
        // (distance, point, place in `order`)
        let mut best: Option<(f64, Vec3, usize)> = None;
        let mut lim = limit;
        if hint < self.tris.len() {
            let v = &self.tris[hint];
            let q = closest_on_triangle(p, v[0], v[1], v[2]);
            let d = p.distance(q);
            if d < lim {
                lim = d.max(1e-9);
                best = Some((d, q, self.place[hint] as usize));
            }
        }
        let mut lim2 = lim * lim;
        let mut lim2_hi = lim2 * (1.0 + 1e-14);
        let mut stack = [(0u32, 0.0f64); 128];
        let mut top = 0;
        let (mut n, mut d2) = (0usize, box_d2(p, &nodes[0].lo, &nodes[0].hi));
        loop {
            if !(d2 > lim2_hi || (best.is_none() && d2 >= lim2)) {
                let nd = &nodes[n];
                if nd.a >= 0 {
                    // The nearer child next; skip pushing the farther child if already beyond lim2_hi.
                    let (l, r) = (nd.a as usize, nd.b as usize);
                    let dl = box_d2(p, &nodes[l].lo, &nodes[l].hi);
                    let dr = box_d2(p, &nodes[r].lo, &nodes[r].hi);
                    if dl <= dr {
                        if dr <= lim2_hi {
                            stack[top] = (r as u32, dr);
                            top += 1;
                        }
                        (n, d2) = (l, dl);
                    } else {
                        if dl <= lim2_hi {
                            stack[top] = (l as u32, dl);
                            top += 1;
                        }
                        (n, d2) = (r, dr);
                    }
                    continue;
                }
                let a = (-nd.a - 1) as usize;
                let cnt = nd.b as usize;
                for (off, (v, lo, hi)) in self.placed[a..a + cnt].iter().enumerate() {
                    // The triangle's box first: no nearer than that.
                    if box_d2(p, lo, hi) > lim2_hi {
                        continue;
                    }
                    let q = closest_on_triangle(p, v[0], v[1], v[2]);
                    let qd2 = (p - q).length_sq();
                    if qd2 > lim2_hi {
                        continue;
                    }
                    let d = qd2.sqrt();
                    let at = a + off;
                    if TriTree::better(d, at, best.map(|b| (b.0, b.2)), lim) {
                        lim = d.max(1e-9);
                        lim2 = lim * lim;
                        lim2_hi = lim2 * (1.0 + 1e-14);
                        best = Some((d, q, at));
                    }
                }
            }
            if top == 0 {
                break;
            }
            top -= 1;
            (n, d2) = (stack[top].0 as usize, stack[top].1);
        }
        best.map(|(d, q, at)| (d, q, self.order[at]))
    }

    /// Whether a triangle `d` away, at `at` in the order, goes before the best so far.
    fn better(d: f64, at: usize, best: Option<(f64, usize)>, lim: f64) -> bool {
        match best {
            None => d < lim,
            Some((_, bat)) if d < 1e-9 && lim <= 1e-9 => at > bat,
            Some((bd, bat)) => d < bd || (d == bd && at < bat),
        }
    }

    /// Which of `found` is `nearest_tri(p, limit)`, given that every triangle closer than
    /// `limit` is among them: the same search, going only where they are. (No other triangle
    /// is ever taken, so none moves the bound.)
    pub(crate) fn first_met(&self, p: Vec3, limit: f64, found: &[(f64, Vec3, usize)]) -> Option<(f64, Vec3, usize)> {
        let mut places = [(0u32, 0u32); 16];
        if found.len() > places.len() {
            return self.nearest_tri(p, limit);
        }
        for (i, f) in found.iter().enumerate() {
            places[i] = (self.place[f.2], i as u32);
        }
        let places = &mut places[..found.len()];
        places.sort_unstable();
        let node_d2 = |n: usize| box_d2(p, &self.nodes[n].lo, &self.nodes[n].hi);
        let mut best: Option<(f64, usize, usize)> = None;
        let mut lim = limit;
        // Nodes to come back to: which, its distance, its run of `order` and of `places`.
        // (Each holds one of `found` at least.)
        let mut stack = [(0usize, 0.0f64, 0usize, 0usize, 0usize, 0usize); 16];
        let mut top = 1;
        stack[0] = (0, node_d2(0), 0, self.order.len(), 0, places.len());
        while top > 0 {
            top -= 1;
            let (n, d2, a, b, i, j) = stack[top];
            if i == j || d2 > lim * lim || (best.is_none() && d2 >= lim * lim) {
                continue;
            }
            let c = self.nodes[n].a;
            if c < 0 {
                for &(at, k) in &places[i..j] {
                    let (at, d) = (at as usize, found[k as usize].0);
                    let (_, lo, hi) = &self.placed[at];
                    if box_d2(p, lo, hi) <= lim * lim && TriTree::better(d, at, best.map(|b| (b.0, b.1)), lim) {
                        lim = d.max(1e-9);
                        best = Some((d, at, k as usize));
                    }
                }
                continue;
            }
            let (l, r, mid) = (c as usize, self.nodes[n].b as usize, self.nodes[n].mid as usize);
            let m = i + places[i..j].partition_point(|x| (x.0 as usize) < mid);
            let (left, right) = ((l, a, mid, i, m), (r, mid, b, m, j));
            let mut push = |(n, a, b, i, j): (usize, usize, usize, usize, usize), d2: f64| {
                stack[top] = (n, d2, a, b, i, j);
                top += 1;
            };
            if m == i {
                push(right, node_d2(r));
            } else if m == j {
                push(left, node_d2(l));
            } else {
                // The nearer child next.
                let (dl, dr) = (node_d2(l), node_d2(r));
                if dl <= dr {
                    push(right, dr);
                    push(left, dl);
                } else {
                    push(left, dl);
                    push(right, dr);
                }
            }
        }
        best.map(|b| found[b.2])
    }
}

/// The face of `mesh` nearest to `p`.
pub(crate) fn nearest_face(mesh: &ploceus_kernel::Mesh, p: Vec3) -> Option<ploceus_kernel::FaceId> {
    let to = |t: &[u32; 3]| {
        let [x, y, z] = t.map(|k| mesh.positions[k as usize]);
        closest_on_triangle(p, x, y, z).distance(p)
    };
    let at = (0..mesh.triangles.len()).map(|i| (to(&mesh.triangles[i]), i)).min_by(|u, v| u.0.total_cmp(&v.0))?.1;
    Some(mesh.tri_face[at])
}

/// The gap between two bodies found on their meshes (`d`, near `m`), settled on the exact
/// faces whose facets are nearest there: each point moved in turn to the exact surface nearest
/// the other. Kept only if it agrees with the meshes to within their sag.
pub(crate) fn exact_gap(a: &Body, ma: &ploceus_kernel::Mesh, b: &Body, mb: &ploceus_kernel::Mesh, m: Vec3, d: f64) -> f64 {
    if !d.is_finite() || d <= 1e-6 {
        return d;
    }
    let near_faces = |mesh: &ploceus_kernel::Mesh, p: Vec3| -> Vec<ploceus_kernel::FaceId> {
        let mut best: Vec<(f64, ploceus_kernel::FaceId)> = Vec::new();
        for (i, t) in mesh.triangles.iter().enumerate() {
            let [x, y, z] = t.map(|k| mesh.positions[k as usize]);
            let q = closest_on_triangle(p, x, y, z);
            best.push((q.distance(p), mesh.tri_face[i]));
        }
        best.sort_by(|u, v| u.0.total_cmp(&v.0));
        let lim = best.first().map_or(0.0, |b| b.0) + 0.05;
        let mut out: Vec<ploceus_kernel::FaceId> = best.into_iter().take_while(|b| b.0 <= lim).map(|b| b.1).collect();
        out.dedup();
        out.truncate(4);
        out
    };
    let (fa, fb) = (near_faces(ma, m), near_faces(mb, m));
    // The nearest point on a face itself, not on its surface carried past its edge (the floor of a
    // recess, level with the end of the bore under it, is nearer that way than the bore's wall).
    let polys = |body: &Body, faces: &[ploceus_kernel::FaceId]| -> Vec<ploceus_kernel::uvpoly::FacePoly> { faces.iter().map(|&f| ploceus_kernel::uvpoly::FacePoly::new(&ploceus_kernel::uvpoly::face_loops(body, f), body.surface_of(f))).collect() };
    let (la, lb) = (polys(a, &fa), polys(b, &fb));
    let onto = |body: &Body, faces: &[ploceus_kernel::FaceId], polys: &[ploceus_kernel::uvpoly::FacePoly], p: Vec3| -> Option<Vec3> {
        let near = faces.iter().zip(polys).map(|(&f, fp)| {
            let s = body.surface_of(f);
            let uv = s.project(p);
            let q = s.eval(uv.x, uv.y);
            (ploceus_kernel::uvpoly::point_on_face(s, fp, q, 1e-4), q)
        });
        // (Or on its edges, where that is nearest: the corner of a block in a rounded one.)
        let rims = faces.iter().flat_map(|f| &body.faces[f.ix()].loops).flat_map(|l| &body.loops[l.ix()].coedges).flat_map(|c| {
            let e = &body.edges[body.coedges[c.ix()].edge.ix()];
            let t = e.curve.project(p);
            let turn = std::f64::consts::TAU;
            let inside = [t, t + turn, t - turn].into_iter().enumerate().filter(|&(k, t)| (k == 0 || e.curve.is_periodic()) && t >= e.t0 && t <= e.t1).map(|x| x.1);
            [e.t0, e.t1].into_iter().chain(inside).map(|t| e.curve.eval(t)).collect::<Vec<_>>()
        });
        near.filter(|x| x.0).map(|x| x.1).chain(rims).min_by(|u, v| u.distance(p).total_cmp(&v.distance(p)))
    };
    let (Some(mut pa), Some(mut pb)) = (onto(a, &fa, &la, m), onto(b, &fb, &lb, m)) else { return d };
    for _ in 0..8 {
        let (Some(na), Some(nb)) = (onto(a, &fa, &la, pb), onto(b, &fb, &lb, pa)) else { return d };
        pa = na;
        pb = nb;
    }
    let e = pa.distance(pb);
    if (e - d).abs() <= 0.05 { e } else { d }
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

/// Is a point inside a body? Counted along two skew rays, which must agree.
pub(crate) fn inside_body(b: &Body, q: Vec3) -> bool {
    let odd = |d: Vec3| ploceus_kernel::ray_hits(b, q, d.normalized()).into_iter().filter(|(t, _)| *t > 1e-6).count() % 2 == 1;
    odd(Vec3 { x: 0.31, y: 0.57, z: 0.76 }) && odd(Vec3 { x: -0.62, y: 0.23, z: -0.75 })
}

/// A port (`cut port(9, 3.2) on phone.bottom`) is where a plug goes in from outside, square to
/// its face. The plug and the start of its cable need room in front of it: about 3 mm round the
/// port and 20 mm straight out. A made part in that room stops the plug.
const PLUG_ROUND: f64 = 3.0;
const PLUG_OUT: f64 = 30.0;

impl Ev {
    /// A `port`'s plug room (about 3 mm round it, 20 mm straight out of its face): for each copy
    /// that a made part gets into, the copy, how far out, and that part. None if `feat` is not
    /// a port that built.
    pub(crate) fn plug_blocked(&self, pm: &PartModel, feat: &str) -> Option<(usize, Vec<(u32, f64, String)>, f64)> {
        let (w, h, reach) = pm.port_size(feat)?;
        let fi = pm.feats.iter().find(|f| f.name == feat)?;
        // The table the design stands on (its lowest made point) is in the way too.
        let table = self.lowest();
        let mut out = Vec::new();
        for inst in &fi.instances {
            let f = &inst.frame;
            // (All the way along lines, not at a few places on them: a wall 2 mm thick without an opening stood between two of those.)
            let from = 0.5;
            let mut first: Option<(f64, String)> = None;
            let mut meets = |t: f64, what: &str| {
                if first.as_ref().is_none_or(|f| t < f.0) {
                    first = Some((t, what.to_string()));
                }
            };
            for i in 0..7 {
                let u = (w / 2.0 + PLUG_ROUND) * (i as f64 / 3.0 - 1.0);
                for j in 0..5 {
                    let v = (h / 2.0 + PLUG_ROUND) * (j as f64 / 2.0 - 1.0);
                    let q = f.origin + f.x * u + f.y * v + f.z * from;
                    // (Its own part only right in front of the opening: a maker's socket may well sit in a recess no wider than its plug.)
                    let q_in = f.origin + f.x * (0.4 * w * (i as f64 / 3.0 - 1.0)) + f.y * (0.4 * h * (j as f64 / 2.0 - 1.0)) + f.z * from;
                    if let Some(own) = self.parts.iter().position(|o| o.name == pm.name)
                        && let Some(t) = self.rays(own, q_in, f.z).into_iter().map(|h| h.0).find(|t| *t > 1e-6 && *t < reach - from)
                    {
                        meets(from + t, &pm.name);
                    }
                    // No made part: nothing stands on a table.
                    if table.is_finite() {
                        let low = table - 0.01;
                        if q.z < low {
                            meets(from, "the table");
                        } else if f.z.z < -1e-9 && (q.z - low) / -f.z.z < reach - from {
                            meets(from + (q.z - low) / -f.z.z, "the table");
                        }
                    }
                    for (k, o) in self.parts.iter().enumerate().filter(|(_, o)| !o.given && o.name != pm.name) {
                        let Some(b) = o.body.as_ref() else { continue };
                        if inside_body(b, q) {
                            meets(from, &o.name);
                        } else if let Some(t) = self.rays(k, q, f.z).into_iter().map(|h| h.0).find(|t| *t > 1e-6 && *t < reach - from) {
                            meets(from + t, &o.name);
                        }
                    }
                }
            }
            if let Some((t, what)) = first {
                out.push((inst.number, t, what));
            }
        }
        Some((fi.instances.len(), out, reach))
    }

    /// A part that is not made and stands right in front of a `port`, and how far out: its plug, or something in
    /// that plug's way.
    pub(crate) fn plug_or_block(&self, pm: &PartModel, feat: &str) -> Option<(f64, String)> {
        let (w, h, reach) = pm.port_size(feat)?;
        let fi = pm.feats.iter().find(|f| f.name == feat)?;
        let mut first: Option<(f64, String)> = None;
        for (f, (u, v)) in fi.instances.iter().map(|i| &i.frame).flat_map(|f| [(0.0, 0.0), (-0.4, -0.4), (0.4, -0.4), (0.4, 0.4), (-0.4, 0.4)].map(|c| (f, c))) {
            let q = f.origin + f.x * (u * w) + f.y * (v * h) + f.z * 0.5;
            for (k, o) in self.parts.iter().enumerate().filter(|(_, o)| o.given && o.name != pm.name) {
                let Some(b) = o.body.as_ref() else { continue };
                let t = if inside_body(b, q) { Some(0.0) } else { self.rays(k, q, f.z).into_iter().map(|h| h.0).find(|t| *t > 1e-6 && *t < reach - 0.5) };
                if let Some(t) = t.filter(|t| first.as_ref().is_none_or(|f| t + 0.5 < f.0)) {
                    first = Some((t + 0.5, o.name.clone()));
                }
            }
        }
        first
    }
}

impl PartModel {
    /// A `port`'s width and height, and how far out its plug and cable reach.
    pub(crate) fn port_size(&self, feat: &str) -> Option<(f64, f64, f64)> {
        let r = self.features.iter().find(|r| r.name == feat && r.status == Status::Ok && r.summary.starts_with("port "))?;
        let words: Vec<&str> = r.summary.strip_prefix("port ")?.split_whitespace().collect();
        let reach = words.iter().position(|w| *w == "plug").and_then(|k| words.get(k + 1)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(PLUG_OUT);
        let mut it = words.first()?.split('x').filter_map(|v| v.parse::<f64>().ok());
        Some((it.next()?, it.next()?, reach))
    }
}

impl Ev {
    /// What room the plug of a port needs, in the design's own directions, and the line that
    /// makes it when a made part is in the way (`; it needs x -8..8, z 2..12 clear …`).
    pub(crate) fn plug_room(&self, pm: &PartModel, feat: &str, blocker: &str) -> String {
        let Some(((w, h, _), f)) = pm.port_size(feat).zip(pm.feats.iter().find(|f| f.name == feat).and_then(|f| f.instances.first()).map(|i| i.frame)) else { return String::new() };
        let half = |a: f64, b: f64| (a * (w / 2.0 + PLUG_ROUND)).abs() + (b * (h / 2.0 + PLUG_ROUND)).abs();
        let r = |v: f64| trim1((v * 10.0).round() / 10.0);
        let span: Vec<String> = [("x", f.origin.x, half(f.x.x, f.y.x), f.z.x), ("y", f.origin.y, half(f.x.y, f.y.y), f.z.y), ("z", f.origin.z, half(f.x.z, f.y.z), f.z.z)]
            .into_iter()
            .filter(|(_, _, _, out)| out.abs() < 0.5)
            .map(|(n, o, d, _)| format!("{n} {}..{}", r(o - d), r(o + d)))
            .collect();
        let line = if blocker == "the table" || blocker == pm.name { String::new() } else { format!("; `plug_room = cut fit({}.{feat})` in `{blocker}` makes that room", pm.name) };
        format!("; it needs {} clear{line}", span.join(", "))
    }

    /// The lowest level the design reaches: the table it stands on. Infinite when there is
    /// none (`mounted on wall`, or nothing here is made: a lone part from the catalogue).
    fn lowest(&self) -> f64 {
        if self.mounted || self.parts.iter().all(|p| p.given) {
            return f64::INFINITY;
        }
        (0..self.parts.len()).filter(|&i| !self.parts[i].outside()).filter_map(|i| self.parts.bounds(i)).map(|b| b.0.z).fold(f64::INFINITY, f64::min)
    }

    /// `ray_hits` at part `i`.
    fn rays(&self, i: usize, o: Vec3, d: Vec3) -> Vec<(f64, ploceus_kernel::FaceId)> {
        let Some(b) = &self.parts[i].body else { return Vec::new() };
        cache::memo(|| reads::Fp::new("ray").key(self.parts.body(i)).of(&o).of(&d).end(), || ploceus_kernel::ray_hits(b, o, d))
    }
}

/// What the design stands on the table with: the features of its parts at its lowest point.
/// Said when more than one feature touches, so a toy whose body rests on the floor beside its
/// wheels, or a stand rocking on two feet and a screw head, shows it.
fn on_the_table(ev: &mut Ev, file: &File) -> Option<Note> {
    let own: Vec<(usize, &PartModel)> = ev.parts.iter().enumerate().filter(|(_, p)| !p.outside() && p.body.is_some()).collect();
    let ground = ev.lowest();
    if !ground.is_finite() {
        return None;
    }
    // (A stand on a modelled counter, with a hook down over its edge: the counter's top.)
    let ground = ev.parts.iter().enumerate().filter(|(_, p)| p.outside() && p.fixed).filter_map(|(i, _)| ev.parts.bounds(i)).find(|(a, b)| {
        b.z > ground + 1.0 && (0..ev.parts.len()).any(|i| ev.parts.bounds(i).is_some_and(|(lo, hi)| (lo.z - b.z).abs() < 0.3 && lo.x < b.x && hi.x > a.x && lo.y < b.y && hi.y > a.y))
    }).map_or(ground, |(_, b)| b.z);
    // (part.feature, copies, x/y extent of its contact)
    let mut touch: Vec<(String, std::collections::BTreeSet<u32>, Vec3, Vec3)> = Vec::new();
    // Each copy's contact: (part, feature, copy) -> extent.
    let mut each: Vec<((String, String, u32), Vec3, Vec3)> = Vec::new();
    for (i, p) in &own {
        let b = p.body.as_ref().unwrap();
        if ev.parts.bounds(*i).is_none_or(|(lo, _)| (lo.z - ground).abs() > 0.3) {
            continue;
        }
        let m = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.3 });
        for (t, f) in m.triangles.iter().zip(&m.tri_face) {
            for &i in t {
                let q = m.positions[i as usize];
                if q.z > ground + 0.05 || q.z < ground - 0.3 {
                    continue;
                }
                let tag = &b.faces[f.ix()].tag;
                // A round or bevel touches only along the edge of the face it rounds.
                if p.features.iter().any(|r| r.name == tag.feature && (r.summary.starts_with("fillet") || r.summary.starts_with("chamfer"))) {
                    continue;
                }
                let k3 = (p.name.clone(), tag.feature.to_string(), tag.instance);
                match each.iter_mut().find(|e| e.0 == k3) {
                    Some(e) => {
                        e.1 = e.1.min(q);
                        e.2 = e.2.max(q);
                    }
                    None => each.push((k3, q, q)),
                }
                let key = format!("`{}.{}`", p.name, tag.feature);
                match touch.iter_mut().find(|e| e.0 == key) {
                    Some(e) => {
                        e.1.insert(tag.instance);
                        e.2 = e.2.min(q);
                        e.3 = e.3.max(q);
                    }
                    None => touch.push((key, [tag.instance].into(), q, q)),
                }
            }
        }
    }
    if touch.len() < 2 {
        return None;
    }
    // Round things meet the table along a line (wheels, rollers). Another part beside them
    // resting flat on the table holds it still: it drags, and they carry nothing.
    let line = |lo: Vec3, hi: Vec3| (hi.x - lo.x).min(hi.y - lo.y) < 0.6 && (hi.x - lo.x).max(hi.y - lo.y) > 2.0;
    let rolling: Vec<&((String, String, u32), Vec3, Vec3)> = each.iter().filter(|e| line(e.1, e.2)).collect();
    let rollers: std::collections::BTreeSet<&String> = rolling.iter().map(|e| &e.0.0).collect();
    let flat: Vec<&((String, String, u32), Vec3, Vec3)> = each.iter().filter(|e| !rollers.contains(&e.0.0) && (e.2.x - e.1.x) > 2.0 && (e.2.y - e.1.y) > 2.0).collect();
    // (Only what the design says turns: round bars and handles lie on a table too.)
    let named = |p: &str| ["wheel", "roll", "caster", "castor", "tire", "tyre", "ball", "drum", "track"].iter().any(|w| p.to_lowercase().contains(w));
    let turns = file.items.iter().any(|i| matches!(i, Item::Assembly { lines, .. } if lines.iter().any(|l| rollers.contains(&l.subject.name) && l.clauses.iter().any(|c| c.kw.name == "hinge"))));
    let turns = turns || rolling.iter().any(|e| named(&e.0.0) || named(&e.0.1));
    if turns && rolling.len() >= 2 && !flat.is_empty() {
        let names = |v: &[&((String, String, u32), Vec3, Vec3)]| {
            let mut n: Vec<String> = v.iter().map(|e| format!("`{}.{}`", e.0.0, e.0.1)).collect();
            n.dedup();
            n.join(", ")
        };
        let part = flat[0].0.0.clone();
        let span = feat_span(file, &part, &flat[0].0.1);
        ev.diags.push(
            Diag::warning("W0552", format!("{} {} flat on the table beside {}, which touch it only along a line: if those are to roll, `{part}` drags on the table and they carry nothing", names(&flat), if flat.len() > 1 { "rest" } else { "rests" }, names(&rolling)), span)
                .fix(format!("raise `{part}` clear of the table by more than the play at its axles (1 mm or more), so only what rolls touches; if that leaves it in the air on the bed, print it on a side (`print: -y`)")),
        );
    }
    let r = |x: f64| ploceus_lang::units::trim((x * 10.0).round() / 10.0);
    let list: Vec<String> = touch
        .iter()
        .map(|(k, c, lo, hi)| {
            let n = if c.len() > 1 { format!(" ({} copies)", c.len()) } else { String::new() };
            format!("{k}{n} within x {}..{}, y {}..{}", r(lo.x), r(hi.x), r(lo.y), r(hi.y))
        })
        .collect();
    // (A guide on a stone, a clip on a shelf: what it stands on is modelled, and lower.)
    let (lo, hi) = touch.iter().fold((touch[0].2, touch[0].3), |b, t| (b.0.min(t.2), b.1.max(t.3)));
    // (And there, not only somewhere under it: a laptop that leans past the feet that hold it up.)
    let beneath = |i: usize| each.iter().flat_map(|e| [e.1, e.2, (e.1 + e.2) * 0.5]).any(|q| ev.rays(i, Vec3 { z: ground + 0.5, ..q }, Vec3 { x: 0.0, y: 0.0, z: -1.0 }).first().is_some_and(|h| h.0 < 0.8));
    let under = ev.parts.iter().enumerate().filter(|(i, p)| p.outside() && beneath(*i)).filter_map(|(i, p)| Some((p, ev.parts.bounds(i)?))).find(|(_, (a, b))| a.z < ground - 0.1 && b.z > ground - 0.1 && a.x < hi.x && b.x > lo.x && a.y < hi.y && b.y > lo.y);
    let on = under.map_or("the table".to_string(), |(p, _)| format!("`{}`", p.name));
    Some(Note::new("N0102", format!("stands on {on} (z {}) on: {}", r(ground), list.join("; "))))
}

/// The way a cable takes from the end of a plug out of the design: a cable (4 mm) moved on a
/// 2 mm grid through the space no made part fills, above the table, to the edge of the design's
/// box. `Ok(None)`: a way out a plug fits through too, or one open along its length so the cable
/// is laid in. `Ok(Some((closed, at)))`: the only ways out run `closed` mm through a passage a
/// plug does not fit, closed all round, near `at`. `Err(())`: no way out at all.
fn cable_route(ev: &Ev, start: Vec3, turn: &mut Option<plugturn::Turn>) -> Option<Result<Option<(f64, Vec3)>, ()>> {
    use ploceus_geom::v3;
    use std::collections::{HashMap, VecDeque};
    const H: f64 = 2.0;
    const CABLE: f64 = 2.0;
    const PLUG: f64 = 4.5;
    let own: Vec<(&Body, (Vec3, Vec3))> = ev.parts.iter().enumerate().filter(|(_, p)| !p.outside()).filter_map(|(i, p)| Some((p.body.as_ref()?, ev.parts.bounds(i)?))).collect();
    // (Nothing made here: a lone port, on no table.)
    if ev.parts.iter().all(|p| p.given) {
        return None;
    }
    let table = own.iter().map(|m| m.1.0.z).fold(f64::INFINITY, f64::min);
    // (Mounted on a wall: well below it is open too.)
    let table = if ev.mounted { table - 60.0 } else { table };
    let (mut lo, mut hi) = (start, start);
    for m in &own {
        lo = lo.min(m.1.0);
        hi = hi.max(m.1.1);
    }
    let lo = v3(lo.x - 8.0, lo.y - 8.0, table);
    let hi = v3(hi.x + 8.0, hi.y + 8.0, hi.z + 8.0);
    let n = [((hi.x - lo.x) / H).ceil() as i64 + 1, ((hi.y - lo.y) / H).ceil() as i64 + 1, ((hi.z - lo.z) / H).ceil() as i64 + 1];
    let at = |c: [i64; 3]| v3(lo.x + c[0] as f64 * H, lo.y + c[1] as f64 * H, lo.z + c[2] as f64 * H);
    // In use, everything modelled is in the way, what it holds included (the cable cannot pass
    // through the phone standing in its slot).
    // Tested on meshes (exact faces are slow for a body of many rounds), each part once.
    let mesh = |b: &Body| checks::Bvh::new(ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.3 }));
    let all: Vec<(checks::Bvh, (Vec3, Vec3))> = ev.parts.iter().enumerate().filter_map(|(i, p)| Some((mesh(p.body.as_ref()?), ev.parts.bounds(i)?))).collect();
    let own_m: Vec<checks::Bvh> = own.iter().map(|(b, _)| mesh(b)).collect();
    let (d1, d2) = (v3(0.31, 0.57, 0.76).normalized(), v3(-0.62, 0.23, -0.75).normalized());
    let solid = |q: Vec3| {
        all.iter().any(|(m, (l, h))| q.x > l.x && q.y > l.y && q.z > l.z && q.x < h.x && q.y < h.y && q.z < h.z && m.count_hits(q, d1, 1e-6) % 2 == 1 && m.count_hits(q, d2, 1e-6) % 2 == 1)
    };
    let mut cache: HashMap<([i64; 3], u8), bool> = HashMap::new();
    let mut free = |c: [i64; 3], r: f64| -> bool {
        let key = (c, (r * 10.0) as u8);
        if let Some(&f) = cache.get(&key) {
            return f;
        }
        let q = at(c);
        // Room all round, down to the table (a cable lies on it).
        let down = (q.z - table - 0.01).min(r);
        let f = q.z >= table + r * 0.5 && ![v3(0.0, 0.0, 0.0), v3(r, 0.0, 0.0), v3(-r, 0.0, 0.0), v3(0.0, r, 0.0), v3(0.0, -r, 0.0), v3(0.0, 0.0, r), v3(0.0, 0.0, -down)].iter().any(|d| solid(q + *d));
        cache.insert(key, f);
        f
    };
    let c0 = [((start.x - lo.x) / H).round() as i64, ((start.y - lo.y) / H).round() as i64, ((start.z - lo.z) / H).round() as i64];
    let edge = |c: [i64; 3]| c[0] <= 0 || c[1] <= 0 || c[0] >= n[0] - 1 || c[1] >= n[1] - 1 || c[2] >= n[2] - 1;
    let steps: [[i64; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
    // Breadth first from the plug's end; the path to the nearest edge.
    let mut search = |r: f64| -> Option<Vec<[i64; 3]>> {
        let mut from: HashMap<[i64; 3], [i64; 3]> = HashMap::new();
        let mut q = VecDeque::new();
        let s = std::iter::once(c0).chain(steps.iter().map(|d| [c0[0] + d[0], c0[1] + d[1], c0[2] + d[2]])).find(|&c| free(c, r))?;
        from.insert(s, s);
        q.push_back(s);
        while let Some(c) = q.pop_front() {
            if edge(c) {
                let mut path = vec![c];
                let mut k = c;
                while from[&k] != k {
                    k = from[&k];
                    path.push(k);
                }
                path.reverse();
                return Some(path);
            }
            if from.len() > 60_000 {
                return None;
            }
            for d in &steps {
                let nb = [c[0] + d[0], c[1] + d[1], c[2] + d[2]];
                if nb.iter().zip(&n).any(|(v, m)| *v < 0 || *v >= *m) || from.contains_key(&nb) || !free(nb, r) {
                    continue;
                }
                from.insert(nb, c);
                q.push_back(nb);
            }
        }
        None
    };
    let Some(path) = search(CABLE) else { return Some(Err(())) };
    let dbg = std::env::var("PLOCEUS_DEBUG_CABLE").is_ok();
    if dbg {
        eprintln!("cable path {} steps: {:?} .. {:?}", path.len(), at(path[0]), at(*path.last().unwrap()));
    }
    // Closed round: no way out square to the path, in any of the four directions, past every
    // made part (the table aside: it is lifted to lay a cable in from below).
    let escapes = |q: Vec3, d: Vec3| !own_m.iter().any(|m| m.first_hit(q, d, 1e-6).is_some());
    let (mut run, mut worst, mut worst_at) = (0usize, 0usize, start);
    for w in 1..path.len().saturating_sub(1) {
        let d = [path[w + 1][0] - path[w - 1][0], path[w + 1][1] - path[w - 1][1], path[w + 1][2] - path[w - 1][2]];
        let q = at(path[w]);
        let open = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z].iter().filter(|a| (a.x * d[0] as f64 + a.y * d[1] as f64 + a.z * d[2] as f64).abs() < 0.5).any(|a| escapes(q, *a));
        if open {
            run = 0;
        } else {
            run += 1;
            if run > worst {
                worst = run;
                worst_at = q;
            }
        }
    }
    let closed = worst as f64 * H;
    if dbg {
        eprintln!("closed {closed} at {worst_at:?}; plug fits: {}", search(PLUG).is_some());
    }
    if closed < 8.0 {
        return Some(Ok(None));
    }
    if let Some(pp) = search(PLUG) {
        // A plug-sized ball gets through; a rigid plug must also turn its corners (W0558).
        // Tested at any point (not only cells), the same way as `free`.
        // The sweep asks at points of a 0.25 mm lattice: each solid test is kept, as most of
        // a point's seven are another point's too.
        let mut inside: HashMap<[i64; 3], bool> = HashMap::new();
        let mut f = |q: Vec3| {
            let down = (q.z - table - 0.01).min(PLUG);
            q.z >= table + PLUG * 0.5
                && ![v3(0.0, 0.0, 0.0), v3(PLUG, 0.0, 0.0), v3(-PLUG, 0.0, 0.0), v3(0.0, PLUG, 0.0), v3(0.0, -PLUG, 0.0), v3(0.0, 0.0, PLUG), v3(0.0, 0.0, -down)].iter().any(|d| {
                    let p = q + *d;
                    *inside.entry([(p.x * 4.0).round() as i64, (p.y * 4.0).round() as i64, (p.z * 4.0).round() as i64]).or_insert_with(|| solid(p))
                })
        };
        let out = |q: Vec3| q.z >= lo.z && (q.x <= lo.x + H || q.y <= lo.y + H || q.x >= hi.x - H || q.y >= hi.y - H || q.z >= hi.z - H);
        let pts: Vec<Vec3> = pp.iter().map(|c| at(*c)).collect();
        let mut g = plugturn::Space { free: &mut f, out: &out };
        *turn = Some(plugturn::rigid(&pts, &mut g, plugturn::RIGID));
        return Some(Ok(None));
    }
    Some(Ok(Some((closed, worst_at))))
}

/// A port (`cut port(9, 3.2) on phone.bottom`) is where a plug goes in from outside, square to
/// its face. A made part in the plug's room stops the plug.
fn port_reach(ev: &mut Ev, file: &File) -> Vec<Note> {
    let mut warns: Vec<Diag> = Vec::new();
    let mut cable_notes: Vec<Note> = Vec::new();
    for pm in ev.parts.iter() {
        for r in pm.features.iter().filter(|r| r.summary.starts_with("port ")) {
            let Some((n, hits, reach)) = ev.plug_blocked(pm, &r.name) else { continue };
            // The plug fits: where does its cable go from there?
            if hits.is_empty()
                && let Some(fi) = pm.feats.iter().find(|f| f.name == r.name)
            {
                for inst in &fi.instances {
                    let end = inst.frame.origin + inst.frame.z * reach;
                    let which = if n > 1 { format!(" [{}]", inst.number) } else { String::new() };
                    let turn;
                    let key = || {
                        let mut h = reads::Fp::new("cable route");
                        h.of(&end).int(ev.mounted as usize);
                        (0..ev.parts.len()).for_each(|i| {
                            h.key(ev.parts.body(i)).int(ev.parts[i].given as usize);
                        });
                        h.end()
                    };
                    let route;
                    (route, turn) = cache::memo_if(key, |x: &(Option<Result<Option<(f64, Vec3)>, ()>>, Option<plugturn::Turn>)| !matches!(x.1, Some(plugturn::Turn::Unsure(_))), || {
                        let mut turn = None;
                        (cable_route(ev, end, &mut turn), turn)
                    });
                    if let Some(plugturn::Turn::Unsure(n)) = turn {
                        cable_notes.push(Note::new("N0308", format!("cable: the sweep of a rigid plug out through the passage from `{}.{}`{which} stopped after {n} poses without finding a way out or a corner it jams at: it is not checked", pm.name, r.name)));
                    }
                    if let Some(plugturn::Turn::Stuck(st)) = turn {
                        warns.push(
                            Diag::warning("W0558", format!("the cable from `{}.{}`{which} leaves through a passage closed all round that a plug's cross-section fits, but a rigid plug {} mm long cannot turn its corner near {} ({} mm along it): a cable is threaded through plug first", pm.name, r.name, trim1(plugturn::RIGID), crate::checks::pt(st.at), trim1(st.along)), feat_span(file, &pm.name, &r.name))
                                .path(format!("{}.{}", pm.name, r.name))
                                .fix("open that stretch on one side (a groove from below or behind, so the cable is pressed in), round the corner off with a wider bend, or widen it there so a plug turns (a square turn needs each leg about 18 mm across for a plug 9 mm across and 25 mm long)"),
                        );
                    }
                    match route {
                        Some(Err(())) => warns.push(
                            Diag::warning("W0554", format!("the cable from `{}.{}`{which} has no way out: past the end of its plug ({} mm out) it is closed in", pm.name, r.name, trim1(reach)), feat_span(file, &pm.name, &r.name))
                                .path(format!("{}.{}", pm.name, r.name))
                                .fix("open a channel at least 5 mm wide from the end of the plug out of the design, ideally a groove open on one side so the cable is pressed in (the table under the design closes it in too: if it hangs on a wall or a pole, write `mounted on wall` at the top level)"),
                        ),
                        Some(Ok(Some((closed, at)))) => warns.push(
                            Diag::warning("W0554", format!("the cable from `{}.{}`{which} leaves through a passage closed all round for {} mm near {} that a plug does not fit through: a cable has a plug at its other end too, so it cannot be threaded through or laid in", pm.name, r.name, trim1(closed), crate::checks::pt(at)), feat_span(file, &pm.name, &r.name))
                                .path(format!("{}.{}", pm.name, r.name))
                                .fix("make that stretch a groove open on one side (from below or behind) so the cable is pressed in, or wide enough for a plug to pass (about 13 x 9 mm)"),
                        ),
                        _ => {}
                    }
                }
            }
            for (num, t, o) in hits {
                let which = if n > 1 { format!(" [{num}]") } else { String::new() };
                let copy = if n > 1 { format!("[{num}]") } else { String::new() };
                // (A part is built before the ones under it in the file, and cannot be cut to fit those.)
                let later = ev.parts.iter().position(|p| p.name == o) < ev.parts.iter().position(|p| p.name == pm.name);
                let room = if later {
                    format!("cut the room named here out of `{o}`: a box over those x and y, from the port out to {} mm past it (`cut fit({}.{}{copy})` cuts it to size only with `part {}` above `part {o}` in the file), and leave a way out for its cable; or raise or turn what holds it so the port faces open space", trim1(reach), pm.name, r.name, pm.name)
                } else {
                    format!("cut room for the plug in `{o}`: `plug_room = cut fit({}.{}{copy})` as its last line, and leave a way out for its cable; or raise or turn what holds it so the port faces open space", pm.name, r.name)
                };
                warns.push(
                    Diag::warning(
                        "W0545",
                        format!(
                            "a plug cannot go into `{}.{}`{which}: {} is in the way {} mm out from it (a plug and its cable need about {PLUG_ROUND} mm round the port and {} mm straight out of it{})",
                            pm.name, r.name, if o == "the table" { o.clone() } else { format!("`{o}`") }, trim1(t), trim1(reach), ev.plug_room(pm, &r.name, "the table")
                        ),
                        feat_span(file, &pm.name, &r.name),
                    )
                    .path(format!("{}.{}", pm.name, r.name))
                    .fix(if o == "the table" {
                        "raise it so the plug clears the table, or turn it so the port faces open space; if it hangs on a wall or a pole and nothing is under it, say so once at the top level: `mounted on wall`"
                    } else {
                        &room
                    }),
                );
            }
        }
    }
    ev.diags.extend(warns);
    cable_notes
}

/// A bought object set down in a hollow open above it (a case in a pocket, a pad in a tray):
/// can fingers get beside it to lift it out? On a side, a fingertip needs about 15 mm of room
/// beside it, or the object standing 10 mm or more above that wall. Two opposite sides must
/// allow it. One under a lid or another part is taken out by taking that off: not checked.
fn lift_out(ev: &mut Ev, file: &File) {
    const FINGER: f64 = 15.0;
    const PINCH: f64 = 10.0;
    let span_of = |n: &str| file.items.iter().find_map(|i| if let Item::Part(p) = i && p.name.name == n { Some(p.name.span) } else { None }).unwrap_or_default();
    let mut warns: Vec<Diag> = Vec::new();
    for (ri, r) in ev.parts.iter().enumerate().filter(|(_, p)| p.given) {
        let Some((lo, hi)) = ev.parts.bounds(ri) else { continue };
        // Held by screws through its mounting holes: it comes out by unscrewing.
        if r.feats.iter().any(|f| f.name.contains("hole") || f.name.contains("mount")) {
            continue;
        }
        // Screwed in by its own thread (a plug, a hose fitting): the same.
        let tapped = |p: &PartModel| p.features.iter().any(|f| f.summary.starts_with("hole d") && [" tap)", " tap, printed)", "(Pipe thread", "(Push-in"].iter().any(|w| f.summary.contains(w)));
        if ev.parts.iter().filter(|p| !p.given && tapped(p)).any(|p| {
            let (Some(a), Some(b)) = (&r.body, &p.body) else { return false };
            ploceus_kernel::boolean(a, b, ploceus_kernel::BoolOp::Intersect).is_ok_and(|c| !c.faces.is_empty() && seals::only_threads(&c, [r, p]))
        }) {
            continue;
        }
        let c = ploceus_geom::v3((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, hi.z - 1.0);
        let made: Vec<(usize, &PartModel)> = ev.parts.iter().enumerate().filter(|(_, p)| !p.given && p.body.is_some()).collect();
        let up = |b: &Body, q: Vec3| ploceus_kernel::ray_hits(b, q, Vec3::Z).iter().any(|(t, _)| *t > 1e-6);
        if made.iter().any(|(_, p)| up(p.body.as_ref().unwrap(), ploceus_geom::v3(c.x, c.y, hi.z + 0.1))) {
            continue;
        }
        for (i, p) in &made {
            let b = p.body.as_ref().unwrap();
            let Some((plo, phi)) = ev.parts.bounds(*i) else { continue };
            if !(plo.x < c.x && phi.x > c.x && plo.y < c.y && phi.y > c.y && plo.z <= lo.z + 1.0 && phi.z > c.z) {
                continue;
            }
            // Set down in it: this part is right under it (one modelled in the air is falling).
            let under = ploceus_kernel::ray_hits(b, ploceus_geom::v3(c.x, c.y, lo.z + 0.5), -Vec3::Z).into_iter().map(|(t, _)| t).filter(|t| *t > 1e-6).fold(f64::INFINITY, f64::min);
            if under > 1.5 {
                continue;
            }
            // Each side: the gap to the wall, and how high that wall stands.
            let mut sides: Vec<(f64, f64)> = Vec::new();
            for (d, half) in [(Vec3::X, hi.x - c.x), (-Vec3::X, c.x - lo.x), (Vec3::Y, hi.y - c.y), (-Vec3::Y, c.y - lo.y)] {
                let first = ploceus_kernel::ray_hits(b, c, d).into_iter().map(|(t, _)| t).filter(|t| *t > half - 0.5).fold(f64::INFINITY, f64::min);
                if !first.is_finite() || first - half > 40.0 {
                    sides.push((f64::INFINITY, f64::NEG_INFINITY));
                    continue;
                }
                let w = c + d * (first + 0.3);
                let top = if inside_body(b, w) {
                    w.z + ploceus_kernel::ray_hits(b, w, Vec3::Z).into_iter().map(|(t, _)| t).filter(|t| *t > 1e-6).fold(f64::INFINITY, f64::min)
                } else {
                    w.z
                };
                sides.push(((first - half).max(0.0), if top.is_finite() { top } else { w.z }));
            }
            let reach = |(gap, top): (f64, f64)| gap >= FINGER || top <= hi.z - PINCH;
            if (reach(sides[0]) && reach(sides[1])) || (reach(sides[2]) && reach(sides[3])) {
                continue;
            }
            // Walled in round it: all four sides hit this part.
            if sides.iter().any(|s| !s.0.is_finite()) {
                continue;
            }
            let rim = sides.iter().map(|s| s.1).fold(f64::NEG_INFINITY, f64::max);
            let gap = sides.iter().map(|s| s.0).fold(f64::INFINITY, f64::min);
            let below = rim - hi.z;
            let stand = if below > 0.05 { format!("its top {} mm below the rim of `{}`", trim1(below), p.name) } else { format!("its top only {} mm above the rim of `{}`", trim1(-below), p.name) };
            warns.push(
                Diag::warning(
                    "W0544",
                    format!(
                        "`{}` sits in `{}` with {stand} and {} mm beside it at the closest: fingers cannot get beside it to lift it out (a fingertip needs about {FINGER} mm of room beside it, or it standing {PINCH} mm above the wall, on two opposite sides)",
                        r.name, p.name, trim1(gap)
                    ),
                    span_of(&r.name),
                )
                .path(r.name.clone())
                .fix("cut a finger notch into two opposite walls, down past its top; or make the hollow shallower so it stands up out of it; or give it room beside it. If something holds it in on purpose (a lid, screws), this does not apply"),
            );
            break;
        }
    }
    ev.diags.extend(warns);
}

/// `tip_angle` of parts one of which says neither what it weighs nor what it is made of, and is a
/// good part of the weight as solid plastic (a roll of paper, a slice of toast): how far it tips
/// rests on a guess.
fn guessed_weights(ev: &mut Ev, file: &File) {
    let mut warns: Vec<Diag> = Vec::new();
    for it in &file.items {
        let (Item::Check { expr, .. } | Item::Require { expr, .. }) = it else { continue };
        let ploceus_lang::ast::ExprKind::Binary { lhs, .. } = &expr.kind else { continue };
        let ploceus_lang::ast::ExprKind::Call { callee, args } = &lhs.kind else { continue };
        if expr::render(callee) != "tip_angle" {
            continue;
        }
        let of: Vec<(String, f64, bool)> = args
            .iter()
            .filter(|a| a.name.as_ref().is_none_or(|n| n.name == "with"))
            .flat_map(|a| ev.with_each(&a.value))
            .filter_map(|e| {
                let p = ev.measure_target(&e).ok()?.0;
                let (g, of) = material::mass_of(p)?;
                Some((p.name.clone(), g, of == material::ASSUMED))
            })
            .collect();
        let all: f64 = of.iter().map(|x| x.1).sum();
        let guessed: Vec<&(String, f64, bool)> = of.iter().filter(|x| x.2).collect();
        let sum: f64 = guessed.iter().map(|x| x.1).sum();
        let Some(first) = guessed.iter().rev().max_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
        if sum < 0.2 * all || warns.iter().any(|w| w.path.as_deref() == Some(&first.0)) {
            continue;
        }
        let more = if guessed.len() > 1 { format!(" and {} more", guessed.len() - 1) } else { String::new() };
        warns.push(
            Diag::warning("W0732", format!("`{}` rests on a guess: `{}`{more} with neither weight nor material given {} taken as solid PLA, {} g of the {} g weighed", expr::check_text(expr), first.0, if guessed.len() > 1 { "are" } else { "is" }, sum.round(), all.round()), expr.span)
                .path(first.0.clone())
                .fix(format!("weigh the real thing or look it up, and write that on it, not a guess: `part {} reference weighs <its weight> g {{`", first.0)),
        );
    }
    ev.diags.extend(warns);
}

/// The line a feature is written on (a part's own line if it is not found): one report per
/// feature, not one per part.
fn feat_span(file: &File, part: &str, feat: &str) -> ploceus_lang::Span {
    file.items
        .iter()
        .find_map(|i| if let Item::Part(p) = i && p.name.name == part { Some(p.features.iter().find(|f| f.name.name == feat).map_or(p.name.span, |f| f.span)) } else { None })
        .unwrap_or_default()
}

/// A cut that opens through the underside a part stands on, walled in all round at the floor
/// (no groove out to an edge): the table shuts it. A cable through it is crushed under the
/// part, water through it cannot drain.
fn floor_openings(ev: &mut Ev, file: &File, src: &str) {
    let floor = ev.lowest();
    if !floor.is_finite() {
        return;
    }
    // (Only where the design speaks of something that has to come out there: a hole to push a
    // thing out from below is as good shut by the table.)
    let runs_out = src.to_lowercase();
    if !["cable", "cord", "plug", "usb", "charg", "wire", "phone", "power", "drain", "water", "hose"].iter().any(|w| runs_out.contains(w)) {
        return;
    }
    let mut warns: Vec<Diag> = Vec::new();
    for (i, pm) in ev.parts.iter().enumerate().filter(|(_, p)| !p.given) {
        let Some(b) = pm.body.as_ref() else { continue };
        if ev.parts.bounds(i).is_none_or(|bb| bb.0.z > floor + 0.05) {
            continue;
        }
        for r in &pm.features {
            // A passage: it runs from the underside into another feature's opening (a cable
            // route up to a slot, a drain from a dish's floor). A blind recess from below, or a
            // bore straight through a part, is not one.
            if r.status != Status::Ok || pm.added.contains(&r.name) || pm.screws.iter().any(|s| s.0 == r.name) || !r.summary.contains("also opens through") {
                continue;
            }
            let Some(fi) = pm.feats.iter().find(|f| f.name == r.name) else { continue };
            let mut shut = 0;
            for inst in &fi.instances {
                let Some((lo, hi)) = part::tag_box(b, &r.name, inst.number) else { continue };
                if lo.z > floor + 0.05 {
                    continue;
                }
                // It leads to a bought object (a cable route up to a phone's port): something
                // has to come out of it at the floor. A part reaching down through it is what it
                // is for (a shaft through a bore).
                let refs: Vec<_> = ev.parts.iter().enumerate().filter(|(_, o)| o.given).filter_map(|(i, o)| Some((o.body.as_ref()?, ev.parts.bounds(i)?))).collect();
                let near = |(a, z): &(Vec3, Vec3)| a.x <= hi.x + 2.0 && z.x >= lo.x - 2.0 && a.y <= hi.y + 2.0 && z.y >= lo.y - 2.0 && a.z <= hi.z + 2.0 && z.z >= lo.z - 2.0;
                if !refs.iter().any(|(_, bb)| near(bb)) || refs.iter().any(|(_, bb)| bb.0.z <= floor + 1.0 && near(bb)) {
                    continue;
                }
                // Just above the floor, in the middle of the cut: air, inside the footprint?
                let q = ploceus_geom::v3((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, floor + 0.3);
                if inside_body(b, q) {
                    continue;
                }
                // Open below (the cut reaches the floor there) and walled in on every side.
                let down = ploceus_kernel::ray_hits(b, q, -Vec3::Z).iter().any(|(t, _)| *t > 1e-6);
                let walled = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y].iter().all(|d| ploceus_kernel::ray_hits(b, q, *d).iter().any(|(t, _)| *t > 1e-6));
                if !down && walled {
                    shut += 1;
                }
            }
            if shut == 0 {
                continue;
            }
            let n = fi.instances.len();
            let which = if n > 1 { format!(" ({shut} of {n})") } else { String::new() };
            warns.push(
                Diag::warning(
                    "W0543",
                    format!("`{}`{which} runs from the underside `{}` stands on up to a part that is not made here, and at the floor it is walled in all round: the table shuts it, so a cable through it is crushed and water stays in it", r.name, pm.name),
                    feat_span(file, &pm.name, &r.name),
                )
                .path(format!("{}.{}", pm.name, r.name))
                .fix("run a groove from it out to an edge of the underside (as wide as the cable, as deep as it is thick), stand the part on feet, or bring it out through a side wall instead"),
            );
        }
    }
    ev.diags.extend(warns);
}

/// An opening cut through a part (a drain, a vent, a cable hole) that comes out flat against
/// another part's material is shut: nothing gets through it as assembled. Screw holes are
/// left out (they end against what they screw into).
fn blocked_openings(ev: &mut Ev, file: &File) {
    let span_of = |n: &str| file.items.iter().find_map(|i| if let Item::Part(p) = i && p.name.name == n { Some(p.name.span) } else { None }).unwrap_or_default();
    let mut warns: Vec<Diag> = Vec::new();
    // Holes a hardware line puts something in: they are stopped by it, not by the part behind.
    let filled: std::collections::HashSet<String> = file.items.iter().filter_map(|i| if let Item::Hardware { clauses, .. } = i { Some(clauses) } else { None }).flatten().filter(|c| c.kw.name == "at").filter_map(|c| c.value.as_ref()).flat_map(|e| match &e.kind {
        ploceus_lang::ast::ExprKind::List(v) => v.iter().map(crate::expr::render).collect::<Vec<_>>(),
        _ => vec![crate::expr::render(e)],
    }).collect();
    for pm in ev.parts.iter() {
        let Some(b) = pm.body.as_ref() else { continue };
        if pm.given {
            continue;
        }
        for r in &pm.features {
            if filled.contains(&format!("{}.{}", pm.name, r.name)) {
                continue;
            }
            // (A tapped hole is for a screw, and so is one of a screw's size: it goes on into what is behind.)
            if r.status != Status::Ok || !r.summary.contains(" through") || r.summary.starts_with("thread ") || [" tap", " clearance", "wood screw", "countersunk"].iter().any(|w| r.summary.contains(w)) || pm.screws.iter().any(|s| s.0 == r.name) {
                continue;
            }
            let Some(fi) = pm.feats.iter().find(|f| f.name == r.name) else { continue };
            if !fi.instances.iter().any(|i| i.faces.iter().any(|(role, _)| role == "opening" || role == "bore" || role == "side")) {
                continue;
            }
            let mut hit: Vec<(String, u32)> = Vec::new();
            for inst in &fi.instances {
                let dir = -inst.frame.z;
                let o = inst.frame.origin;
                // The far end of what the cut left in the body, along its axis.
                let Some((lo, hi)) = part::tag_box(b, &r.name, inst.number) else { continue };
                let far = (0..8)
                    .map(|i| Vec3 { x: if i & 1 == 0 { lo.x } else { hi.x }, y: if i & 2 == 0 { lo.y } else { hi.y }, z: if i & 4 == 0 { lo.z } else { hi.z } })
                    .map(|c| (c - o).dot(dir))
                    .fold(f64::NEG_INFINITY, f64::max);
                if !far.is_finite() || far <= 0.0 {
                    continue;
                }
                let q = o + dir * (far + 0.3);
                // Still in this part: it opens into its own material or a room of its own.
                if inside_body(b, q) {
                    continue;
                }
                for other in ev.parts.iter() {
                    // A bought or modelled-for-fit part behind an opening is what the opening is
                    // for (a board's socket behind its port, the rod a set screw presses, the
                    // cables in a clip's mouth); a made part there (a saucer under a drain) blocks it.
                    if other.name == pm.name || other.given {
                        continue;
                    }
                    // It reaches into the opening (a motor's boss in its hole, a peg in its
                    // socket): the opening is there for it.
                    if let Some(ob) = other.body.as_ref()
                        && inside_body(ob, q)
                        && !inside_body(ob, o + dir * (far - 0.3))
                        && !hit.iter().any(|h| h.0 == other.name && h.1 == inst.number)
                    {
                        hit.push((other.name.clone(), inst.number));
                    }
                }
            }
            if hit.is_empty() {
                continue;
            }
            let mut others: Vec<String> = hit.iter().map(|h| format!("`{}`", h.0)).collect();
            others.sort();
            others.dedup();
            let n = fi.instances.len();
            let k = hit.iter().map(|h| h.1).collect::<std::collections::BTreeSet<_>>().len();
            let which = if n > 1 { format!(" ({k} of {n})") } else { String::new() };
            warns.push(
                Diag::warning("W0519", format!("`{}.{}`{which} comes out flat against {}: as assembled, nothing gets through it (water, air, a cable)", pm.name, r.name, others.join(", ")), span_of(&pm.name))
                    .path(format!("{}.{}", pm.name, r.name))
                    .fix("leave a way out past it: raise the part on feet or ribs, cut a matching hole or channel in the part it sits against, or move the opening clear of it"),
            );
        }
    }
    ev.diags.extend(warns);
}

/// Joints of which the same is to say (five trays alike) are said once: "`tray1`, `tray2`, … slide".
fn same_motions(model: &mut Model) {
    let split = |n: &Note| {
        let t = n.text.strip_prefix("motion: `").filter(|_| n.code == "N0300")?;
        let (name, rest) = t.split_once("` ")?;
        // (Its own name further on is "it".)
        Some((name.to_string(), rest.replace(&format!("`{name}`"), "it")))
    };
    let mut k = 0;
    while k < model.notes.len() {
        let Some((first, rest)) = split(&model.notes[k]) else {
            k += 1;
            continue;
        };
        let more: Vec<usize> = (k + 1..model.notes.len()).filter(|&j| split(&model.notes[j]).is_some_and(|x| x.1 == rest)).collect();
        if more.len() >= 2 {
            let names: Vec<String> = std::iter::once(first).chain(more.iter().filter_map(|&j| split(&model.notes[j])).map(|x| x.0)).collect();
            model.notes[k].text = format!("motion: `{}`, each: {rest}", names.join("`, `"));
            more.into_iter().rev().for_each(|j| {
                model.notes.remove(j);
            });
        }
        k += 1;
    }
    // A chain's links (each on the one before, at a place of its own) differ in names and places
    // alone: the first in full, the others named.
    let alike = |n: &Note| {
        // (Parts that lie the same way and need nothing: the first with its size.)
        if n.code == "N0604" && n.text.ends_with("on the bed; needs no support") {
            let (name, side) = n.text.strip_prefix("print: `")?.split_once("` ")?;
            return Some((name.to_string(), side.split_once(':')?.0.to_string() + " no support"));
        }
        if n.code == "N0604" {
            return n.text.strip_prefix("print: `")?.split_once("` ").map(|(name, rest)| (name.to_string(), rest.to_string()));
        }
        if n.code == "N0111" {
            return Some((n.text.split('`').nth(1)?.to_string(), format!("N0111 {}", n.text.split_once("`: ")?.1.split(" (").next()?)));
        }
        if !matches!(n.code, "N0300" | "N0301" | "N0302") {
            return None;
        }
        let name = n.text.split('`').nth(1)?.to_string();
        let places: String = n.text.split(" through (").enumerate().map(|(i, r)| if i == 0 { r } else { r.split_once(')').map_or(r, |x| x.1) }).collect();
        let places = places.split(" (around ").enumerate().map(|(i, r)| if i == 0 { r } else { r.split_once(')').map_or(r, |x| x.1) }).collect::<String>();
        Some((name, places.split('`').step_by(2).collect::<Vec<_>>().join("`")))
    };
    let mut k = 0;
    while k < model.notes.len() {
        if let Some((_, key)) = alike(&model.notes[k]) {
            let more: Vec<usize> = (k + 1..model.notes.len()).filter(|&j| alike(&model.notes[j]).is_some_and(|x| x.1 == key)).collect();
            if more.len() >= if model.notes[k].code == "N0604" { 2 } else { 3 } {
                let names: Vec<String> = more.iter().filter_map(|&j| alike(&model.notes[j])).map(|x| format!("`{}`", x.0)).collect();
                model.notes[k].text += &format!(". The same, each at its own place: {}", names.join(", "));
                more.into_iter().rev().for_each(|j| {
                    model.notes.remove(j);
                });
            }
        }
        k += 1;
    }
}

/// Where each screw through a clearance hole first bites: follow its path past the hole and
/// find the first material, in any part. A screw that meets nothing holds nothing.
/// Says where each part's screws go; gives the pairs of parts they join (a part screwed into
/// nothing modelled, a wall, is paired with itself).
fn screw_paths(ev: &mut Ev, file: &File, model: &mut Model) -> Vec<(String, String)> {
    let mut joined: Vec<(String, String)> = Vec::new();
    const REACH: f64 = 40.0;
    let span_of = |n: &str| file.items.iter().find_map(|i| if let Item::Part(p) = i && p.name.name == n { Some(p.name.span) } else { None }).unwrap_or_default();
    let mut warns: Vec<Diag> = Vec::new();
    let inserts = hardware::inserts(ev, file);
    let nutted: Vec<Frame> = file
        .items
        .iter()
        .filter_map(|i| if let Item::Hardware { clauses, .. } = i { Some(clauses) } else { None })
        .filter(|c| c.iter().any(|c| c.kw.name == "nut"))
        .flat_map(|c| c.iter().filter(|c| c.kw.name == "at").filter_map(|c| c.value.as_ref()))
        .flat_map(|e| match &e.kind {
            ploceus_lang::ast::ExprKind::List(v) => v.iter().map(crate::expr::render).collect::<Vec<_>>(),
            _ => vec![crate::expr::render(e)],
        })
        .filter_map(|path| path.split_once('.').and_then(|(p, f)| Some((*ev.part_index.get(p)?, f.to_string()))))
        .filter_map(|(i, f)| ev.parts.get(i).map(|p| hardware::target_frames(p, &f)))
        .flatten()
        .collect();
    for (pi, pm) in ev.parts.iter().enumerate() {
        for (feat, size, d, frames0) in &pm.screws {
          // A bought part's through hole takes a screw from either end (a drawer front's holes,
          // screwed from behind into the pull): try both, keep the end that bites into the design.
          let mut cands: Vec<(Vec<Frame>, &str)> = vec![(frames0.clone(), "")];
          if pm.given {
              let back: Vec<Frame> = frames0
                  .iter()
                  .filter_map(|fr| {
                      let b = pm.body.as_ref()?;
                      let o = fr.origin + fr.x * (1.6 * d) - fr.z * 1e-3;
                      let th = ploceus_kernel::ray_hits(b, o, -fr.z).into_iter().map(|(t, _)| t + 1e-3).filter(|t| *t > 2e-3).fold(f64::INFINITY, f64::min);
                      th.is_finite().then(|| Frame { origin: fr.origin - fr.z * th, x: fr.x, y: -fr.y, z: -fr.z })
                  })
                  .collect();
              if back.len() == frames0.len() {
                  cands.push((back, " (from the far side)"));
              }
          }
          for (frames, side) in &cands {
            let frames = frames;
            // Per hole: the nearest material along the thread's outside, just outside the
            // screw's radius: a pilot hole does not hide the boss around it, a threaded hole
            // modelled at the screw's size (a motor's M3 holes, 3 mm) is where it bites, and a
            // clearance hole (3.2 mm and up for M3) lets it through.
            let mut found: Vec<(f64, String)> = Vec::new();
            for fr in frames {
                let dir = -fr.z;
                let mut best: Option<(f64, String)> = None;
                for k in 0..4 {
                    let a = std::f64::consts::FRAC_PI_2 * k as f64 + 0.3;
                    let o = fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * (0.5 * d + 0.03);
                    let mut first: Option<(f64, String)> = None;
                    for (qi, q) in ev.parts.iter().enumerate() {
                        for (t, _) in ev.rays(qi, o, dir) {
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
            // Probe four directions around the hole so a corner bolt doesn't clip a rounded outer wall.
            let own = pm.body.as_ref().and_then(|b| {
                let fr = frames.first()?;
                let dir = -fr.z;
                let mut best: Option<f64> = None;
                // (And close round it: a stem under a wider head.)
                for (k, out) in (0..8).map(|k| (k, if k < 4 { 1.6 } else { 0.8 })) {
                    let a = std::f64::consts::FRAC_PI_2 * k as f64;
                    let o = fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * (out * d) + dir * 1e-3;
                    for (t, f) in ploceus_kernel::ray_hits(b, o, dir) {
                        let depth = t + 1e-3;
                        if depth <= 2e-3 {
                            continue;
                        }
                        let s = b.surface_of(f);
                        let uv = s.project(o + dir * t);
                        let n = b.face_normal(f, uv.x, uv.y);
                        // Only count exiting a face roughly square to the hole axis, not grazing a side wall.
                        if n.dot(dir) > 0.5 {
                            best = Some(best.map_or(depth, |m| m.max(depth)));
                            break;
                        }
                    }
                }
                best
            });
            // A bought part's holes matter only where a screw through them reaches the design.
            if pm.given && hits.iter().all(|(_, p)| ev.parts.iter().any(|q| q.name == *p && q.given)) {
                continue;
            }
            let t = |x: f64| ploceus_lang::units::trim(x);
            joined.push((pm.name.clone(), pm.name.clone()));
            for (_, p) in &hits {
                joined.push((pm.name.clone(), p.clone()));
            }
            let what = if hits.is_empty() {
                // Into something not modelled (a wall, a panel): that surface lies flat against
                // the face the screws come out of. If the part itself reaches past that face,
                // a flat surface there would run into it, so the heads are on the wrong side.
                let headed = pm.features.iter().any(|f| f.name == *feat && (f.summary.contains("countersunk") || f.summary.contains("counterbore")));
                let fr = frames.first();
                let past = match (headed, fr, own, ev.parts.bounds(pi)) {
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
                // The heads are in the face that lies against the wall (`rests`), and nothing
                // modelled is where the screws go: they point out into the room.
                let on_wall = fr.is_some_and(|fr| {
                    model.loads.iter().flat_map(|c| &c.supports).any(|s| s.pushes && s.part == pm.name && s.faces.normal.dot(fr.z) > 0.999 && (fr.origin - s.faces.centroid).dot(fr.z).abs() < 0.1)
                });
                if past.is_none() && headed && on_wall {
                    let way = crate::part::lean_name(fr.expect("just looked").z);
                    warns.push(
                        Diag::warning("W0525", format!("the heads of the {size} screws through `{}.{feat}` are sunk into the {way} face, the one that `rests` on a wall or a table: once it is up, no screwdriver reaches them, and the screws point away from the wall", pm.name), span_of(&pm.name))
                            .path(format!("{}.{feat}", pm.name))
                            .fix("cut the hole on the opposite face, the one a screwdriver reaches; if they do go in from there into something not modelled, model it (`bought`, or `reference`) or `accept` this"),
                    );
                }
                // Where the screw finally leaves the part, a nut, a head or the wall it screws
                // into must sit flat. Follow the hole just outside its wall to its last exit.
                if let (Some(b), Some(fr)) = (pm.body.as_ref(), fr) {
                    let dir = -fr.z;
                    let mut sloped: Vec<(f64, String)> = Vec::new();
                    // Just outside the hole, and further out past a rounded or chamfered rim
                    // (which a head or nut bridges): sloped at both is a sloped seat.
                    let exit = |k: usize, r: f64| -> Option<(f64, String)> {
                        let a = std::f64::consts::FRAC_PI_2 * k as f64 + 0.3;
                        let o = fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * r - dir * 1e-3;
                        let (t, f) = ploceus_kernel::ray_hits(b, o, dir).into_iter().filter(|(t, _)| *t > 2e-3 && *t <= REACH).fold(None, |m: Option<(f64, ploceus_kernel::FaceId)>, h| if m.is_none_or(|m| h.0 > m.0) { Some(h) } else { m })?;
                        let s = b.surface_of(f);
                        let uv = s.project(o + dir * t);
                        let n = b.face_normal(f, uv.x, uv.y);
                        // (Into the part again there, and on past the reach: not where it comes out.)
                        if n.dot(dir) < 0.0 {
                            return None;
                        }
                        Some((n.dot(dir).clamp(-1.0, 1.0).dacos().to_degrees(), b.faces[f.ix()].tag.to_string()))
                    };
                    for k in 0..4 {
                        if let (Some(near), Some(out)) = (exit(k, 0.65 * d), exit(k, 1.5 * d))
                            && near.0 > 20.0
                            && out.0 > 20.0
                        {
                            sloped.push(near);
                        }
                    }
                    if sloped.len() >= 3 {
                        let ang = sloped.iter().map(|s| s.0).fold(0.0, f64::max);
                        let mut faces: Vec<String> = sloped.into_iter().map(|s| s.1).collect();
                        faces.sort();
                        faces.dedup();
                        warns.push(
                            Diag::warning("W0529", format!("the {size} screw holes `{}.{feat}` come out of the part through `{}`, at {} deg to the screw: a nut, a screw head or the surface it screws into cannot sit flat there", pm.name, faces.join("`, `"), t((ang * 10.0).round() / 10.0)), span_of(&pm.name))
                                .path(format!("{}.{feat}", pm.name))
                                .fix("end the holes on a face square to them: move them clear of the slope, or give them a flat seat (a counterbore down to flat material, or a boss with a flat face)"),
                        );
                    }
                }
                if file.items.iter().any(|i| matches!(i, Item::Hardware { words, .. } if words.iter().any(|w| w == "nut" || w == "nuts") && words.iter().any(|w| w.eq_ignore_ascii_case(size)))) {
                    format!("go into the {size} nuts on the hardware list")
                } else if let nuts = captive::traps_on_axis(ev, *d, &[(pi, feat.clone(), frames.clone())], &|_, _, _, _| true)
                    && !nuts.is_empty()
                {
                    format!("go into the captive nut{} in {}", if n == 1 { "" } else { "s" }, nuts.iter().map(|(q, f)| format!("`{}.{f}`", ev.parts[*q].name)).collect::<Vec<_>>().join(", "))
                } else {
                    if ev.parts.iter().any(|p| !p.failed.is_empty()) { "go into nothing that is built (part of it failed)".to_string() } else if ev.mounted { "go on into what the design is `mounted on`, which is not modelled".to_string() } else { "go into nothing in the design (as screws into a wall should)".to_string() }
                }
            } else {
                let (lo, hi) = hits.iter().fold((f64::INFINITY, 0.0f64), |(l, h), (t, _)| (l.min(*t), h.max(*t)));
                let mut parts: Vec<&str> = hits.iter().map(|(_, p)| p.as_str()).collect();
                parts.dedup();
                let at = if (hi - lo).abs() < 0.05 { t(lo) } else { format!("{}..{}", t(lo), t(hi)) };
                let gap = match own {
                    Some(th) if lo - th > 0.05 => format!(" (through {} mm of `{}`, then {} mm of air: a hole it passes freely, or a gap)", t(th), pm.name, t(lo - th)),
                    _ => String::new(),
                };
                // A screw joining parts that must cross air before it bites: the parts are not
                // held together (no standard screw is long enough to be sure of it).
                // (An insert at the far side of the gap closes it.)
                let held = frames.first().is_some_and(|f| inserts.iter().any(|x| x.part != pi && x.on_axis(*d, f.origin, -f.z).is_some_and(|a| a - own.unwrap_or(0.0) < 2.0)));
                // Or a captive nut on its way or just past the gap.
                let held = held || {
                    let to = [(pi, feat.clone(), frames.clone())];
                    !captive::traps_on_axis(ev, *d, &to, &|_, _, _, near| near < lo + 10.0).is_empty()
                };
                // Or something else clamped there, that the screw goes through on its way (a fan, a
                // middle plate): material round the screw most of the way across.
                let held = held
                    || frames.first().is_some_and(|f| {
                        let (a, b) = (own.unwrap_or(0.0), lo);
                        let n = 12;
                        let round = |down: f64| {
                                let c = f.origin - f.z * down;
                                ev.parts.iter().enumerate().filter(|(q, _)| *q != pi).any(|(_, q)| {
                                    q.body.as_ref().is_some_and(|b| {
                                        (0..8).filter(|j| {
                                            let (s, cs) = (*j as f64 * std::f64::consts::FRAC_PI_4).dsin_cos();
                                            crate::inside_body(b, c + (f.x * cs + f.y * s) * (0.8 * d))
                                        }).count() >= 4
                                    })
                                })
                        };
                        // (Or right under it, 2.5 mm of it: a flange, its nut behind it.)
                        [0.3, 1.0, 1.7, 2.4].iter().all(|k| round(a + k)) || (0..n).filter(|k| round(a + (b - a) * (*k as f64 + 0.5) / n as f64)).count() * 3 >= n * 2
                    });
                // Or its line puts a nut on it: that line checks how far the bolt reaches.
                let held = held || frames.first().is_some_and(|f| nutted.iter().any(|n| n.z.dot(f.z).abs() > 0.999 && (n.origin - f.origin).cross(f.z).length() < 0.3));
                // The hole meant for it is there, but to one side: that is what is wrong, not air.
                let beside = || {
                    frames.iter().find_map(|f| {
                        ev.parts.iter().enumerate().filter(|(q, _)| *q != pi).find_map(|(_, q)| {
                            q.features.iter().filter(|r| r.summary.starts_with("hole") && r.summary.contains(" tap")).find_map(|r| {
                                q.feats.iter().filter(|x| x.name == r.name).flat_map(|x| &x.instances).find_map(|i| {
                                    let off = i.frame.origin - f.origin;
                                    let side = off - f.z * off.dot(f.z);
                                    (i.frame.z.dot(f.z).abs() > 0.999 && (0.1..*d).contains(&side.length())).then(|| (format!("{}.{}", q.name, r.name), side))
                                })
                            })
                        })
                    })
                };
                if let Some(th) = own
                    && lo - th >= 2.0
                    && !held
                    && let Some((tap, side)) = beside()
                {
                    let way: Vec<String> = [("x", side.x), ("y", side.y), ("z", side.z)].iter().filter(|c| c.1.abs() > 0.005).map(|c| format!("{} mm in {}", t((c.1 * 100.0).round() / 100.0), c.0)).collect();
                    warns.push(
                        Diag::warning("W0521", format!("the {size} screws through `{}.{feat}` miss their holes: `{tap}` is {} from the screw's axis", pm.name, way.join(" and ")), span_of(&pm.name))
                            .path(format!("{}.{feat}", pm.name))
                            .fix(format!("give both the same points: one `let` list for `{}.{feat}` and `{tap}`", pm.name)),
                    );
                } else if let Some(th) = own
                    && lo - th >= 2.0
                    && !held
                    // (A clamp's jaws are one part: the slit between them is what closes.)
                    && !parts.iter().all(|p| *p == pm.name)
                    // (The pin of a hinge: the air is what the part turns in.)
                    && !(lo - th < 10.0 && file.items.iter().any(|i| matches!(i, Item::Assembly { lines, .. } if lines.iter().any(|l| (parts.contains(&l.subject.name.as_str()) || l.subject.name == pm.name) && l.clauses.iter().any(|c| c.kw.name == "hinge")))))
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
            let mut through: Option<String> = None;
            for (i, fr) in frames.iter().enumerate() {
                // A screw driven through another part's hole on the same axis, further out,
                // is not driven from this one: no driver comes here, so nothing blocks it.
                if let Some(other) = mech_driven_through(ev, &pm.name, fr).or_else(|| clamped_over(ev, pi, fr, head)) {
                    through.get_or_insert(other);
                    continue;
                }
                let mut first: Option<(f64, String)> = None;
                for k in 0..5 {
                    let o = if k == 0 { fr.origin } else {
                        let a = std::f64::consts::FRAC_PI_2 * k as f64;
                        fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * head
                    } + fr.z * 0.05;
                    for (qi, q) in ev.parts.iter().enumerate() {
                        for (t, _) in ev.rays(qi, o, fr.z) {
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
                if *q0 == pm.name {
                    format!("; DRIVER BLOCKED for {} of {n}: straight out of the hole, `{q0}` is in the way {} mm out (no matter if the head is held there and its nut is what you turn)", blocked.len(), t(*t0))
                } else {
                    format!("; `{q0}` sits over {} of {n} ({} mm out), so drive them before it goes on{}", blocked.len(), t(*t0), if file.items.iter().any(|i| matches!(i, Item::Assembly { lines, .. } if lines.iter().any(|l| l.subject.name == *q0 && l.clauses.iter().any(|c| matches!(c.kw.name.as_str(), "hinge" | "slide"))))) { ", or with it moved clear" } else { "" })
                }
            };
            let reach = match &through {
                Some(o) => format!("{reach}; driven through `{o}`"),
                None => reach,
            };
            // (A part on its own: nothing they could go into is modelled, so only a driver in the way
            // is news.)
            if ev.parts.len() > 1 || misses < n || !reach.is_empty() {
                model.notes.push(Note::new("N0200", format!("screws: {size} through `{}.{feat}`{side} x{n} {what}{reach}", pm.name)));
            }
            // Blocked by its own part: no assembly order gets a screwdriver in.
            // (Not where the head lies in a hex pocket: it is held there and the nut is turned.)
            let trapped = |i: usize| frames.get(i - 1).is_some_and(|f| pm.features.iter().any(|x| x.summary.starts_with("hex ") && x.extent.is_some_and(|(lo, hi)| {
                let p = f.origin;
                p.x > lo.x - 0.1 && p.x < hi.x + 0.1 && p.y > lo.y - 0.1 && p.y < hi.y + 0.1 && p.z > lo.z - 0.1 && p.z < hi.z + 0.1
            })));
            if let Some((i, t0, _)) = blocked.iter().find(|(i, _, q)| *q == pm.name && !trapped(*i)) {
                warns.push(
                    Diag::warning("W0522", format!("no straight screwdriver path to `{}.{feat}` (copy {i}): `{}` itself is in the way {} mm out from the hole", pm.name, pm.name, t(*t0)), span_of(&pm.name))
                        .path(format!("{}.{feat}", pm.name))
                        .fix(format!("move the hole where a driver can reach it straight on, or cut an access hole in front of it; where a short hex key or a spanner on the nut does it in {} mm, `accept` it with that", t(*t0))),
                );
            }
          }
        }
    }
    ev.diags.extend(warns);
    joined
}

/// The screw hole of another part on the same axis as `fr`, out past its face: the screw is
/// driven through that one (`lid.screws` over `base.holes`).
fn mech_driven_through(ev: &Ev, part: &str, fr: &Frame) -> Option<String> {
    for q in ev.parts.iter().filter(|q| q.name != part) {
        for (f, _, _, frames) in &q.screws {
            for o in frames {
                let off = o.origin - fr.origin;
                let perp = (off - fr.z * off.dot(fr.z)).length();
                if perp < 0.5 && o.z.dot(fr.z) > 0.99 && off.dot(fr.z) > 0.1 && off.dot(fr.z) < 150.0 {
                    return Some(format!("{}.{f}", q.name));
                }
            }
        }
    }
    None
}

/// A part lying right on the hole's face with a hole of its own round the screw's axis, open all
/// the way out (a fan on its duct): the screw goes in through it.
fn clamped_over(ev: &Ev, part: usize, fr: &Frame, head: f64) -> Option<String> {
    let o = fr.origin + fr.z * 0.05;
    (0..ev.parts.len()).filter(|&q| q != part).find(|&q| {
        ev.rays(q, o, fr.z).is_empty()
            && (0..8).all(|k| {
                let a = std::f64::consts::FRAC_PI_4 * k as f64;
                let side = fr.x * a.dcos() + fr.y * a.dsin();
                [1.0, 1.5, 2.2].iter().any(|r| ev.parts[q].body.as_ref().is_some_and(|b| crate::inside_body(b, o + side * (head * r) + fr.z * 0.3)))
            })
    }).map(|q| ev.parts[q].name.clone())
}

/// Parts share one coordinate system and are placed where they are assembled, so two parts
/// filling the same space is almost always a mistake: say where, and how much.
fn overlaps(ev: &mut Ev, file: &File) -> (usize, usize) {
    let (mut pairs, mut clashes) = (0, 0);
    let spans: Vec<ploceus_lang::Span> = file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(p.name.span) } else { None }).collect();
    let n = ev.parts.len().min(spans.len());
    // The CAD file each part is from: how a bolt sits in its hole there is that file's business.
    let from: Vec<Option<&str>> = file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(import::file_of(p)) } else { None }).collect();
    let seated = |i: usize, j: usize| from[i].is_some() && from[i] == from[j];
    let mut near: Vec<(usize, usize, (Vec3, Vec3), (Vec3, Vec3))> = Vec::new();
    let boxes: Vec<Option<(Vec3, Vec3)>> = (0..n).map(|k| ev.parts.bounds(k)).collect();
    for i in 0..n {
        for j in i + 1..n {
            // Bought objects touching each other are not this design's business.
            if ev.parts[i].given && ev.parts[j].given {
                continue;
            }
            pairs += 1;
            let (Some((alo, ahi)), Some((blo, bhi))) = (boxes[i], boxes[j]) else { continue };
            let gap = 1e-6;
            if alo.x >= bhi.x - gap || blo.x >= ahi.x - gap || alo.y >= bhi.y - gap || blo.y >= ahi.y - gap || alo.z >= bhi.z - gap || blo.z >= ahi.z - gap {
                continue;
            }
            near.push((i, j, (alo, ahi), (blo, bhi)));
        }
    }
    let parts = &ev.parts;
    // Each part's mesh+BVH, cached by body fingerprint across phases (overlaps <-> motion)
    // and across one-line edit rebuilds for unchanged parts.
    let bvh_params = ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.2 };
    let meshes: Vec<std::sync::OnceLock<std::sync::Arc<checks::Bvh>>> = (0..n).map(|_| Default::default()).collect();
    let mesh = |k: usize| Some(meshes[k].get_or_init(|| checks::cached_bvh(parts[k].body.as_ref().expect("a near pair has bodies"), parts.body(k), &bvh_params)));
    let key = |&(i, j, ..): &(usize, usize, (Vec3, Vec3), (Vec3, Vec3))| {
        let curved = mech::curved_teeth(&parts[i]) || mech::curved_teeth(&parts[j]);
        reads::Fp::new("overlap").key(parts.body(i)).key(parts.body(j)).int(curved as usize).int((seated(i, j) && (parts[i].given || parts[j].given)) as usize).end()
    };
    let found = cache::memo_all(&near, key, |&(i, j, (alo, ahi), (blo, bhi))| -> Option<(f64, Vec3, Vec3, f64, [Vec<String>; 2])> {
        let (ma, mb) = (mesh(i)?, mesh(j)?);
        // Apart or only touching by their meshes: no exact intersection to compute.
        if !checks::meshes_may_overlap(ma, mb) {
            return None;
        }
        // Swept teeth and coils: measured on the meshes (the exact boolean is slow there).
        if mech::curved_teeth(&parts[i]) || mech::curved_teeth(&parts[j]) {
            return mech::sampled_overlap(ma, mb, alo.max(blo), ahi.min(bhi)).map(|(v, a, b)| (v, a, b, f64::INFINITY, Default::default()));
        }
        let (a, b) = (parts[i].body.as_ref()?, parts[j].body.as_ref()?);
        // A screw drawn at its full diameter in its own tapped hole is where it belongs.
        let threaded = |p: &PartModel| p.given || p.threads.iter().any(|t| !t.internal && !t.real);
        let common = match ploceus_kernel::boolean(a, b, ploceus_kernel::BoolOp::Intersect) {
            Ok(common) => common,
            Err(e) if e.is(ploceus_kernel::FaultKind::Empty) => return None,
            // (No answer is not "nothing": measured.)
            Err(_) => {
                let m = mech::measured((a, ma, &Frame::WORLD), (b, mb, &Frame::WORLD))?;
                return (!m.ring || !(threaded(&parts[i]) || threaded(&parts[j]))).then_some((m.volume, m.lo, m.hi, f64::INFINITY, Default::default()));
            }
        };
        if (threaded(&parts[i]) || threaded(&parts[j])) && seals::only_threads(&common, [&parts[i], &parts[j]]) {
            return None;
        }
        if seated(i, j) && (parts[i].given || parts[j].given) && seals::only_a_ring(&common) {
            return None;
        }
        let (lo, hi) = common.bounds().unwrap_or_default();
        let m = ploceus_kernel::mass_props(&common);
        // (How deep they are in each other: thin skins all round a tube, as grip ribs leave.)
        // Which of their features: what bounds the piece both have (a name both parts have
        // tells nothing).
        let of = |p: &PartModel, q: &PartModel| -> Vec<String> {
            let has = |p: &PartModel, t: &ploceus_kernel::Tag| p.body.as_ref().is_some_and(|b| b.has_tag(t));
            let mut names: Vec<String> = common.faces.iter().map(|f| &f.tag).filter(|t| has(p, t) && !has(q, t)).map(|t| format!("`{}.{}`", p.name, t.feature)).collect();
            names.sort();
            names.dedup();
            names
        };
        Some((m.volume, lo, hi, 2.0 * m.volume / m.area.max(1e-9), [of(&parts[i], &parts[j]), of(&parts[j], &parts[i])]))
    });
    for (&(i, j, ..), found) in near.iter().zip(found) {
        let Some((vol, lo, hi, deep, by)) = found else { continue };
        let by = if by.iter().all(|b| !b.is_empty()) { let few = |b: &[String]| if b.len() > 3 { format!("{} and {} more", b[..3].join(", "), b.len() - 3) } else { b.join(", ") }; format!(", where {} and {} meet", few(&by[0]), few(&by[1])) } else { String::new() };
        // Below a hundredth of a cubic millimetre: tangent contact or rounding (meshed
        // gear teeth), far under any printing clearance.
        // (In a CAD file parts are drawn to touch, and written with less care than that.)
        if vol <= if seated(i, j) { 0.05 } else { 1e-2 } {
            continue;
        }
        let (na, nb) = (ev.parts[i].name.clone(), ev.parts[j].name.clone());
        clashes += 1;
        let sides = [hi.x - lo.x, hi.y - lo.y, hi.z - lo.z];
        let thin = sides.iter().copied().fold(deep, f64::min);
        let fix = checks::step_fix(ev, i, j).or_else(|| way_apart(ev, i, j, sides, thin));
        ev.diags.push(
            Diag::warning(
                "W0520",
                format!(
                    "parts `{na}` and `{nb}` overlap: {} mm³ of both, about {} mm deep on average, within x {}..{}, y {}..{}, z {}..{}{by}",
                    ploceus_lang::units::trim(vol),
                    ploceus_lang::units::trim(((hi.x - lo.x).min(hi.y - lo.y).min(hi.z - lo.z).min(deep) * 100.0).round().max(1.0) / 100.0),
                    ploceus_lang::units::trim(lo.x),
                    ploceus_lang::units::trim(hi.x),
                    ploceus_lang::units::trim(lo.y),
                    ploceus_lang::units::trim(hi.y),
                    ploceus_lang::units::trim(lo.z),
                    ploceus_lang::units::trim(hi.z)
                ),
                spans[j],
            ),
        );
        // (That one of them is to be moved or given room goes without saying.)
        if let (Some(fix), Some(d)) = (fix, ev.diags.last_mut()) {
            d.fix = Some(fix);
        }
    }
    (pairs, clashes)
}

/// What is so of two parts that overlap: a rubbery one may be meant to be squeezed there, a few
/// tenths may be a press fit or a clip's grip, and a short way may take one off the other.
/// Nothing where none of it is.
fn way_apart(ev: &Ev, i: usize, j: usize, sides: [f64; 3], thin: f64) -> Option<String> {
    let trim = ploceus_lang::units::trim;
    let (a, b) = (&ev.parts[i], &ev.parts[j]);
    let mut ways: Vec<String> = Vec::new();
    // (The made one is the one to move; of two made, the later.)
    let (own, other) = if b.given { (a, b) } else { (b, a) };
    let k = (0..3).min_by(|&x, &y| sides[x].total_cmp(&sides[y]))?;
    if let (true, Some(p), Some(q), Some((lo, hi)), Some((olo, ohi))) = (sides[k] <= SHORT_WAY, own.body.as_ref(), other.body.as_ref(), own.body.as_ref().and_then(|x| x.bounds()), other.body.as_ref().and_then(|x| x.bounds())) {
        let way = [Vec3::X, Vec3::Y, Vec3::Z][k];
        let by = (sides[k] * 100.0).ceil() / 100.0;
        let up = (lo + hi - olo - ohi).dot(way) >= 0.0;
        let clear = [up, !up].into_iter().find(|&up| {
            let moved = p.placed(&Frame { origin: way * if up { by } else { -by }, ..Frame::WORLD });
            matches!(ploceus_kernel::boolean(&moved, q, ploceus_kernel::BoolOp::Intersect), Err(e) if e.is(ploceus_kernel::FaultKind::Empty))
        });
        if let Some(up) = clear {
            ways.push(format!("`{}` is clear of `{}` {} mm further toward {}{}", own.name, other.name, trim(by), if up { "+" } else { "-" }, ["x", "y", "z"][k]));
        }
    }
    let rubbery = |p: &&PartModel| !p.soft && p.of.is_some_and(|m| m.row.class == material::Class::Rubber || m.row.e_xy < 500.0);
    if let Some(p) = [own, other].into_iter().find(rubbery) {
        ways.push(format!("`{}` is {}: if it is meant to be squeezed there, write `soft` after that in its first line", p.name, p.material.as_deref().unwrap_or("rubbery")));
    } else if thin <= 0.4 && ![a, b].iter().any(|p| p.soft) {
        ways.push(format!("if it is meant to be this tight, a press fit or a clip that grips, say so: `accept W0520 {} \"press fit\"`", b.name));
    }
    (!ways.is_empty()).then(|| ways.join("; or "))
}

/// How far one of two overlapping parts may have to go for that to be worth telling, mm.
const SHORT_WAY: f64 = 3.0;

/// Read the lines of `file` (the parts, assembly and hardware lines of every unit, with the
/// unit of each in `units`) a group at a time, each with its own unit's values. With no units
/// given, the design is one file: read with the values as they are.
fn scoped<T>(ev: &mut Ev, file: &File, units: &[usize], mut f: impl FnMut(&mut Ev, &File) -> Vec<T>) -> Vec<T> {
    if units.is_empty() {
        return f(ev, file);
    }
    let mut out = Vec::new();
    let saved = ev.vars.clone();
    let mut i = 0;
    while i < file.items.len() {
        let u = units[i];
        let mut j = i;
        while j < file.items.len() && units[j] == u {
            j += 1;
        }
        let group = File { items: file.items[i..j].iter().filter(|it| !matches!(it, Item::Part(_))).cloned().collect() };
        if !group.items.is_empty() {
            ev.vars = ev.scopes[u].clone();
            ev.here = ev.unit_at.get(&u).copied();
            out.extend(f(ev, &group));
        }
        i = j;
    }
    ev.vars = saved;
    ev.here = None;
    out
}

/// As [`scoped`], all lines of a file at once: some name others of the same file.
fn by_file<T>(ev: &mut Ev, file: &File, units: &[usize], f: impl Fn(&Ev, &File) -> (Vec<T>, Vec<Diag>)) -> (Vec<T>, Vec<Diag>) {
    if units.is_empty() {
        return f(ev, file);
    }
    let (mut out, mut diags) = (Vec::new(), Vec::new());
    let saved = ev.vars.clone();
    let mut each = units.to_vec();
    each.sort_unstable();
    each.dedup();
    for u in each {
        let own = File { items: file.items.iter().zip(units).filter(|(it, of)| **of == u && !matches!(it, Item::Part(_))).map(|x| x.0.clone()).collect() };
        ev.vars = ev.scopes[u].clone();
        ev.here = ev.unit_at.get(&u).copied();
        let (o, d) = f(ev, &own);
        out.extend(o);
        diags.extend(d);
    }
    ev.vars = saved;
    ev.here = None;
    (out, diags)
}

/// A check that compares values worked out with the design's own functions: what it and its left
/// side were read as, and as they are written, where that is much shorter.
fn own_words(e: &ploceus_lang::ast::Expr, (text, base): (&str, u32)) -> Option<[String; 4]> {
    let ploceus_lang::ast::ExprKind::Binary { lhs, .. } = &e.kind else { return None };
    let words = |e: &ploceus_lang::ast::Expr| {
        let own = text.get(e.span.start.checked_sub(base)? as usize..e.span.end.checked_sub(base)? as usize)?;
        Some((expr::check_text(e), own.split_whitespace().collect::<Vec<_>>().join(" ")))
    };
    let ((read, own), (read_left, own_left)) = (words(e)?, words(lhs)?);
    (finding::check_code(&read) == "C0001" && !own.is_empty() && !own_left.is_empty() && read.len() > own.len() + 24).then_some([read, read_left, own, own_left])
}

/// Build a unit: the design's own file (0), or a file it includes, with the values its
/// `include` line gives (`over`). Its parts are pushed in order; a file it includes is built
/// where its `include` line is.
/// `early` (the design's own file, when it is the only one): the file, and where to leave the
/// phases after the build once they are started ahead of it ([`ahead::Phases::early`]).
fn run_unit(ev: &mut Ev, src: &str, plan: &files::Plan, u: usize, mut over: files::Overrides, model: &mut Model, mut early: Option<(&File, &mut Option<ahead::Phases>)>) {
    let unit = &plan.units[u];
    let main = u == 0;
    let first = ev.parts.len();
    // An included file has values, components and a folder of its own.
    let saved = (!main).then(|| {
        let (vars, comps) = (reads::Vars::new(&ev.reads), reads::Comps::new(&ev.reads));
        let s = (std::mem::replace(&mut ev.vars, vars), std::mem::replace(&mut ev.components, comps), std::mem::take(&mut ev.comp_cache), std::mem::take(&mut ev.comp_origin), ev.base_dir.clone(), ev.around);
        ev.base_dir = unit.dir.clone();
        (s, printer::speaking_of(printer::said(&unit.ast)))
    });
    let (base, text) = match unit.file {
        Some(i) => (plan.sources.files[i].base, plan.sources.files[i].text.as_str()),
        None => (0, src),
    };
    // What its steps read besides what they look up: the printer, the folder, and (an included
    // file is built with its parts renamed) which names were changed.
    let renamed = if main { String::new() } else { format!("{:?}", unit.renamed) };
    ev.around = cache::surroundings(&[text], ev.base_dir.as_deref()).map(|k| cache::mix(k, &[], renamed.as_bytes()));
    let written = |sp: ploceus_lang::Span| text.get(sp.start.saturating_sub(base) as usize..sp.end.saturating_sub(base) as usize).unwrap_or(text);
    let mut seen = Vec::new();
    for it in &unit.ast.items {
        if let Item::Use { span, .. } = it
            && let Some(&i) = plan.use_of.get(&span.start)
        {
            ev.use_components(plan, i, *span, &mut seen);
        }
    }
    for it in &unit.ast.items {
        if let Item::Component(c) = it {
            ev.components.insert(c.name.name.clone(), c.clone(), written(c.span), &renamed);
        }
    }
    let mut uses_seen = Vec::new();
    let mut mates_later = mate::Deferred::default();
    let mut ahead = ahead::Ahead::default();
    let mut checking = false;
    // The last line that makes or moves a part.
    let shaped = unit.ast.items.iter().rposition(|it| matches!(it, Item::Part(_) | Item::Assembly { .. } | Item::Include { .. }));
    let asks_from = early.as_ref().filter(|_| plan.single() && !progress::only_shapes()).and_then(|_| ahead::asks_only_from(&unit.ast.items, written));
    for (at, item) in unit.ast.items.iter().enumerate() {
        if asks_from == Some(at)
            && mates_later.is_empty()
            && let Some((file, kept)) = early.as_mut()
        {
            **kept = ahead::Phases::early(ev, src, file, model);
        }
        match item {
            Item::Design { name, title, .. } => {
                if main {
                    model.design = Some((name.name.clone(), title.clone()));
                }
            }
            Item::Param(p) => {
                if let Some(r) = ev.param_over(p, &mut over)
                    && main
                {
                    model.params.push(r);
                }
            }
            Item::Use { span, .. } => {
                if let Some(&i) = plan.use_of.get(&span.start) {
                    ev.use_values(plan, i, &mut over, &mut uses_seen, model, main);
                }
            }
            Item::Let { name, value, .. } => match ev.eval(value, None, false) {
                Ok(v) => {
                    ev.vars.insert(name.name.clone(), v);
                }
                Err(e) => {
                    ev.report(e, None);
                    ev.valueless.push(name.name.clone());
                }
            },
            Item::Part(p) => {
                let mark = ev.diags.len();
                // The lines nothing has changed for are taken from the rebuild cache, with their
                // problems.
                let t = Instant::now();
                ahead.parts(ev, &unit.ast.items, at, (text, base));
                let (pm, mut key, built) = match ahead.late(ev, at) {
                    Some(pm) => (pm, None, true),
                    None => ev.part_kept(p, (text, base)),
                };
                if built || ahead.built(at) {
                    cache::trace(&format!("part {}: built in {:.0} ms", p.name.name, t.elapsed().as_secs_f64() * 1e3));
                    cache::built(&p.name.name);
                } else {
                    cache::trace(&format!("part {}: from the cache", p.name.name));
                }
                joined_later(ev, &pm, mark);
                let mut pm = pm;
                if p.modifiers.iter().any(|(k, _)| k.name == "dropped") {
                    settle::drop_in_place(ev, &mut pm, p, model);
                    key = None;
                }
                // `weighs pack`: the value was worked out just before the part.
                if let Some((_, Some(w))) = p.modifiers.iter().find(|(k, v)| k.name == "weighs" && v.as_ref().is_some_and(|v| v.name == "=")) {
                    match ev.vars.get(&format!("weighs of {}", p.name.name)) {
                        Some(Value::Num(t, Some(d))) if *d == ploceus_lang::units::Dim::MASS && *t > 0.0 => pm.weighs = Some(t * 1e6),
                        // (No value: said where it was worked out.)
                        None => {}
                        Some(v) => {
                            let d = Diag::error("E0108", format!("`weighs` takes a weight, got {}", v.describe()), w.span).fix("give it its unit: `param pack = 540 g`, or `weighs (n * 45) g`");
                            ev.diags.push(d);
                        }
                    }
                    key = key.map(|_| reads::part_key(&pm));
                }
                hardware::down_the_bore(&mut pm);
                if hardware::wood_holes(&ev.components.own_entries(), &unit.ast.items, &mut pm) {
                    key = None;
                }
                plan::read_endless(ev, p, &pm);
                ev.parts.push(pm, key);
                ev.part_unit.push(u);
                progress::keep(ev, model, true);
            }
            // Registered before the items are run: built where they are used.
            Item::Component(_) => {}
            // Joints are read once every part is built (see `run`); mates place parts here.
            Item::Assembly { .. } => mate::place(ev, &File { items: vec![item.clone()] }, (text, base), model, &mut mates_later),
            // Checked once every part is built (see `run`).
            Item::Hardware { .. } | Item::Weld { .. } | Item::Glue { .. } | Item::Precise { .. } => {}
            // The printer is read before anything is built; variants after the design; loads
            // once every part is built; `accept` lines last (see `build`, `run`, `accept`).
            Item::Settings { .. } | Item::Loads { .. } | Item::Accept { .. } => {}
            Item::Sketch { name, lines, .. } => sketch::solve(ev, name, lines, model),
            Item::Check { .. } | Item::Require { .. } if progress::only_shapes() => {}
            Item::Check { expr, .. } | Item::Require { expr, .. } => {
                // (The parts are done, or a long search begins: what is known by now is kept for
                // sure, or a build stopped in there would tell less than it had.)
                if !std::mem::replace(&mut checking, true) || ahead::is_timed(&cache::written(text, base, expr.span, expr)) {
                    progress::keep(ev, model, false);
                }
                ahead.checks(ev, &unit.ast.items, at, (text, base));
                let r = ploceus_kernel::times::timed(|| format!("check: {}", src.get(expr.span.start as usize..expr.span.end as usize).unwrap_or("?")), || ev.check_kept(expr, &cache::written(text, base, expr.span, expr)));
                if sim::is_sim_check(expr) {
                    ev.sim_checks.push(sim::Deferred { index: model.checks.len(), expr: expr.clone(), vars: ev.vars.clone() });
                }
                if let Some(w) = own_words(expr, (text, base)) {
                    ev.as_written.push((model.checks.len(), expr.span, w));
                }
                model.checks.push(r);
                progress::keep(ev, model, true);
            }
            Item::Include { span, path, .. } => match unit.children.get(&span.start) {
                Some(&files::Child::Unit(c)) if !plan.units[c].broken => {
                    let given = ev.overrides(&plan.units[c].args);
                    run_unit(ev, src, plan, c, given, model, None);
                }
                Some(&files::Child::Same(c)) => same_include(ev, src, plan, item, c, path, *span),
                _ => {}
            },
        }
        if main && shaped == Some(at) && mates_later.is_empty() {
            progress::shaped(ev, model);
        }
    }
    mate::finish(ev, model, &mut mates_later);
    if !main {
        let path = unit.file.map(|i| plan.sources.files[i].path.clone()).unwrap_or_default();
        let d = files::unused_overrides(&over, &unit.args, unit, plan, &path);
        ev.diags.extend(d);
    }
    ev.scopes[u] = ev.vars.clone();
    if let Some(((vars, comps, cache_c, origin, dir, around), said)) = saved {
        printer::speaking_of(said);
        ev.around = around;
        ev.vars = vars;
        ev.comp_cache = cache_c;
        let home = (std::mem::replace(&mut ev.components, comps), std::mem::replace(&mut ev.comp_origin, origin), std::mem::replace(&mut ev.base_dir, dir));
        ev.homes.insert(u, home);
        // Placed by its `include` line, in the including file's values.
        let frame = match ev.placement(&unit.clauses, unit.site) {
            Ok(f) => f,
            Err(d) => {
                ev.diags.push(d);
                None
            }
        };
        if let Some(fr) = &frame {
            // (With what the files it includes made on the way.)
            let mut units = vec![u];
            for i in first..ev.parts.len() {
                stdparts::move_part(&mut ev.parts[i], fr);
                ev.parts[i].moved.push((true, *fr));
                ev.parts[i].measured = std::sync::OnceLock::new();
                units.push(ev.part_unit[i]);
            }
            units.sort_unstable();
            units.dedup();
            for k in units {
                let at = ev.unit_at.get(&k).map_or(*fr, |a| fr.compose(a));
                ev.unit_at.insert(k, at);
            }
        }
        let given: Vec<String> = over.iter().map(|o| format!("{}={:?}", o.0, o.1)).collect();
        ev.unit_built.insert(u, (given, frame));
    }
}

impl Ev {
    /// Part `i` built again from other lines (`p`), with the values, components and folder of the
    /// file it is in, and moved to where it went.
    pub(crate) fn again(&mut self, p: &ploceus_lang::ast::Part, i: usize) -> PartModel {
        let u = self.part_unit.get(i).copied().unwrap_or(0);
        let around = self.homes.get(&u).cloned().map(|(comps, origin, dir)| {
            let vars = self.scopes[u].with(&self.reads);
            let comps = comps.with(&self.reads);
            (std::mem::replace(&mut self.vars, vars), std::mem::replace(&mut self.components, comps), std::mem::take(&mut self.comp_cache), std::mem::replace(&mut self.comp_origin, origin), std::mem::replace(&mut self.base_dir, dir))
        });
        let mut pm = self.part(p);
        if let Some(was) = around {
            (self.vars, self.components, self.comp_cache, self.comp_origin, self.base_dir) = was;
        }
        for (by_include, f) in self.parts[i].moved.clone() {
            if by_include {
                stdparts::move_part(&mut pm, &f);
                pm.moved.push((true, f));
            } else {
                pm.place(&f);
            }
        }
        if !pm.moved.is_empty() {
            pm.measured = std::sync::OnceLock::new();
        }
        pm
    }
}

/// An `include` of parts in the design already: nothing is built. A bare line (no values, no
/// placement) means "those parts, as the design has them": a lid's file includes the box it
/// fits, and inside the assembly it gets the assembly's box. A line that asks for other values
/// or another place than the line that built them is an error, since which one wins would
/// depend on the order of the lines.
fn same_include(ev: &mut Ev, src: &str, plan: &files::Plan, item: &Item, c: usize, path: &str, span: ploceus_lang::Span) {
    let Item::Include { args, clauses, .. } = item else { return };
    if args.is_empty() && clauses.is_empty() {
        return;
    }
    let given: Vec<String> = ev.overrides(args).iter().map(|o| format!("{}={:?}", o.0, o.1)).collect();
    let frame = ev.placement(clauses, span).ok().flatten();
    let Some((built, at)) = ev.unit_built.get(&c).cloned() else { return };
    let bare = built.is_empty() && at.is_none();
    let mut a = given;
    let mut b = built;
    a.sort();
    b.sort();
    let moved = format!("{frame:?}") != format!("{at:?}");
    if a != b || moved {
        let site = ev.sources.line_from(plan.units[c].site, span, src);
        let what = if moved { " and placed elsewhere" } else { " with other values" };
        let fix = if bare {
            format!("the line at {site} includes it bare, so it was built with its own values: put this line before that one (before the include of the file that has it), or build a second copy with its own name: include \"{path}\" (…) as other_name")
        } else {
            format!("give the same values here, or build a second copy with its own name: include \"{path}\" (…) as other_name")
        };
        ev.diags.push(Diag::error("E0565", format!("the parts of `{path}` are built already (included at {site}){what}"), span).fix(fix));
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

/// A joint that runs into something on its own (W0570), and does not in the order a `sequence` check
/// goes through all of its range: no warning. And a pawl that runs into its wheel where nothing
/// lifts it, when `one_way` has written the line that does.
fn lifted(ev: &mut Ev, model: &mut Model) {
    let mut whole: Vec<String> = Vec::new();
    for c in model.checks.iter().filter(|c| c.pass == Some(true) && c.text.starts_with("sequence(")) {
        if let Some((_, over)) = c.detail.split_once(physics::WHOLE_RANGE) {
            whole.extend(over.split(" [").next().unwrap_or("").split(", ").map(|w| w.trim_matches('`').to_string()));
        }
    }
    ev.diags.retain(|d| {
        let Some(part) = d.path.as_ref().filter(|p| d.code == "W0570" && whole.contains(p)) else { return true };
        for n in model.notes.iter_mut().filter(|n| n.code == "N0300" && n.text.starts_with(&format!("motion: `{part}` ")) && n.text.ends_with(": see W0570")) {
            let into: Vec<String> = accept::ran_into(&d.message).iter().map(|o| format!("`{o}`")).collect();
            n.text = format!("{}: hits nothing in the order of the `sequence` check (moved on its own it runs into {})", n.text.trim_end_matches(": see W0570"), into.join(" and "));
        }
        false
    });
    let written: Vec<(&str, &str)> = model
        .checks
        .iter()
        .filter(|c| c.pass == Some(true) && c.text.starts_with("one_way(") && c.detail.contains("to show it clicking"))
        .filter_map(|c| c.text["one_way(".len()..].split(')').next()?.split_once(','))
        .map(|(a, b)| (a.trim(), b.split(',').next().unwrap_or(b).trim()))
        .collect();
    for d in ev.diags.iter_mut().filter(|d| d.code == "W0570") {
        if let Some((pawl, wheel)) = written.iter().find(|(p, w)| d.message.contains(&format!("`{p}`")) && d.message.contains(&format!("`{w}`"))) {
            d.fix = Some(format!("nothing lifts `{pawl}` over the teeth of `{wheel}` in the motion check: put the `follows {wheel} steps […]` that `check one_way({pawl}, {wheel})` writes on the line of `{pawl}`, in place of its `range`"));
        }
    }
}

/// A part solved together with the one a check asks of is not unsolved (W0740): what is asked says
/// which of the others is nearer its limit.
fn solved_with(ev: &mut Ev, file: &File, model: &Model) {
    let done = |part: &str, case: &str| {
        model.checks.iter().filter(|c| c.text.starts_with("assembly_") && c.detail.contains("parts solved together") && c.detail.contains(&format!("[case {case}]"))).any(|c| c.detail.contains(&format!("`{part}` on `")) || c.detail.contains(&format!(" on `{part}`")))
    };
    ev.diags.retain(|d| {
        let named: Vec<&str> = d.message.split('`').collect();
        !(d.code == "W0740" && named.len() > 3 && named[2].ends_with("case ") && done(named[1], named[3]))
    });
    // One of the others past its limit in such a solve, and nothing asks of it: not only a word at
    // the end of a check that passes.
    let mut past: Vec<(String, f64, String, String, bool)> = Vec::new();
    for c in model.checks.iter().filter(|c| c.text.starts_with("assembly_")) {
        let Some((before, after)) = c.detail.split_once("` is nearer its limit, at ") else { continue };
        let (Some(part), Some(at), Some(case)) = (before.rsplit('`').next(), after.split([':', ',']).next().and_then(|x| x.parse::<f64>().ok()), c.detail.rsplit("[case ").next().and_then(|x| x.split(']').next())) else { continue };
        let asked = model.checks.iter().any(|k| k.text.split_once("safety(").is_some_and(|(_, r)| r.split([',', ')']).next() == Some(part)));
        if at < 1.0 && !asked && past.iter().all(|p| p.0 != part) {
            past.push((part.to_string(), at, case.to_string(), c.text.split(['<', '>']).next().unwrap_or(&c.text).trim().to_string(), after.split(':').next().is_some_and(|x| x.contains(studies::TIPS))));
        }
    }
    for (part, at, case, by, tips) in past {
        let span = file.items.iter().find_map(|i| if let Item::Part(p) = i && p.name.name == part { Some(p.name.span) } else { None }).unwrap_or_default();
        ev.diags.push(
            Diag::warning("W0740", format!("`{part}` goes past its limit in case `{case}`: it takes {at} of that load{}, as solved for `{by}`, and no check asks of it", if tips { format!(" {}", studies::TIPS) } else { String::new() }), span)
                .path(&part)
                .fix(format!("`check assembly_safety({part}, case: {case}) >= 1.5`, and {}", if tips { "hold it from the side as the real thing does (`rests` on what guides it), or make it stouter" } else { "make it stronger where that says" })),
        );
    }
    // The same part loaded in several cases: one warning, naming them.
    let key = |d: &Diag| (d.code == "W0740").then(|| d.message.split_once(" is loaded in case `").and_then(|(p, rest)| Some((p.to_string(), rest.split_once("`")?.0.to_string())))).flatten();
    let mut more: Vec<(String, Vec<String>)> = Vec::new();
    ev.diags.retain(|d| {
        let Some((part, case)) = key(d) else { return true };
        match more.iter_mut().find(|m| m.0 == part) {
            Some(m) => { m.1.push(format!("`{case}`")); false }
            None => { more.push((part, Vec::new())); true }
        }
    });
    for d in &mut ev.diags {
        if let Some((part, _)) = key(d) && let Some((_, cases)) = more.iter().find(|m| m.0 == part && !m.1.is_empty()) {
            d.message += &format!(" (the same in {} {})", if cases.len() == 1 { "case" } else { "cases" }, cases.join(", "));
        }
    }
}

/// `<those>` in a fix (the edges a round already names), in the words of its own line.
fn those(diags: &mut [Diag], src: &str) {
    for d in diags.iter_mut().filter(|d| d.fix.as_ref().is_some_and(|f| f.contains("<those>"))) {
        let named = src.get(d.span.start as usize..d.span.end as usize).and_then(|line| {
            let rest = ["fillet ", "chamfer "].iter().find_map(|k| line.split_once(k)).map(|x| x.1.trim_start())?;
            let mut depth = 0;
            let end = rest.find(|c: char| {
                depth += i32::from("([{".contains(c)) - i32::from(")]}".contains(c));
                depth <= 0 && c.is_whitespace()
            });
            let sel = rest[..end.unwrap_or(rest.len())].trim();
            let sel = sel.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(sel);
            (!sel.is_empty() && !sel.contains('\n')).then(|| sel.to_string())
        });
        if let (Some(named), Some(f)) = (named, d.fix.as_mut()) {
            *f = f.replace("<those>", &named);
        }
    }
}

/// "Not connected" is said when a feature is added; a later feature (an arm to a hinge knuckle,
/// a rib to a boss) may join it to the part. Drop it for features that end up in the same solid
/// as the part's first feature. (A near miss stays while the gap is there: joined elsewhere, a
/// brace is still 1.5 mm short of its plate. Filled by a later line, it goes.)
fn joined_later(ev: &mut Ev, pm: &PartModel, mark: usize) {
    let Some(b) = &pm.body else { return };
    let Some(first) = pm.added.first() else { return };
    let shell_of = |feat: &str| -> Vec<usize> {
        b.shells.iter().enumerate().filter(|(_, sh)| sh.faces.iter().any(|f| { let f = &b.faces[f.0 as usize]; f.tag.feature == feat || f.merged.iter().any(|t| t.feature == feat) })).map(|(i, _)| i).collect()
    };
    let main = shell_of(first);
    let tail = ev.diags.split_off(mark);
    for d in tail {
        let feat = d.path.as_deref().and_then(|p| p.strip_prefix(&format!("{}.", pm.name)));
        // Something the part was to have is missing: what stood on it, or was held by it, is no
        // finding of its own until that is fixed.
        if d.code == "W0511" && !pm.failed.is_empty() {
            continue;
        }
        // (A cut that parted it: until a later line joins the pieces.)
        if d.code == "W0511" && d.message.contains("` cuts `") {
            if ploceus_kernel::topology(b).solids > 1 {
                ev.diags.push(d);
            }
            continue;
        }
        // (A round that stopped either side of a short edge, which a later one took in.)
        if d.code == "W0533"
            && d.message.contains(part::STOPS_AND_STARTS)
            && let Some(f) = feat
            && !b.faces.iter().any(|x| x.tag.feature == f && matches!(x.tag.role.as_str(), "start" | "end"))
        {
            continue;
        }
        let filled = d.code == "W0526" && {
            let gaps: Vec<ploceus_geom::Vec3> = d.message.split(" near (").skip(1).filter_map(|r| {
                let v: Vec<f64> = r.split(')').next()?.split(", ").filter_map(|n| n.parse().ok()).collect();
                (v.len() == 3).then(|| ploceus_geom::v3(v[0], v[1], v[2]))
            }).collect();
            let way = ploceus_geom::v3(0.31, 0.52, 0.795).normalized();
            !gaps.is_empty() && gaps.iter().all(|p| {
                // (Just round it: the nearest two points often lie on a rim, level with what filled the gap.)
                (0..8).any(|k| {
                    let to = |bit: i32| if k & bit == 0 { 0.2 } else { -0.2 };
                    ploceus_kernel::ray_hits(b, *p + ploceus_geom::v3(to(1), to(2), to(4)), way).len() % 2 == 1
                })
            })
        };
        if (d.code == "W0511" || filled)
            && let Some(f) = feat
            && shell_of(f).iter().any(|s| main.contains(s))
        {
            continue;
        }
        ev.diags.push(d);
    }
}

/// A part with a feature that did not build is not the part the design describes: what a check
/// found of it may be told, but it does not pass (a lug that is not there runs into nothing), nor
/// fail (a stand without its foot tips over).
fn of_whole_parts(model: &mut Model) {
    let lost: Vec<(String, String)> = model.parts.iter().filter_map(|p| Some((p.name.clone(), format!("{}.{}", p.name, p.failed.first()?)))).collect();
    if lost.is_empty() {
        return;
    }
    for c in model.checks.iter_mut().filter(|c| c.pass.is_some() && c.look.is_none()) {
        // (`clip[2]` is `clip2`.)
        let text = c.text.replace('[', "").replace(']', " ");
        let Some((_, what)) = lost.iter().find(|(p, _)| text.split(|ch: char| !(ch.is_alphanumeric() || ch == '_')).any(|w| w == p)) else { continue };
        c.pass = None;
        c.detail = format!("`{what}` did not build, so this is not the whole part{}{}", if c.detail.is_empty() { "" } else { "; of what there is: " }, c.detail);
    }
}
