//! The Model tab on Checks: what the build found, sorted into a few plain questions with one answer
//! each, and the setup behind them. The 3D solve that colours the model runs on its own and
//! never changes the design; loads and supports edited here are written to it.
mod answers;
mod faults;
mod field;
mod forms;
mod opening;
mod panel;
mod parts;
mod runs;
pub(crate) mod sight;
pub(crate) mod source;
mod strained;
mod strength;
mod study;
mod together;
mod tested;
mod fatigue;
mod flexing;
mod spare;
mod heat;
mod motion;
mod moves;
mod stability;
mod hot;
mod vibration;
mod viewport;
mod water;
mod welds;

pub(crate) use answers::{Group, case_name, group_of};
pub(crate) use parts::working_badge;
pub(crate) use tested::{How, title as part_title};

pub(crate) use answers::unmade_spot;
pub(crate) use panel::spoken;

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, CursorIcon, Id, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use glam::Vec3;

use crate::app::App;
use ploceus_eval::studies::{Ask, Course};
use crate::data::ModelKind;
use crate::icons;
use crate::model_view::deck;
use crate::model_view::fit::{self, Fit};
use crate::real::{Build, Check};
use crate::theme::{Theme, hex, mix, mono, sans};
use crate::viewer::{Camera, RenderOpts, View};
use crate::widgets::{self, lerp_color};

/// What the panel shows.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
enum Page {
    #[default]
    List,
    /// One check: the parts it was made of.
    Group(answers::Group),
    /// What it found of one part ("" for the whole design).
    Part(answers::Group, &'static str),
}

impl Page {
    fn group(self) -> Option<answers::Group> {
        match self {
            Page::List => None,
            Page::Group(g) | Page::Part(g, _) => Some(g),
        }
    }
    fn part(self) -> Option<&'static str> {
        if let Page::Part(_, p) = self { Some(p) } else { None }
    }
    /// How far in it is from the list.
    fn depth(self) -> u8 {
        match self {
            Page::List => 0,
            Page::Group(_) => 1,
            Page::Part(..) => 2,
        }
    }
}

