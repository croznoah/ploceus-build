//! Values, expressions and parts: what a design's lines say, and the bodies they build.
//!
//! The lowest of the crates the evaluator is split into, so that a change to one of them compiles
//! that one alone (docs/agent-dev.md, "What a rebuild costs"): `ploceus-parts`, `ploceus-checks`,
//! `ploceus-studies`, `ploceus-eval`. Each hands on all of the one below, so `crate::expr` is the
//! same in all four; nothing outside them uses any but `ploceus-eval`.
#![allow(clippy::result_large_err)]

pub mod asked;
pub mod blend_walls;
pub mod blendto;
pub mod bvh;
pub mod cache;
pub mod catalog;
pub mod codes;
pub mod deferred;
pub mod estimates;
pub mod everyday;
pub mod expr;
pub mod files;
pub mod freeform;
pub mod gear_chamfer;
pub mod import;
pub mod incoming;
pub mod infill;
pub mod installs;
pub mod joint;
pub mod kept;
pub mod marks;
pub mod material;
pub mod matprops;
pub mod mech;
pub mod near;
pub mod neartree;
pub mod nnls;
pub mod note;
pub mod onfree;
pub mod part;
pub mod plugturn;
pub mod precise;
pub mod printer;
pub mod printing;
pub mod reads;
pub mod refs;
pub mod roots;
pub mod round_budget;
pub mod running;
pub mod screwpins;
pub mod sculpt;
pub mod shell_law;
pub mod sketch;
pub mod sockets;
pub mod spine_loft;
pub mod stdparts;
pub mod stroke;
pub mod text;
pub mod texture;
pub mod threads;
pub mod validate;
pub mod value;
pub mod walls;
pub mod words;
pub mod wrap;

pub use near::*;
pub use note::Note;
pub use files::{SourceFile, Sources};
pub use value::Value;

use ploceus_geom::{Frame, Vec3};
use ploceus_kernel::{Body, FacePlace};
use ploceus_lang::Diag;
use ploceus_lang::ast::{File, Item};
use std::collections::HashMap;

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
    pub body: Option<Body>,
    pub features: Vec<FeatureReport>,
    pub feats: Vec<FeatInfo>,
    pub failed: Vec<String>,
    /// Holes a screw passes through (clearance, countersunk, counterbored): feature, screw
    /// size, nominal diameter, and each entry frame (the screw runs along -z).
    pub screws: Vec<(String, String, f64, Vec<Frame>)>,
    /// Where the last shape feature landed in the world (for a cut: the part of the cutter
    /// inside the part before the cut).
    pub last_extent: Option<(Vec3, Vec3)>,
    /// Volume of the body the last feature made, if it measured it.
    pub last_volume: Option<f64>,
    /// Features that added material (the first one included).
    pub added: Vec<String>,
    /// Features that trim it to their shape (`intersect`): their walls are its own outside.
    pub trims: Vec<String>,
    /// Features that cut material away.
    pub cuts: Vec<String>,
    /// Thread features, where they are (for checking that mating threads fit).
    pub threads: Vec<threads::ThreadRec>,
    /// Water left standing on it after a rinse, as it sits: ml and deepest mm.
    pub water: Option<(f64, f64)>,
    /// Held up by another part, let go as modelled: what it stays on (`settle`).
    pub settles: Option<String>,
    /// Mass properties and topology of the finished body, worked out on first use (the
    /// digest, the bill of materials, the checks and the material all want them).
    pub measured: std::sync::OnceLock<(ploceus_kernel::MassProps, ploceus_kernel::Topology)>,
    /// Gears, springs, hinges, pins, nut traps and cores placed in it (`mech`).
    pub mechs: Vec<mech::MechRec>,
    /// Threads, lettering and textures inside the components it uses (`making`).
    pub marks: Vec<marks::Mark>,
    /// Where it went once it was built: by its `include` line (true), or by a mate.
    pub moved: Vec<(bool, Frame)>,
    /// The body before the outside edges its last lines blended ([`Unblended`]).
    pub unblended: Option<std::sync::Arc<Unblended>>,
}

