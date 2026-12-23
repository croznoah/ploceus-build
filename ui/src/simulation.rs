//! The Checks tab: what the build found, sorted into a few plain questions with one answer
//! each, and the setup behind them. The 3D solve that colours the model runs on its own and
//! never changes the design; loads and supports edited here are written to it.
mod answers;
mod field;
mod panel;
mod runs;
pub(crate) mod source;
mod viewport;

pub(crate) use answers::{figures, side_words};
pub(crate) use runs::pretty;
pub(crate) use viewport::track;

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, Id, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use glam::Vec3;

use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::real::{Build, Check};
use crate::theme::{Theme, hex, mix, mono, sans};
use crate::viewer::{Camera, RenderOpts, View};
use crate::widgets::{self, lerp_color};

/// What the panel shows.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
enum Page {
    #[default]
    List,
    Group(answers::Group),
}

/// A value being edited in the panel; the numbers are where its line starts in the source.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Slot {
    Amount(u32),
    Place(u32),
    /// The line, and which of its faces.
    Held(u32, usize),
    NewLoad,
    NewPlace,
    NewHeld,
    NewMargin,
}

#[derive(Default)]
struct Sim {
    view: View,
    framed_part: Option<&'static str>,
    /// The check whose marker is picked out in the view.
    selected: Option<usize>,
    form: Form,
    width: Option<f32>,
    height: Option<f32>,
    page: Page,
    /// The view was turned to look from below.
    below: bool,
    /// "Show details" is on (it stays on from page to page).
    details: bool,
    /// The value being edited, and its text so far.
    edit: Option<(Slot, String)>,
    /// Waiting for a face to be clicked in the view, for that value.
    pick: Option<Slot>,
    /// The view has just filled `edit` in.
    picked: bool,
    /// Why the last edit was not written.
    slip: Option<String>,
    loading: Loading,
    wire: bool,
    /// The section view, as in the model view, and its state for the card's outro.
    section: Option<crate::model_view::Section>,
    section_last: Option<crate::model_view::Section>,
    build: Option<u32>,
    choice: usize,
    case: usize,
    metric: usize,
    probe: Option<(usize, u32)>,
    study: field::Study,
    archive: runs::Archive,
    sample: Option<(Vec3, f32)>,
    fraction: f32,
    amplification: f32,
    phase: f32,
    playing: bool,
    cube_drag: Option<(Pos2, bool)>,
    tween: Option<(f64, Camera, Camera)>,
}
impl Sim {
    fn historical(&self) -> bool {
        self.study.current.as_ref().is_some_and(|r| r.revision != self.archive.revision)
    }
    fn go(&mut self, page: Page) {
        self.page = page;
        self.selected = None;
        self.edit = None;
        self.pick = None;
        self.slip = None;
        self.form.picking = false;
    }
    fn picking(&self) -> bool {
        self.pick.is_some() || self.form.picking
    }
    fn open_run(&mut self, run: runs::Run, frame: &Frame<'_>, ctx: &egui::Context) {
        if let Some(m) = &frame.build.analysis
            && let Some(index) = frame.choices.iter().position(|(i, p)| run.part == *p && run.case == m.loads[*i].name)
        {
            self.choice = index;
        }
        self.reset_field();
        self.go(Page::Group(answers::Group::Strength));
        self.probe = None;
        self.view.fitted = false;
        self.study.restore(run, &self.archive, ctx.clone());
        ctx.request_repaint();
    }
    fn reset_field(&mut self) {
        self.study = Default::default();
        self.sample = None;
        self.fraction = 1.;
        self.amplification = 1.;
        self.playing = false;
        self.selected = None;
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

/// The "New load" form.
#[derive(Clone)]
struct Loading {
    open: bool,
    load: String,
    on: String,
    held: String,
    way: usize,
    margin: String,
}

impl Default for Loading {
    fn default() -> Self {
        Self { open: false, load: "2 kg".into(), on: String::new(), held: String::new(), way: 0, margin: "2".into() }
    }
}

const WAYS: [(&str, &str); 6] =
    [("Down", "-z"), ("Up", "+z"), ("To the left", "-x"), ("To the right", "+x"), ("To the front", "-y"), ("To the back", "+y")];

const TOWARD: [&str; 7] = ["-z (weight)", "+z", "+x", "-x", "+y", "-y", ""];

#[derive(Default)]
pub struct SimulationState {
    sims: HashMap<u32, Sim>,
}

impl SimulationState {
    /// `PLOCEUS_ACT=check:strength` (or a group's name, `details`), for screenshots.
    pub(crate) fn act(&mut self, design: u32, arg: &str) {
        let sim = self.sims.entry(design).or_default();
        match arg {
            "details" => sim.details = !sim.details,
            "add" => sim.loading.open = true,
            _ => {
                if let Some(g) = answers::Group::ALL.into_iter().find(|g| g.name().to_lowercase().starts_with(arg)) {
                    sim.go(Page::Group(g));
                }
            }
        }
    }

    pub(crate) fn viewport(&self, design: u32) -> Option<&View> {
        self.sims.get(&design).map(|s| &s.view)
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
            .min(r.find(" through ").unwrap_or(r.len()))
            .min(r.find(" after ").unwrap_or(r.len()));
        r[..end].trim().to_string()
    });
    let load = c.detail.split_once("under ").and_then(|(_, r)| {
        let (force, rest) = r.split_once(" at ")?;
        let p = triple(rest)?;
        let toward = c.text.split_once("toward:").and_then(|(_, r)| r.split_whitespace().next()).and_then(dir).unwrap_or(-Vec3::Z);
        Some((p, force.to_string(), toward))
    });
    let at =
        c.detail.split_once("near ").and_then(|(_, r)| triple(r)).or_else(|| c.detail.split_once(" is ")?.1.split_once(" at ").and_then(|(_, r)| triple(r)));
    Read { part, value: value.filter(|v| !v.is_empty() && v.len() < 24), load, at }
}

// ---------------------------------------------------------------- the tab

type Case = ploceus_eval::loads::LoadCase;

/// Data shared by the viewport and panel during one frame.
struct Frame<'a> {
    project: &'a crate::data::Project,
    build: &'a Build,
    reads: &'a [Read],
    valid: bool,
    building: bool,
    case: Option<&'a Case>,
    choices: &'a [(usize, &'static str)],
    summary: &'a answers::Summary,
    /// The design's source as it is now.
    text: &'a str,
}