#[derive(Default)]
struct Sim {
    view: View,
    /// The parts the view was last pointed at (none: all).
    framed: Vec<&'static str>,
    /// The check whose marker is picked out in the view.
    selected: Option<usize>,
    form: Form,
    page: Page,
    /// The page going out, and when the one shown was opened.
    leaving: Option<(Page, f64)>,
    /// How tall each page was when last drawn.
    heights: HashMap<Page, f32>,
    /// The design does not build, and there is no earlier one to show.
    nothing: bool,
    /// What the page is about does not hold, so where it is worst has the colour of it.
    strained: bool,
    /// What each check found of each part, for the build shown.
    found: std::rc::Rc<Vec<tested::Found>>,
    /// The pictures on a check's page.
    shots: parts::Shots,
    /// The part whose picture is pointed at.
    near_part: Option<&'static str>,
    /// The size the model shows, of the cards on the page of its size: along x, y or z.
    sizes: crate::model_view::figure::Shows<usize>,
    /// All of a long page's parts or rows show.
    all_shown: bool,
    /// A part's page to open, by its name in the source ("": the first), once its check is there.
    wants_part: Option<String>,
    // What is open on the pages (it stays so from page to page).
    assume_open: bool,
    solver_open: bool,
    notes_open: bool,
    wants_mesh: bool,
    wants_hidden: Option<usize>,
    wants_open: Option<usize>,
    // What the view leaves out.
    hidden: HashSet<String>,
    /// Whether the mesh is drawn over the colours, once that is picked.
    mesh: Option<bool>,
    /// The places the page lists, what they were worked out for, and the one picked.
    spots: Vec<answers::Spot>,
    /// What of the part moves most in the load shown.
    farthest: String,
    spots_of: Option<(Page, u128)>,
    /// They were just listed (again, for a part gone back to): the page picks its own anew.
    relisted: bool,
    /// The faces each of them is about, on the page of how the parts are made.
    lit: Vec<answers::Lit>,
    spot: usize,
    /// Turn to the place picked (true: and go up to it).
    look: Option<bool>,
    /// What is cut away to show it, where nothing else does.
    cut: Option<(Vec3, f32)>,
    /// The callout's way from the place before to the one picked, and when it set off.
    callout: Option<(Vec3, Vec3, f64)>,
    /// Frame the model again, gliding there.
    refit: bool,
    /// The view is close up at a place picked: what is shown next is seen whole again.
    near: bool,
    /// The colours of the load case before, shown until those of this one are in: most come
    /// from an earlier solve, within a few frames.
    past: Option<(field::Study, f64)>,
    /// The warning whose place the view shows, instead of a reading's.
    fault: Option<faults::Fault>,
    /// What the page of a load listed last: it stays up for as long as the view of it does.
    listed: strength::Listed,
    shook: vibration::Shook,
    heated: heat::Heated,
    tired: fatigue::Tired,
    hot: hot::Hot,
    joined: together::Joined,
    welded: welds::Seen,
    bent: flexing::Bending,
    sparing: spare::Sparing,
    moving: motion::Moving,
    standing: stability::Standing,
    wet: water::Wet,
    /// How much of what a part does not need is taken away in the view (1: all of it).
    gone: f32,
    /// Where each support holds, for the build and load case shown.
    held: Vec<(String, viewport::Hold)>,
    held_of: Option<(u32, String)>,
    /// The metric's list is open, and the controls for how it bends.
    metric_open: bool,
    /// The view was turned to look from below.
    below: bool,
    /// Why the last edit was not written.
    slip: Option<String>,
    /// Whether the mesh was put away: until then it is drawn over the design, as the paths are on Motion.
    bare: bool,
    build: Option<u32>,
    choice: usize,
    /// The load case was picked, not chosen for its result.
    chosen: bool,
    /// A load case to show, by its name in the source, as soon as the build has it.
    wanted: Option<String>,
    case: usize,
    metric: field::Metric,
    source: Option<Source>,
    /// The check whose study the page shows, else which of those that fit the design.
    subject: Option<usize>,
    /// Checks this design was solved for already, by their text: one that stays without an answer is
    /// not solved over and over.
    sought: HashSet<String>,
    /// The text of the design those are of.
    sought_of: String,
    /// The build shown before, to tell what another one says otherwise.
    last: Option<std::sync::Arc<Build>>,
    /// The text of the last build shown, as its revision.
    built_of: String,
    offer: usize,
    /// How the heat page was asked to show it: settled, or over time (None: as its checks ask).
    course: Option<Option<Course>>,
    /// The heat case picked there, of those the build has.
    warm: Option<usize>,
    /// Shown so far through, and not played; the place and the shape to show (screenshots).
    hold: Option<f32>,
    wants_spot: Option<usize>,
    wants_go: Option<bool>,
    wants_fault: Option<usize>,
    wants_card: Option<usize>,
    /// What the part moved runs into, whose card on the Motion page is asked for.
    wants_hit: Option<String>,
    wants_gone: Option<f32>,
    wants_made: bool,
    study: field::Study,
    archive: runs::Archive,
    sample: Option<(Vec3, f32)>,
    fraction: f32,
    amplification: f32,
    phase: f32,
    playing: bool,
    /// How far the colours are in, as last drawn, and the part they are of (none: of several).
    bloom: f32,
    only: Option<&'static str>,
    /// The page has turned the view: the one to go back to as Checks is left, and the page's own
    /// for when it is back.
    steered: bool,
    before: Option<Camera>,
    kept: Option<Camera>,
}
/// What the colours on the model come from, on the pages that have them.
#[derive(Clone, Debug, PartialEq)]
enum Source {
    /// A part's stress in a load case.
    Load(&'static str, String),
    /// The same, held against how long a check asks it to last.
    Wear(field::Lasting),
    /// How hot the parts get in a case, or how they get there, told of one of them.
    /// `None` where the design has it, or in a place a check puts it.
    Heat(String, Option<(Course, &'static str)>, Option<&'static str>),
    /// One of the studies with a page of its own.
    Study(study::Asked),
}
impl Source {
    /// The part it is of and its case (no part: all of them).
    fn of(&self) -> (&str, &str) {
        match self {
            Source::Load(part, case) => (part, case),
            Source::Wear(l) => (l.part, &l.case),
            Source::Heat(case, ..) => ("", case),
            Source::Study(a) => (a.part, &a.case),
        }
    }
    /// Both of these are colours of the same strength solve.
    fn alike(&self, other: &Source) -> bool {
        let stress = |s: &Source| matches!(s, Source::Load(..) | Source::Wear(_));
        self == other || stress(self) && stress(other) && self.of() == other.of()
    }
    /// What its places are the highest of.
    fn metric(&self) -> field::Metric {
        use field::Metric;
        match self {
            Source::Load(..) => Metric::Stress,
            Source::Wear(_) => Metric::Wear,
            Source::Heat(..) => Metric::Temperature,
            Source::Study(a) => match a.ask {
                Ask::Rings(_) => Metric::Swing,
                Ask::Hot(_) | Ask::Holds { .. } | Ask::Shakes(_) | Ask::Welds(_) => Metric::Used,
                Ask::Bends => Metric::Stretch,
                Ask::Spares { .. } => Metric::Spare,
            },
        }
    }
}

impl Sim {
    /// What was solved for already is of this text of the design: of another, nothing was.
    fn seek_in(&mut self, revision: &str) {
        if self.sought_of != revision {
            self.sought_of = revision.into();
            self.sought.clear();
        }
    }
    /// Whether the view marks a reading's place: not a check's, nor a warning's.
    fn on_spot(&self) -> bool {
        // (Nor one on a part that is partly gone.)
        self.selected.is_none() && self.fault.is_none() && self.gone <= 0.
    }
    /// What the run of this page found. (A part with nothing to solve has none: what is still there
    /// is of the page before.)
    fn told(&self) -> Option<std::sync::Arc<study::Told>> {
        self.source.as_ref()?;
        self.study.result.as_ref()?.told.clone()
    }
    /// What its colours are called: of a weld loaded over and over, they are of how often it takes that.
    fn called(&self, m: field::Metric) -> &'static str {
        let often = || self.study.result.as_ref()?.told.as_ref()?.welded.as_ref()?.cycles;
        if m == field::Metric::Used && often().is_some() { field::Metric::Wear.name() } else { m.name() }
    }
    /// Whether the mesh is over the colours. (Until it is picked, it stays off those that are of
    /// what is under it.)
    fn meshed(&self) -> bool {
        let welds = self.study.result.as_ref().is_some_and(|f| f.kind == field::Kind::Welds);
        self.mesh.unwrap_or(!(self.gone > 0. || welds && self.metric == field::Metric::Used))
    }
    /// The mesh is drawn, or not: over the design and over the colours alike.
    fn show_mesh(&mut self, on: bool) {
        (self.bare, self.mesh) = (!on, Some(on));
    }
    /// The colours the page's places are of (how far it moves has one peak, and no list).
    fn at_peaks(&mut self) {
        if self.metric == field::Metric::Displacement || matches!(self.source, Some(Source::Study(_))) {
            self.metric = self.source.as_ref().map_or(field::Metric::Stress, |s| s.metric());
        }
    }
    /// Of places just listed, the one marked. (Which a screenshot may ask for.)
    fn first_spot(&mut self, own: Option<usize>) {
        let asked = if self.spots.is_empty() { None } else { self.wants_spot.take().filter(|&i| i < self.spots.len()) };
        self.spot = asked.or(own).unwrap_or(0);
        if asked.is_some() {
            self.look = self.wants_go.take().or(self.look);
        }
    }
    /// The colours are to come from `source` now: those of another go.
    fn colour_from(&mut self, source: Source) {
        if self.source.as_ref() == Some(&source) {
            return;
        }
        let fits = match &self.study.of {
            Some(of) => of.alike(&source),
            None => matches!(source, Source::Load(..) | Source::Wear(_)) && self.study.current.as_ref().is_some_and(|r| (r.part.as_str(), r.case.as_str()) == source.of()),
        };
        if !fits && (self.study.current.is_some() || self.study.error.is_some()) {
            self.reset_field();
        }
        self.metric = match (&source, self.metric) {
            (Source::Load(..), field::Metric::Displacement) => field::Metric::Displacement,
            (s, _) => s.metric(),
        };
        self.sample = None;
        self.source = Some(source);
    }
    /// Keep to a page there is: a check of one part has no page of them to pick from, and a part
    /// may be gone from the build. On the strength page the load shown is one of the part's.
    fn settle(&mut self, found: &[tested::Found], choices: &[(usize, &'static str)], held: &[answers::Case], now: f64) {
        if self.study.busy() && self.study.of.is_none() {
            return;
        }
        let Some(g) = self.page.group() else { return };
        let Some(f) = found.iter().find(|f| f.group == g) else {
            self.page = Page::List;
            return;
        };
        if let Some(name) = self.wants_part.take()
            && let Some(p) = if name.is_empty() { f.parts.first() } else { f.part(&name) }
        {
            self.page = Page::Part(g, p.part);
        }
        if self.page.part().is_none_or(|p| f.part(p).is_none()) {
            self.page = f.page();
        }
        if let Page::Part(answers::Group::Strength, part) = self.page
            && choices.get(self.choice).is_none_or(|c| c.1 != part)
        {
            let worst = (0..choices.len()).filter(|&i| choices[i].1 == part).min_by(|&x, &y| {
                let of = |i: usize| (held[i].status, held[i].safety.unwrap_or(f64::INFINITY));
                of(x).partial_cmp(&of(y)).unwrap_or(std::cmp::Ordering::Equal)
            });
            if let Some(k) = worst {
                let chosen = self.chosen;
                self.pick_case(k, choices, now);
                self.chosen = chosen;
            }
        }
    }
    fn go(&mut self, page: Page, now: f64) {
        if page != self.page {
            self.leaving = Some((self.page, now));
            self.spot = 0;
            self.gone = 0.;
            self.fault = None;
            self.cut = None;
            self.callout = None;
            self.all_shown = false;
            self.near_part = None;
            self.sizes.clear();
            self.warm = None;
            self.refit |= std::mem::take(&mut self.near);
            self.subject = None;
            self.offer = 0;
            self.course = None;
        }
        self.page = page;
        self.selected = None;
        self.slip = None;
        self.form.picking = false;
    }
    /// Show another load case.
    fn pick_case(&mut self, i: usize, choices: &[(usize, &str)], now: f64) {
        self.cut = None;
        self.refit |= std::mem::take(&mut self.near);
        self.chosen = true;
        let same = choices.get(self.choice).zip(choices.get(i)).is_some_and(|(a, b)| a.1 == b.1);
        self.choice = i;
        let past = Some(std::mem::take(&mut self.study)).filter(|s| same && s.result.is_some());
        let spots = std::mem::take(&mut self.spots);
        self.reset_field();
        if let Some(past) = past {
            self.past = Some((past, now));
            self.spots = spots;
        }
    }
    fn picking(&self) -> bool {
        self.form.picking
    }
    /// Show what another check of the page asks.
    fn pick_check(&mut self, i: usize, asks: study::Asked, now: f64) {
        self.subject = Some(i);
        (self.selected, self.fault, self.sample) = (None, None, None);
        self.all_shown = false;
        self.switch(Source::Study(asks), now);
    }
    /// Colours of another of the page's cards.
    fn switch(&mut self, source: Source, now: f64) {
        (self.selected, self.fault, self.sample) = (None, None, None);
        if self.source.as_ref() == Some(&source) {
            return;
        }
        // (What is up stays until the other is there, unless that has other colours.)
        let past = Some(std::mem::take(&mut self.study)).filter(|s| s.result.is_some() && self.source.as_ref().is_some_and(|s| s.metric() == source.metric()));
        let spots = std::mem::take(&mut self.spots);
        self.reset_field();
        if let Some(past) = past {
            self.past = Some((past, now));
            self.spots = spots;
        }
    }
    fn reset_field(&mut self) {
        self.study = Default::default();
        self.sample = None;
        self.fraction = 1.;
        self.amplification = 1.;
        self.playing = false;
        self.selected = None;
        self.spot = 0;
        self.spots.clear();
        self.spots_of = None;
    }
}

struct Form {
    open: bool,
    part: String,
    load: String,
    /// `part.feature` the load pushes at (picked in the view, or typed).
    at: String,
    toward: usize,
    limit: String,
    picking: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self { open: false, part: String::new(), load: "2 kg".into(), at: String::new(), toward: 0, limit: "1".into(), picking: false }
    }
}

const TOWARD: [&str; 7] = ["-z (weight)", "+z", "+x", "-x", "+y", "-y", ""];

/// How a design's part does in one load case, for its chat.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Held {
    pub part: String,
    pub case: String,
    /// "Heavy pull".
    pub name: String,
    /// "220 N".
    pub amount: String,
    pub safety: Option<f64>,
    /// It has the margin the design asks for.
    pub good: bool,
    /// The feature it is most stressed at.
    pub place: Option<String>,
}

/// The load cases a part made here is held and loaded in, by their number, with that part.
fn choices(b: &Build) -> Vec<(usize, &'static str)> {
    let cases = b.analysis.as_ref().map(|m| m.loads.as_slice()).unwrap_or_default();
    cases
        .iter()
        .enumerate()
        .flat_map(|(index, c)| {
            b.parts
                .iter()
                .filter(move |p| {
                    p.made_here()
                        && c.supports.iter().any(|s| s.part == p.name)
                        && (c.loads.iter().any(|l| l.part == p.name) || c.gravity.as_ref().is_some_and(|g| g.parts.iter().any(|x| x.0 == p.name)))
                })
                .map(move |p| (index, p.name))
        })
        .collect()
}

/// How a simulation came out, for the design's chat: the worst of what it was asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Told {
    pub group: Group,
    pub how: How,
}

/// How checks that were just solved came out, by their simulation, judged as Checks does. `asked`:
/// their text, whether they passed, and what was found.
pub(crate) fn came_out(b: &Build, asked: &[(String, Option<bool>, String)]) -> Vec<Told> {
    let mut out: Vec<Told> = Vec::new();
    for (text, pass, detail) in asked {
        let c = Check { text: text.clone(), pass: *pass, detail: detail.clone(), waits: false, with: vec![] };
        let (group, how) = (group_of(text), tested::how(b, &c, &read(&c, b)));
        match out.iter_mut().find(|t| t.group == group) {
            Some(t) => t.how = t.how.min(how),
            None => out.push(Told { group, how }),
        }
    }
    out.retain(|t| tested::SIMULATIONS.contains(&t.group) && !matches!(t.how, How::Untested | How::Plain));
    out
}