/// A part's body before the run of blends that ends with its last line: what a shell after them
/// follows inside, behind blends of outside edges smaller than its walls.
pub struct Unblended {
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
    pub fn empty(p: &ploceus_lang::ast::Part) -> PartModel {
        let said = |w: &str| p.modifiers.iter().find(|(k, _)| k.name == w);
        let value = |w: &str| said(w).and_then(|(_, v)| v.as_ref().map(|v| v.name.clone()));
        let material = value("material");
        let (made, grain) = material::said(p);
        PartModel {
            name: p.name.name.clone(),
            given: said("reference").is_some() || said("bought").is_some(),
            bought: said("bought").is_some(),
            fixed: said("fixed").is_some(),
            of: material.as_ref().and_then(|m| material::settle(m, made, false)),
            material,
            made,
            grain,
            color: value("color"),
            weighs: value("weighs").and_then(|g| g.parse().ok()),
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
    pub fn opening(&self) -> String {
        let own = self.material.as_ref().filter(|m| printer::current().material.as_ref() != Some(m));
        let material = own.map(|m| format!(" material {m}")).unwrap_or_default();
        format!("part {}{material}", self.name)
    }
    pub fn measured(&self) -> Option<&(ploceus_kernel::MassProps, ploceus_kernel::Topology)> {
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
pub struct FeatInfo {
    pub name: String,
    pub instances: Vec<Inst>,
}

impl PartModel {
    /// Move the whole part (its body and everything placed on it) by `f`.
    pub fn place(&mut self, f: &Frame) {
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
pub struct Inst {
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

/// Each copy's world box of a feature (copy number, box): one per place it was made when it
/// was made several times and each copy was measured, else its own box (copy 0).
pub fn copy_boxes(pm: &PartModel, f: &FeatureReport) -> Vec<(u32, (Vec3, Vec3))> {
    if let Some(fi) = pm.feats.iter().find(|x| x.name == f.name)
        && fi.instances.len() > 1
        && let Some(v) = fi.instances.iter().map(|i| i.extent.map(|e| (i.number, e))).collect::<Option<Vec<_>>>()
    {
        return v;
    }
    f.extent.map(|e| vec![(0, e)]).unwrap_or_default()
}

/// The box round the eight corners of `lo..hi` moved by `f`.
pub fn placed_box(f: &Frame, (lo, hi): (Vec3, Vec3)) -> (Vec3, Vec3) {
    let corners = (0..8).map(|k| f.to_world(ploceus_geom::v3(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z })));
    corners.fold((ploceus_geom::v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), ploceus_geom::v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, b), p| (a.min(p), b.max(p)))
}

pub struct Ev {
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
    pub sim_checks: Vec<deferred::Deferred>,
    /// Checks made of the design's own functions: which one, where it is written, its words
    /// there, and what it and its left side were read as and written.
    pub as_written: Vec<(usize, ploceus_lang::Span, [String; 4])>,
    /// How far the loft just built swells past its outlines, for its line in the digest.
    pub swell: Option<String>,
    /// `mounted on wall`: the design stands on no table.
    pub mounted: bool,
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
    pub bought: Vec<(String, material::Weight)>,
    /// How exact the parts are made (`tolerance …`), once every part is built.
    pub precise: std::sync::Arc<Vec<precise::Precise>>,
}

/// A port (`cut port(9, 3.2) on phone.bottom`) is where a plug goes in from outside, square to
/// its face. The plug and the start of its cable need room in front of it: about 3 mm round the
/// port and 20 mm straight out. A made part in that room stops the plug.
pub const PLUG_ROUND: f64 = 3.0;

pub const PLUG_OUT: f64 = 30.0;

impl Ev {
    /// A `port`'s plug room (about 3 mm round it, 20 mm straight out of its face): for each copy
    /// that a made part gets into, the copy, how far out, and that part. None if `feat` is not
    /// a port that built.
    pub fn plug_blocked(&self, pm: &PartModel, feat: &str) -> Option<(usize, Vec<(u32, f64, String)>, f64)> {
        let (w, h, reach) = pm.port_size(feat)?;
        let fi = pm.feats.iter().find(|f| f.name == feat)?;
        // The table the design stands on (its lowest made point) is in the way too.
        let table = self.lowest();
        let mut out = Vec::new();
        for inst in &fi.instances {
            let f = &inst.frame;
            'out: for k in 0..10 {
                let t = 0.5 + (reach - 0.5) * k as f64 / 9.0;
                for i in 0..5 {
                    let u = (w / 2.0 + PLUG_ROUND) * (i as f64 / 2.0 - 1.0);
                    for j in 0..3 {
                        let v = (h / 2.0 + PLUG_ROUND) * (j as f64 - 1.0);
                        let q = f.origin + f.x * u + f.y * v + f.z * t;
                        // No made part: nothing stands on a table.
                        if table.is_finite() && q.z < table - 0.01 {
                            out.push((inst.number, t, "the table".to_string()));
                            break 'out;
                        }
                        for o in self.parts.iter().filter(|o| !o.given && o.name != pm.name) {
                            if let Some(b) = o.body.as_ref()
                                && inside_body(b, q)
                            {
                                out.push((inst.number, t, o.name.clone()));
                                break 'out;
                            }
                        }
                    }
                }
            }
        }
        Some((fi.instances.len(), out, reach))
    }
}

impl PartModel {
    /// A `port`'s width and height, and how far out its plug and cable reach.
    pub fn port_size(&self, feat: &str) -> Option<(f64, f64, f64)> {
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
    pub fn plug_room(&self, pm: &PartModel, feat: &str, blocker: &str) -> String {
        let Some(((w, h, _), f)) = pm.port_size(feat).zip(pm.feats.iter().find(|f| f.name == feat).and_then(|f| f.instances.first()).map(|i| i.frame)) else { return String::new() };
        let half = |a: f64, b: f64| (a * (w / 2.0 + PLUG_ROUND)).abs() + (b * (h / 2.0 + PLUG_ROUND)).abs();
        let r = |v: f64| trim1((v * 10.0).round() / 10.0);
        let span: Vec<String> = [("x", f.origin.x, half(f.x.x, f.y.x), f.z.x), ("y", f.origin.y, half(f.x.y, f.y.y), f.z.y), ("z", f.origin.z, half(f.x.z, f.y.z), f.z.z)]
            .into_iter()
            .filter(|(_, _, _, out)| out.abs() < 0.5)
            .map(|(n, o, d, _)| format!("{n} {}..{}", r(o - d), r(o + d)))
            .collect();
        let line = if blocker == "the table" { String::new() } else { format!("; `plug_room = cut fit({}.{feat})` in `{blocker}` makes that room", pm.name) };
        format!("; it needs {} clear{line}", span.join(", "))
    }

    /// The lowest level the design reaches: the table it stands on. Infinite when there is
    /// none (`mounted on wall`, or nothing here is made: a lone part from the catalogue).
    pub fn lowest(&self) -> f64 {
        if self.mounted || self.parts.iter().all(|p| p.given) {
            return f64::INFINITY;
        }
        (0..self.parts.len()).filter(|&i| !self.parts[i].outside()).filter_map(|i| self.parts.bounds(i)).map(|b| b.0.z).fold(f64::INFINITY, f64::min)
    }

    /// `ray_hits` at part `i`.
    pub fn rays(&self, i: usize, o: Vec3, d: Vec3) -> Vec<(f64, ploceus_kernel::FaceId)> {
        let Some(b) = &self.parts[i].body else { return Vec::new() };
        cache::memo(|| reads::Fp::new("ray").key(self.parts.body(i)).of(&o).of(&d).end(), || ploceus_kernel::ray_hits(b, o, d))
    }
}

/// The line a feature is written on (a part's own line if it is not found): one report per
/// feature, not one per part.
pub fn feat_span(file: &File, part: &str, feat: &str) -> ploceus_lang::Span {
    file.items
        .iter()
        .find_map(|i| if let Item::Part(p) = i && p.name.name == part { Some(p.features.iter().find(|f| f.name.name == feat).map_or(p.name.span, |f| f.span)) } else { None })
        .unwrap_or_default()
}

impl Ev {
    /// Part `i` built again from other lines (`p`), with the values, components and folder of the
    /// file it is in, and moved to where it went.
    pub fn again(&mut self, p: &ploceus_lang::ast::Part, i: usize) -> PartModel {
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

/// An evaluation failure: a diagnostic to report, or a dependency on a feature that failed.
pub enum Fail {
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

impl Ev {
    /// A copy to work on another thread with: all that is built and named so far, its own notes,
    /// and no problems.
    pub fn copy(&self) -> Ev {
        let reads = reads::Reads::new();
        Ev {
            valueless: Vec::new(),
            vars: self.vars.with(&reads),
            parts: self.parts.with(&reads),
            part_index: self.part_index.with(&reads),
            diags: Vec::new(),
            components: self.components.with(&reads),
            comp_cache: self.comp_cache.clone(),
            building: self.building.clone(),
            base_dir: self.base_dir.clone(),
            comp_origin: self.comp_origin.clone(),
            around: self.around,
            text_key: self.text_key,
            sources: self.sources.clone(),
            scopes: self.scopes.iter().map(|v| v.with(&reads)).collect(),
            part_unit: self.part_unit.clone(),
            homes: self.homes.clone(),
            unit_built: self.unit_built.clone(),
            unit_at: self.unit_at.clone(),
            here: self.here,
            sim_checks: Vec::new(),
            as_written: Vec::new(),
            swell: None,
            sim_variant: self.sim_variant,
            run: self.run.clone(),
            mounted: self.mounted,
            endless: self.endless.clone(),
            held_loads: self.held_loads.clone(),
            screwed: self.screwed.clone(),
            one_thing: self.one_thing.clone(),
            bought: self.bought.clone(),
            precise: self.precise.clone(),
            reads,
        }
    }
}