#[derive(Default)]
struct Actions {
    run: Option<runs::Run>,
    ask: Option<String>,
    write: Option<String>,
    fine: Option<(String, String)>,
    edit: Option<source::Edit>,
    /// Open Properties at the printer, on this part.
    printer: Option<String>,
    export: bool,
}
impl Actions {
    /// Queue an edit of the source, or say why it would not read.
    fn replace(&mut self, text: &str, range: std::ops::Range<usize>, new: String, slip: &mut Option<String>) {
        let edit = (range, new);
        match source::parses(text, &edit) {
            Ok(()) => {
                *slip = None;
                self.edit = Some(edit);
            }
            Err(e) => *slip = Some(format!("Not changed: {e}")),
        }
    }
}

/// Make an edit of a design's source, and say what became of it.
pub(crate) fn change(app: &mut App, id: u32, (range, new): source::Edit, now: f64) {
    let Some(doc) = app.docs.get_mut(&id) else { return };
    let clean = !doc.dirty();
    let r = doc.apply_edit(range, &new, now);
    app.notify(match r {
        Ok(()) if clean => "Changed in the design; rebuilding".to_string(),
        Ok(()) => "Changed in the design (unsaved, with your other edits)".to_string(),
        Err(_) => "Changed, but the file could not be written".to_string(),
    });
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = widgets::theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let now = widgets::now(ui);
    ui.painter().rect_filled(rect, 0.0, t.viewer);
    let ModelKind::File { id, .. } = project.model else {
        empty(ui, rect, &t, "No design file", "Checks come from a design opened from a .weave file. This one has none.");
        return;
    };
    let Some(doc) = app.docs.get(&id) else { return };
    let building = doc.building().is_some();
    let Some(b) = doc.latest.clone() else {
        empty(ui, rect, &t, "Building…", "The checks show when the first build finishes.");
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        return;
    };
    let shown = crate::real::get(project.model);

    let mut st = std::mem::take(&mut app.editor.simulation);
    let sim = st.sims.entry(project.id).or_default();
    let reads: Vec<_> = b.checks.iter().map(|c| read(c, &b)).collect();
    let valid = b.errors == 0 && shown.as_ref().is_some_and(|model| std::sync::Arc::ptr_eq(model, &b));
    let cases = b.analysis.as_ref().map(|m| m.loads.as_slice()).unwrap_or_default();
    let choices: Vec<_> = cases
        .iter()
        .enumerate()
        .flat_map(|(index, c)| {
            b.parts
                .iter()
                .filter(move |p| {
                    !p.reference
                        && c.supports.iter().any(|s| s.part == p.name)
                        && (c.loads.iter().any(|l| l.part == p.name) || c.gravity.as_ref().is_some_and(|g| g.parts.iter().any(|x| x.0 == p.name)))
                })
                .map(move |p| (index, p.name))
        })
        .collect();
    if sim.build != Some(doc.builds_done) {
        sim.build = Some(doc.builds_done);
        sim.archive = runs::Archive::open(&doc.path, &b.revision);
        sim.selected = None;
        sim.probe = None;
        sim.edit = None;
        sim.pick = None;
        sim.case = sim.case.min(cases.len().saturating_sub(1));
        sim.choice = sim.choice.min(choices.len().saturating_sub(1));
        sim.reset_field();
    }
    let choice = choices.get(sim.choice).copied();
    if valid
        && sim.page == Page::Group(answers::Group::Strength)
        && !building
        && !sim.study.busy()
        && sim.study.result.is_none()
        && sim.study.error.is_none()
        && let Some((i, part)) = choice
    {
        if let Some(run) = sim.archive.latest(part, &cases[i].name) {
            sim.study.restore(run.clone(), &sim.archive, ui.ctx().clone());
        } else {
            sim.study.start(b.analysis.clone().unwrap(), part.into(), cases[i].name.clone(), false, &sim.archive, ui.ctx().clone());
        }
    }
    let busy = sim.study.busy();
    sim.study.poll(&mut sim.archive);
    if busy && !sim.study.busy() {
        sim.sample = None;
        if sim.historical() {
            sim.view.fitted = false;
        }
    }
    let summary = answers::summary(&b, &reads);
    let text = doc.text.clone();
    let (stage, aside, grip, color) = split(ui, rect, sim, &t);
    let mut actions = Actions::default();

    let mut stage_ui = widgets::child(ui, stage, ("simulation-view", project.id));
    let case = cases.get(choice.map_or(sim.case, |c| c.0));
    let frame = Frame { project: &project, build: &b, reads: &reads, valid, building, case, choices: &choices, summary: &summary, text: &text };
    viewport::show(app, &mut stage_ui, stage, sim, &t, &frame, shown.as_deref(), &mut actions.ask);
    let doc = &app.docs[&id];

    panel::show(ui, aside, sim, &t, &frame, &doc.log, &mut actions);
    ui.painter().rect_filled(grip, 2., color);
    let Actions { ask, write, fine, edit, printer, export, run } = actions;
    if let Some(run) = run {
        sim.open_run(run, &frame, ui.ctx());
    }
    if export {
        let result = report(&doc.path, &b, sim);
        app.notify(result.unwrap_or_else(|e| format!("Report export failed · {e}")));
    }
    if let Some(prompt) = ask {
        app.editor.side_open = true;
        app.editor.chat.suggest(&prompt);
    }
    if let Some(edit) = edit
        && app.docs.get(&id).is_some_and(|d| d.text == text)
    {
        change(app, id, edit, now);
    }
    if let Some(part) = printer {
        crate::properties::open_printer(app, &part);
    }
    // Fine FEA on a structural check: `fine: true` in its call, written into the source.
    if let Some((text, to)) = fine
        && let Some(doc) = app.docs.get_mut(&id)
    {
        let at = doc.text.match_indices(&format!("check {text}")).map(|(k, _)| k + "check ".len()).next().or_else(|| doc.text.find(&text));
        match at {
            Some(k) => {
                let r = doc.apply_edit(k..k + text.len(), &to, now);
                app.notify(format!("Wrote `check {to}`{}", if r.is_ok() { "; rebuilding" } else { " (not saved: could not write the file)" }));
            }
            None => app.notify(format!("Could not find `check {text}` in the source: edit it in Code")),
        }
    }
    // A new load test goes into the source; the design rebuilds from it.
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

/// A check the tiered structural solve answers (reduced models, then FEA).
fn is_structural(text: &str) -> bool {
    ["deflection(", "stress(", "safety_factor(", "buckling(", "fatigue(", "creep("].iter().any(|m| text.starts_with(m))
}

/// `stress(s) <= 20 MPa` -> `stress(s, fine: true) <= 20 MPa` (as ploceus-eval's own fix line writes it).
fn with_fine(text: &str) -> Option<String> {
    let open = text.find('(')?;
    let mut depth = 0;
    for (k, c) in text[open..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    let at = open + k;
                    return Some(format!("{}, fine: true{}", &text[..at], &text[at..]));
                }
            }
            _ => {}
        }
    }
    None
}