/// Every simulation of a design that was made, as the last build found it.
pub(crate) fn told(kind: crate::data::ModelKind) -> Vec<Told> {
    let Some(b) = crate::real::get(kind) else { return Vec::new() };
    let reads: Vec<_> = b.checks.iter().map(|c| read(c, &b)).collect();
    let (summary, choices) = (answers::summary(&b, &reads), choices(&b));
    let several = choices.iter().any(|c| c.1 != choices[0].1);
    let cases = b.analysis.as_ref().map(|m| m.loads.as_slice()).unwrap_or_default();
    let held: Vec<_> = choices.iter().map(|&(i, part)| answers::case(&b, part, &cases[i].name, several)).collect();
    let found = tested::all(&b, &reads, &summary, &held);
    // (In the order of the list. What was not solved says nothing yet.)
    let how = |f: &tested::Found| match f.how() {
        How::Unsolved | How::Untested | How::Plain => None,
        how => Some(Told { group: f.group, how }),
    };
    tested::SIMULATIONS.iter().filter_map(|g| found.iter().find(|f| f.group == *g && !f.untested)).filter_map(how).collect()
}

/// Every load case of a design, as the last build found it.
pub(crate) fn held(kind: crate::data::ModelKind) -> Vec<Held> {
    let Some(b) = crate::real::get(kind) else { return Vec::new() };
    let of = |c: answers::Case| {
        let at = b.strength.iter().find(|s| s.part == c.part && s.case == c.case).and_then(|s| s.answer.as_ref()).map(|a| Vec3::new(a.stress_at.x as f32, a.stress_at.y as f32, a.stress_at.z as f32));
        let place = at.and_then(|at| answers::feature_at(b.part(&c.part)?, at));
        Held { part: c.part, case: c.case, name: c.name, amount: c.amount, safety: c.safety, good: !c.status.trouble(), place }
    };
    answers::cases(&b).into_iter().map(of).collect()
}

#[derive(Default)]
pub struct SimulationState {
    sims: HashMap<u32, Sim>,
    /// Checks was drawn since [`ahead`] last looked: it solves what its page needs first by itself.
    live: bool,
}

impl SimulationState {
    /// Free the pictures kept of a design that is no longer shown (`open`: the ones that are).
    pub(crate) fn forget(&mut self, kind: ModelKind, open: &[u32], rs: &egui_wgpu::RenderState) {
        for (_, s) in self.sims.iter_mut().filter(|(id, s)| s.shots.of(kind) && !open.contains(id)) {
            s.shots.clear(rs);
        }
    }

    /// The view drawn on Checks, once it is still.
    pub(crate) fn view(&self, design: u32) -> Option<&View> {
        self.sims.get(&design).map(|s| &s.view).filter(|v| v.target.is_some() && v.still())
    }

    /// Checks opens on a view that is at `cam`: where its page had turned it, if it had.
    pub(crate) fn enter(&mut self, design: u32, cam: Camera) -> Option<Camera> {
        let sim = self.sims.entry(design).or_default();
        sim.before = Some(cam);
        sim.steered = sim.kept.is_some();
        sim.kept.take()
    }

    /// Checks is left with the view at `cam`: where to turn it back to, if a page had turned it.
    pub(crate) fn leave(&mut self, design: u32, cam: Camera) -> Option<Camera> {
        let sim = self.sims.entry(design).or_default();
        if !std::mem::take(&mut sim.steered) {
            return None;
        }
        sim.kept = Some(cam);
        sim.before.take()
    }

    /// Show a load case of a design on the Strength page (from its chat).
    pub(crate) fn open_case(&mut self, design: u32, case: Option<&str>, now: f64) {
        let sim = self.sims.entry(design).or_default();
        sim.go(Page::Group(answers::Group::Strength), now);
        sim.wanted = case.map(String::from);
    }

    /// Show what a simulation found (from its chat).
    pub(crate) fn open_check(&mut self, design: u32, group: Group, now: f64) {
        let sim = self.sims.entry(design).or_default();
        let page = sim.found.iter().find(|f| f.group == group).map_or(Page::Group(group), |f| f.page());
        sim.go(page, now);
    }

    /// Show what a part runs into as it moves (from the Motion menu): the card of `other`, as the
    /// build's collision names it, or that part's first.
    pub(crate) fn open_hit(&mut self, design: u32, part: &'static str, other: Option<String>, now: f64) {
        let sim = self.sims.entry(design).or_default();
        sim.go(Page::Part(answers::Group::Motion, part), now);
        // (It comes from another menu, not from the page Checks was left on.)
        sim.leaving = None;
        sim.wants_hit = other;
    }

    /// Whether what is on the model is of the build `of` (its revision), all there and still.
    pub(crate) fn settled(&self, design: u32, of: &str) -> bool {
        self.sims.get(&design).is_some_and(|s| s.built_of == of && s.study.result.is_some() && !s.study.busy() && !s.playing && s.fraction == 1.)
    }

    /// Whether something it shows is still being solved.
    pub(crate) fn working(&self, design: u32) -> bool {
        self.sims.get(&design).is_some_and(|s| s.study.busy())
    }

    /// Have it bend and come back, over and over, from as far as it is bent now.
    pub(crate) fn sway(&mut self, design: u32) {
        if let Some(s) = self.sims.get_mut(&design) {
            (s.playing, s.phase) = (true, 0.5);
        }
    }

    /// `PLOCEUS_ACT=check:strength` (or a group's name, `assume`, `case:<name>`, …), for screenshots.
    pub(crate) fn act(&mut self, design: u32, arg: &str) {
        let sim = self.sims.entry(design).or_default();
        match arg {
            "assume" => sim.assume_open = !sim.assume_open,
            // `hide:1`: the second of the loads and supports listed.
            _ if arg.starts_with("hide:") => sim.wants_hidden = arg[5..].parse().ok(),
            "details" => sim.solver_open = !sim.solver_open,
            "notes" => sim.notes_open = true,
            "mesh" => sim.wants_mesh = true,
            // `part:arm`: that part's page of the check, `first`: the one that did worst.
            "first" => sim.wants_part = Some(String::new()),
            "all" => sim.all_shown = true,
            // `side:2`: as clicking the card of the height.
            _ if arg.starts_with("side:") => sim.sizes.picked = arg[5..].parse().ok(),
            _ if arg.starts_with("part:") => sim.wants_part = Some(arg[5..].into()),
            _ if arg.starts_with("open:") => sim.wants_open = arg[5..].parse().ok(),
            "metric" => sim.metric_open = !sim.metric_open,
            "moved" => sim.metric = field::Metric::Displacement,
            "warming" => sim.course = Some(Some(Course::Warms)),
            "cooling" => sim.course = Some(Some(Course::Cools)),
            // `take:0.5`: the slider that takes material away is half way.
            _ if arg.starts_with("take:") => sim.wants_gone = arg[5..].parse().ok(),
            // `make`: and it is asked for.
            "make" => sim.wants_made = true,
            // `spot:2`: the third place in the list, once it is there; `at:0.6`: so far through.
            _ if arg.starts_with("spot:") => sim.wants_spot = arg[5..].parse().ok(),
            // `go:2`: the same, and its locator is clicked; `mark:2`: its row is.
            _ if arg.starts_with("go:") => (sim.wants_spot, sim.wants_go) = (arg[3..].parse().ok(), Some(true)),
            _ if arg.starts_with("mark:") => (sim.wants_spot, sim.wants_go) = (arg[5..].parse().ok(), Some(false)),
            // `fix:0`: the first under "The fix" that has a place.
            _ if arg.starts_with("fix:") => sim.wants_fault = arg[4..].parse().ok(),
            _ if arg.starts_with("at:") => sim.hold = arg[3..].parse().ok(),
            // `card:5`: the card of that check is clicked, once the page has it.
            _ if arg.starts_with("card:") => sim.wants_card = arg[5..].parse().ok(),
            _ if arg.starts_with("of:") => sim.subject = arg[3..].parse().ok(),
            // `case:heavy_pull`, once the build is there.
            _ if arg.starts_with("case:") => sim.wanted = Some(arg[5..].into()),
            _ => {
                if let Some(g) = answers::Group::ALL.into_iter().find(|g| g.name().to_lowercase().starts_with(arg)) {
                    sim.go(Page::Group(g), 0.);
                    sim.leaving = None;
                }
            }
        }
    }
}

// ---------------------------------------------------------------- reading the build

/// What a check says, picked out of its text and detail (the digest's wording).
struct Read {
    /// The part it measures (`moves(hook, …)` → `hook`), when that part is in the build.
    part: Option<&'static str>,
    /// The measured value, "0.91 mm".
    value: Option<String>,
    /// Where the load pushes, the force and the way it pushes.
    load: Option<(Vec3, String, Vec3)>,
    /// Where the result is ("near (…)").
    at: Option<Vec3>,
    /// Why it could not be made, or nothing.
    why: String,
}

fn triple(s: &str) -> Option<Vec3> {
    let s = s.strip_prefix('(')?;
    let end = s.find(')')?;
    let v: Vec<f32> = s[..end].split(',').filter_map(|x| x.trim().parse().ok()).collect();
    (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]))
}

