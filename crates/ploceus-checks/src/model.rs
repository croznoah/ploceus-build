//! What a build gives.

use crate::*;
use ploceus_lang::{Diag, Severity};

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
    pub welds: Vec<reports::Weld>,
    /// How exact its parts are to be made: datums, tolerances, surface finish.
    pub precise: Vec<precision::Precise>,
    /// Each `variant name { param: value }`, built and checked like the design.
    pub variants: Vec<reports::VariantReport>,
    /// Each made part as it prints: its side down, what it needs there, its mass.
    pub prints: Vec<printing::PartPrint>,
    /// Pairs of parts that print together, already assembled (N0302).
    pub in_place: Vec<(String, String)>,
    /// Each part made another way, looked over for that.
    pub makings: Vec<making::Making>,
    /// Each loaded, held part's strength, by load case (empty when nothing is loaded).
    pub strength: Vec<reports::Strength>,
    /// How hot each part gets, by load case (empty when nothing heats them).
    pub heat: Vec<reports::HeatMap>,
    /// Something heats them, and how hot they get was not worked out ([`asked::HEAT`]).
    pub heat_waits: bool,
    /// What each check on `studies` was asked and which load case was the worst, to show it again.
    pub studied: Vec<reports::Studied>,
    /// Warnings an `accept` line took out of the count, each with its reason (listed as notes).
    pub accepted: Vec<reports::Accepted>,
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