fn without_fine(text: &str) -> Option<String> {
    text.contains(", fine: true").then(|| text.replacen(", fine: true", "", 1))
}

fn split(ui: &mut Ui, rect: Rect, sim: &mut Sim, t: &Theme) -> (Rect, Rect, Rect, Color32) {
    let stacked = rect.width() < 620.;
    let size = if stacked { &mut sim.height } else { &mut sim.width };
    let (extent, default, min, max) = if stacked {
        (rect.height(), rect.height() * 0.58, 200f32.min(rect.height() / 2.), rect.height() - 270.)
    } else {
        (rect.width(), 340f32.min(rect.width() * 0.32), 286., rect.width() - 330.)
    };
    let d = size.unwrap_or(default).clamp(min, max.max(min));
    let mut view = rect;
    let mut panel = rect;
    let mut bar = rect;
    if stacked {
        view.max.y -= d;
        panel.min.y = view.bottom();
        bar.min.y = panel.top() - 5.;
        bar.max.y = panel.top() + 5.;
    } else {
        view.max.x -= d;
        panel.min.x = view.right();
        bar.min.x = panel.left() - 5.;
        bar.max.x = panel.left() + 5.;
    }
    let drag = ui.interact(bar, ui.scope_id().with("resize-simulation"), Sense::click_and_drag()).on_hover_cursor(if stacked {
        CursorIcon::ResizeVertical
    } else {
        CursorIcon::ResizeHorizontal
    });
    if drag.double_clicked() {
        *size = None;
    } else if drag.dragged()
        && let Some(p) = drag.interact_pointer_pos()
    {
        *size = Some((extent - if stacked { p.y - rect.top() } else { p.x - rect.left() }).clamp(min, max.max(min)));
    }
    ui.painter().rect_filled(bar, 0., t.line);
    let grip = Rect::from_center_size(bar.center(), if stacked { vec2(38., 4.) } else { vec2(4., 38.) });

    if stacked {
        view.max.y -= 1.;
    } else {
        view.max.x -= 1.;
    }
    (view, panel, grip, if drag.hovered() || drag.dragged() { t.text2 } else { t.line2 })
}