fn dir(word: &str) -> Option<Vec3> {
    Some(match word.trim().trim_end_matches([')', ',']) {
        "+x" | "x" => Vec3::X,
        "-x" => -Vec3::X,
        "+y" | "y" => Vec3::Y,
        "-y" => -Vec3::Y,
        "+z" | "z" | "up" => Vec3::Z,
        "-z" | "down" => -Vec3::Z,
        _ => return None,
    })
}

fn read(c: &Check, b: &Build) -> Read {
    let part = c.text.split_once('(').and_then(|(_, r)| r.split([',', ')']).next()).map(str::trim).and_then(|n| b.part(n)).map(|p| p.name);
    let value = c.detail.split_once(" is ").map(|(_, r)| {
        let end = r
            .find([':', ',', '('])
            .unwrap_or(r.len())
            .min(r.find(" under ").unwrap_or(r.len()))
            .min(r.find(" at ").unwrap_or(r.len()))
            .min(r.find(" for ").unwrap_or(r.len()))
            .min(r.find(" through ").unwrap_or(r.len()))
            .min(r.find(" after ").unwrap_or(r.len()))
            .min(r.find(" to ").unwrap_or(r.len()))
            .min(r.find(" [").unwrap_or(r.len()))
            // ("4.25 in case resting, the worst of 3")
            .min(r.find(" in case ").unwrap_or(r.len()));
        // ("66.1 °C 5 min after …": the second is when.)
        let said = r[..end].trim();
        match said.match_indices(' ').nth(1) {
            Some((i, _)) if said[i + 1..].starts_with(|c: char| c.is_ascii_digit()) => said[..i].to_string(),
            _ => said.to_string(),
        }
    });
    let load = c.detail.split_once("under ").and_then(|(_, r)| {
        let (force, rest) = r.split_once(" at ")?;
        let p = triple(rest)?;
        let toward = c.text.split_once("toward:").and_then(|(_, r)| r.split_whitespace().next()).and_then(dir).unwrap_or(-Vec3::Z);
        Some((p, force.to_string(), toward))
    });
    let at =
        c.detail.split_once("near ").and_then(|(_, r)| triple(r)).or_else(|| c.detail.split_once(" is ")?.1.split_once(" at ").and_then(|(_, r)| triple(r)));
    Read { part, value: value.filter(|v| !v.is_empty() && v.len() < 24), load, at, why: if c.pass.is_none() && !c.detail.is_empty() { answers::why_not(b, c) } else { String::new() } }
}

// ---------------------------------------------------------------- the tab

type Case = ploceus_eval::loads::LoadCase;

/// A speed as its page has it: "440 Hz".
pub(crate) fn hz(x: f64) -> String {
    format!("{} Hz", answers::figures(x))
}

/// Data shared by the viewport and panel during one frame.
struct Frame<'a> {
    project: &'a crate::data::Project,
    build: &'a Build,
    reads: &'a [Read],
    valid: bool,
    building: bool,
    case: Option<&'a Case>,
    /// The parts its loads and supports are marked on.
    parts: &'a [&'static str],
    choices: &'a [(usize, &'static str)],
    /// The same, with how each holds.
    cases: &'a [answers::Case],
    summary: &'a answers::Summary,
    found: &'a [tested::Found],
    /// The check the page is about, and only what it asks of the part when it is about one.
    here: Option<&'a answers::Answer>,
    /// The parts the page is about (none: all of them).
    focus: &'a [&'static str],
    /// The design's source as it is now.
    text: &'a str,
    /// Its simulated checks are being solved, or are about to be.
    solving: bool,
}

#[derive(Default)]
struct Actions {
    ask: Option<String>,
    write: Option<String>,
    export: bool,
    /// Solve the page's checks.
    solve: bool,
}
/// What a warning says, in a few words.
pub(crate) fn warning(d: &crate::real::Diag) -> String {
    answers::warning(d)
}

pub(crate) use answers::lies;

/// What to do about a diagnostic, in a few words.
pub(crate) fn todo(fix: &str) -> String {
    panel::todo(fix)
}

/// The checks that fail, and by how much.
pub(crate) fn failures(b: &Build) -> Vec<(usize, String)> {
    b.checks.iter().enumerate().filter(|(_, c)| c.pass == Some(false)).map(|(i, c)| (i, answers::failure(c, &read(c, b)))).collect()
}

/// What Checks is drawn in: the Model tab's view, as it is this frame.
pub(crate) struct Stage<'a> {
    /// The card's place, and what it leaves for the model, now and once it is as it is to be.
    pub slot: deck::Slot,
    pub free: Rect,
    pub settled: Rect,
    /// Where what is over the foot of the view ends, over the tools there.
    pub foot: f32,
    /// The model as the other modes show it.
    pub base: RenderOpts,
    pub cam: &'a mut Camera,
    pub fits: &'a mut Vec<Fit>,
    pub glide: &'a mut Option<(Camera, Camera, f64)>,
    /// Checks is what the tab is on (it is not going), and it was not drawn the frame before.
    pub live: bool,
    pub fresh: bool,
    /// How much of it shows, over the other modes.
    pub k: f32,
    /// How far the parts are from where they are built.
    pub apart: f32,
    /// How far what is on its card has gone to the side, for what is on a tool's; whether one is
    /// out, and all of the card is that one's.
    pub shift: f32,
    pub aside: bool,
    pub gone: bool,
    /// The size drawn on the model: along which way, and the box it is of.
    pub look: Option<(usize, Vec3, Vec3)>,
    /// How much of the view's foot is not for the model now, and how high the scale over the
    /// tools is (or is to be).
    pub low: f32,
    pub legend: f32,
    /// What a section cuts, when that is not all of the design.
    pub cut: Option<(Vec3, Vec3)>,
    /// The mesh shows; its tool was clicked; so was the one to fit the view.
    pub mesh: bool,
    /// What it shows is being solved.
    pub solving: bool,
    pub press_mesh: bool,
    pub press_fit: bool,
}

impl Stage<'_> {
    /// How much of the view's foot is not for the model once the scale is there.
    pub(crate) fn takes(&self) -> f32 {
        self.free.bottom() - self.foot + if self.legend > 0. { self.legend + 14. } else { 0. }
    }
}

/// Draw Checks over the model: `between` draws the tools and what else goes under the card, and
/// says where the next line at the top of the view goes.
pub(crate) fn show(app: &mut App, ui: &mut Ui, rect: Rect, stage: &mut Stage<'_>, between: &mut dyn FnMut(&mut App, &mut Ui) -> f32) {
    let t = widgets::theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let now = widgets::now(ui);
    // (Nothing built yet: the view says so by itself.)
    let doc = match project.model {
        ModelKind::File { id, .. } => app.docs.get(&id).map(|d| (id, d)),
        _ => None,
    };
    let Some((id, doc, b)) = doc.and_then(|(id, d)| Some((id, d, d.latest.clone()?))) else {
        between(app, ui);
        return;
    };
    let building = doc.building().is_some();
    let testing = doc.testing(None);
    // (While the agent is at it the design is not done: it solves what it wants to know itself.)
    let idle = !app.editor.chat.working_on(project.id);
    let shown = crate::real::get(project.model);

    let mut st = std::mem::take(&mut app.editor.simulation);
    st.live = stage.live;
    let sim = st.sims.entry(project.id).or_default();
    sim.seek_in(&b.revision);
    let reads: Vec<_> = b.checks.iter().map(|c| read(c, &b)).collect();
    let valid = b.errors == 0 && shown.as_ref().is_some_and(|model| std::sync::Arc::ptr_eq(model, &b));
    let cases = b.analysis.as_ref().map(|m| m.loads.as_slice()).unwrap_or_default();
    let choices = choices(&b);
    let open = sim.wants_open.take();
    let fresh = sim.build != Some(doc.builds_done);
    if fresh {
        sim.build = Some(doc.builds_done);
        let was = sim.last.replace(b.clone());
        // More of the same design was solved, and nothing this page shows: it stays as it is.
        let same = was.is_some_and(|w| w.revision == b.revision && sim.page.group().is_none_or(|g| answers::same(&w, &b, g)));
        if !same {
            sim.archive = runs::Archive::open(&doc.path, &b.revision);
            sim.selected = None;
            sim.fault = None;
            sim.warm = None;
            sim.reset_field();
        }
        // (A new text may order its checks another way, and what fails in it comes first.)
        if sim.built_of != b.revision {
            sim.built_of = b.revision.clone();
            sim.subject = None;
        }
        sim.case = sim.case.min(cases.len().saturating_sub(1));
        sim.choice = sim.choice.min(choices.len().saturating_sub(1));
        // The case that matters most, until one is picked.
        if !sim.chosen && (!same || sim.page.group() != Some(answers::Group::Strength)) {
            sim.choice = first_shown(&b, &choices);
        }
    }
    sim.selected = open.or(sim.selected);
    let summary = answers::summary(&b, &reads);
    let several = choices.iter().any(|c| c.1 != choices[0].1);
    let held: Vec<_> = choices.iter().map(|&(i, part)| answers::case(&b, part, &cases[i].name, several)).collect();
    if fresh {
        sim.found = std::rc::Rc::new(tested::all(&b, &reads, &summary, &held));
    }
    let found = sim.found.clone();
    if let Some(name) = sim.wanted.take()
        && let Some(k) = choices.iter().position(|(i, _)| cases[*i].name == name)
    {
        sim.chosen = true;
        if k != sim.choice {
            sim.pick_case(k, &choices, now);
        }
        if sim.page.group() == Some(answers::Group::Strength) {
            sim.page = Page::Part(answers::Group::Strength, choices[k].1);
        }
    }
    sim.settle(&found, &choices, &held, now);
    let here = sim.page.group().and_then(|g| summary.get(g)).map(|a| sim.page.part().map_or_else(|| a.clone(), |p| tested::of_part(&b, &reads, a, p)));
    let here = here.as_ref();
    // What the page's checks still need: an answer, or (one given elsewhere: by the agent, or on
    // another day) what it is shown with.
    let here_open = here.map(|a| to_solve(&b, a)).unwrap_or_default();
    let next = summary.groups.iter().map(|a| b.waiting(&a.checks)).find(|l| l.iter().any(|t| !sim.sought.contains(t))).unwrap_or_default();
    let solving = testing || idle && valid && here_open.iter().chain(&next).any(|t| !sim.sought.contains(t));
    let busy = sim.study.busy();
    sim.study.poll(&mut sim.archive);
    if busy && !sim.study.busy() {
        sim.sample = None;
        if let Some(f) = &sim.study.result {
            // As it is best seen: small bends larger, and what goes on over time played.
            sim.amplification = f.told.as_ref().map_or(1., |t| t.larger.max(1.));
            sim.phase = 0.;
            sim.playing = f.kind.plays() && sim.hold.is_none();
            sim.fraction = match (f.kind, sim.hold) {
                (k, Some(at)) if k.plays() => at,
                (k, None) if k.plays() => 0.,
                _ => 1.,
            };
            // (Solved again, or for another of its cards, the slider stays where it is.)
            sim.gone = sim.wants_gone.take().unwrap_or(sim.gone);
        }
    }
    let heat = b.analysis.as_ref().map(|m| m.heat.as_slice()).unwrap_or_default();
    let source = here.zip(sim.page.part()).and_then(|(a, part)| match a.group {
        answers::Group::Strength => choices.get(sim.choice).filter(|c| c.1 == part).map(|&(i, part)| Source::Load(part, cases[i].name.clone())),
        answers::Group::Fatigue => found.iter().find(|f| f.group == a.group).and_then(|f| f.part(part)).and_then(|p| fatigue::source(sim, &b, &reads, p)),
        answers::Group::Heat => {
            let own = found.iter().find(|f| f.group == a.group).and_then(|f| f.part(part));
            // (With none of its own to show, that of what the design asks about.)
            own.and_then(|p| heat::source(sim, &b, p)).or_else(|| {
                let course = sim.course.unwrap_or_default().map(|c| (c, part));
                Some(Source::Heat(answers::hot_case(&b, heat, a, sim.subject).filter(|_| own.is_none_or(|p| !p.rows().any(|r| matches!(r.pick, tested::Pick::Check(_) | tested::Pick::Heat(_)))))?, course, None))
            })
        }
        g if g.studied() => study::asked(&b, a, Some(part).filter(|p| !p.is_empty()), sim.subject, sim.offer).map(Source::Study),
        _ => None,
    });
    match source {
        _ if !valid => {}
        // (What it is to show comes with the answers.)
        _ if !here_open.is_empty() && (solving || here.is_some_and(|a| a.group.studied())) => sim.source = None,
        None => sim.source = None,
        Some(source) => {
            if !sim.study.busy() {
                sim.colour_from(source.clone());
            }
            if !building && !sim.study.busy() && sim.study.result.is_none() && sim.study.error.is_none() {
                let (part, case) = source.of();
                sim.study.of = Some(source.clone());
                match &source {
                    Source::Heat(_, course, place) => {
                        if let Some(map) = heat.iter().find(|m| m.case == case) {
                            sim.study.heat(b.clone(), map.clone(), *course, *place, ui.ctx().clone());
                        }
                    }
                    Source::Study(a) => sim.study.study(b.clone(), doc.text.clone(), doc.path.parent().map(|p| p.to_owned()), a.clone(), ui.ctx().clone()),
                    _ => match sim.archive.latest(part, case) {
                        Some(run) => sim.study.restore(run.clone(), &sim.archive, ui.ctx().clone()),
                        None => sim.study.start(b.analysis.clone().unwrap(), part.into(), case.into(), &sim.archive, ui.ctx().clone()),
                    },
                }
            }
            if let (Source::Wear(l), Some(f), Some(m)) = (&source, &mut sim.study.result, &b.analysis) {
                if b.part(l.part).is_some_and(|p| f.wear(m, p, l)) {
                    sim.spots_of = None;
                }
            }
            if let (Source::Load(part, case), Some(f)) = (&source, &mut sim.study.result)
                && let Some(a) = answers::strength_of(&b, part, case)
                && b.part(part).is_some_and(|p| f.judge(p, a))
            {
                sim.spots_of = None;
            }
        }
    }
    // The load case the view marks: the one picked, or on the fatigue page the one that is about.
    let shown_case = match &sim.source {
        Some(Source::Wear(l)) => choices.iter().position(|&(i, part)| part == l.part && cases[i].name == l.case),
        _ => None,
    }
    .unwrap_or(sim.choice);
    let choice = choices.get(shown_case).copied();
    list_spots(sim, &b, now);
    motion::step(sim, &b, &found, ui.ctx(), now);
    stability::step(sim, &b, &found, ui.ctx(), now);
    water::step(sim, &b, &found, ui.ctx(), now);
    let text = doc.text.clone();
    let mut actions = Actions::default();
    sim.nothing = !valid && b.parts.is_empty();
    if sim.nothing {
        sim.page = Page::List;
    }
    let on = sim.page.group().and_then(|g| found.iter().find(|f| f.group == g));
    sim.strained = match (sim.page, sim.page.part().and_then(|p| on?.part(p))) {
        (Page::Part(answers::Group::Strength, _), Some(_)) if !held.is_empty() => held.get(sim.choice).is_some_and(|c| c.status.trouble()),
        (_, p) => p.is_some_and(|p| p.how.trouble()),
    };
    let focus = here.zip(sim.page.part()).map(|(a, p)| tested::beside(&b, a, p)).unwrap_or_default();
    if stage.live && valid && let (Some(f), None) = (on, sim.page.part()) {
        parts::picture(app, ui, sim, &project, &b, f, &held, building || solving && !here_open.is_empty());
    }
    let place = panel::place(ui, stage.slot, sim);
    // What the marks in the view are of.
    let (case, parts) = match &sim.source {
        Some(Source::Study(a)) => {
            let case = cases.iter().find(|c| c.name == a.case);
            let all = matches!(a.ask, Ask::Holds { .. } | Ask::Welds(_));
            (case, if all { b.parts.iter().map(|p| p.name).collect() } else { vec![a.part] })
        }
        _ => (cases.get(choice.map_or(sim.case, |c| c.0)), choice.iter().map(|c| c.1).collect()),
    };
    let frame = Frame { parts: &parts, project: &project, build: &b, reads: &reads, valid, building, case, choices: &choices, cases: &held, summary: &summary, found: &found, here, focus: &focus, text: &text, solving };
    let mut past = sim.past.take();
    if let Some((study, since)) = &mut past {
        std::mem::swap(study, &mut sim.study);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((*since + 0.41 - now).max(0.)));
    }
    viewport::show(app, ui, rect, stage, sim, &t, &frame, shown.as_deref(), &mut actions.ask);
    if let Some((study, _)) = &mut past {
        std::mem::swap(study, &mut sim.study);
    }
    sim.past = past;
    let y = between(app, ui);
    if stage.live {
        let mut wui = widgets::child(ui, rect, "checks-waits");
        viewport::waits(&mut wui, stage.free.center().x, y, sim, &t);
    }
    let doc = &app.docs[&id];
    let mut cui = widgets::child(ui, rect, "checks-over");
    if stage.aside {
        crate::model_view::inert(&mut cui);
    }
    if !stage.gone {
        if stage.shift != 0. {
            cui.set_clip_rect(rect.intersect(ui.clip_rect()).translate(vec2(-stage.shift, 0.)));
        }
        let by = egui::emath::TSTransform::from_translation(vec2(stage.shift, 0.));
        cui.with_visual_transform(by, |ui| panel::show(ui, &place, &mut app.editor.model.deck, sim, &t, &frame, &mut actions));
    }
    let Actions { ask, write, export, solve } = actions;
    if export {
        let result = report(&doc.path, &b, sim);
        app.notify(result.unwrap_or_else(|e| format!("Report export failed · {e}")));
    }
    if solve {
        sim.sought.retain(|t| !here_open.contains(t));
    }
    // One lot at a time: the page's own, and once that is shown the rest of the list.
    let lot = if here_open.iter().any(|t| solve || !sim.sought.contains(t)) { &here_open } else { &next };
    if valid
        && !building
        && !testing
        && (solve || stage.live && idle)
        && !lot.is_empty()
        && (std::ptr::eq(lot, &here_open) || !sim.study.busy() && !sim.shots.busy())
        && let Some(doc) = app.docs.get_mut(&id)
    {
        sim.sought.extend(lot.iter().cloned());
        doc.test(ui.ctx(), lot.clone());
    }
    if let Some(prompt) = ask {
        app.editor.side_open = true;
        app.editor.chat.suggest(&prompt);
    }
    // A new check goes into the source; the design rebuilds from it.
    if let Some(line) = write
        && let Some(doc) = app.docs.get_mut(&id)
    {
        let clean = !doc.dirty();
        if !doc.text.is_empty() && !doc.text.ends_with('\n') {
            doc.text.push('\n');
        }
        doc.text.push_str(&line);
        doc.text.push('\n');
        doc.edited(now);
        let saved =
            if clean { doc.save().map(|_| " and saved").unwrap_or(" (not saved: could not write the file)") } else { " (unsaved, with your other edits)" };
        app.notify(format!("Added {} to the design{saved}", if line.contains('\n') { "the load".into() } else { format!("`{line}`") }));
    }
    app.editor.simulation = st;
}