fn number(v: f32) -> String {
    if v != 0. && v.abs() < 0.001 { format!("{v:.2e}") } else { trim(v as f64) }
}

fn intersection([a, b, c]: [Vec3; 3], o: Vec3, d: Vec3, clip: Option<(Vec3, f32)>) -> Option<(f32, f32, f32)> {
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
fn empty(ui: &mut Ui, rect: Rect, t: &Theme, title: &str, body: &str) {
    let p = ui.painter();
    let c = rect.center();
    icons::paint(p, icons::ACTIVITY, c - vec2(0.0, 44.0), 26.0, t.muted);
    p.text(c - vec2(0.0, 12.0), Align2::CENTER_CENTER, title, sans(16.0, 650), t.text);
    let g = p.layout(body.to_string(), sans(13.0, 400), t.muted, 380.0);
    let w = g.size().x;
    p.galley(pos2(c.x - w / 2.0, c.y + 8.0), g, t.muted);
}

fn report(path: &std::path::Path, b: &Build, sim: &Sim) -> std::io::Result<String> {
    use std::io::Write;
    let dir = path.with_file_name("exports");
    std::fs::create_dir_all(&dir)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let file = dir.join(format!("{}-checks-{stamp}.md", path.file_stem().unwrap_or_default().to_string_lossy()));
    let mut w = std::fs::File::create_new(&file)?;
    writeln!(w, "# Checks report\n\n{}\n", path.display())?;
    if sim.historical() {
        writeln!(w, "Earlier revision · saved surface results only.\n")?;
    } else {
        writeln!(w, "{} errors · {} warnings\n", b.errors, b.warnings)?;
    }
    if let (Some(f), Some(run)) = (&sim.study.result, &sim.study.current) {
        let (case, part) = (&run.case, &run.part);
        writeln!(w, "## {part} · {case} · {} FEA\n\n{}\n", if f.fine { "Fine" } else { "Standard" }, f.stats)?;
        for (i, (name, unit)) in field::METRICS.iter().enumerate() {
            writeln!(w, "- {name} (surface) from {} to {} {unit}", number(f.range[i].0), number(f.range[i].1))?;
        }
        for (label, v) in &f.forces {
            writeln!(w, "- {label} force (N) · X {} · Y {} · Z {}", trim(v[0]), trim(v[1]), trim(v[2]))?;
        }
        for n in &f.notes {
            writeln!(w, "- {n}")?;
        }
    }
    if sim.historical() {
        return Ok(format!("Exported {}", file.display()));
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
/// The lines the "New load" form writes, or what is missing.
fn new_load(f: &Loading, held: bool, b: &Build) -> Result<String, String> {
    let load = f.load.trim();
    let force = load.split_once(' ').is_some_and(|(n, u)| n.parse::<f64>().is_ok_and(|n| n > 0.) && matches!(u.trim(), "N" | "kN" | "kg" | "g"));
    if !force {
        return Err("The load is a weight or a force, like 2 kg or 20 N.".into());
    }
    let part = f.on.split('.').next().unwrap_or_default();
    if f.on.is_empty() {
        return Err("Pick the face the load pushes on.".into());
    }
    if !held && f.held.split('.').next() != Some(part) {
        return Err(format!("Pick a face of the {} that holds it still.", part.replace('_', " ")));
    }
    let margin: f64 = f.margin.trim().parse().ok().filter(|m| *m >= 1.).ok_or("The margin is a number, 1 or more.")?;
    let (_, way) = WAYS[f.way];
    let push = format!("load {load} on {} toward {way}", f.on);
    let mut out = String::new();
    if !held {
        out.push_str(&format!("fixed {}\n", f.held));
    }
    let names: Vec<&str> = b.analysis.iter().flat_map(|m| m.loads.iter().map(|c| c.name.as_str())).collect();
    if b.analysis.as_ref().is_some_and(|m| m.loads.iter().any(|c| c.loads.iter().any(|l| l.part == part))) {
        // On its own, not on top of the loads already there.
        let name = (2..).map(|n| format!("load_{n}")).find(|n| !names.contains(&n.as_str())).unwrap();
        out.push_str(&format!("loadcase {name} {{\n  {push}\n}}\n"));
    } else {
        out.push_str(&format!("{push}\n"));
    }
    // `safety_factor` without a case is the worst of them: one line covers every load.
    if !b.checks.iter().any(|c| c.text.starts_with(&format!("safety_factor({part})"))) {
        out.push_str(&format!("check safety_factor({part}) >= {}\n", trim(margin)));
    }
    Ok(out.trim_end().to_string())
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

/// `ViewCube.svelte`: a 60px CSS cube turned with the camera; drag to orbit. Returns
/// the face clicked (lowercase), which the caller turns to with `viewOrbit`'s tween.
pub(crate) fn view_cube(
    ui: &mut Ui,
    cam: &mut Camera,
    c: Pos2,
    t: &Theme,
    drag: &mut Option<(Pos2, bool)>,
    tween: &mut Option<(f64, Camera, Camera)>,
) -> Option<&'static str> {
    let dir = cam.dir();
    let fwd = -dir;
    let right = fwd.cross(Vec3::Z).normalize_or(Vec3::X);
    let up = right.cross(fwd).normalize_or(Vec3::Z);
    let proj = |p: Vec3| c + vec2(p.dot(right), -p.dot(up));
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
            cam.yaw -= dd.x * 0.018;
            cam.pitch = (cam.pitch + dd.y * 0.018).clamp(-1.55, 1.55);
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
        let g = widgets::galley_ls(ui, f.0, sans(12.0, 650), if on { t.text } else { t.text2 }, -0.01);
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
    fn fine_fea_is_written_into_the_check() {
        assert!(is_structural("stress(hook) <= 20 MPa") && !is_structural("moves(hook, load: 5 N, at: hook.tip) <= 1 mm"));
        assert_eq!(with_fine("stress(hook) <= hook.material.yield / 2").as_deref(), Some("stress(hook, fine: true) <= hook.material.yield / 2"));
        assert_eq!(with_fine("deflection(hook, at: hook.arm.top) <= 8 mm").as_deref(), Some("deflection(hook, at: hook.arm.top, fine: true) <= 8 mm"));
        assert_eq!(without_fine("stress(hook, fine: true) <= 20 MPa").as_deref(), Some("stress(hook) <= 20 MPa"));
        let b = Build::crashed(String::new());
        let c = Check {
            text: "stress(hook) <= 20 MPa".into(),
            pass: Some(true),
            detail: "stress(hook) is 14.9 MPa at (2.5, 5, 13) in case main [reduced: …]".into(),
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
        };
        let r = read(&c, &b);
        assert_eq!(r.value.as_deref(), Some("0.91 mm"));
        let (p, f, d) = r.load.unwrap();
        assert_eq!((p, f.as_str(), d), (Vec3::new(-25.4, -58.5, 31.4), "19.6 N", -Vec3::Z));
        let c = Check {
            text: "min_wall(hook) >= 1.6".into(),
            pass: Some(true),
            detail: "min_wall(hook) is 4 mm, between `a` and `b` near (-21.8, -2, 21.3)".into(),
        };
        let r = read(&c, &b);
        assert_eq!(r.value.as_deref(), Some("4 mm"));
        assert_eq!(r.at, Some(Vec3::new(-21.8, -2.0, 21.3)));
    }

    #[test]
    fn a_new_load_builds_and_is_solved() {
        let part = "part arm {\n  a = box(60, 10, 6)\n}\n";
        let build = |s: &str| crate::real::build(s, std::path::Path::new("design.weave"));
        let b = build(part);
        // Light loads: far from the limit both cases use the same formula, so they compare.
        let mut f = Loading { on: "arm.a.side(+x)".into(), load: "200 g".into(), ..Default::default() };
        assert!(new_load(&f, false, &b).is_err(), "nothing holds it");
        f.held = "arm.a.side(-x)".into();
        let src = format!("{part}{}\n", new_load(&f, false, &b).unwrap());
        let b = build(&src);
        assert_eq!(b.errors, 0, "{src}\n{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        assert_eq!((b.strength.len(), b.checks.len()), (1, 1));
        // A second load is a case of its own, with the same support and check.
        f.load = "500 g".into();
        let src = format!("{src}{}\n", new_load(&f, true, &b).unwrap());
        let b = build(&src);
        assert_eq!((b.errors, b.strength.len(), b.checks.len()), (0, 2, 1), "{src}");
        let safety: Vec<f64> = b.strength.iter().map(|s| s.answer.as_ref().unwrap().safety).collect();
        assert!((safety[0] / safety[1] - 2.5).abs() < 0.01, "500 g alone, not 700: {safety:?}");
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