/// Solve what the open design's checks still wait for, wherever in it the user is: one simulation
/// after another. Answers kept from before are in its build already, and are not solved again.
pub(crate) fn ahead(app: &mut App, ctx: &egui::Context) {
    // (Not in the tour, nor for a screenshot.)
    if std::mem::take(&mut app.editor.simulation.live) || app.editor.tour || cfg!(test) || std::env::var_os("PLOCEUS_SCENE").is_some() {
        return;
    }
    let Some(project) = app.current().map(|p| p.id) else { return };
    let ModelKind::File { id, .. } = app.current().map_or(ModelKind::Empty, |p| p.model) else { return };
    if app.editor.chat.working_on(project) {
        return;
    }
    let Some(doc) = app.docs.get_mut(&id) else { return };
    let Some(b) = doc.latest.clone().filter(|b| b.errors == 0) else { return };
    // (Text that is not saved is still being worked on.)
    if doc.building().is_some() || doc.testing(None) || doc.dirty() {
        return;
    }
    let sim = app.editor.simulation.sims.entry(project).or_default();
    sim.seek_in(&b.revision);
    let lot = next_lot(&b.checks, &sim.sought);
    if !lot.is_empty() {
        sim.sought.extend(lot.iter().cloned());
        doc.test(ctx, lot);
    }
}

/// Of the checks that wait and were not solved for already, those of the first one's simulation.
fn next_lot(checks: &[Check], sought: &HashSet<String>) -> Vec<String> {
    let open = || checks.iter().filter(|c| c.waits && !sought.contains(&c.text));
    let Some(g) = open().next().map(|c| group_of(&c.text)) else { return vec![] };
    open().filter(|c| group_of(&c.text) == g).map(|c| c.text.clone()).collect()
}

/// The checks of a page to solve for it, by their text.
fn to_solve(b: &Build, a: &answers::Answer) -> Vec<String> {
    let Some(m) = &b.analysis else { return vec![] };
    let mut out = b.waiting(&a.checks);
    if a.group.studied() {
        let bare = |c: &&Check| c.pass.is_some() && !m.studied.iter().any(|s| s.check == c.text);
        out.extend(a.checks.iter().map(|&i| &b.checks[i]).filter(bare).map(|c| c.text.clone()));
    }
    if a.group == answers::Group::Heat && m.heat_waits {
        out.push(ploceus_eval::asked::HEAT.into());
    }
    out
}

/// The load case to show first: the one that fails, or comes closest to it.
fn first_shown(b: &Build, choices: &[(usize, &'static str)]) -> usize {
    let loads = b.analysis.as_ref().map(|m| m.loads.as_slice()).unwrap_or_default();
    let safety = |&(i, part): &(usize, &str)| answers::case(b, part, &loads[i].name, false).safety.unwrap_or(f64::INFINITY);
    choices.iter().enumerate().min_by(|x, y| safety(x.1).total_cmp(&safety(y.1))).map_or(0, |x| x.0)
}

/// Work out the places the page lists, when what they come from is another.
fn list_spots(sim: &mut Sim, b: &Build, now: f64) {
    if let Some((_, since)) = &sim.past {
        if sim.study.result.is_none() && sim.study.error.is_none() && now - since < 0.4 {
            return;
        }
        sim.past = None;
        sim.spots.clear();
    }
    use answers::Group as G;
    let part = sim.page.part();
    let solved = |g: G| g.studied() || matches!(g, G::Strength | G::Fatigue | G::Heat);
    let of = match (sim.page.group().filter(|_| part.is_some()), &sim.study.current) {
        (Some(g), Some(run)) if solved(g) && sim.study.result.is_some() && sim.source.is_some() => Some((sim.page, run.id)),
        (Some(G::Printability | G::Making), _) => Some((sim.page, 0)),
        _ => None,
    };
    if of == sim.spots_of {
        return;
    }
    let part = part.unwrap_or_default();
    let g = of.and_then(|o| o.0.group());
    if let Some(t) = sim.study.result.as_ref().filter(|_| g.is_some_and(solved)).and_then(|f| f.told.clone()) {
        sim.spots = t.spots.clone();
        sim.relisted = true;
        if let (Some(G::Vibration | G::HeatStress | G::Flexing), Some(f)) = (g, &sim.study.result) {
            sim.farthest = b.part(part).and_then(|p| answers::feature_at(p, f.peak(1, 0.))).unwrap_or_default();
        }
        sim.spots_of = of;
        sim.first_spot(None);
        return;
    }
    sim.spots = match (g, &sim.study.result, &sim.study.current) {
        (Some(G::Heat), Some(f), _) => answers::heated(f, Some(part).filter(|p| !p.is_empty())),
        (Some(g @ (G::Strength | G::Fatigue)), Some(f), Some(run)) => {
            let m = if g == G::Fatigue { field::Metric::Wear } else { field::Metric::Stress };
            let mut all = answers::stressed(b.part(&run.part), f, m);
            all.truncate(4);
            sim.farthest = b.part(&run.part).and_then(|p| answers::feature_at(p, f.peak(1, 0.))).unwrap_or_default();
            all
        }
        (Some(G::Making), ..) => {
            let (spots, lit) = answers::unmade_spots(b, part);
            sim.lit = lit;
            spots
        }
        (Some(G::Printability), ..) => answers::overhangs(b, Some(part)),
        _ => Vec::new(),
    };
    sim.spots_of = of;
    sim.first_spot(None);
}

fn number(v: f32) -> String {
    if v != 0. && v.abs() < 0.001 { format!("{v:.2e}") } else { trim(v as f64) }
}

pub(crate) fn intersection([a, b, c]: [Vec3; 3], o: Vec3, d: Vec3, clip: Option<(Vec3, f32)>) -> Option<(f32, f32, f32)> {
    let (e1, e2) = (b - a, c - a);
    let h = d.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-9 {
        return None;
    }
    let s = o - a;
    let u = s.dot(h) / det;
    let q = s.cross(e1);
    let v = d.dot(q) / det;
    let dist = e2.dot(q) / det;
    (u >= 0. && v >= 0. && u + v <= 1. && dist > 0. && clip.is_none_or(|(n, k)| (o + d * dist).dot(n) <= k)).then_some((dist, u, v))
}
fn report(path: &std::path::Path, b: &Build, sim: &Sim) -> std::io::Result<String> {
    use std::io::Write;
    let dir = path.with_file_name("exports");
    std::fs::create_dir_all(&dir)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let file = dir.join(format!("{} checks {stamp}.md", crate::export::name(b.design.as_ref(), path)));
    let mut w = std::fs::File::create_new(&file)?;
    writeln!(w, "# Checks report\n\n{}\n", path.display())?;
    writeln!(w, "{} errors · {} warnings\n", b.errors, b.warnings)?;
    if let (Some(f), Some(run)) = (&sim.study.result, &sim.study.current) {
        let (case, part) = (&run.case, &run.part);
        if let Some(t) = &f.told {
            let what = sim.page.group().map_or("Study", |g| g.name());
            writeln!(w, "## {what}{} · {case}\n\n{}\n\n{}\n", if part.is_empty() { String::new() } else { format!(" · {part}") }, t.title, f.stats)?;
            for s in &t.stats {
                writeln!(w, "- {}: {} {} ({})", s.label, answers::figures(s.value as f64), s.unit, answers::lower(&s.sub))?;
            }
            for (k, v) in &t.facts {
                writeln!(w, "- {k}: {v}")?;
            }
            for s in &t.spots {
                writeln!(w, "- {}: {} at ({:.1}, {:.1}, {:.1}) mm", s.name, s.value, s.at.x, s.at.y, s.at.z)?;
            }
            for l in &t.lines {
                writeln!(w, "- `{l}`")?;
            }
        } else if !f.parts.is_empty() {
            writeln!(w, "## Heat · {case}\n\n{}\n\n- Temperature from {} to {} °C", f.stats, number(f.range[0].0), number(f.range[0].1))?;
        } else {
        writeln!(w, "## {part} · {case} · FEA\n\n{}\n", f.stats)?;
        for (i, (name, unit)) in field::METRICS.iter().enumerate() {
            writeln!(w, "- {name} (surface) from {} to {} {unit}", number(f.range[i].0), number(f.range[i].1))?;
        }
        for (label, v) in &f.forces {
            writeln!(w, "- {label} force (N) · X {} · Y {} · Z {}", trim(v[0]), trim(v[1]), trim(v[2]))?;
        }
        }
        for n in &f.notes {
            writeln!(w, "- {n}")?;
        }
    }
    let reads: Vec<_> = b.checks.iter().map(|c| read(c, b)).collect();
    let summary = answers::summary(b, &reads);
    writeln!(w, "\n## {}\n\n{}\n", summary.title, summary.sub)?;
    for a in &summary.groups {
        writeln!(w, "- {} · {} — {}", a.group.name(), a.status.word(), a.line)?;
    }
    writeln!(w, "\nPrint setup: {}", answers::print_line(b))?;
    writeln!(w, "\n## Design checks\n")?;
    for c in &b.checks {
        writeln!(
            w,
            "- {} · `{}` — {}",
            match c.pass {
                Some(true) => "Passed",
                Some(false) => "Failed",
                None if c.waits => "Not solved",
                None if answers::estimate(c) => "Estimate",
                None if answers::unproven(c) => "Not proven",
                None => "Not measured",
            },
            c.text,
            c.detail
        )?;
    }
    if let Some(e) = &sim.study.error {
        writeln!(w, "\nField solve failed · {e}")?;
    }
    writeln!(w, "\n## Build details\n\n```text\n{}\n```", b.digest)?;
    Ok(format!("Exported {}", file.display()))
}
/// The `check` line the form writes, or what is missing.
fn load_line(f: &Form) -> Result<String, String> {
    let load = f.load.trim();
    let ok_load = load.split_once(' ').is_some_and(|(n, u)| n.parse::<f64>().is_ok() && matches!(u.trim(), "N" | "kg" | "g"));
    if !ok_load {
        return Err("load: a force or a weight, like 20 N or 2 kg".into());
    }
    let limit: f64 = f.limit.trim().parse().map_err(|_| "moves at most: a number of mm".to_string())?;
    let at = f.at.trim();
    if at.is_empty() {
        return Err("at: pick the face the load pushes on, or type part.feature".into());
    }
    if !at.starts_with(&format!("{}.", f.part)) {
        return Err(format!("at: a feature of `{}` (`{}.<feature>`)", f.part, f.part));
    }
    let toward = if f.toward == 0 { String::new() } else { format!(", toward: {}", TOWARD[f.toward]) };
    Ok(format!("check moves({}, load: {load}, at: {at}{toward}) <= {} mm", f.part, trim(limit)))
}

fn trim(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// ---------------------------------------------------------------- easing and transitions (view cube)

/// `cubic-bezier(x1, y1, x2, y2)`, solved for x the way browsers do (Newton, then bisection).
#[derive(Clone, Copy)]
struct Bezier(f64, f64, f64, f64);

/// `--ease` (app.css).
#[cfg(test)]
const EASE: Bezier = Bezier(0.22, 1.0, 0.36, 1.0);
/// The `ease` keyword: what a `transition` without a timing function uses.
const CSS_EASE: Bezier = Bezier(0.25, 0.1, 0.25, 1.0);
#[cfg(test)]
const EASE_IN_OUT: Bezier = Bezier(0.42, 0.0, 0.58, 1.0);

impl Bezier {
    fn at(self, x: f32) -> f32 {
        let x = x as f64;
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let Bezier(x1, y1, x2, y2) = self;
        let (cx, cy) = (3.0 * x1, 3.0 * y1);
        let (bx, by) = (3.0 * (x2 - x1) - cx, 3.0 * (y2 - y1) - cy);
        let (ax, ay) = (1.0 - cx - bx, 1.0 - cy - by);
        let sx = |t: f64| ((ax * t + bx) * t + cx) * t;
        let mut t = x;
        let mut solved = false;
        for _ in 0..8 {
            let e = sx(t) - x;
            if e.abs() < 1e-7 {
                solved = true;
                break;
            }
            let d = (3.0 * ax * t + 2.0 * bx) * t + cx;
            if d.abs() < 1e-6 {
                break;
            }
            t -= e / d;
        }
        if !solved || !(0.0..=1.0).contains(&t) {
            let (mut lo, mut hi) = (0.0, 1.0);
            t = x;
            for _ in 0..60 {
                let v = sx(t);
                if (v - x).abs() < 1e-7 {
                    break;
                }
                if x > v {
                    lo = t;
                } else {
                    hi = t;
                }
                t = (lo + hi) / 2.0;
            }
        }
        (((ay * t + by) * t + cy) * t) as f32
    }
}
/// `PLOCEUS_SIM_T=0.1` holds every animation that many seconds after it began (screenshots).
fn frozen() -> Option<f64> {
    static T: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var("PLOCEUS_SIM_T").ok().and_then(|s| s.parse().ok()))
}

fn clock(ui: &Ui) -> f64 {
    ui.input(|i| i.time)
}

#[derive(Clone)]
struct Tr {
    from: [f32; 4],
    to: [f32; 4],
    at: f64,
    dur: f32,
    /// Reversing-adjusted start value and shortening factor (CSS Transitions §3).
    back: [f32; 4],
    factor: f32,
}

/// A CSS `transition` toward `target`. A change restarts from the current value;
/// reversing a running transition is shortened like the browser does. The first
/// value is taken as is (no transition from the initial style).
fn tr4(ui: &Ui, id: Id, target: [f32; 4], dur: f32, curve: Bezier) -> [f32; 4] {
    let t = clock(ui);
    let progress = move |s: &Tr| {
        let e = (t - s.at).max(0.0);
        let e = frozen().map_or(e, |f| e.min(f));
        (e as f32 / (s.dur * s.factor).max(1e-6)).min(1.0)
    };
    let value = move |s: &Tr, p: f32| {
        let k = curve.at(p);
        std::array::from_fn(|i| s.from[i] + (s.to[i] - s.from[i]) * k)
    };
    let (v, moving) = ui.data_mut(|d| {
        let s = d.get_temp_mut_or_insert_with(id, || Tr { from: target, to: target, at: t, dur, back: target, factor: 1.0 });
        if s.to != target {
            let p = progress(s);
            let cur = value(s, p);
            *s = if p < 1.0 && target == s.back {
                let factor = (curve.at(p) * s.factor + 1.0 - s.factor).clamp(0.0, 1.0);
                Tr { from: cur, to: target, at: t, dur, back: s.to, factor }
            } else {
                Tr { from: cur, to: target, at: t, dur, back: cur, factor: 1.0 }
            };
        }
        let p = progress(s);
        (value(s, p), p < 1.0)
    });
    if moving {
        ui.ctx().request_repaint();
    }
    v
}

/// A colour transition, interpolated premultiplied like CSS.
fn trc(ui: &Ui, id: Id, target: Color32, dur: f32, curve: Bezier) -> Color32 {
    let v = tr4(ui, id, target.to_array().map(|c| c as f32), dur, curve);
    let b = |x: f32| x.round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(b(v[0]), b(v[1]), b(v[2]), b(v[3]))
}

// ---------------------------------------------------------------- view cube

/// The view cube's size, of one with 60-point sides.
pub(crate) const CUBE: f32 = 0.85;

/// `ViewCube.svelte`: a 60px CSS cube turned with the camera; drag to orbit. Returns
/// the face clicked (lowercase), which the caller turns to with `viewOrbit`'s tween.
pub(crate) fn view_cube(
    ui: &mut Ui,
    view: &mut crate::viewer::View,
    c: Pos2,
    t: &Theme,
    drag: &mut Option<(Pos2, bool)>,
    tween: &mut Option<(f64, Camera, Camera)>,
) -> Option<&'static str> {
    let cam = view.cam;
    let dir = cam.dir();
    let (right, up) = (cam.right(), cam.up());
    let proj = |p: Vec3| c + vec2(p.dot(right), -p.dot(up)) * CUBE;
    // label, normal, text right, text up, fill (0 odd, 1 even, 2 plain)
    let faces: [(&str, Vec3, Vec3, Vec3, u8); 6] = [
        ("Front", -Vec3::Y, Vec3::X, Vec3::Z, 0),
        ("Right", Vec3::X, Vec3::Y, Vec3::Z, 1),
        ("Back", Vec3::Y, -Vec3::X, Vec3::Z, 0),
        ("Left", -Vec3::X, -Vec3::Y, Vec3::Z, 1),
        // rotateX(90deg): the label's top edge points to the back (+Y), readable from the front.
        ("Top", Vec3::Z, Vec3::X, Vec3::Y, 2),
        ("Bottom", -Vec3::Z, Vec3::X, -Vec3::Y, 1),
    ];
    // Face-local CSS px (x right, y down, 0..60) to screen.
    let corner = |i: usize, a: f32, b: f32| proj(faces[i].1 * 30.0 + faces[i].2 * (a - 30.0) + faces[i].3 * (30.0 - b));
    let widget = Rect::from_center_size(c, vec2(118.0, 108.0));
    let resp = ui.interact(widget, ui.scope_id().with("view-cube"), Sense::click_and_drag());
    let visible: Vec<usize> = (0..6).filter(|&i| faces[i].1.dot(dir) > 0.02).collect();
    let inside = |i: usize, q: Pos2| {
        let o = corner(i, 0.0, 0.0);
        let ex = corner(i, 60.0, 0.0) - o;
        let ey = corner(i, 0.0, 60.0) - o;
        let det = ex.x * ey.y - ex.y * ey.x;
        if det.abs() < 1e-3 {
            return false;
        }
        let v = q - o;
        let a = (v.x * ey.y - v.y * ey.x) / det;
        let b = (ex.x * v.y - ex.y * v.x) / det;
        (0.0..=1.0).contains(&a) && (0.0..=1.0).contains(&b)
    };
    let hovered = resp.hover_pos().and_then(|q| visible.iter().copied().find(|&i| inside(i, q)));
    // `.face { cursor: grab }`; around the faces the canvas (grab) shows through.
    if resp.hovered() || resp.dragged() {
        let held = resp.dragged() || resp.is_pointer_button_down_on();
        ui.ctx().set_cursor_icon(if held { CursorIcon::Grabbing } else { CursorIcon::Grab });
    }
    // Drag orbits (after 4px), click turns to the face.
    if resp.drag_started() {
        *drag = resp.interact_pointer_pos().map(|p| (p, false));
        view.take_cube();
    }
    if resp.dragged()
        && let (Some((start, moved)), Some(pp)) = (drag.as_mut(), resp.interact_pointer_pos())
    {
        if !*moved && (pp - *start).length() >= 4.0 {
            *moved = true;
        }
        if *moved {
            let dd = resp.drag_delta();
            *tween = None;
            view.turn(dd, 0.018);
        }
    }
    if resp.drag_stopped() {
        *drag = None;
    }
    let clicked = if resp.clicked() { hovered.map(|i| ["front", "right", "back", "left", "top", "bottom"][i]) } else { None };
    let p = ui.painter().clone();
    // drop-shadow(0 4px 5px rgb(0 0 0 / .10)), approximated with offset silhouettes.
    for (k, off) in [vec2(0.0, 4.0), vec2(-2.0, 4.0), vec2(2.0, 4.0), vec2(0.0, 6.5), vec2(0.0, 2.0)].iter().enumerate() {
        for &i in &visible {
            let pts: Vec<Pos2> = [(0.0, 0.0), (60.0, 0.0), (60.0, 60.0), (0.0, 60.0)].iter().map(|(a, b)| corner(i, *a, *b) + *off).collect();
            p.add(Shape::convex_polygon(pts, Color32::from_black_alpha(if k == 0 { 9 } else { 5 }), Stroke::NONE));
        }
    }
    let border = mix(t.surface, 0.79, t.text);
    let hover_bg = mix(t.surface, 0.8, hex(0x609aff));
    let id = ui.scope_id().with("view-cube");
    let font_px = ui.ctx().fonts(|f| f.font_image_resolution());
    for &i in &visible {
        let f = &faces[i];
        let (c0, c1) = match f.4 {
            0 => (t.surface, t.bg2),
            1 => (t.bg2, t.bg3),
            _ => (t.surface, t.surface),
        };
        // `transition: background 120ms` (ease). The gradient (`background-image`) cannot
        // transition and switches at once; `background-color` goes from transparent (or
        // the Top face's surface) to the hover colour. So a gradient face clears and fills
        // in on hover, and snaps back on leave; Top fades both ways. Text colour snaps.
        let on = hovered == Some(i);
        let fill = trc(
            ui,
            id.with(("bg", i)),
            if on {
                hover_bg
            } else if f.4 == 2 {
                t.surface
            } else {
                Color32::TRANSPARENT
            },
            0.12,
            CSS_EASE,
        );
        // linear-gradient(145deg) in face-local px.
        let grad = |x: f32, y: f32| {
            if on || f.4 == 2 {
                return fill;
            }
            let k = 0.5 + ((x - 30.0) * 0.5736 + (y - 30.0) * 0.8192) / 83.57;
            lerp_color(c0, c1, k)
        };
        let mut mesh = Mesh::default();
        for (x, y) in [(0.0, 0.0), (60.0, 0.0), (60.0, 60.0), (0.0, 60.0)] {
            mesh.colored_vertex(corner(i, x, y), grad(x, y));
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(Shape::mesh(mesh));
        let outline = vec![corner(i, 0.0, 0.0), corner(i, 60.0, 0.0), corner(i, 60.0, 60.0), corner(i, 0.0, 60.0)];
        p.add(Shape::closed_line(outline, Stroke::new(1.0, border)));
        // Label: lay the galley out flat, then map its glyph quads onto the face.
        let g = widgets::galley_ls(ui, f.0, sans(14.0, 650), if on { t.text } else { t.text2 }, -0.01);
        let origin = vec2(30.0 - g.size().x / 2.0, 30.0 - g.size().y / 2.0);
        let mut tm = Mesh::with_texture(egui::TextureId::default());
        for row in &g.rows {
            let base = tm.vertices.len() as u32;
            for v in &row.row.visuals.mesh.vertices {
                let lp = origin + row.pos.to_vec2() + v.pos.to_vec2();
                tm.vertices.push(egui::epaint::Vertex {
                    pos: corner(i, lp.x, lp.y),
                    uv: pos2(v.uv.x / font_px[0] as f32, v.uv.y / font_px[1] as f32),
                    color: v.color,
                });
            }
            tm.indices.extend(row.row.visuals.mesh.indices.iter().map(|ix| ix + base));
        }
        p.add(Shape::mesh(tm));
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_waits_is_solved_one_simulation_at_a_time_and_once() {
        let check = |text: &str, waits: bool| Check { text: text.into(), pass: (!waits).then_some(true), detail: String::new(), waits, with: Default::default() };
        let checks = [check("mass(arm) <= 90 g", false), check("safety_factor(arm) >= 2", true), check("temperature(arm) <= 65 degC", true), check("safety_factor(hook) >= 2", true)];
        let mut sim = Sim::default();
        let mut lots = vec![];
        sim.seek_in("a");
        while let lot = next_lot(&checks, &sim.sought) && !lot.is_empty() {
            sim.sought.extend(lot.iter().cloned());
            lots.push(lot.len());
        }
        assert_eq!(lots, [2, 1]);
        // The same text is not gone through again, another is.
        sim.seek_in("a");
        assert!(next_lot(&checks, &sim.sought).is_empty());
        sim.seek_in("b");
        assert_eq!(next_lot(&checks, &sim.sought).len(), 2);
    }

    #[test]
    fn a_part_with_nothing_to_solve_does_not_wait_for_the_last_ones_result() {
        let mut sim = Sim::default();
        sim.study.result = Some(field::Field { told: Some(Default::default()), ..Default::default() });
        assert!(sim.told().is_none());
        sim.source = Some(Source::Load("arm", "main".into()));
        assert!(sim.told().is_some());
    }

    #[test]
    fn bezier_matches_reference() {
        // Reference values from an 80-step bisection of the same curves.
        let cases = [(0.1, 0.4011, 0.0948, 0.01972), (0.25, 0.76486, 0.40851, 0.12916), (0.5, 0.96138, 0.8024, 0.5), (0.75, 0.99689, 0.96046, 0.87084)];
        for (x, e, c, io) in cases {
            assert!((EASE.at(x) - e).abs() < 1e-4, "ease {x}");
            assert!((CSS_EASE.at(x) - c).abs() < 1e-4, "css ease {x}");
            assert!((EASE_IN_OUT.at(x) - io).abs() < 1e-4, "ease-in-out {x}");
        }
        assert_eq!(EASE.at(0.0), 0.0);
        assert_eq!(EASE.at(1.0), 1.0);
    }

    #[test]
    fn the_mesh_goes_on_and_off_over_any_colours() {
        let mut sim = Sim::default();
        assert!(sim.meshed());
        sim.gone = 0.5;
        assert!(!sim.meshed());
        for _ in 0..2 {
            let was = sim.meshed();
            sim.mesh = Some(!was);
            assert_eq!(sim.meshed(), !was);
        }
    }

    #[test]
    fn reads_a_value_without_where_it_is() {
        let b = Build::crashed(String::new());
        let c = Check {
            text: "stress(hook) <= 20 MPa".into(),
            pass: Some(true),
            detail: "stress(hook) is 14.9 MPa at (2.5, 5, 13) in case main [reduced: …]".into(),
            waits: false,
            with: vec![],
        };
        assert_eq!(read(&c, &b).value.as_deref(), Some("14.9 MPa"));
    }

    #[test]
    fn reads_a_load_test() {
        let b = Build::crashed(String::new());
        let c = Check {
            text: "moves(hook, load: bag, at: hook.tip) <= 1 mm".into(),
            pass: Some(true),
            detail: "moves(hook, load: bag, at: hook.tip) is 0.91 mm under 19.6 N at (-25.4, -58.5, 31.4): it settles".into(),
            waits: false,
            with: vec![],
        };
        let r = read(&c, &b);
        assert_eq!(r.value.as_deref(), Some("0.91 mm"));
        let (p, f, d) = r.load.unwrap();
        assert_eq!((p, f.as_str(), d), (Vec3::new(-25.4, -58.5, 31.4), "19.6 N", -Vec3::Z));
        let c = Check {
            text: "min_wall(hook) >= 1.6".into(),
            pass: Some(true),
            detail: "min_wall(hook) is 4 mm, between `a` and `b` near (-21.8, -2, 21.3)".into(),
            waits: false,
            with: vec![],
        };
        let r = read(&c, &b);
        assert_eq!(r.value.as_deref(), Some("4 mm"));
        assert_eq!(r.at, Some(Vec3::new(-21.8, -2.0, 21.3)));
    }

    #[test]
    fn writes_a_load_test() {
        let mut f = Form { part: "hook".into(), at: "hook.tip".into(), ..Default::default() };
        assert_eq!(load_line(&f).unwrap(), "check moves(hook, load: 2 kg, at: hook.tip) <= 1 mm");
        f.toward = 4;
        f.load = "20 N".into();
        f.limit = "0.5".into();
        assert_eq!(load_line(&f).unwrap(), "check moves(hook, load: 20 N, at: hook.tip, toward: +y) <= 0.5 mm");
        f.at = "other.tip".into();
        assert!(load_line(&f).is_err());
    }
}
