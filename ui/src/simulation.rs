//! Simulation stage tab (`Simulation.svelte`, `SimProgress.svelte`): the result
//! viewport with its floating controls, legend and playback, and the details
//! panel (verdict, result fields, metrics, checks, setup). Dummy studies only:
//! "running" a study animates the progress card for a few seconds.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

use egui::emath::TSTransform;
use egui::layers::ShapeIdx;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, CursorIcon, FontId, Galley, Id, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use glam::{Vec3, vec3};

use crate::app::App;
use crate::data::{self, ModelKind};
use crate::icons::{self, Icon};
use crate::theme::{Theme, alpha, hex, mix, mono, sans};
use crate::viewer::{Camera, RenderOpts, Target, View};
use crate::widgets::{self, MenuItem, card, cr, galley, lerp_color, put, shadows};

/// `simulation-view.js` palette (legend ramp).
const PALETTE: [u32; 6] = [0x2946bd, 0x158dda, 0x19bdad, 0xe6ce42, 0xf38234, 0xcc3545];
const PIN_RED: Color32 = hex(0xcc3545);
const SEGMENTS: usize = 24;
const RUN_SECS: f64 = 6.4;

// ---------------------------------------------------------------- dummy data

#[derive(Clone)]
struct Run {
    title: String,
    analysis: &'static str,
    peak: f32,
    disp: f32,
    ratio: f32,
    quality: f32,
    elements: u32,
    /// Coarse mesh: elements, travel, peak.
    coarse: (u32, f32, f32),
    mass: f32,
    load: f32,
}

impl Run {
    fn latest() -> Self {
        Run {
            title: "50 N lid pull-off on dovetail rails — verified (PLA 50%)".into(),
            analysis: "Static stress",
            peak: 4.336,
            disp: 0.05361,
            ratio: 6.96,
            quality: 0.2516,
            elements: 48213,
            coarse: (12604, 0.0529, 3.6135),
            mass: 13.2,
            load: 49.9,
        }
    }
    fn previous() -> Self {
        Run {
            title: "50 N lid pull-off on dovetail rails (PLA 50%)".into(),
            analysis: "Static stress",
            peak: 4.198,
            disp: 0.05302,
            ratio: 7.18,
            quality: 0.2611,
            elements: 31540,
            coarse: (9822, 0.05215, 3.877),
            mass: 13.2,
            load: 49.9,
        }
    }
    fn fresh(title: &str) -> Self {
        Run {
            title: title.into(),
            analysis: "Static stress",
            peak: 4.342,
            disp: 0.05366,
            ratio: 6.95,
            quality: 0.2516,
            elements: 48213,
            coarse: (12604, 0.05297, 4.12),
            mass: 13.2,
            load: 49.9,
        }
    }
    fn stress_change(&self) -> f32 {
        100.0 * (self.peak - self.coarse.2).abs() / self.coarse.2
    }
    fn disp_change(&self) -> f32 {
        100.0 * (self.disp - self.coarse.1).abs() / self.coarse.1
    }
    fn fields(&self) -> Vec<Field> {
        let capped_max = (self.ratio * 3.0).max(5.0);
        vec![
            Field { row: "Peak stress", value: self.peak, unit: "MPa", legend: "Surface stress", lunit: "MPa", min: 0.0, max: self.peak * 0.55925, capped: false, reverse: false, playable: true, smoothed: true },
            Field { row: "Displacement", value: self.disp, unit: "mm", legend: "Displacement", lunit: "mm", min: 0.0, max: self.disp, capped: false, reverse: false, playable: true, smoothed: false },
            Field { row: "Min. print strength ratio", value: self.ratio, unit: "×", legend: "Print strength ratio", lunit: "×", min: self.ratio, max: capped_max, capped: true, reverse: true, playable: false, smoothed: false },
            Field { row: "Mesh quality", value: self.quality, unit: "", legend: "Mesh quality", lunit: "", min: self.quality, max: 1.0, capped: false, reverse: true, playable: false, smoothed: false },
        ]
    }
}

#[derive(Clone)]
struct Field {
    row: &'static str,
    value: f32,
    unit: &'static str,
    legend: &'static str,
    lunit: &'static str,
    min: f32,
    max: f32,
    capped: bool,
    reverse: bool,
    playable: bool,
    smoothed: bool,
}

struct Condition {
    kind: &'static str,
    face: u32,
    value: &'static str,
    fixture: bool,
    area: f32,
}

const CONDITIONS: [Condition; 3] = [
    Condition { kind: "Fixed", face: 3, value: "", fixture: true, area: 436.2 },
    Condition { kind: "Restrained", face: 11, value: "XY", fixture: true, area: 159.0 },
    Condition { kind: "Force", face: 7, value: "+Z 50 N", fixture: false, area: 251.2 },
];

const SUGGESTIONS: [(&str, &str); 3] = [
    ("How much will this part bend under load?", "check stress and deflection under "),
    ("Which frequencies will make this part vibrate most?", "find the first four natural frequencies. "),
    ("How will heat spread through this part?", "simulate heat flow from "),
];

const NOTES: [&str; 3] = [
    "Layers are modelled as a weaker bonded direction (interlayer 21.5 MPa against 48 MPa along the bead).",
    "The base is held rigidly on its rail faces; the real clips flex slightly, which lowers the peak.",
    "The 50 N pull is spread evenly over both dovetail rails.",
];

#[derive(Clone, Copy)]
struct Probe {
    face: u32,
    value: f32,
    area: f32,
}

// ---------------------------------------------------------------- state

struct Design {
    view: View,
    fit_key: Option<[i32; 5]>,
    part: &'static str,
    label: &'static str,
    parts: Vec<(&'static str, &'static str, [f32; 3])>,
    history: Vec<Run>,
    /// The run on show; `None` is the current setup without a result.
    selected: Option<usize>,
    has_study: bool,
    /// 0 setup, 1 results
    mode: usize,
    field: usize,
    probe: Option<Probe>,
    run_started: Option<f64>,
    run_title: String,
    /// Playback: deformation amount, playing, easing back.
    progress: f32,
    animate: bool,
    returning: bool,
    deform: bool,
    anim_origin: (f64, f32),
    /// Details open: sensitivity, solver checks, compare runs, assumptions.
    open: [bool; 4],
    progress_open: bool,
    content_key: (Option<usize>, usize, usize),
    legend_h: f32,
    exporting: Option<f64>,
    scroll_to: Option<f32>,
    /// Hover readout: where and what it last showed (it fades out in place).
    tip: Option<(Pos2, String)>,
    /// `fadePrevious`: the outgoing frame and when it started fading.
    prev: Option<(View, f64)>,
    last_opts: Option<RenderOpts>,
    fade_key: Option<(Option<usize>, &'static str, Option<usize>)>,
    /// View cube turn (`viewOrbit`): start time, from, to.
    tween: Option<(f64, Camera, Camera)>,
    /// Fake latency: the result mesh (`busy === "load"`), test suggestions, a part or run being loaded.
    loaded_at: f64,
    suggest_at: Option<f64>,
    part_load: Option<(f64, usize)>,
    run_load: Option<(f64, Option<usize>)>,
}

impl Design {
    fn new(kind: ModelKind) -> Self {
        let parts: Vec<_> = data::parts(kind).into_iter().filter(|p| !p.reference).map(|p| (p.name, p.label, p.dims)).collect();
        let (part, label) = parts.first().map(|p| (p.0, p.1)).unwrap_or(("", ""));
        let has = kind == ModelKind::SensorBox;
        Self {
            view: View::default(),
            fit_key: None,
            part,
            label,
            parts,
            history: if has { vec![Run::latest(), Run::previous()] } else { vec![] },
            selected: if has { Some(0) } else { None },
            has_study: has,
            mode: if has { 1 } else { 0 },
            field: 0,
            probe: None,
            run_started: None,
            run_title: String::new(),
            progress: 0.0,
            animate: false,
            returning: false,
            deform: false,
            anim_origin: (0.0, 0.0),
            open: [false; 4],
            progress_open: false,
            content_key: (if has { Some(0) } else { None }, if has { 1 } else { 0 }, 0),
            legend_h: 0.0,
            exporting: None,
            scroll_to: None,
            tip: None,
            prev: None,
            last_opts: None,
            fade_key: None,
            tween: None,
            loaded_at: f64::NEG_INFINITY,
            suggest_at: None,
            part_load: None,
            run_load: None,
        }
    }
    fn result(&self) -> Option<&Run> {
        self.selected.and_then(|i| self.history.get(i))
    }
    fn reset_playback(&mut self) {
        self.probe = None;
        self.animate = false;
        self.deform = false;
        self.returning = false;
        self.progress = 0.0;
    }
}

pub struct SimulationState {
    designs: HashMap<u32, Design>,
    wire: bool,
    section: Option<usize>,
    cut: f32,
    /// Details panel width chosen by dragging (0 = default).
    width: f32,
    drag: Option<(f32, f32)>,
    thumbs: HashMap<u32, (Target, Vec2)>,
    /// Every part's render for the part menu, per design colour.
    part_thumbs: HashMap<(ModelKind, u32, &'static str), (Target, Vec2)>,
    cube_drag: Option<(Pos2, bool)>,
    /// Passes of this tab, for telling inserted elements from kept ones.
    pass: u64,
    /// Part triangles for hover and probe picking.
    tris: HashMap<(ModelKind, &'static str), Arc<Vec<[Vec3; 3]>>>,
    /// Test hooks applied after a few passes (`PANDA_SIM=late-open,...`).
    late: Vec<String>,
}

impl Default for SimulationState {
    fn default() -> Self {
        Self { designs: HashMap::new(), wire: false, section: None, cut: 0.5, width: 0.0, drag: None, thumbs: HashMap::new(), part_thumbs: HashMap::new(), cube_drag: None, pass: 0, late: vec![], tris: HashMap::new() }
    }
}

/// The old tab's load latency; screenshots skip it.
fn latency(secs: f64) -> f64 {
    static SHOT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *SHOT.get_or_init(|| std::env::var("PANDA_SHOT").is_ok()) { 0.0 } else { secs }
}

enum Act {
    Notify(String),
    Menu(&'static str, Vec<MenuItem>, Pos2, bool),
}

// ---------------------------------------------------------------- entry

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = widgets::theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let mut st = std::mem::take(&mut app.editor.simulation);
    let mut acts = vec![];
    let now = widgets::now(ui);
    st.pass += 1;
    let pass_no = st.pass;
    ui.data_mut(|d| d.insert_temp(Id::NULL.with("sim-pass"), pass_no));

    if !st.designs.contains_key(&project.id) {
        let mut d = Design::new(project.model);
        d.loaded_at = now + latency(0.8);
        // Test hooks for screenshots of the other states: PANDA_SIM=setup,running,intro,field2,open,section,...
        // `late-*` hooks change state after a few passes so the change animates.
        for k in std::env::var("PANDA_SIM").unwrap_or_default().split(',') {
            match k {
                "setup" => d.mode = 0,
                "current" => (d.selected, d.mode) = (None, 0),
                "running" => {
                    d.run_started = Some(now - 4.2);
                    d.run_title = "50 N lid pull-off on dovetail rails (rerun)".into();
                    d.progress_open = true;
                    (d.selected, d.mode) = (None, 0);
                }
                "scroll" => d.scroll_to = Some(420.0),
                "probe" => d.probe = Some(Probe { face: 7, value: 2.318, area: 251.2 }),
                "scrollend" => d.scroll_to = Some(5000.0),
                "intro" => (d.history, d.selected, d.has_study, d.mode) = (vec![], None, false, 0),
                "field1" => d.field = 1,
                "field2" => d.field = 2,
                "open" => d.open = [true; 4],
                "section" => st.section = Some(0),
                "loading" => d.loaded_at = f64::INFINITY,
                "suggesting" => d.suggest_at = Some(f64::INFINITY),
                k if k.starts_with("late-") => st.late.push(k.to_string()),
                _ => {}
            }
        }
        d.content_key = (d.selected, d.mode, d.field);
        st.designs.insert(project.id, d);
    }
    if st.pass == 24 {
        let d = st.designs.get_mut(&project.id).unwrap();
        for k in std::mem::take(&mut st.late) {
            match k.as_str() {
                "late-open" => d.open = [true; 4],
                "late-close" => d.open = [false; 4],
                "late-field" => d.field = 1,
                "late-setup" => d.mode = 0,
                "late-section" => st.section = Some(0),
                "late-run" => {
                    d.run_started = Some(now);
                    d.run_title = "50 N lid pull-off on dovetail rails (rerun)".into();
                    (d.selected, d.mode) = (None, 0);
                }
                "late-cube" => {
                    let mut to = d.view.cam;
                    to.face("front");
                    d.tween = Some((now, d.view.cam, to));
                }
                _ => {}
            }
        }
    }
    // Menu picks from earlier frames: the old tab reloads (`busy === "load"`) before showing them.
    {
        let d = st.designs.get_mut(&project.id).unwrap();
        if let Some(i) = app.take_pick("sim-runs") {
            let sel = if i < d.history.len() { Some(i) } else { None };
            if sel != d.selected {
                d.run_load = Some((now + latency(0.45), sel));
            }
        }
        if let Some((at, sel)) = d.run_load
            && now >= at
        {
            d.run_load = None;
            d.selected = sel;
            d.mode = if sel.is_some() { 1 } else { 0 };
            d.field = 0;
            d.reset_playback();
        }
        if let Some(i) = app.take_pick("sim-part")
            && d.parts.get(i).is_some_and(|p| p.0 != d.part)
        {
            d.part_load = Some((now + latency(0.5), i));
        }
        if let Some((at, i)) = d.part_load
            && now >= at
        {
            d.part_load = None;
            let p = d.parts[i];
            d.part = p.0;
            d.label = p.1;
            d.fit_key = None;
            d.probe = None;
            st.thumbs.remove(&project.id);
        }
        if d.run_load.is_some() || d.part_load.is_some() {
            ui.ctx().request_repaint();
        }
    }
    let runs_open = app.menu_open("sim-runs");
    let part_open = app.menu_open("sim-part");

    // Fake run completion.
    {
        let d = st.designs.get_mut(&project.id).unwrap();
        if let Some(s) = d.run_started
            && now - s >= RUN_SECS
        {
            d.run_started = None;
            d.history.insert(0, Run::fresh(&d.run_title));
            d.selected = Some(0);
            d.has_study = true;
            d.mode = 1;
            d.field = 0;
            d.reset_playback();
            acts.push(Act::Notify(format!("Simulation finished: {}", d.run_title)));
        }
    }

    if project.model == ModelKind::Empty {
        veil(ui, rect, &t, &mut acts);
    } else {
        // Part thumbnail for the header art and the badge.
        if let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.as_ref())
            && !st.thumbs.contains_key(&project.id)
        {
            let d = &st.designs[&project.id];
            if !d.part.is_empty() {
                let thumb = renderer.thumbnail_of(rs, project.model, project.theme, 46.0, ui.ctx().pixels_per_point(), Some(d.part));
                st.thumbs.insert(project.id, thumb);
            }
        }
        // The part menu's renders (`previews` in the old tab).
        if let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.as_ref()) {
            let theme = u32::from_be_bytes(project.theme.to_array());
            for &(name, ..) in &st.designs[&project.id].parts {
                let key = (project.model, theme, name);
                if !name.is_empty() && !st.part_thumbs.contains_key(&key) {
                    let thumb = renderer.thumbnail_of(rs, project.model, project.theme, 46.0, ui.ctx().pixels_per_point(), Some(name));
                    st.part_thumbs.insert(key, thumb);
                }
            }
        }
        let d = &st.designs[&project.id];
        if now < d.loaded_at {
            let thumb = st.thumbs.get(&project.id).map(|(tg, s)| (tg.tex, *s));
            preparing(ui, rect, &t, thumb, project.id);
            ui.ctx().request_repaint();
        } else {
            layout(app, &mut st, ui, rect, &project, &t, now, (runs_open, part_open), &mut acts);
        }
    }

    app.editor.simulation = st;
    for a in acts {
        match a {
            Act::Notify(s) => app.notify(s),
            Act::Menu(key, items, pos, right) => app.open_custom_menu(ui.ctx(), key, items, pos, right),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn layout(app: &mut App, st: &mut SimulationState, ui: &mut Ui, rect: Rect, project: &data::Project, t: &Theme, now: f64, menus: (bool, bool), acts: &mut Vec<Act>) {
    let (runs_open, part_open) = menus;
    let pid = project.id;
    let thumb = st.thumbs.get(&pid).map(|(tg, s)| (tg.tex, *s));
    let has_aside = st.designs[&pid].has_study;
    // Panel width: min(340, 32%) unless dragged, clamped.
    let width = rect.width();
    let (minimum, maximum) = (286.0f32, (width - 330.0).max(286.0));
    let preferred = if st.width > 0.0 { st.width } else { 340.0f32.min(width * 0.32) };
    let size = preferred.clamp(minimum, maximum).round();
    // The details panel floats over the right of the view: the 3D view fills the
    // whole stage (`view`), the overlays keep to the part left of the card (`stage`),
    // and the camera centres the part there.
    let aside = widgets::floating_rect(rect, size);
    let stage = if has_aside { Rect::from_min_max(rect.min, pos2(aside.left() - widgets::FLOAT_GAP, rect.bottom())) } else { rect };
    let view = rect;
    let right_inset = view.right() - stage.right();

    // ---- viewport
    let resp = ui.interact(view, ui.scope_id().with("sim-viewport"), Sense::click_and_drag());
    let part = st.designs[&pid].part;
    let tris = st
        .tris
        .entry((project.model, part))
        .or_insert_with(|| Arc::new(crate::models::build(project.model).into_iter().filter(|p| p.name == part).flat_map(|p| p.meshes.into_iter().flat_map(|(m, _)| m.tris)).collect()))
        .clone();
    let d = st.designs.get_mut(&pid).unwrap();
    if d.content_key != (d.selected, d.mode, d.field) {
        d.content_key = (d.selected, d.mode, d.field);
        d.reset_playback();
    }
    let running = d.run_started.is_some();
    let result = d.result().cloned();
    let fields = result.as_ref().map(|r| r.fields()).unwrap_or_default();
    let field = if d.mode == 1 && !running { fields.get(d.field).cloned() } else { None };

    let mut part_box = None;
    let mut model_z = (0.0, 1.0);
    if let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.clone()) {
        let info = renderer.parts_info(&rs.device, project.model, project.theme);
        if let Some((lo, hi)) = renderer.bounds(project.model, project.theme) {
            model_z = (lo.z, hi.z);
        }
        let mine = info.iter().find(|p| p.0 == d.part).or(info.iter().find(|p| !p.1));
        let (lo, hi) = mine.map(|p| (p.2, p.3)).unwrap_or((Vec3::splat(-10.0), Vec3::splat(10.0)));
        part_box = Some((lo, hi));
        let hidden: Vec<&'static str> = info.iter().filter(|p| p.0 != d.part).map(|p| p.0).collect();
        // Frame the part above the legend (simulation-view.js `fit`).
        let inset = if field.as_ref().is_some_and(|f| f.playable) || running || !d.has_study { d.legend_h } else { 0.0 };
        let key = [view.width() as i32, view.height() as i32, inset as i32, right_inset as i32, d.part.bytes().map(|b| b as i32).sum()];
        if d.fit_key != Some(key) {
            if d.fit_key.is_none() {
                let v = vec3(1.0, -1.6, 1.0).normalize();
                d.view.cam.yaw = v.y.atan2(v.x);
                d.view.cam.pitch = v.z.asin();
            }
            fit(&mut d.view.cam, lo, hi, view.size(), inset, right_inset);
            d.fit_key = Some(key);
            d.view.fitted = true;
        }
        // View cube turn (view-orbit.js): 480 ms smoothstep; azimuth the short way
        // round, polar angle, distance and target lerped, ending framed.
        if let Some((t0, from, mut to)) = d.tween {
            fit(&mut to, lo, hi, view.size(), inset, right_inset);
            let k = (since(ui, t0) / 0.48).min(1.0);
            let e = k * k * (3.0 - 2.0 * k);
            let pi = std::f32::consts::PI;
            let turn = (to.yaw - from.yaw + pi).rem_euclid(std::f32::consts::TAU) - pi;
            d.view.stop_tween();
            let cam = &mut d.view.cam;
            cam.yaw = from.yaw + turn * e;
            cam.pitch = from.pitch + (to.pitch - from.pitch) * e;
            cam.dist = from.dist + (to.dist - from.dist) * e;
            cam.target = from.target.lerp(to.target, e);
            if k >= 1.0 {
                d.tween = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        let clip = st.section.map(|a| {
            let n = [Vec3::X, Vec3::Y, Vec3::Z][a];
            (n, lo[a] + st.cut * (hi[a] - lo[a]))
        });
        let o = RenderOpts {
            background: Some((t.viewer_a, t.viewer_b)),
            grid: false,
            dark: t.dark,
            edges: true,
            hidden,
            clip,
            stress: field.is_some(),
            ..Default::default()
        };
        if resp.dragged() {
            d.tween = None;
        }
        // `fadePrevious`: when the run, part or field changes, the outgoing frame
        // stays on top and fades out over 260 ms ease-in-out.
        let fade_key = (d.selected, d.part, field.as_ref().map(|_| d.field));
        if d.fade_key.is_some_and(|k| k != fade_key)
            && let Some(last) = d.last_opts.clone()
        {
            let mut prev = View::default();
            prev.cam = d.view.cam;
            prev.fitted = true;
            // Surfaces blur the live view, not the one fading out over it.
            prev.backdrop = false;
            d.prev = Some((prev, now));
            d.last_opts = Some(last);
        }
        d.fade_key = Some(fade_key);
        d.view.show(ui, renderer, &rs, view, &resp, project.model, project.theme, o.clone());
        if let Some((prev, t0)) = &mut d.prev {
            let k = (since(ui, *t0) / 0.26).min(1.0);
            if k < 1.0 {
                let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(view));
                fui.multiply_opacity(1.0 - EASE_IN_OUT.at(k));
                let none = fui.interact(Rect::NOTHING, fui.scope_id().with("sim-prev"), Sense::hover());
                if let Some(last) = &d.last_opts {
                    prev.show(&mut fui, renderer, &rs, view, &none, project.model, project.theme, last.clone());
                }
                ui.ctx().request_repaint();
            } else {
                d.prev = None;
            }
        }
        if d.prev.is_none() {
            d.last_opts = Some(o);
        }
    }
    let (lo, hi) = part_box.unwrap_or((Vec3::ZERO, Vec3::ONE));
    let clip = st.section.map(|a| ([Vec3::X, Vec3::Y, Vec3::Z][a], lo[a] + st.cut * (hi[a] - lo[a])));

    // Hover readout and face probe.
    let hit = resp.hover_pos().filter(|_| !resp.dragged()).and_then(|p| {
        let (o, dir) = d.view.cam.ray(pos2(p.x - view.left(), p.y - view.top()), view.size());
        pick(&tris, o, dir, clip).map(|h| (p, h))
    });
    let value_at = |p: Vec3, f: &Field| {
        let s = fake_stress(p, model_z);
        if f.reverse { f.max - s * (f.max - f.min) } else { f.min + s * (f.max - f.min) }
    };
    if resp.clicked()
        && let Some((_, (point, side))) = hit
        && !running
    {
        let faces = [5u32, 9, 3, 11, 7, 1];
        let dims = hi - lo;
        let area = match side / 2 {
            0 => dims.y * dims.z,
            1 => dims.x * dims.z,
            _ => dims.x * dims.y,
        };
        d.probe = Some(Probe { face: faces[side], value: field.as_ref().map(|f| value_at(point, f)).unwrap_or(0.0), area });
    }
    // `simulation-view.js`: OrbitControls' `cursorStyle = "grab"`, grabbing
    // while it orbits or pans; hovering a face only shows the tip.
    if resp.dragged() || resp.is_pointer_button_down_on() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }

    let painter = ui.painter().clone().with_clip_rect(view.intersect(ui.clip_rect()));
    // Result pin.
    if let Some(r) = &result
        && field.is_some()
    {
        let (label, value, unit, point) = match d.field {
            0 => ("Peak", r.peak, "MPa", lo + (hi - lo) * vec3(0.93, 0.0, 1.0)),
            1 => ("Max", r.disp, "mm", lo + (hi - lo) * vec3(0.5, 0.0, 1.0)),
            2 => ("Weakest", r.ratio, "×", lo + (hi - lo) * vec3(0.12, 0.0, 0.95)),
            _ => ("Weakest", r.quality, "", lo + (hi - lo) * vec3(0.3, 0.0, 0.35)),
        };
        let clipped = clip.is_some_and(|(n, dd)| n.dot(point) > dd);
        if !clipped && let Some(sp) = d.view.cam.project(point, view.size()) {
            let at = view.min + sp.to_vec2();
            let (o, dir) = d.view.cam.ray(sp, view.size());
            let hidden = pick(&tris, o, dir, clip).is_some_and(|(q, _)| (q - point).length() > (hi - lo).length() * 0.04 && (q - o).length() < (point - o).length());
            // `setPins` makes a new pin (its label pops in) whenever the viewer is re-shown.
            let key = (d.selected, d.field, d.probe.map(|p| p.face), st.wire, d.deform, t.dark);
            let age = mounted(ui, ui.scope_id().with(("sim-pin", pid)), key);
            pin(ui, &painter, t, at, label, format!("{} {}", prec(value, 3), unit).trim(), hidden, age);
        }
    }
    // `.sim-tip`: fades (opacity .15s) to .94 where the pointer is, and out in place.
    if let (Some((p, (point, _))), Some(f)) = (hit, &field) {
        d.tip = Some((p, format!("{} {}", prec(value_at(point, f), 3), f.lunit).trim().to_string()));
    }
    let tip_a = tr(ui, ui.scope_id().with(("sim-tip", pid)), if hit.is_some() && field.is_some() { 0.94 } else { 0.0 }, 0.15, CSS_EASE);
    if field.is_none() {
        d.tip = None;
    }
    if let Some((p, text)) = &d.tip
        && tip_a > 0.0
    {
        let g = galley(ui, text.clone(), mono(11.5, 600), t.bg);
        let r = Rect::from_min_size(pos2((p.x + 14.0).round(), (p.y - 34.0).round()), g.size() + vec2(18.0, 10.0));
        let mut tp = painter.clone();
        tp.multiply_opacity(tip_a);
        shadows(&tp, r, cr(9.0), &t.shadow_sm());
        tp.rect_filled(r, cr(9.0), t.text);
        put(&tp, r.center(), Align2::CENTER_CENTER, g);
    }

    // ---- top controls
    let top = stage.top() + 16.0;
    let mut x = stage.left() + 16.0;
    let gy = top + 18.0;
    if result.is_some() && !running {
        let mut m = d.mode;
        let r = seg_raised(ui, pos2(x, gy), "sim-mode", &["Setup", "Results"], &mut m, t);
        d.mode = m;
        x = r.right() + 8.0;
    } else {
        // Part badge (a picker before any study exists).
        let can_pick = d.parts.len() > 1 && !d.has_study && !running;
        let font = sans(13.5, 630);
        let lw = widgets::text_width(ui, d.label, font.clone()).min(180.0);
        let w = 11.0 + 28.0 + 8.0 + lw + if can_pick { 8.0 + 14.0 } else { 0.0 } + 11.0;
        let r = Rect::from_min_size(pos2(x, gy - 18.0), vec2(w, 36.0));
        let id = ui.scope_id().with(("sim-badge", pid));
        // A plain badge still takes the pointer (default cursor) over the stage.
        let resp = ui.interact(r, id, Sense::click_and_drag());
        // `.badge.picker:hover, :has(:open)`: `.picker` transitions background and border .2s.
        let hot = can_pick && (resp.hovered() || part_open);
        let bg = trc(ui, id.with("bg"), if hot { t.surface } else { t.raised }, 0.2, CSS_EASE);
        let bc = trc(ui, id.with("bc"), if hot { t.line2 } else { t.line }, 0.2, CSS_EASE);
        let p = ui.painter();
        shadows(p, r, cr(18.0), &t.shadow_sm());
        // `.badge`: backdrop-filter blur(14px).
        widgets::backdrop_blur(p, r, 18.0, 14.0);
        p.rect(r, cr(18.0), bg, Stroke::new(1.0, bc), StrokeKind::Inside);
        if let Some((at, _)) = d.part_load {
            // `busy === "load"`: a spinning LoaderCircle in place of the part image.
            let age = mounted(ui, id.with("spin"), at.to_bits());
            spin(ui, p, pos2(r.left() + 11.0 + 8.0, r.center().y), 16.0, t.text, age);
        } else if let Some((Some(tex), s)) = thumb {
            let k = (28.0 / s.x).min(26.0 / s.y) * 1.28;
            p.image(tex, Rect::from_center_size(pos2(r.left() + 11.0 + 14.0, r.center().y), s * k), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        } else {
            icons::paint(p, icons::BOX, pos2(r.left() + 11.0 + 8.0, r.center().y), 16.0, t.text);
        }
        let g = widgets::galley_elide(ui, d.label, font, t.text, lw + 1.0);
        put(p, pos2(r.left() + 47.0, r.center().y), Align2::LEFT_CENTER, g);
        if can_pick {
            // `.picker > svg:last-of-type`: rotate(180deg) while open, .25s --ease.
            let rot = tr(ui, id.with("chev"), if part_open { std::f32::consts::PI } else { 0.0 }, 0.25, EASE);
            icons::paint_rotated(p, icons::CHEVRON_DOWN, pos2(r.right() - 11.0 - 7.0, r.center().y), 14.0, t.text, rot);
            if resp.clicked() {
                let theme = u32::from_be_bytes(project.theme.to_array());
                let items = d.parts.iter().map(|p| MenuItem::new(icons::BOX, p.1).image(st.part_thumbs.get(&(project.model, theme, p.0)).and_then(|(tg, s)| tg.tex.map(|x| (x, *s)))).note(format!("{} mm", p.2.iter().map(|v| prec(*v, 4)).collect::<Vec<_>>().join(" × "))).checked(p.0 == d.part)).collect();
                acts.push(Act::Menu("sim-part", items, pos2(r.left(), r.bottom() + 8.0), false));
            }
            resp.on_hover_cursor(CursorIcon::PointingHand);
        }
        x = r.right() + 8.0;
    }
    // Mesh and section toggles.
    for (i, (icon, on)) in [(icons::GRID3_X3, st.wire), (icons::SCISSORS, st.section.is_some())].into_iter().enumerate() {
        let c = pos2(x + 18.0, gy);
        let r = Rect::from_center_size(c, Vec2::splat(36.0));
        let resp = ui.interact(r, ui.scope_id().with(("sim-tool", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let resp = resp.on_hover_text(if i == 0 { "Show mesh" } else { "Section view" });
        // `.top .icon.on` has no transition: the accent fill switches at once.
        let p = ui.painter();
        shadows(p, r, cr(18.0), &t.shadow_sm());
        // `.top .icon`: backdrop-filter blur(14px).
        widgets::backdrop_blur(p, r, 18.0, 14.0);
        p.rect(r, cr(18.0), if on { t.accent } else { t.raised }, Stroke::new(1.0, t.line), StrokeKind::Inside);
        icons::paint(p, icon, c, 16.0, if on { t.on_accent } else { t.text });
        if resp.clicked() {
            if i == 0 {
                st.wire = !st.wire;
            } else {
                st.section = if st.section.is_some() { None } else { Some(0) };
            }
        }
        x = r.right() + 8.0;
    }
    if let Some(axis) = st.section {
        section_group(ui, pos2(x, gy), st, axis, t);
    }
    // View cube.
    let d = st.designs.get_mut(&pid).unwrap();
    let cube_c = pos2(stage.right() - 16.0 - 59.0, top + 54.0);
    if let Some(face) = view_cube(ui, &mut d.view.cam, cube_c, t, &mut st.cube_drag, &mut d.tween) {
        let mut to = d.view.cam;
        to.face(face);
        d.tween = Some((now, d.view.cam, to));
    }

    // ---- bottom stack
    let mut bottom = stage.bottom() - 20.0;
    let cx = stage.center().x;
    let avail = stage.width() - 32.0;
    if running {
        let h = waiting(ui, pos2(cx, bottom), avail, t, pid);
        d.legend_h = h;
        bottom -= h + 10.0;
    } else if let Some(f) = &field {
        let hint = format!("{}Hover to read values · click to ask about a spot", if d.deform { "Exaggerated shape · " } else { "" });
        let g = galley(ui, hint, sans(12.0, 450), t.text2);
        cover(ui, Rect::from_center_size(pos2(cx, bottom - 9.0), g.size()), "legend-hint");
        put(ui.painter(), pos2(cx, bottom - 9.0), Align2::CENTER_CENTER, g);
        bottom -= 18.0 + 10.0;
        let h = legend(ui, d, f, pos2(cx, bottom), avail.min(330.0), t, now, pid);
        d.legend_h = h;
        bottom -= h + 10.0;
    } else if !d.has_study {
        let h = intro(ui, d, pos2(cx, bottom), avail.min(590.0), t, acts, now, pid);
        d.legend_h = h;
        bottom -= h + 10.0;
    } else if d.probe.is_none() {
        hint_pill(ui, pos2(cx, bottom), t);
    }
    if let Some(pr) = d.probe {
        let text = match &field {
            Some(f) => format!("Face {} · {} {}", pr.face, prec(pr.value, 4), f.lunit),
            None => format!("Face {} · Plane · {} mm²", pr.face, prec(pr.area, 4)),
        };
        match probe_pill(ui, pos2(cx, bottom), text.trim(), t) {
            Some(true) => {
                let what = if field.is_some() { "explain this result and how to improve it." } else { "use this face for " };
                acts.push(Act::Notify(format!("Asked Panda about face {}: {what}", pr.face)));
            }
            Some(false) => d.probe = None,
            None => {}
        }
    }

    // ---- details panel
    if has_aside {
        // `aside { animation: enter .32s var(--ease) }` when the study appears; the page
        // background shows through while it fades.
        let age = mounted(ui, ui.scope_id().with(("sim-aside", pid)), ());
        let m = mark(ui);
        details(ui, st, pid, aside, size, (minimum, maximum), thumb, t, now, runs_open, acts);
        enter(ui, m, age, 0.32, 0.0, true);
    }
    if st.designs[&pid].animate || st.designs[&pid].run_started.is_some() {
        ui.ctx().request_repaint();
    }
}

/// Fit the camera like the old orthographic `fit`: the part's bounding sphere
/// fills `min(w, 0.74 h, h - inset - min(95, 0.24 h))`, shifted up by inset / 2.
/// `right`: points on the right covered by the floating panel; the part centres
/// in what is left.
fn fit(cam: &mut Camera, lo: Vec3, hi: Vec3, size: Vec2, legend: f32, right: f32) {
    let (w, h) = (size.x, size.y);
    let inset = legend.min(h * 0.48);
    let radius = (hi - lo).length() / 2.0;
    let m = (w - right).min(h * 0.74).min(h - inset - (95.0f32).min(h * 0.24)).max(50.0);
    let half_h = h * radius * 1.24 / m;
    let aspect = w / h;
    let vhalf = ((cam.fov / 2.0).to_radians().tan() / aspect.min(1.0)).atan();
    cam.target = (lo + hi) / 2.0;
    cam.dist = half_h / vhalf.tan();
    let per_px = 2.0 * half_h / h;
    let fwd = -cam.dir();
    let right_v = fwd.cross(Vec3::Z).normalize_or_zero();
    let up = right_v.cross(fwd).normalize_or_zero();
    cam.target -= up * (inset / 2.0) * per_px;
    cam.target += right_v * (right / 2.0) * per_px;
}

/// The viewer's fake stress field (same formula as the shader), 0..1.
fn fake_stress(p: Vec3, z: (f32, f32)) -> f32 {
    let h = ((p.z - z.0) / (z.1 - z.0).max(1.0)).clamp(0.0, 1.0);
    let ripple = 0.5 + 0.5 * (p.x * 0.21 + (p.y * 0.3).cos() * 2.0).sin() * (p.y * 0.17 + p.z * 0.13).cos();
    let k = ((h - 0.82) / 0.18).clamp(0.0, 1.0);
    let rim = k * k * (3.0 - 2.0 * k) * (0.55 + 0.45 * (p.x * 0.35).sin());
    (0.06 + ripple * 0.16 + rim * 0.5).clamp(0.0, 1.0)
}

/// Closest hit of a ray with the part's triangles on the kept side of the section:
/// point and the axis side of its normal (0 -x, 1 +x, 2 -y ...).
fn pick(tris: &[[Vec3; 3]], o: Vec3, d: Vec3, clip: Option<(Vec3, f32)>) -> Option<(Vec3, usize)> {
    let mut best: Option<(f32, Vec3, Vec3)> = None;
    for [a, b, c] in tris {
        let (e1, e2) = (*b - *a, *c - *a);
        let p = d.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-9 {
            continue;
        }
        let inv = 1.0 / det;
        let s = o - *a;
        let u = s.dot(p) * inv;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = d.dot(q) * inv;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let dist = e2.dot(q) * inv;
        if dist <= 0.0 || best.is_some_and(|b| b.0 <= dist) {
            continue;
        }
        let hit = o + d * dist;
        if clip.is_some_and(|(n, k)| hit.dot(n) > k) {
            continue;
        }
        best = Some((dist, hit, e1.cross(e2)));
    }
    best.map(|(_, hit, n)| {
        let n = if n.dot(d) > 0.0 { -n } else { n };
        let a = (0..3).max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs())).unwrap_or(2);
        (hit, a * 2 + usize::from(n[a] > 0.0))
    })
}

// ---------------------------------------------------------------- motion
//
// The old tab's CSS transitions, CSS keyframes and Svelte transitions, timed like
// the browser: exact cubic-bezier curves, the same durations and delays, and both
// directions where the old app animates both.

/// `cubic-bezier(x1, y1, x2, y2)`, solved for x the way browsers do (Newton, then bisection).
#[derive(Clone, Copy)]
struct Bezier(f64, f64, f64, f64);

/// `--ease` (app.css).
const EASE: Bezier = Bezier(0.22, 1.0, 0.36, 1.0);
/// The `ease` keyword: what a `transition` without a timing function uses.
const CSS_EASE: Bezier = Bezier(0.25, 0.1, 0.25, 1.0);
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

/// `svelte/easing` cubicOut, the default of `fly` and what `slide` uses here.
fn cubic_out(t: f32) -> f32 {
    let f = t.clamp(0.0, 1.0) - 1.0;
    f * f * f + 1.0
}

/// `PANDA_SIM_T=0.1` holds every animation that many seconds after it began (screenshots).
fn frozen() -> Option<f64> {
    static T: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var("PANDA_SIM_T").ok().and_then(|s| s.parse().ok()))
}

fn clock(ui: &Ui) -> f64 {
    ui.input(|i| i.time)
}

/// Animation time since `start`, held by `PANDA_SIM_T`.
fn since(ui: &Ui, start: f64) -> f32 {
    let e = (clock(ui) - start).max(0.0);
    frozen().map_or(e, |f| e.min(f)) as f32
}

/// Linear progress of a keyframe animation `age` seconds after insertion; repaints until done.
fn prog(ui: &Ui, age: f32, dur: f32, delay: f32) -> f32 {
    let p = ((age - delay) / dur).clamp(0.0, 1.0);
    if p < 1.0 && frozen().is_none_or(|f| (age as f64) < f) {
        ui.ctx().request_repaint();
    }
    p
}

/// Ticks once per pass of this tab (hidden tabs keep their elements, like `visibility:hidden`).
fn pass(ui: &Ui) -> u64 {
    ui.data(|d| d.get_temp(Id::NULL.with("sim-pass"))).unwrap_or(0)
}

#[derive(Clone)]
struct Mount {
    key: u64,
    seen: u64,
    at: f64,
    still: bool,
}

/// Seconds since an element was inserted: first drawn, drawn again after a pass
/// without it, or drawn with a new `key` (`{#key}`). CSS animations restart then.
fn mounted(ui: &Ui, id: Id, key: impl Hash) -> f32 {
    insert(ui, id, key, false).0
}

/// For a local Svelte intro: the element's age and whether its intro plays, which it
/// does not when the parent block (`parent` seconds old) was inserted in the same pass.
fn born(ui: &Ui, id: Id, key: impl Hash, parent: f32) -> (f32, bool) {
    let (age, still) = insert(ui, id, key, parent <= 0.0);
    (age, !still)
}

fn insert(ui: &Ui, id: Id, key: impl Hash, still: bool) -> (f32, bool) {
    let key = {
        use std::hash::Hasher;
        let mut h = std::hash::DefaultHasher::new();
        key.hash(&mut h);
        h.finish()
    };
    let (p, t) = (pass(ui), clock(ui));
    let fresh = || Mount { key, seen: p, at: t, still };
    let m = ui.data_mut(|d| {
        let m = d.get_temp_mut_or_insert_with(id, fresh);
        if m.key != key || m.seen + 1 < p {
            *m = fresh();
        }
        m.seen = p;
        m.clone()
    });
    (since(ui, m.at), m.still)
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

fn tr(ui: &Ui, id: Id, target: f32, dur: f32, curve: Bezier) -> f32 {
    tr4(ui, id, [target, 0.0, 0.0, 0.0], dur, curve)[0]
}

fn trb(ui: &Ui, id: Id, on: bool, dur: f32, curve: Bezier) -> f32 {
    tr(ui, id, if on { 1.0 } else { 0.0 }, dur, curve)
}

/// A colour transition, interpolated premultiplied like CSS.
fn trc(ui: &Ui, id: Id, target: Color32, dur: f32, curve: Bezier) -> Color32 {
    let v = tr4(ui, id, target.to_array().map(|c| c as f32), dur, curve);
    let b = |x: f32| x.round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(b(v[0]), b(v[1]), b(v[2]), b(v[3]))
}

#[derive(Clone)]
struct Sv {
    from: f32,
    to: f32,
    at: f64,
    dur: f32,
}

/// A Svelte 5 `transition:` (intro and outro): t moves from where it is to 1 or 0,
/// eased, over the duration scaled by the distance. 0 means removed.
fn svelte(ui: &Ui, id: Id, on: bool, dur: f32, easing: fn(f32) -> f32) -> f32 {
    let t = clock(ui);
    let target = if on { 1.0 } else { 0.0 };
    let cur = move |s: &Sv| {
        if s.dur <= 0.0 {
            return (s.to, false);
        }
        let e = (t - s.at).max(0.0);
        let p = (frozen().map_or(e, |f| e.min(f)) as f32 / s.dur).min(1.0);
        (s.from + (s.to - s.from) * easing(p), p < 1.0)
    };
    let (v, moving) = ui.data_mut(|d| {
        let s = d.get_temp_mut_or_insert_with(id, || Sv { from: target, to: target, at: t, dur: 0.0 });
        if s.to != target {
            let c = cur(s).0;
            *s = Sv { from: c, to: target, at: t, dur: dur * (target - c).abs() };
        }
        cur(s)
    });
    if moving {
        ui.ctx().request_repaint();
    }
    v
}

/// Marks the paint list; everything after it can be `post`-processed.
fn mark(ui: &Ui) -> ShapeIdx {
    ui.painter().add(Shape::Noop)
}

/// CSS `opacity` and `transform` on an element: everything painted on this layer since
/// `start` is faded, scaled about `origin` and shifted. `move_clip` also moves clip
/// rects (the element is itself a scroll or overflow container).
fn post(ui: &Ui, start: ShapeIdx, opacity: f32, origin: Pos2, scale: f32, shift: Vec2, move_clip: bool) {
    let still = scale == 1.0 && shift == Vec2::ZERO;
    if still && opacity >= 1.0 {
        return;
    }
    let end = ui.painter().add(Shape::Noop);
    let tf = TSTransform::new(shift + origin.to_vec2() * (1.0 - scale), scale);
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for i in start.0 + 1..end.0 {
            list.mutate_shape(ShapeIdx(i), |cs| {
                if !still {
                    cs.shape.transform(tf);
                    if move_clip {
                        cs.clip_rect = tf.mul_rect(cs.clip_rect);
                    }
                }
                if opacity < 1.0 {
                    egui::epaint::shape_transform::adjust_colors(&mut cs.shape, move |c| {
                        if *c != Color32::PLACEHOLDER {
                            *c = c.gamma_multiply(opacity);
                        }
                    });
                }
            });
        }
    });
}

/// `@keyframes enter` (opacity 0 and translateY(6px) → none) on what was painted since `start`.
fn enter(ui: &Ui, start: ShapeIdx, age: f32, dur: f32, delay: f32, move_clip: bool) {
    let e = EASE.at(prog(ui, age, dur, delay));
    post(ui, start, e, Pos2::ZERO, 1.0, vec2(0.0, 6.0 * (1.0 - e)), move_clip);
}

/// `@keyframes pop` (Simulation.svelte): from opacity 0, translateX(-6px) scale(.96)
/// to the element's own `transform`, translateX(`base`). Shapes are painted at the end
/// state; `origin` is the end box's centre.
fn pop(ui: &Ui, start: ShapeIdx, age: f32, dur: f32, origin: Pos2, base: f32) {
    let e = EASE.at(prog(ui, age, dur, 0.0));
    post(ui, start, e, origin, 0.96 + 0.04 * e, vec2((-6.0 - base) * (1.0 - e), 0.0), false);
}

/// `.spin` (0.9 s linear) on a LoaderCircle, timed from `age`.
fn spin(ui: &Ui, p: &Painter, c: Pos2, size: f32, color: Color32, age: f32) {
    let turn = (age % 0.9) / 0.9;
    icons::paint_rotated(p, icons::LOADER_CIRCLE, c, size, color, turn * std::f32::consts::TAU);
    ui.ctx().request_repaint();
}

// ---------------------------------------------------------------- text helpers

struct Sp<'a>(&'a str, FontId, Color32, f32);

fn rich(ui: &Ui, spans: &[Sp], width: f32, lh: Option<f32>, max_rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    for s in spans {
        job.append(s.0, 0.0, TextFormat { font_id: s.1.clone(), color: s.2, extra_letter_spacing: s.3 * s.1.size, line_height: lh, ..Default::default() });
    }
    job.wrap = TextWrapping { max_width: width.max(1.0), max_rows, break_anywhere: false, overflow_character: Some('…') };
    ui.fonts_mut(|f| f.layout_job(job))
}

fn wrap(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, lh: f32) -> Arc<Galley> {
    rich(ui, &[Sp(text, font, color, 0.0)], width, Some(lh), usize::MAX)
}

/// CSS `text-wrap: balance`: the narrowest width that keeps the line count.
fn balanced(ui: &Ui, spans: &[Sp], width: f32, lh: f32, max_rows: usize) -> Arc<Galley> {
    let g = rich(ui, spans, width, Some(lh), max_rows);
    let rows = g.rows.len();
    if rows <= 1 {
        return g;
    }
    let (mut a, mut b) = (width * 0.3, width);
    for _ in 0..14 {
        let m = (a + b) / 2.0;
        if rich(ui, spans, m, Some(lh), usize::MAX).rows.len() <= rows {
            b = m;
        } else {
            a = m;
        }
    }
    rich(ui, spans, b + 0.5, Some(lh), max_rows)
}

/// JS `String(+x.toPrecision(p))`.
fn prec(x: f32, p: i32) -> String {
    if !x.is_finite() {
        return "—".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    let mag = x.abs().log10().floor() as i32;
    if mag < -6 {
        let m = x / 10f32.powi(mag);
        return format!("{}e{}", trim(format!("{:.*}", (p - 1).max(0) as usize, m)), mag);
    }
    let decimals = (p - 1 - mag).max(0) as usize;
    if decimals == 0 {
        let k = 10f64.powi(mag - p + 1);
        return format!("{}", ((x as f64 / k).round() * k) as i64);
    }
    trim(format!("{:.*}", decimals, x))
}

fn trim(s: String) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

fn thousands(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

// ---------------------------------------------------------------- stage pieces

/// `Segmented size="sm"` restyled by `.group :global(.segmented)`: a raised pill.
fn seg_raised(ui: &mut Ui, left_center: Pos2, salt: &str, opts: &[&str], selected: &mut usize, t: &Theme) -> Rect {
    let font = sans(12.5, 560);
    let widths: Vec<f32> = opts.iter().map(|o| 22.0 + widgets::text_width(ui, o, font.clone())).collect();
    let rect = Rect::from_min_size(pos2(left_center.x, left_center.y - 17.0), vec2(widths.iter().sum::<f32>() + 8.0, 34.0));
    let p = ui.painter().clone();
    shadows(&p, rect, cr(17.0), &t.shadow_sm());
    // `.group :global(.segmented)`: backdrop-filter blur(14px).
    widgets::backdrop_blur(&p, rect, 17.0, 14.0);
    p.rect(rect, cr(17.0), t.raised, Stroke::new(1.0, t.line), StrokeKind::Inside);
    cover(ui, rect, "seg");
    let id = ui.scope_id().with(("seg", salt));
    let mut xs = vec![];
    let mut x = rect.left() + 4.0;
    for w in &widths {
        xs.push(x);
        x += w;
    }
    let sel = (*selected).min(opts.len() - 1);
    // `.thumb.ready`: transform and width .32s --ease (measured relative to the track,
    // so moving the whole control does not animate it).
    let tv = tr4(ui, id.with("thumb"), [xs[sel] - rect.left(), widths[sel], 0.0, 0.0], 0.32, EASE);
    let thumb = Rect::from_min_size(pos2(rect.left() + tv[0], rect.top() + 4.0), vec2(tv[1], 26.0));
    shadows(&p, thumb, cr(13.0), &t.shadow_sm());
    p.rect(thumb, cr(13.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    for (i, o) in opts.iter().enumerate() {
        let r = Rect::from_min_size(pos2(xs[i], rect.top() + 4.0), vec2(widths[i], 26.0));
        let resp = ui.interact(r, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        // `button:hover:not(.on)` background has no transition; colour is .2s --ease.
        if i != sel && resp.hovered() {
            p.rect_filled(r, cr(13.0), t.accent_bg);
        }
        let fg = trc(ui, id.with(("fg", i)), if i == sel || resp.hovered() { t.text } else { mix(t.text2, 0.5, t.muted) }, 0.2, EASE);
        widgets::text(ui, &p, pos2(r.left() + 11.0, r.center().y), Align2::LEFT_CENTER, o, font.clone(), fg);
        if resp.clicked() {
            *selected = i;
        }
    }
    rect
}

/// The section plane group: X / Y / Z and a position slider.
/// `.section { animation: pop .22s var(--ease) }` when it appears.
fn section_group(ui: &mut Ui, left_center: Pos2, st: &mut SimulationState, axis: usize, t: &Theme) {
    let age = mounted(ui, ui.scope_id().with("sec-pop"), ());
    let m = mark(ui);
    let w = 4.0 + 3.0 * 26.0 + 2.0 * 2.0 + 6.0 + 96.0 + 10.0;
    let r = Rect::from_min_size(pos2(left_center.x, left_center.y - 17.0), vec2(w, 34.0));
    let p = ui.painter().clone();
    shadows(&p, r, cr(17.0), &t.shadow_sm());
    p.rect(r, cr(17.0), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
    cover(ui, r, "section");
    let mut x = r.left() + 4.0;
    for (i, name) in ["X", "Y", "Z"].iter().enumerate() {
        let b = Rect::from_min_size(pos2(x, r.center().y - 13.0), vec2(26.0, 26.0));
        let resp = ui.interact(b, ui.scope_id().with(("sec-axis", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        // `.section button`: background .2s, colour .2s (ease); pressed beats hover.
        let (bg, fg) = if axis == i {
            (t.text, t.bg)
        } else if resp.hovered() {
            (t.bg2, t.text2)
        } else {
            (Color32::TRANSPARENT, t.text2)
        };
        let bg = trc(ui, resp.id.with("bg"), bg, 0.2, CSS_EASE);
        let fg = trc(ui, resp.id.with("fg"), fg, 0.2, CSS_EASE);
        p.rect_filled(b, cr(13.0), bg);
        widgets::text(ui, &p, b.center(), Align2::CENTER_CENTER, name, sans(11.5, 600), fg);
        if resp.clicked() {
            st.section = Some(i);
        }
        x += 28.0;
    }
    // Range input (accent-color: text).
    let track = Rect::from_min_size(pos2(x - 2.0 + 6.0, r.center().y - 8.0), vec2(96.0, 16.0));
    // A range input keeps the UA's default cursor.
    let resp = ui.interact(track, ui.scope_id().with("sec-cut"), Sense::click_and_drag());
    if (resp.dragged() || resp.clicked())
        && let Some(pp) = resp.interact_pointer_pos()
    {
        st.cut = ((pp.x - track.left() - 8.0) / (track.width() - 16.0)).clamp(0.02, 0.98);
    }
    let tx = track.left() + 8.0 + st.cut * (track.width() - 16.0);
    let line = |a: f32, b: f32, c: Color32| p.rect_filled(Rect::from_min_max(pos2(a, track.center().y - 2.0), pos2(b, track.center().y + 2.0)), cr(2.0), c);
    line(track.left(), track.right(), t.bg3);
    line(track.left(), tx, t.text);
    p.circle_filled(pos2(tx, track.center().y), 8.0, t.text);
    pop(ui, m, age, 0.22, r.center(), 0.0);
}

/// `.sim-pin`: red dot with a raised label above it. The label (with its stem)
/// pops in (`pop .3s`) from beside the dot to centred over it; the dot does not.
/// Its `hidden` dimming and the pin's `transition: opacity` change nothing in time:
/// `.hidden i` has no transition and nothing sets the pin's opacity.
#[allow(clippy::too_many_arguments)]
/// A card over the stage takes the pointer, as one over the canvas does in the
/// DOM: no grab cursor, orbit or probe through it.
fn cover(ui: &Ui, r: Rect, salt: &str) {
    let _ = ui.interact(r, ui.scope_id().with(("cover", salt)), Sense::click_and_drag());
}

fn pin(ui: &Ui, p: &Painter, t: &Theme, at: Pos2, label: &str, value: &str, hidden: bool, age: f32) {
    let g = rich(ui, &[Sp(label, sans(11.5, 560), t.text2, 0.0), Sp(" ", sans(11.5, 560), t.text2, 0.0), Sp(value, sans(11.5, 650), t.text, 0.0)], 400.0, None, 1);
    let at = pos2(at.x.round(), at.y.round());
    let size = g.size() + vec2(18.0, 12.0);
    let r = Rect::from_min_size(pos2(at.x - size.x / 2.0, at.y - 13.0 - size.y), size);
    let m = mark(ui);
    shadows(p, r, cr(10.0), &t.shadow_sm());
    // `.sim-pin span`: backdrop-filter blur(14px).
    widgets::backdrop_blur(p, r, 10.0, 14.0);
    p.rect(r, cr(10.0), t.raised, Stroke::new(1.0, t.line), StrokeKind::Inside);
    put(p, r.center(), Align2::CENTER_CENTER, g);
    p.line_segment([pos2(at.x, r.bottom() + 1.0), pos2(at.x, r.bottom() + 8.0)], Stroke::new(1.5, alpha(t.text2, 0.6)));
    pop(ui, m, age, 0.3, r.center(), -size.x / 2.0);
    if hidden {
        p.circle_stroke(at, 4.0, Stroke::new(2.0, alpha(PIN_RED, 0.35)));
    } else {
        p.circle_filled(at + vec2(0.0, 1.0), 6.5, Color32::from_black_alpha(40));
        p.circle_filled(at, 5.0, PIN_RED);
        p.circle_stroke(at, 4.0, Stroke::new(2.0, Color32::WHITE));
    }
}

/// `.probe` hint: "Click a face to reference it in chat".
fn hint_pill(ui: &mut Ui, bottom_center: Pos2, t: &Theme) {
    let font = sans(12.0, 540);
    let text = "Click a face to reference it in chat";
    let w = 13.0 + 14.0 + 8.0 + widgets::text_width(ui, text, font.clone()) + 13.0;
    let r = Rect::from_min_size(pos2(bottom_center.x - w / 2.0, bottom_center.y - 38.0), vec2(w, 38.0));
    let p = ui.painter();
    shadows(p, r, cr(19.0), &t.shadow_sm());
    // `.probe`: backdrop-filter blur(14px).
    widgets::backdrop_blur(p, r, 19.0, 14.0);
    p.rect(r, cr(19.0), t.raised, Stroke::new(1.0, t.line), StrokeKind::Inside);
    cover(ui, r, "hint");
    icons::paint(p, icons::MOUSE_POINTER2, pos2(r.left() + 13.0 + 7.0, r.center().y), 14.0, t.text);
    widgets::text(ui, p, pos2(r.left() + 35.0, r.center().y), Align2::LEFT_CENTER, text, font, t.text);
}

/// `.probe` with a face readout: returns Some(true) on ask, Some(false) on clear.
fn probe_pill(ui: &mut Ui, bottom_center: Pos2, text: &str, t: &Theme) -> Option<bool> {
    let font = sans(12.0, 540);
    let tw = widgets::text_width(ui, text, font.clone());
    let w = 13.0 + tw + 7.0 + 13.0 + 8.0 + 13.0 + 13.0;
    let r = Rect::from_min_size(pos2(bottom_center.x - w / 2.0, bottom_center.y - 38.0), vec2(w, 38.0));
    let p = ui.painter().clone();
    shadows(&p, r, cr(19.0), &t.shadow_sm());
    // `.probe`: backdrop-filter blur(14px).
    widgets::backdrop_blur(&p, r, 19.0, 14.0);
    p.rect(r, cr(19.0), t.raised, Stroke::new(1.0, t.line), StrokeKind::Inside);
    cover(ui, r, "probe");
    let ask = Rect::from_min_max(pos2(r.left() + 13.0, r.top() + 4.0), pos2(r.left() + 13.0 + tw + 20.0, r.bottom() - 4.0));
    let clear = Rect::from_center_size(pos2(r.right() - 13.0 - 6.5, r.center().y), vec2(22.0, 22.0));
    let a = ui.interact(ask, ui.scope_id().with("probe-ask"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let c = ui.interact(clear, ui.scope_id().with("probe-x"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    widgets::text(ui, &p, pos2(ask.left(), r.center().y), Align2::LEFT_CENTER, text, font, t.text);
    icons::paint(&p, icons::ARROW_UP_RIGHT, pos2(ask.left() + tw + 7.0 + 6.5, r.center().y), 13.0, t.text);
    icons::paint(&p, icons::X, clear.center(), 13.0, t.text);
    if a.clicked() {
        Some(true)
    } else if c.clicked() {
        Some(false)
    } else {
        None
    }
}

/// The colour legend with its playback controls; returns its height.
/// `{#key field}` + `.legend { animation: enter .24s var(--ease) }`.
#[allow(clippy::too_many_arguments)]
fn legend(ui: &mut Ui, d: &mut Design, f: &Field, bottom_center: Pos2, width: f32, t: &Theme, now: f64, pid: u32) -> f32 {
    let inner = width - 32.0 - 2.0;
    let note = "Colours average neighbouring elements; the pin marks the sharper element peak.";
    let note_g = f.smoothed.then(|| wrap(ui, note, sans(11.5, 450), t.muted, inner, 11.5 * 1.35));
    let mut h = 1.0 + 13.0 + 18.0 + 9.0 + 9.0 + 6.0 + 14.5;
    if let Some(g) = &note_g {
        h += 7.0 + g.size().y;
    }
    if f.playable {
        h += 11.0 + 1.0 + 10.0 + 30.0;
    }
    h += 13.0 + 1.0;
    let r = Rect::from_min_size(pos2(bottom_center.x - width / 2.0, bottom_center.y - h), vec2(width, h));
    let age = mounted(ui, ui.scope_id().with(("legend", pid)), (d.selected, d.field));
    let m = mark(ui);
    let p = ui.painter().clone();
    shadows(&p, r, cr(14.0), &t.shadow_sm());
    // `.legend`: backdrop-filter blur(14px).
    widgets::backdrop_blur(&p, r, 14.0, 14.0);
    p.rect(r, cr(14.0), t.raised, Stroke::new(1.0, t.line), StrokeKind::Inside);
    cover(ui, r, "legend");
    let (l, rr) = (r.left() + 17.0, r.right() - 17.0);
    let mut y = r.top() + 14.0;
    widgets::text(ui, &p, pos2(l, y + 9.0), Align2::LEFT_CENTER, f.legend, sans(12.0, 700), t.text);
    widgets::text(ui, &p, pos2(rr, y + 9.0), Align2::RIGHT_CENTER, f.lunit, sans(12.0, 540), t.text);
    y += 18.0 + 9.0;
    let colors: Vec<Color32> = if f.reverse { PALETTE.iter().rev().map(|c| hex(*c)).collect() } else { PALETTE.iter().map(|c| hex(*c)).collect() };
    ramp(&p, Rect::from_min_max(pos2(l, y), pos2(rr, y + 9.0)), &colors);
    y += 9.0 + 6.0;
    let span = f.max - f.min;
    let lo_s = if f.min.abs() < 1e-4 * span.max(1e-30) { "0".to_string() } else { prec(f.min, 4) };
    let nf = mono(11.0, 400);
    widgets::text(ui, &p, pos2(l, y + 7.25), Align2::LEFT_CENTER, &lo_s, nf.clone(), t.text);
    widgets::text(ui, &p, pos2((l + rr) / 2.0, y + 7.25), Align2::CENTER_CENTER, &prec((f.min + f.max) / 2.0, 4), nf.clone(), t.text);
    widgets::text(ui, &p, pos2(rr, y + 7.25), Align2::RIGHT_CENTER, &format!("{}{}", prec(f.max, 4), if f.capped { "+" } else { "" }), nf, t.text);
    y += 14.5;
    if let Some(g) = note_g {
        y += 7.0;
        let gh = g.size().y;
        p.galley(pos2(l, y), g, t.muted);
        y += gh;
    }
    if f.playable {
        y += 11.0;
        widgets::hline(&p, l, rr, y + 0.5, t.line2);
        y += 11.0;
        let cy = y + 15.0;
        // Play / pause.
        let pc = pos2(l + 15.0, cy);
        let pr = Rect::from_center_size(pc, Vec2::splat(30.0));
        let resp = ui.interact(pr, ui.scope_id().with("sim-play"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        // `.transport button`: background .2s, transform .18s (ease); `:active` scale(.92).
        let bg = trc(ui, resp.id.with("bg"), if resp.hovered() { t.accent_hover } else { t.accent }, 0.2, CSS_EASE);
        let sc = tr(ui, resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.92 } else { 1.0 }, 0.18, CSS_EASE);
        let bm = mark(ui);
        p.circle_filled(pc, 15.0, bg);
        let icon: Icon = if d.animate { icons::icon(icons::PAUSE).filled() } else { icons::icon(icons::PLAY).filled() };
        icons::paint(&p, icon, pc, 14.0, t.on_accent);
        post(ui, bm, 1.0, pc, sc, Vec2::ZERO, false);
        if resp.clicked() {
            if !d.animate {
                if d.progress >= 1.0 {
                    d.progress = 0.0;
                }
                d.deform = true;
                let phase = (1.0 - 2.0 * d.progress).clamp(-1.0, 1.0).acos() / std::f32::consts::PI;
                d.anim_origin = (now, if d.returning { 2.0 - phase } else { phase });
            }
            d.animate = !d.animate;
        }
        // Reset.
        let rc = pos2(rr - 15.0, cy);
        let rrect = Rect::from_center_size(rc, Vec2::splat(30.0));
        let resp = ui.interact(rrect, ui.scope_id().with("sim-reset"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Reset playback");
        let bg = trc(ui, resp.id.with("bg"), if resp.hovered() { t.bg2 } else { Color32::TRANSPARENT }, 0.2, CSS_EASE);
        let sc = tr(ui, resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.92 } else { 1.0 }, 0.18, CSS_EASE);
        let bm = mark(ui);
        p.circle_filled(rc, 15.0, bg);
        icons::paint(&p, icons::ROTATE_CCW, rc, 15.0, t.text2);
        post(ui, bm, 1.0, rc, sc, Vec2::ZERO, false);
        if resp.clicked() {
            d.animate = false;
            d.returning = false;
            d.deform = false;
            d.progress = 0.0;
        }
        // Slider.
        let track = Rect::from_min_max(pos2(pr.right() + 12.0, cy - 13.0), pos2(rrect.left() - 12.0, cy + 13.0));
        let resp = ui.interact(track, ui.scope_id().with("sim-scrub"), Sense::click_and_drag());
        // `.transport input { cursor: grab }`, `:active` grabbing.
        if resp.dragged() || resp.is_pointer_button_down_on() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
            && let Some(pp) = resp.interact_pointer_pos()
        {
            let fr = ((pp.x - track.left() - 7.5) / (track.width() - 15.0)).clamp(0.0, 1.0);
            d.animate = false;
            d.returning = false;
            d.deform = fr > 0.0;
            d.progress = fr;
        }
        if d.animate {
            let dur = 0.4 * std::f64::consts::PI;
            let phase = d.anim_origin.1 as f64 + (now - d.anim_origin.0).max(0.0) / dur;
            d.returning = phase % 2.0 >= 1.0;
            d.progress = ((1.0 - (phase * std::f64::consts::PI).cos()) / 2.0) as f32;
        }
        let tx = track.left() + 7.5 + d.progress * (track.width() - 15.0);
        let bar = |a: f32, b: f32, c: Color32| p.rect_filled(Rect::from_min_max(pos2(a, cy - 2.5), pos2(b, cy + 2.5)), cr(2.5), c);
        bar(track.left(), track.right(), t.bg3);
        if tx > track.left() {
            bar(track.left(), tx, t.text);
        }
        let thumb = Rect::from_center_size(pos2(tx, cy), Vec2::splat(15.0));
        shadows(&p, thumb, cr(7.5), &t.shadow_sm());
        p.circle_filled(pos2(tx, cy), 7.5, t.surface);
        p.circle_filled(pos2(tx, cy), 5.5, t.text);
    }
    enter(ui, m, age, 0.24, 0.0, false);
    h
}

/// A rounded gradient bar through `colors`.
fn ramp(p: &Painter, r: Rect, colors: &[Color32]) {
    let rad = r.height() / 2.0;
    let mut xs: Vec<f32> = (0..=12).map(|i| r.left() + rad * (1.0 - (i as f32 / 12.0 * std::f32::consts::FRAC_PI_2).cos())).collect();
    let mut x = r.left() + rad + 3.0;
    while x < r.right() - rad {
        xs.push(x);
        x += 3.0;
    }
    xs.extend((0..=12).rev().map(|i| r.right() - rad * (1.0 - (i as f32 / 12.0 * std::f32::consts::FRAC_PI_2).cos())));
    let mut mesh = Mesh::default();
    for (i, &x) in xs.iter().enumerate() {
        let f = (x - r.left()) / r.width();
        let dx = (x - r.left()).min(r.right() - x);
        let half = if dx < rad { (rad * rad - (rad - dx) * (rad - dx)).max(0.0).sqrt() } else { rad };
        let seg = f * (colors.len() - 1) as f32;
        let k = (seg.floor() as usize).min(colors.len() - 2);
        let c = lerp_color(colors[k], colors[k + 1], seg - k as f32);
        mesh.colored_vertex(pos2(x, r.center().y - half), c);
        mesh.colored_vertex(pos2(x, r.center().y + half), c);
        if i > 0 {
            let b = (i * 2) as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}

/// `.intro`: suggested simulations before any study exists. Returns its height.
/// The suggestions arrive after a fake fetch; until then `testSkeleton` shimmers.
#[allow(clippy::too_many_arguments)]
fn intro(ui: &mut Ui, d: &mut Design, bottom_center: Pos2, width: f32, t: &Theme, acts: &mut Vec<Act>, now: f64, pid: u32) -> f32 {
    mounted(ui, ui.scope_id().with(("sim-intro", pid)), ());
    let ready_at = *d.suggest_at.get_or_insert(now + latency(1.0));
    let ready = now >= ready_at;
    if !ready && ready_at.is_finite() {
        ui.ctx().request_repaint();
    }
    let inner = width - 36.0 - 2.0;
    let rows: Vec<Arc<Galley>> = SUGGESTIONS.iter().map(|s| wrap(ui, s.0, sans(14.0, 570), t.text, inner - 28.0 - 12.0 - 16.0, 19.6)).collect();
    let row_h: Vec<f32> = if ready { rows.iter().map(|g| (g.size().y + 20.0 + 2.0).max(44.0)).collect() } else { vec![44.0; 3] };
    let h = 1.0 + 18.0 + 27.0 + 4.0 + 19.5 + 15.0 + row_h.iter().sum::<f32>() + 7.0 * 2.0 + 18.0 + 1.0;
    let r = Rect::from_min_size(pos2(bottom_center.x - width / 2.0, bottom_center.y - h), vec2(width, h));
    let p = ui.painter().clone();
    shadows(&p, r, cr(20.0), &t.shadow());
    // `.intro`: backdrop-filter blur(16px).
    widgets::backdrop_blur(&p, r, 20.0, 16.0);
    p.rect(r, cr(20.0), t.raised, Stroke::new(1.0, t.line), StrokeKind::Inside);
    cover(ui, r, "intro");
    let mut y = r.top() + 19.0;
    let title = widgets::galley_ls(ui, "Suggested simulations", sans(18.0, 660), t.text, -0.55 / 18.0);
    let tw = title.size().x + 17.0 + 7.0;
    icons::paint(&p, icons::SPARKLES, pos2(r.center().x - tw / 2.0 + 8.5, y + 13.5), 17.0, t.text);
    put(&p, pos2(r.center().x - tw / 2.0 + 24.0, y + 13.5), Align2::LEFT_CENTER, title);
    y += 27.0 + 4.0;
    let sub = if ready { "Choose a test or describe your own in chat.".to_string() } else { format!("Finding tests for {}…", d.label) };
    widgets::text(ui, &p, pos2(r.center().x, y + 9.75), Align2::CENTER_CENTER, &sub, sans(13.0, 450), t.text2);
    y += 19.5 + 15.0;
    if !ready {
        // `testSkeleton`: placeholder rows whose bar and square shimmer.
        let age = mounted(ui, ui.scope_id().with(("sim-skeleton", pid)), ());
        for len in [65.0, 78.0, 70.0] {
            let b = Rect::from_min_size(pos2(r.left() + 19.0, y), vec2(inner, 44.0));
            p.rect(b, cr(12.0), t.bg1, Stroke::new(1.0, t.line), StrokeKind::Inside);
            let content = inner - 28.0 - 2.0;
            shimmer(ui, &p, Rect::from_min_size(pos2(b.left() + 15.0, b.center().y - 5.5), vec2(content * len / 100.0, 11.0)), 8.0, age, t);
            shimmer(ui, &p, Rect::from_min_size(pos2(b.right() - 15.0 - 18.0, b.center().y - 9.0), vec2(18.0, 18.0)), 6.0, age, t);
            y += 44.0 + 7.0;
        }
        return h;
    }
    let age = mounted(ui, ui.scope_id().with(("sim-tests", pid)), ());
    for (i, g) in rows.into_iter().enumerate() {
        let b = Rect::from_min_size(pos2(r.left() + 19.0, y), vec2(inner, row_h[i]));
        let resp = ui.interact(b, ui.scope_id().with(("suggest", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        // `.tests button`: background and border .16s (ease), transform .16s --ease:
        // hover translateY(-1px), `:active` scale(.99).
        let hot = resp.hovered();
        let bg = trc(ui, resp.id.with("bg"), if hot { t.bg2 } else { t.surface }, 0.16, CSS_EASE);
        let bc = trc(ui, resp.id.with("bc"), if hot { t.muted } else { t.line2 }, 0.16, CSS_EASE);
        let tf = if resp.is_pointer_button_down_on() {
            [0.0, 0.99, 0.0, 0.0]
        } else if hot {
            [-1.0, 1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0, 0.0]
        };
        let tf = tr4(ui, resp.id.with("tf"), tf, 0.16, EASE);
        let m = mark(ui);
        shadows(&p, b, cr(12.0), &t.shadow_sm());
        p.rect(b, cr(12.0), bg, Stroke::new(1.0, bc), StrokeKind::Inside);
        put(&p, pos2(b.left() + 15.0, b.center().y), Align2::LEFT_CENTER, g);
        icons::paint(&p, icons::ARROW_UP_RIGHT, pos2(b.right() - 15.0 - 8.0, b.center().y), 16.0, t.text2);
        // `animation: enter .26s var(--ease) var(--delay) backwards`, 45 ms apart; it
        // overrides the transform while it runs.
        let delay = 0.045 * i as f32;
        if prog(ui, age, 0.26, delay) < 1.0 {
            enter(ui, m, age, 0.26, delay, false);
        } else {
            post(ui, m, 1.0, b.center(), tf[1], vec2(0.0, tf[0]), false);
        }
        if resp.clicked() {
            acts.push(Act::Notify(format!("Asked Panda: For {}, {}", d.label, SUGGESTIONS[i].1)));
            d.run_started = Some(now);
            d.run_title = ["Stress and deflection under 40 N", "Stress under a 2 g vibration load", "Thermal stress near the hot face"][i].to_string();
            d.selected = None;
            d.mode = 0;
            d.progress_open = false;
        }
        y += row_h[i] + 7.0;
    }
    h
}

/// `.skeleton > i, .placeholder > *`: linear-gradient(105deg, bg-3 35%, bg-2 50%, bg-3 65%)
/// at background-size 250%, moved by `shimmer 1.6s linear infinite` (position 100% → 0%).
fn shimmer(ui: &Ui, p: &Painter, r: Rect, radius: f32, age: f32, t: &Theme) {
    let pos = 1.0 - (age % 1.6) / 1.6;
    let iw = r.width() * 2.5;
    let left = r.left() + (r.width() - iw) * pos;
    let a = 105f32.to_radians();
    let dir = vec2(a.sin(), -a.cos());
    let len = iw * a.sin().abs() + r.height() * a.cos().abs();
    let c = pos2(left + iw / 2.0, r.center().y);
    let color = |q: Pos2| {
        let s = (q - c).dot(dir) / len + 0.5;
        let k = if s <= 0.35 || s >= 0.65 { 0.0 } else if s <= 0.5 { (s - 0.35) / 0.15 } else { (0.65 - s) / 0.15 };
        lerp_color(t.bg3, t.bg2, k)
    };
    let rad = radius.min(r.height() / 2.0).min(r.width() / 2.0);
    let n = ((r.width() / 1.5).ceil() as usize).max(2);
    let mut mesh = Mesh::default();
    for i in 0..=n {
        // Denser near the rounded ends.
        let u = i as f32 / n as f32;
        let x = r.left() + u * r.width();
        let dx = (x - r.left()).min(r.right() - x);
        let inset = if dx < rad { rad - (rad * rad - (rad - dx) * (rad - dx)).max(0.0).sqrt() } else { 0.0 };
        let (top, bot) = (pos2(x, r.top() + inset), pos2(x, r.bottom() - inset));
        mesh.colored_vertex(top, color(top));
        mesh.colored_vertex(bot, color(bot));
        if i > 0 {
            let b = (i * 2) as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    p.add(Shape::mesh(mesh));
    ui.ctx().request_repaint();
}

/// The first load (`busy === "load"` with no data yet): the part in a ring that
/// spins (1.35 s linear), the image breathing (2 s ease-in-out), a skeleton intro.
fn preparing(ui: &mut Ui, rect: Rect, t: &Theme, thumb: Option<(Option<egui::TextureId>, Vec2)>, pid: u32) {
    let p = ui.painter().clone();
    let mut bg = Mesh::default();
    for (q, c) in [(rect.left_top(), t.viewer_a), (rect.right_top(), t.viewer_a), (rect.right_bottom(), t.viewer_b), (rect.left_bottom(), t.viewer_b)] {
        bg.colored_vertex(q, c);
    }
    bg.add_triangle(0, 1, 2);
    bg.add_triangle(0, 2, 3);
    p.add(Shape::mesh(bg));
    p.rect_filled(rect, 0.0, t.scrim);
    let age = mounted(ui, ui.scope_id().with(("sim-preparing", pid)), ());
    // `.veil .bottom` skeleton intro: two bars and three placeholders.
    let iw = (rect.width() - 32.0).min(590.0);
    let ih = 1.0 + 18.0 + 4.0 + 18.0 + 10.0 + 12.0 + 7.0 + 15.0 + 3.0 * 44.0 + 2.0 * 7.0 + 18.0 + 1.0;
    let ir = Rect::from_min_size(pos2(rect.center().x - iw / 2.0, rect.bottom() - 20.0 - ih), vec2(iw, ih));
    shadows(&p, ir, cr(20.0), &t.shadow());
    p.rect(ir, cr(20.0), t.raised, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let inner = iw - 36.0 - 2.0;
    let mut y = ir.top() + 19.0 + 4.0;
    shimmer(ui, &p, Rect::from_center_size(pos2(ir.center().x, y + 9.0), vec2(inner * 0.42, 18.0)), 8.0, age, t);
    y += 18.0 + 10.0;
    shimmer(ui, &p, Rect::from_center_size(pos2(ir.center().x, y + 6.0), vec2(inner * 0.6, 12.0)), 8.0, age, t);
    y += 12.0 + 7.0 + 15.0;
    for len in [65.0, 78.0, 70.0] {
        let b = Rect::from_min_size(pos2(ir.left() + 19.0, y), vec2(inner, 44.0));
        p.rect(b, cr(12.0), t.bg1, Stroke::new(1.0, t.line), StrokeKind::Inside);
        let content = inner - 28.0 - 2.0;
        shimmer(ui, &p, Rect::from_min_size(pos2(b.left() + 15.0, b.center().y - 5.5), vec2(content * len / 100.0, 11.0)), 8.0, age, t);
        shimmer(ui, &p, Rect::from_min_size(pos2(b.right() - 15.0 - 18.0, b.center().y - 9.0), vec2(18.0, 18.0)), 6.0, age, t);
        y += 44.0 + 7.0;
    }
    // `.preparing`, centred in the space above (margin: auto).
    let dia = (rect.height() * 0.14).clamp(76.0, 120.0);
    let block_h = dia + 18.0 + 19.5;
    let free = Rect::from_min_max(pos2(rect.left(), rect.top() + 16.0), pos2(rect.right(), ir.top() - 13.0));
    let c = pos2(free.center().x, free.center().y - block_h / 2.0 + dia / 2.0);
    let disc = Rect::from_center_size(c, Vec2::splat(dia));
    shadows(&p, disc, cr(dia / 2.0), &t.shadow());
    p.circle(c, dia / 2.0, t.surface, Stroke::new(1.0, t.line));
    // `::after`: inset -6px, 2px border, only the top edge coloured.
    let turn = (age % 1.35) / 1.35 * std::f32::consts::TAU;
    let rad = dia / 2.0 - 1.0 + 6.0 - 1.0;
    let arc: Vec<Pos2> = (0..=24).map(|i| {
        let a = -std::f32::consts::FRAC_PI_2 - std::f32::consts::FRAC_PI_4 + std::f32::consts::FRAC_PI_2 * i as f32 / 24.0 + turn;
        c + vec2(a.cos(), a.sin()) * rad
    }).collect();
    p.add(Shape::line(arc, Stroke::new(2.0, t.text2)));
    // breathe: translateY(-3px) at 50%, ease-in-out each half.
    let u = (age % 2.0) / 2.0;
    let lift = if u < 0.5 { -3.0 * EASE_IN_OUT.at(u * 2.0) } else { -3.0 * (1.0 - EASE_IN_OUT.at(u * 2.0 - 1.0)) };
    let img = dia * 0.68;
    if let Some((Some(tex), s)) = thumb {
        let k = (img / s.x).min(img / s.y) * 1.28;
        p.image(tex, Rect::from_center_size(c + vec2(0.0, lift), s * k), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        icons::paint(&p, icons::BOX, c + vec2(0.0, lift), 52.0, t.text2);
    }
    widgets::text(ui, &p, pos2(c.x, disc.bottom() + 18.0 + 9.75), Align2::CENTER_CENTER, "Preparing simulation view…", sans(13.0, 570), t.text2);
    ui.ctx().request_repaint();
}

/// `.intro.waiting`: only the spinning heading (`width: auto`). Returns its height.
fn waiting(ui: &mut Ui, bottom_center: Pos2, avail: f32, t: &Theme, pid: u32) -> f32 {
    let intro_age = mounted(ui, ui.scope_id().with(("sim-intro", pid)), ());
    let title = widgets::galley_ls(ui, "Waiting for study results", sans(18.0, 660), t.text, -0.55 / 18.0);
    let tw = title.size().x + 17.0 + 7.0;
    let width = (tw + 36.0 + 2.0).min(avail);
    let h = 1.0 + 18.0 + 27.0 + 18.0 + 1.0;
    let r = Rect::from_min_size(pos2(bottom_center.x - width / 2.0, bottom_center.y - h), vec2(width, h));
    let p = ui.painter().clone();
    shadows(&p, r, cr(20.0), &t.shadow());
    // `.intro`: backdrop-filter blur(16px).
    widgets::backdrop_blur(&p, r, 20.0, 16.0);
    p.rect(r, cr(20.0), t.raised, Stroke::new(1.0, t.line), StrokeKind::Inside);
    cover(ui, r, "waiting");
    let y = r.top() + 19.0;
    spin(ui, &p, pos2(r.center().x - tw / 2.0 + 8.5, y + 13.5), 17.0, t.text, intro_age);
    put(&p, pos2(r.center().x - tw / 2.0 + 24.0, y + 13.5), Align2::LEFT_CENTER, title);
    h
}

/// The waiting intro with a `SimProgress` card under the heading. Not shown in this
/// tab (the old tab's waiting state is the heading alone); kept for chat's tool group,
/// which hosts `SimProgress` in the old app. Returns its height.
#[allow(dead_code, clippy::too_many_arguments)]
fn waiting_with_progress(ui: &mut Ui, d: &mut Design, bottom_center: Pos2, avail: f32, t: &Theme, now: f64, pid: u32) -> f32 {
    let width = avail.min(400.0);
    let intro_age = mounted(ui, ui.scope_id().with(("sim-intro", pid)), ());
    let started = d.run_started.unwrap_or(now);
    let el = (now - started).max(0.0);
    // The card reads simulation/.progress.json, which is rewritten every half second or so.
    let mut pr = progress_at((el * 2.0).floor() / 2.0, &d.run_title);
    pr.elapsed = (el.floor() - ((el * 2.0).floor() / 2.0 - pr.elapsed)).max(0.0).floor();
    let run = started.to_bits();
    // `.card { transition: slide 220ms cubicOut }` when the run starts inside an existing intro.
    let (card_age, slides) = born(ui, ui.scope_id().with(("sp-card", pid)), run, intro_age);
    let card_v = if slides { cubic_out(prog(ui, card_age, 0.22, 0.0)) } else { 1.0 };
    let fin = if pr.finished.is_empty() {
        None
    } else {
        // `.finished { transition: slide 200ms cubicOut }` once the first study is done.
        let a = born(ui, ui.scope_id().with(("sp-fin", pid)), run, card_age);
        Some((a, if a.1 { cubic_out(prog(ui, a.0, 0.2, 0.0)) } else { 1.0 }))
    };
    let ul_v = svelte(ui, ui.scope_id().with(("sp-ul", pid, run)), d.progress_open && fin.is_some(), 0.22, cubic_out);
    let card_w = width - 36.0 - 2.0;
    let card_h = sim_progress_height(&pr, fin.map_or(0.0, |f| f.1), ul_v);
    let foot = (14.0 + card_h) * card_v;
    let h = 1.0 + 18.0 + 27.0 + foot + 18.0 + 1.0;
    let r = Rect::from_min_size(pos2(bottom_center.x - width / 2.0, bottom_center.y - h), vec2(width, h));
    let p = ui.painter().clone();
    shadows(&p, r, cr(20.0), &t.shadow());
    // `.intro`: backdrop-filter blur(16px).
    widgets::backdrop_blur(&p, r, 20.0, 16.0);
    p.rect(r, cr(20.0), t.raised, Stroke::new(1.0, t.line), StrokeKind::Inside);
    cover(ui, r, "waiting");
    let y = r.top() + 19.0;
    let title = widgets::galley_ls(ui, "Waiting for study results", sans(18.0, 660), t.text, -0.55 / 18.0);
    let tw = title.size().x + 17.0 + 7.0;
    spin(ui, &p, pos2(r.center().x - tw / 2.0 + 8.5, y + 13.5), 17.0, t.text, intro_age);
    put(&p, pos2(r.center().x - tw / 2.0 + 24.0, y + 13.5), Align2::LEFT_CENTER, title);
    if card_v > 0.0 {
        let full = Rect::from_min_size(pos2(r.left() + 19.0, y + 27.0 + 14.0 * card_v), vec2(card_w, card_h));
        let shown = Rect::from_min_size(full.min, vec2(card_w, card_h * card_v));
        let mut cp = p.with_clip_rect(shown.intersect(p.clip_rect()));
        cp.multiply_opacity((card_v * 20.0).min(1.0));
        let pulse_age = mounted(ui, ui.scope_id().with(("sp-pulse", pid)), run);
        sim_progress(ui, &cp, full, shown, &pr, &mut d.progress_open, t, (pid, run), pulse_age, fin, ul_v);
    }
    h
}

// ---------------------------------------------------------------- SimProgress
//
// `SimProgress.svelte`, with its animations. Unused in this tab; chat's tool group
// will host it.

#[allow(dead_code)]
struct Finished {
    title: &'static str,
    summary: &'static str,
    seconds: u32,
}

#[allow(dead_code)]
struct Progress {
    title: String,
    count: u32,
    detail: &'static str,
    /// Stage index; 3 = between studies.
    stage: usize,
    fraction: Option<f32>,
    elapsed: f64,
    finished: Vec<Finished>,
}

#[allow(dead_code)]
const STAGES: [(&str, f32); 3] = [("Meshing", 0.22), ("Solving", 0.66), ("Saving", 0.12)];

#[allow(dead_code)]
fn progress_at(el: f64, title: &str) -> Progress {
    // Study 1: a coarse mesh pass; study 2: the requested setup.
    let plan = |e: f64, mesh: f64, solve: f64| -> (usize, Option<f32>) {
        if e < mesh {
            (0, None)
        } else if e < mesh + solve {
            (1, Some(((e - mesh) / solve) as f32))
        } else {
            (2, None)
        }
    };
    if el < 2.6 {
        let (stage, fraction) = plan(el, 0.7, 1.5);
        Progress { title: "Coarse mesh check".into(), count: 1, detail: "12,604 elements", stage, fraction, elapsed: el, finished: vec![] }
    } else {
        let done = vec![Finished { title: "Coarse mesh check", summary: "3.61 MPa", seconds: 3 }];
        if el < 3.0 {
            Progress { title: title.into(), count: 2, detail: "", stage: 3, fraction: None, elapsed: 0.0, finished: done }
        } else {
            let (stage, fraction) = plan(el - 3.0, 0.8, 2.6);
            Progress { title: title.into(), count: 2, detail: "48,213 elements", stage, fraction, elapsed: el - 3.0, finished: done }
        }
    }
}

#[allow(dead_code)]
fn list_height(pr: &Progress) -> f32 {
    let n = pr.finished.len() as f32;
    2.0 + n * 17.0 + (n - 1.0) * 6.0 + 4.0
}

/// The card's height with the finished block and its list at slide `fin` and `list`.
#[allow(dead_code)]
fn sim_progress_height(pr: &Progress, fin: f32, list: f32) -> f32 {
    let mut h = 11.0 + 18.0;
    if pr.stage < 3 {
        h += 3.0 + 17.0 + 9.0 + 7.0 + 5.0 + 16.0;
    }
    if !pr.finished.is_empty() {
        h += (10.0 + 1.0 + 4.0 + 28.0 - 3.0 + list_height(pr) * list) * fin;
    }
    h + 10.0 + 2.0
}

#[allow(dead_code)]
/// `SimProgress`: `r` is the card at full size, `shown` what its slide reveals.
#[allow(clippy::too_many_arguments)]
fn sim_progress(ui: &mut Ui, p: &Painter, r: Rect, shown: Rect, pr: &Progress, open: &mut bool, t: &Theme, key: (u32, u64), pulse_age: f32, fin: Option<((f32, bool), f32)>, list_v: f32) {
    p.rect(shown, cr(12.0), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let (l, rr) = (r.left() + 13.0, r.right() - 13.0);
    let mut y = r.top() + 12.0;
    let between = pr.stage >= 3;
    // `.pulse`: 1.6 s ease-in-out infinite, opacity .35 at 50%.
    let u = (pulse_age % 1.6) / 1.6;
    let pulse = if u < 0.5 { 1.0 - 0.65 * EASE_IN_OUT.at(u * 2.0) } else { 0.35 + 0.65 * EASE_IN_OUT.at(u * 2.0 - 1.0) };
    ui.ctx().request_repaint();
    icons::paint(p, icons::ACTIVITY, pos2(l + 7.0, y + 9.0), 14.0, alpha(t.text, pulse));
    // The clock ticks once a second.
    let secs = pr.elapsed as u32;
    let clock = format!("{}:{:02}", secs / 60, secs % 60);
    let cw = if between { 0.0 } else { widgets::text_width(ui, &clock, mono(11.0, 400)) + 8.0 };
    let title = if between { "Preparing the next study" } else { pr.title.as_str() };
    let g = widgets::galley_elide(ui, title, sans(12.5, 610), t.text, rr - (l + 22.0) - cw);
    put(p, pos2(l + 22.0, y + 9.0), Align2::LEFT_CENTER, g);
    if !between {
        widgets::text(ui, p, pos2(rr, y + 9.0), Align2::RIGHT_CENTER, &clock, mono(11.0, 400), t.muted);
    }
    y += 18.0;
    if !between {
        y += 3.0;
        let meta = [if pr.count > 1 || !pr.finished.is_empty() { format!("Study {}", pr.count) } else { String::new() }, "Static".into(), pr.detail.to_string()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let g = widgets::galley_elide(ui, &meta, sans(11.5, 450), t.muted, rr - l - 22.0);
        put(p, pos2(l + 22.0, y + 8.5), Align2::LEFT_CENTER, g);
        y += 17.0 + 9.0;
        let total = rr - l - 6.0;
        let wsum: f32 = STAGES.iter().map(|s| s.1).sum();
        let mut x = l;
        for (i, (name, w)) in STAGES.iter().enumerate() {
            let sw = total * w / wsum;
            let b = Rect::from_min_size(pos2(x, y), vec2(sw, 7.0));
            p.rect_filled(b, cr(3.0), mix(t.text, 0.09, Color32::TRANSPARENT));
            let indeterminate = i == pr.stage && pr.fraction.is_none();
            let target = if i < pr.stage {
                1.0
            } else if i == pr.stage {
                pr.fraction.unwrap_or(1.0)
            } else {
                0.0
            };
            // `.stage i`: scaleX(--fill) from the left, `transition: transform .4s --ease`.
            // The indeterminate band is `transform: none`, so it grows in the same way.
            // The bar is rebuilt for each study (it is hidden in between).
            let id = ui.scope_id().with(("sp-fill", key, pr.count, i));
            let sx = tr(ui, id, target, 0.4, EASE);
            let cp = p.with_clip_rect(b.intersect(p.clip_rect()));
            if indeterminate {
                // `sweep` 1.3 s --ease: a 45%-wide band, background-position -60% → 160%.
                let age = mounted(ui, id.with("sweep"), ());
                let k = EASE.at((age % 1.3) / 1.3);
                let bw = sw * 0.45;
                let left = (sw - bw) * (-0.6 + 2.2 * k);
                let mid = mix(t.text, 0.55, Color32::TRANSPARENT);
                let mut mesh = Mesh::default();
                for (j, (rel, c)) in [(left, Color32::TRANSPARENT), (left + bw / 2.0, mid), (left + bw, Color32::TRANSPARENT)].into_iter().enumerate() {
                    let xx = b.left() + rel * sx;
                    mesh.colored_vertex(pos2(xx, b.top()), c);
                    mesh.colored_vertex(pos2(xx, b.bottom()), c);
                    if j > 0 {
                        let o = (j * 2) as u32;
                        mesh.add_triangle(o - 2, o - 1, o);
                        mesh.add_triangle(o - 1, o, o + 1);
                    }
                }
                cp.add(Shape::mesh(mesh));
                ui.ctx().request_repaint();
            } else if sx > 0.0 {
                // A square-ended fill inside the rounded, overflow-hidden track.
                let fw = sw * sx;
                let right = (3.0 - (sw - fw)).clamp(0.0, 3.0).round() as u8;
                cp.rect_filled(Rect::from_min_size(b.min, vec2(fw, 7.0)), egui::CornerRadius { nw: 3, sw: 3, ne: right, se: right }, t.text);
            }
            let pct = if i == pr.stage { pr.fraction.map(|f| format!(" {}%", (f * 100.0).round())).unwrap_or_default() } else { String::new() };
            let (font, color) = if i == pr.stage {
                (sans(10.5, 610), t.text)
            } else if i < pr.stage {
                (sans(10.5, 540), t.text2)
            } else {
                (sans(10.5, 540), t.muted)
            };
            let g = widgets::galley_elide(ui, &format!("{name}{pct}"), font, color, sw);
            put(p, pos2(x, y + 7.0 + 5.0 + 8.0), Align2::LEFT_CENTER, g);
            x += sw + 3.0;
        }
        y += 7.0 + 5.0 + 16.0;
    }
    let Some(((fin_age, _), fv)) = fin else { return };
    // The finished block slides open: clip it to the revealed height.
    let full = 40.0 + list_height(pr) * list_v;
    let clip = Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + full * fv)).intersect(p.clip_rect());
    let mut fp = p.with_clip_rect(clip);
    fp.multiply_opacity((fv * 20.0).min(1.0));
    let p = &fp;
    y += 10.0;
    widgets::hline(p, l - 4.0, rr + 4.0, y + 0.5, t.line);
    y += 1.0 + 4.0;
    let sr = Rect::from_min_max(pos2(l - 4.0, y), pos2(rr + 4.0, y + 28.0));
    let resp = ui.interact(sr, ui.scope_id().with("sp-summary"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    // `.summary:hover` has no transition.
    if resp.hovered() {
        p.rect_filled(sr, cr(8.0), t.accent_bg);
    }
    if resp.clicked() {
        *open = !*open;
    }
    let cy = sr.center().y;
    let mut x = sr.left() + 4.0;
    icons::paint(p, icons::CIRCLE_CHECK, pos2(x + 6.5, cy), 13.0, t.ok);
    x += 13.0 + 5.0;
    let n = pr.finished.len();
    // `{#key finished.length}`: the count flies up 6px (260 ms) and the latest slot 8px
    // (300 ms), cubicOut, when another study finishes (not when the block appears).
    let fly = |salt: &str, dy: f32, dur: f32| {
        let (age, plays) = born(ui, ui.scope_id().with((salt, key)), n, fin_age);
        if plays {
            let e = cubic_out(prog(ui, age, dur, 0.0));
            (e, dy * (1.0 - e))
        } else {
            (1.0, 0.0)
        }
    };
    let (ca, cdy) = fly("sp-count", 6.0, 0.26);
    let m = mark(ui);
    let r1 = widgets::text(ui, p, pos2(x, cy), Align2::LEFT_CENTER, &n.to_string(), sans(12.0, 610), t.text);
    post(ui, m, ca, Pos2::ZERO, 1.0, vec2(0.0, cdy), false);
    let r2 = widgets::text(ui, p, pos2(r1.right() + 3.5, cy), Align2::LEFT_CENTER, "done", sans(12.0, 450), t.muted);
    x = r2.right() + 9.0;
    let latest = pr.finished.last().unwrap();
    let chev = sr.right() - 4.0 - 6.5;
    let (la, ldy) = fly("sp-latest", 8.0, 0.3);
    let m = mark(ui);
    let nw = widgets::text_width(ui, latest.summary, sans(12.0, 560));
    widgets::text(ui, p, pos2(chev - 6.5 - 9.0, cy), Align2::RIGHT_CENTER, latest.summary, sans(12.0, 560), t.text);
    let g = widgets::galley_elide(ui, latest.title, sans(12.0, 450), t.text2, chev - 6.5 - 9.0 - nw - 8.0 - x);
    put(p, pos2(x, cy), Align2::LEFT_CENTER, g);
    post(ui, m, la, Pos2::ZERO, 1.0, vec2(0.0, ldy), false);
    // ChevronRight: rotate(90deg) .22s --ease.
    let rot = tr(ui, resp.id.with("open"), if *open { std::f32::consts::FRAC_PI_2 } else { 0.0 }, 0.22, EASE);
    icons::paint_rotated(p, icons::CHEVRON_RIGHT, pos2(chev, cy), 13.0, t.muted, rot);
    y += 28.0;
    if list_v > 0.0 {
        // `ul { transition: slide 220ms cubicOut }`, both ways.
        let list_age = mounted(ui, ui.scope_id().with(("sp-ul-m", key)), ());
        let lc = Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + list_height(pr) * list_v)).intersect(p.clip_rect());
        let mut lp = p.with_clip_rect(lc);
        lp.multiply_opacity((list_v * 20.0).min(1.0));
        let mut ly = y + 2.0;
        for (i, f) in pr.finished.iter().enumerate() {
            // `li { in:fly y:-4 200ms, delay min(i, 8) * 20ms }` for studies added while open.
            let (age, plays) = born(ui, ui.scope_id().with(("sp-li", key, i)), (), list_age);
            let m = mark(ui);
            let (ll, lr) = (l - 4.0 + 25.0, rr + 4.0 - 4.0);
            widgets::text(ui, &lp, pos2(lr, ly + 8.5), Align2::RIGHT_CENTER, &format!("{}:{:02}", f.seconds / 60, f.seconds % 60), mono(10.5, 400), t.muted);
            let sw = widgets::text_width(ui, f.summary, sans(11.5, 560));
            widgets::text(ui, &lp, pos2(lr - 34.0 - 8.0, ly + 8.5), Align2::RIGHT_CENTER, f.summary, sans(11.5, 560), t.text);
            let g = widgets::galley_elide(ui, f.title, sans(11.5, 450), t.text2, lr - 42.0 - sw - 8.0 - ll);
            put(&lp, pos2(ll, ly + 8.5), Align2::LEFT_CENTER, g);
            if plays {
                let e = cubic_out(prog(ui, age, 0.2, 0.02 * i.min(8) as f32));
                post(ui, m, e, Pos2::ZERO, 1.0, vec2(0.0, -4.0 * (1.0 - e)), false);
            }
            ly += 17.0 + 6.0;
        }
    }
}

// ---------------------------------------------------------------- view cube

/// `ViewCube.svelte`: a 60px CSS cube turned with the camera; drag to orbit. Returns
/// the face clicked (lowercase), which the caller turns to with `viewOrbit`'s tween.
pub(crate) fn view_cube(ui: &mut Ui, cam: &mut Camera, c: Pos2, t: &Theme, drag: &mut Option<(Pos2, bool)>, tween: &mut Option<(f64, Camera, Camera)>) -> Option<&'static str> {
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
        let fill = trc(ui, id.with(("bg", i)), if on { hover_bg } else if f.4 == 2 { t.surface } else { Color32::TRANSPARENT }, 0.12, CSS_EASE);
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
                tm.vertices.push(egui::epaint::Vertex { pos: corner(i, lp.x, lp.y), uv: pos2(v.uv.x / font_px[0] as f32, v.uv.y / font_px[1] as f32), color: v.color });
            }
            tm.indices.extend(row.row.visuals.mesh.indices.iter().map(|ix| ix + base));
        }
        p.add(Shape::mesh(tm));
    }
    clicked
}

// ---------------------------------------------------------------- empty state

fn veil(ui: &mut Ui, rect: Rect, t: &Theme, acts: &mut Vec<Act>) {
    let p = ui.painter().clone();
    p.rect_filled(rect, 0.0, t.viewer_b);
    let c = rect.center();
    icons::paint(&p, icons::ACTIVITY, pos2(c.x, c.y - 60.0), 32.0, t.text);
    widgets::text(ui, &p, pos2(c.x, c.y - 18.0), Align2::CENTER_CENTER, "New simulation", sans(18.0, 660), t.text);
    let g = wrap(ui, "Describe a part and a test in chat. Results will appear here.", sans(14.0, 450), t.text2, 340.0, 21.0);
    put(&p, pos2(c.x, c.y + 6.0), Align2::CENTER_TOP, g);
    let b = widgets::Pill::new("Start in chat").primary().icon_right(icons::ARROW_UP_RIGHT).icon_size(14.0);
    if b.show_at(ui, pos2(c.x, c.y + 70.0), Align2::CENTER_CENTER).clicked() {
        acts.push(Act::Notify("Asked Panda: Help me set up a simulation for ".into()));
    }
}

// ---------------------------------------------------------------- details panel

#[allow(clippy::too_many_arguments)]
fn details(ui: &mut Ui, st: &mut SimulationState, pid: u32, aside: Rect, size: f32, limits: (f32, f32), thumb: Option<(Option<egui::TextureId>, Vec2)>, t: &Theme, now: f64, runs_open: bool, acts: &mut Vec<Act>) {
    let p = ui.painter().clone();
    widgets::floating_panel(ui, aside, t, "sim-aside-card");
    let inner = aside.shrink(1.0);

    let d = st.designs.get_mut(&pid).unwrap();
    let result = d.result().cloned();
    let w = inner.width();

    // ---- header
    let run_label = result.as_ref().map(|r| r.title.clone()).unwrap_or_else(|| if d.run_title.is_empty() { "50 N lid pull-off on dovetail rails (PLA 50%)".into() } else { d.run_title.clone() });
    let analysis = result.as_ref().map(|r| r.analysis).unwrap_or("Static stress");
    let title_g = balanced(ui, &[Sp(&run_label, sans(15.0, 610), t.text, -0.2 / 15.0)], w - 32.0, 15.0 * 1.35, 3);
    let head_h = 16.0 + 46.0 + 11.0 + title_g.size().y + 16.0;
    let head = Rect::from_min_size(inner.min, vec2(w, head_h));
    let art = Rect::from_min_size(pos2(head.left() + 16.0, head.top() + 16.0), vec2(46.0, 46.0));
    // `{#key label}` + `.part-art { animation: enter .25s var(--ease) }`.
    let art_age = mounted(ui, ui.scope_id().with(("sim-art", pid)), d.label);
    let m = mark(ui);
    if let Some((Some(tex), s)) = thumb {
        // The thumbnail keeps room for its shadow; the old preview filled the box.
        let k = (46.0 / s.x).min(46.0 / s.y) * 1.28;
        p.image(tex, Rect::from_center_size(art.center(), s * k), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        icons::paint(&p, icons::BOX, art.center(), 20.0, t.muted);
    }
    enter(ui, m, art_age, 0.25, 0.0, false);
    // Runs picker.
    let show_runs = d.history.len() > 1 || (result.is_none() && !d.history.is_empty());
    let mut id_right = head.right() - 16.0;
    if show_runs {
        let tw = widgets::text_width(ui, "Runs", sans(13.0, 620));
        let rw = 12.0 + tw + 6.0 + 14.0 + 9.0 + 2.0;
        let r = Rect::from_min_size(pos2(head.right() - 16.0 - rw, art.center().y - 17.0), vec2(rw, 34.0));
        let resp = ui.interact(r, ui.scope_id().with("sim-runs"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        // `.history:hover` background through `.picker`'s .2s transition (ease).
        let bg = trc(ui, resp.id.with("bg"), if resp.hovered() { t.bg2 } else { t.bg1 }, 0.2, CSS_EASE);
        p.rect(r, cr(17.0), bg, Stroke::new(1.0, t.line), StrokeKind::Inside);
        widgets::text(ui, &p, pos2(r.left() + 13.0, r.center().y), Align2::LEFT_CENTER, "Runs", sans(13.0, 620), t.text);
        let cc = pos2(r.right() - 10.0 - 7.0, r.center().y);
        // ChevronDown turns 180° while the list is open (.25s --ease); a spinner while loading a run.
        let rot = tr(ui, resp.id.with("open"), if runs_open { std::f32::consts::PI } else { 0.0 }, 0.25, EASE);
        if let Some((at, _)) = d.run_load {
            let age = mounted(ui, resp.id.with("spin"), at.to_bits());
            spin(ui, &p, cc, 14.0, t.text, age);
        } else {
            icons::paint_rotated(&p, icons::CHEVRON_DOWN, cc, 14.0, t.text, rot);
        }
        if resp.clicked() {
            let mut items: Vec<MenuItem> = d
                .history
                .iter()
                .enumerate()
                .map(|(i, run)| {
                    let when = match i {
                        0 => "Latest".to_string(),
                        1 => "Previous".to_string(),
                        n => format!("{n} runs ago"),
                    };
                    MenuItem::plain(run.title.clone()).note(format!("{} · {}", run.analysis, when)).checked(d.selected == Some(i))
                })
                .collect();
            items.push(MenuItem::Sep);
            items.push(MenuItem::new(icons::SLIDERS_HORIZONTAL, "Current setup").note("Not run yet").checked(d.selected.is_none()));
            acts.push(Act::Menu("sim-runs", items, pos2(r.right(), r.bottom() + 8.0), true));
        }
        id_right = r.left() - 10.0;
    }
    let id_left = art.right() + 10.0;
    let h2 = widgets::galley_ls(ui, d.label, sans(18.0, 660), t.text, -0.55 / 18.0);
    let h2 = if h2.size().x > id_right - id_left { widgets::galley_elide(ui, d.label, sans(18.0, 660), t.text, id_right - id_left) } else { h2 };
    let show_analysis = analysis != run_label;
    let id_h = 22.5 + if show_analysis { 3.0 + 18.0 } else { 0.0 };
    let iy = art.center().y - id_h / 2.0;
    put(&p, pos2(id_left, iy + 11.25), Align2::LEFT_CENTER, h2);
    if show_analysis {
        widgets::text(ui, &p, pos2(id_left, iy + 22.5 + 3.0 + 9.0), Align2::LEFT_CENTER, analysis, sans(12.0, 510), t.text2);
    }
    // `{#key runLabel}` + `.run-title { animation: enter .22s var(--ease) }`.
    let title_age = mounted(ui, ui.scope_id().with(("sim-run-title", pid)), &run_label);
    let m = mark(ui);
    p.galley(pos2(head.left() + 16.0, art.bottom() + 11.0), title_g, t.text);
    enter(ui, m, title_age, 0.22, 0.0, false);
    widgets::hline(&p, inner.left(), inner.right(), head.bottom() + 0.5, t.line);

    // ---- footer
    let foot_h = 18.0 + 34.0 + 18.0 + 1.0;
    let foot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - foot_h), inner.max);
    widgets::hline(&p, inner.left(), inner.right(), foot.top() + 0.5, t.line);
    let btn = Rect::from_min_max(pos2(foot.left() + 20.0, foot.top() + 19.0), pos2(foot.right() - 20.0, foot.top() + 19.0 + 34.0));
    let running = d.run_started.is_some();
    if let Some(e) = d.exporting
        && now - e > 1.4
    {
        d.exporting = None;
        acts.push(Act::Notify("Saved the simulation report to Downloads/".into()));
    }
    if result.is_some() {
        let label = if d.exporting.is_some() { "Exporting…" } else { "Export report" };
        let b = widgets::Pill::new(label).primary().icon(icons::DOWNLOAD).enabled(d.exporting.is_none());
        if b.show_in(ui, btn).clicked() {
            d.exporting = Some(now);
        }
        if d.exporting.is_some() {
            ui.ctx().request_repaint();
        }
    } else {
        let b = widgets::Pill::new("Review in chat").primary().icon_right(icons::ARROW_UP_RIGHT).enabled(!running);
        if b.show_in(ui, btn).clicked() {
            acts.push(Act::Notify(format!("Asked Panda: For {}, run this setup and explain the results.", d.label)));
            d.run_started = Some(now);
            d.run_title = run_label.clone();
            d.progress_open = false;
        }
    }

    // ---- scrolling content
    let body = Rect::from_min_max(pos2(inner.left(), head.bottom() + 1.0), pos2(inner.right(), foot.top()));
    // `{#key (result?.id || study.revision) + mode}` + `.content { animation: slide-in .3s
    // var(--ease) }`: opacity 0 and translateX(12px), or -12px for setup.
    let key = (pid, d.content_key.0, d.content_key.1);
    let content_age = mounted(ui, ui.scope_id().with(("sim-content-m", pid)), key);
    let slide = EASE.at(prog(ui, content_age, 0.3, 0.0));
    let offset = (1.0 - slide) * if d.mode == 0 { -12.0 } else { 12.0 };
    let cm = mark(ui);
    let mut cui = widgets::child(ui, body, ("sim-content", key));
    let mut area = egui::ScrollArea::vertical().id_salt(("sim-scroll", key)).auto_shrink([false, false]);
    if let Some(off) = d.scroll_to.take() {
        area = area.vertical_scroll_offset(off);
    }
    area.show(&mut cui, |ui| {
        let origin = ui.max_rect().min + vec2(16.0, 0.0);
        let cw = body.width() - 32.0 - 10.0;
        let y = match (&result, d.mode) {
            (Some(r), 1) => results_content(ui, d, r, origin, cw, t, content_age),
            _ => setup_content(ui, d, result.as_ref(), origin, cw, t),
        };
        ui.allocate_rect(Rect::from_min_size(ui.max_rect().min, vec2(body.width() - 10.0, y - origin.y + 16.0)), Sense::hover());
    });
    post(ui, cm, slide, Pos2::ZERO, 1.0, vec2(offset, 0.0), true);

    // Resize handle (on top of the content edge).
    let handle = Rect::from_min_max(pos2(aside.left() - 6.0, aside.top()), pos2(aside.left() + 6.0, aside.bottom()));
    let resp = ui.interact(handle, ui.scope_id().with("sim-resize"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeColumn);
    if resp.drag_started() {
        st.drag = resp.interact_pointer_pos().map(|p| (p.x, size));
    }
    if resp.dragged()
        && let (Some((x0, s0)), Some(pp)) = (st.drag, resp.interact_pointer_pos())
    {
        st.width = (s0 + x0 - pp.x).clamp(limits.0, limits.1).round();
    }
    if resp.drag_stopped() {
        st.drag = None;
    }
    if resp.double_clicked() {
        st.width = 0.0;
    }
    // `.resize::before { transition: background .18s }` (ease).
    let grip = trc(ui, resp.id.with("grip"), if resp.hovered() || st.drag.is_some() { t.text2 } else { t.line2 }, 0.18, CSS_EASE);
    p.rect_filled(Rect::from_center_size(handle.center(), vec2(4.0, 38.0)), cr(9.0), grip);
}

/// `.line.compare`: name on the left, bold value (and unit) on the right. Returns the row height.
#[allow(clippy::too_many_arguments)]
fn metric(ui: &Ui, p: &Painter, x: f32, y: f32, w: f32, name: &str, value: &str, unit: &str, first: bool, color: Option<Color32>, t: &Theme) -> f32 {
    if !first {
        widgets::hline(p, x, x + w, y + 0.5, t.line);
    }
    let cy = y + 5.0 + 9.0 + if first { 0.0 } else { 1.0 };
    let c = color.unwrap_or(t.text2);
    let vc = color.unwrap_or(t.text);
    let mut spans = vec![Sp(value, sans(12.0, 600), vc, 0.0)];
    if !unit.is_empty() {
        spans.push(Sp("\u{a0}", sans(12.0, 600), vc, 0.0));
        spans.push(Sp(unit, sans(11.0, 500), t.text2, 0.0));
    }
    let vg = rich(ui, &spans, w * 0.6, None, 1);
    let vw = vg.size().x;
    put(p, pos2(x + w, cy), Align2::RIGHT_CENTER, vg);
    let ng = widgets::galley_elide(ui, name, sans(12.0, 450), c, w - vw - 8.0);
    put(p, pos2(x, cy), Align2::LEFT_CENTER, ng);
    28.0 + if first { 0.0 } else { 1.0 }
}

/// `{@render vector(...)}`: a title line and three axis cells.
#[allow(clippy::too_many_arguments)]
fn vector(ui: &Ui, p: &Painter, x: f32, y: f32, w: f32, name: &str, values: [f32; 3], unit: &str, t: &Theme) -> f32 {
    let y = y + 8.0;
    widgets::text(ui, p, pos2(x, y + 9.0), Align2::LEFT_CENTER, name, sans(12.0, 450), t.text2);
    widgets::text(ui, p, pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, unit, sans(12.0, 450), t.text2);
    let cy = y + 18.0 + 6.0;
    let cw = (w - 8.0) / 3.0;
    for (i, v) in values.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x + i as f32 * (cw + 4.0), cy), vec2(cw, 43.0));
        p.rect_filled(r, cr(9.0), t.bg1);
        widgets::text(ui, p, pos2(r.center().x, r.top() + 5.0 + 7.5), Align2::CENTER_CENTER, ["X", "Y", "Z"][i], sans(10.0, 450), t.text2);
        widgets::text(ui, p, pos2(r.center().x, r.top() + 5.0 + 15.0 + 9.0), Align2::CENTER_CENTER, &prec(*v, 4), sans(12.0, 700), t.text);
    }
    8.0 + 18.0 + 6.0 + 43.0 + 8.0
}

fn alpha_over(base: Color32, over: Color32) -> Color32 {
    let [r, g, b, a] = over.to_srgba_unmultiplied();
    mix(Color32::from_rgb(r, g, b), a as f32 / 255.0, base)
}

/// A collapsible `details` card; `draw(ui, painter, x, y, w)` paints the inset and returns its height.
#[allow(clippy::too_many_arguments)]
fn details_card(
    ui: &mut Ui,
    x: f32,
    y: f32,
    w: f32,
    salt: &str,
    open: &mut bool,
    icon: impl Into<Icon>,
    icon_color: Color32,
    title: &str,
    sub: Option<&str>,
    review: bool,
    t: &Theme,
    draw: impl FnOnce(&mut Ui, &Painter, f32, f32, f32) -> f32,
) -> f32 {
    let sum_h = 14.0 + 19.5 + sub.map(|_| 3.0 + 17.25).unwrap_or(0.0) + 14.0;
    let id = ui.scope_id().with(("details", salt));
    let head = Rect::from_min_size(pos2(x, y), vec2(w, sum_h + 2.0));
    let resp = ui.interact(head, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *open = !*open;
    }
    // `::details-content`: height .27s --ease, opacity .22s (ease), both ways
    // (`interpolate-size` and `content-visibility` allow-discrete).
    let hk = trb(ui, id.with("height"), *open, 0.27, EASE);
    let ok = trb(ui, id.with("opacity"), *open, 0.22, CSS_EASE);
    let base = ui.painter().clone();
    // Reserve the card's slot under the inset, draw the inset, then clip it to the animated height.
    let bg = base.add(Shape::Noop);
    let mut inset_h = 0.0;
    let shown = hk > 0.0 || ok > 0.0;
    if shown {
        let mut ip = base.clone();
        ip.multiply_opacity(ok);
        inset_h = draw(ui, &ip, x + 13.0, y + 1.0 + sum_h, w - 26.0) + 13.0;
    }
    let end = base.add(Shape::Noop);
    let total = 2.0 + sum_h + inset_h * hk;
    let r = Rect::from_min_size(pos2(x, y), vec2(w, total));
    if shown {
        let clip = r.shrink(1.0);
        base.ctx().graphics_mut(|g| {
            let list = g.entry(base.layer_id());
            for i in bg.0 + 1..end.0 {
                list.mutate_shape(egui::layers::ShapeIdx(i), |cs| cs.clip_rect = cs.clip_rect.intersect(clip));
            }
        });
    }
    // `details`: border-color .2s and background .2s (ease); `:hover, [open]` line-2,
    // `:not([open]):hover` bg-1 (the review tint wins over it).
    let hot = ui.rect_contains_pointer(r);
    let fill = if review { alpha_over(t.surface, t.warn_bg) } else if hot && !*open { t.bg1 } else { t.surface };
    let fill = trc(ui, id.with("bg"), fill, 0.2, CSS_EASE);
    let border = trc(ui, id.with("border"), if hot || *open { t.line2 } else { t.line }, 0.2, CSS_EASE);
    let mut shapes: Vec<Shape> = t.shadow_sm().iter().map(|s| s.as_shape(r, cr(16.0)).into()).collect();
    shapes.push(Shape::rect_filled(r, cr(16.0), fill));
    shapes.push(Shape::rect_stroke(r, cr(16.0), Stroke::new(1.0, border), StrokeKind::Inside));
    base.set(bg, Shape::Vec(shapes));
    let tc = if review { mix(t.warn, 0.78, t.text) } else { t.text };
    let isz = if sub.is_some() { 16.0 } else { 15.0 };
    let mid = y + 1.0 + sum_h / 2.0;
    icons::paint(&base, icon, pos2(x + 13.0 + isz / 2.0, mid), isz, icon_color);
    let tx = x + 13.0 + isz + 9.0;
    let ty = y + 1.0 + 14.0;
    widgets::text(ui, &base, pos2(tx, ty + 9.75), Align2::LEFT_CENTER, title, sans(13.0, 590), tc);
    if let Some(s) = sub {
        widgets::text(ui, &base, pos2(tx, ty + 19.5 + 3.0 + 8.6), Align2::LEFT_CENTER, s, sans(11.5, 450), t.text2);
    }
    // `summary svg:last-child`: rotate(180deg) .25s --ease.
    let rot = tr(ui, id.with("chev"), if *open { std::f32::consts::PI } else { 0.0 }, 0.25, EASE);
    icons::paint_rotated(&base, icons::CHEVRON_DOWN, pos2(x + w - 13.0 - 7.5, mid), 15.0, t.muted, rot);
    total
}

/// The results column. `age`: seconds since this content was inserted (the verdict
/// and its meter are inserted with it).
fn results_content(ui: &mut Ui, d: &mut Design, r: &Run, o: Pos2, w: f32, t: &Theme, age: f32) -> f32 {
    let p = ui.painter().clone();
    let x = o.x;
    let mut y = o.y + 16.0;

    // Verdict: `animation: enter .32s var(--ease)`.
    let vm = mark(ui);
    {
        let ratio = r.ratio;
        let iw = w - 28.0 - 2.0;
        let detail = format!("At {} N: peak {} MPa against layer adhesion.", prec(r.load, 3), prec(r.peak, 3));
        let detail_g = wrap(ui, &detail, sans(11.5, 450), t.text2, iw, 11.5 * 1.45);
        let printed = rich(
            ui,
            &[Sp("50% gyroid · 3 walls · 0.2 mm layers · +Z up · ", sans(11.5, 450), t.text2, 0.0), Sp("your settings", sans(11.5, 450), t.muted, 0.0)],
            iw - 18.0,
            Some(11.5 * 1.45),
            usize::MAX,
        );
        let head_h = 14.5 * 1.3;
        let sub_h = 1.0 + 11.5 * 1.45;
        let meter_h = 12.0 + 13.0 + 3.0 + 5.0 + 1.0 + 15.75 + 6.0;
        let h = 13.0 + head_h + sub_h + meter_h + detail_g.size().y + 7.0 + 1.0 + 7.0 + printed.size().y + 13.0 + 2.0;
        let vr = Rect::from_min_size(pos2(x, y), vec2(w, h));
        p.rect(vr, cr(16.0), alpha_over(t.bg, t.ok_bg), Stroke::new(1.0, t.line), StrokeKind::Inside);
        let l = x + 15.0;
        let mut yy = y + 14.0;
        let hg = widgets::galley_ls(ui, &format!("Holds with {}× margin", prec(ratio, 3)), sans(14.5, 660), t.text, -0.3 / 14.5);
        put(&p, pos2(l, yy + head_h / 2.0), Align2::LEFT_CENTER, hg);
        yy += head_h + 1.0;
        widgets::text(ui, &p, pos2(l, yy + 11.5 * 1.45 / 2.0), Align2::LEFT_CENTER, "Limited by layer adhesion", sans(11.5, 560), t.ok);
        yy += 11.5 * 1.45 + 12.0;
        // Segmented meter: `.filled { animation: fill-segment .24s var(--ease)
        // calc(var(--step) * 18ms) backwards }`, from opacity .17 and scaleY(.65).
        let filled = ((ratio / (ratio + 1.0)) * SEGMENTS as f32).round() as usize;
        let sw = (iw - 3.0 * (SEGMENTS - 1) as f32) / SEGMENTS as f32;
        for i in 0..SEGMENTS {
            let sx = l + i as f32 * (sw + 3.0);
            let sr = Rect::from_min_size(pos2(sx, yy), vec2(sw, 13.0));
            if i < filled {
                let k = EASE.at(prog(ui, age, 0.24, 0.018 * i as f32));
                let sy = 0.65 + 0.35 * k;
                let sr = Rect::from_center_size(sr.center(), vec2(sw, 13.0 * sy));
                // scaleY squashes the corner radii vertically; at 3px the difference is sub-pixel.
                p.rect_filled(sr, cr(3.0), alpha(t.ok, 0.17 + 0.83 * k));
            } else {
                p.rect_filled(sr, cr(3.0), mix(t.ok, 0.17, Color32::TRANSPARENT));
            }
        }
        yy += 13.0;
        let mid = (l + iw / 2.0).round() + 0.5;
        p.vline(mid, (yy + 3.0)..=(yy + 8.0), Stroke::new(1.0, t.text2));
        yy += 3.0 + 5.0 + 1.0;
        widgets::text(ui, &p, pos2(l + iw / 2.0, yy + 7.875), Align2::CENTER_CENTER, "1× limit", sans(10.5, 560), t.text2);
        yy += 15.75 + 6.0;
        let dh = detail_g.size().y;
        p.galley(pos2(l, yy), detail_g, t.text2);
        yy += dh + 7.0;
        widgets::hline(&p, l, l + iw, yy + 0.5, mix(t.ok, 0.18, Color32::TRANSPARENT));
        yy += 1.0 + 7.0;
        icons::paint(&p, icons::LAYERS, pos2(l + 6.0, yy + 2.0 + 6.0), 12.0, t.text2);
        p.galley(pos2(l + 18.0, yy), printed, t.text2);
        y += h;
    }
    enter(ui, vm, age, 0.32, 0.0, false);

    // Results.
    y += 15.0;
    widgets::text(ui, &p, pos2(x + 3.0, y + 9.75), Align2::LEFT_CENTER, "Results", sans(13.0, 630), t.text);
    y += 19.5 + 10.0;
    let fields = r.fields();
    let fr = Rect::from_min_size(pos2(x, y), vec2(w, 10.0 + 46.0 * fields.len() as f32));
    p.rect_filled(fr, cr(19.0), t.bg1);
    // `.fields::before`: translateY(index × row), `transition: transform .27s var(--ease)`.
    let ty = tr(ui, ui.scope_id().with("field-thumb"), d.field as f32 * 46.0, 0.27, EASE);
    let thumb = Rect::from_min_size(pos2(x + 5.0, y + 5.0 + ty), vec2(w - 10.0, 46.0));
    card(&p, thumb, 15.0, t.surface, Some(t.line), &t.shadow_sm());
    for (i, f) in fields.iter().enumerate() {
        let rr = Rect::from_min_size(pos2(x + 5.0, y + 5.0 + i as f32 * 46.0), vec2(w - 10.0, 46.0));
        let resp = ui.interact(rr, ui.scope_id().with(("field", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let pressed = d.field == i;
        // `.result-row { transition: color .2s }` (ease): text-2, or text when pressed or hovered.
        let fg = trc(ui, resp.id.with("fg"), if pressed || resp.hovered() { t.text } else { t.text2 }, 0.2, CSS_EASE);
        // `.result-row i { transition: border .2s var(--ease) }`: 1.5px line-2, muted on
        // hover, 4px text when pressed (the ring's hole shows the row behind).
        let ring = if pressed { t.text } else if resp.hovered() { t.muted } else { t.line2 };
        let ring = trc(ui, resp.id.with("ring"), ring, 0.2, EASE);
        let bw = tr(ui, resp.id.with("ring-w"), if pressed { 4.0 } else { 1.5 }, 0.2, EASE);
        let ic = pos2(rr.left() + 11.0 + 6.5, rr.center().y);
        p.circle_stroke(ic, 6.5 - bw / 2.0, Stroke::new(bw, ring));
        let val = prec(f.value, 4);
        let mut spans = vec![Sp(&val, sans(14.0, 630), fg, -0.35 / 14.0)];
        if !f.unit.is_empty() {
            spans.push(Sp(" ", sans(14.0, 630), fg, 0.0));
            spans.push(Sp(f.unit, sans(11.0, 500), t.text2, 0.0));
        }
        let vg = rich(ui, &spans, 200.0, None, 1);
        let vw = vg.size().x;
        put(&p, pos2(rr.right() - 11.0, rr.center().y), Align2::RIGHT_CENTER, vg);
        let nf = if d.field == i { sans(12.5, 640) } else { sans(12.5, 530) };
        let ng = widgets::galley_elide(ui, f.row, nf, fg, rr.width() - 22.0 - 13.0 - 9.0 - vw - 9.0);
        put(&p, pos2(ic.x + 6.5 + 9.0, rr.center().y), Align2::LEFT_CENTER, ng);
        if resp.clicked() {
            d.field = i;
        }
    }
    y = fr.bottom();

    // Additional metrics.
    y += 10.0;
    {
        let h = 13.0 + 19.5 + 6.0 + 28.0 + 13.0 + 2.0;
        let ar = Rect::from_min_size(pos2(x, y), vec2(w, h));
        card(&p, ar, 16.0, t.surface, Some(t.line), &t.shadow_sm());
        widgets::text(ui, &p, pos2(x + 14.0, y + 14.0 + 9.75), Align2::LEFT_CENTER, "Additional metrics", sans(13.0, 630), t.text);
        metric(ui, &p, x + 14.0, y + 14.0 + 19.5 + 6.0, w - 28.0, "Ratio away from supports", &prec(r.ratio, 4), "", true, None, t);
        y += h;
    }

    // Mesh sensitivity.
    y += 10.0;
    let sc = r.stress_change();
    let dc = r.disp_change();
    let review = sc.max(dc) > 5.0;
    let sub = format!("{} changed {}% · Target 5%", if dc > sc { "Deflection" } else { "Stress" }, prec(sc.max(dc), 4));
    let mut open = d.open;
    let (coarse, elements, disp, peak) = (r.coarse, r.elements, r.disp, r.peak);
    let (icon, ic) = if review { (icons::TRIANGLE_ALERT, mix(t.warn, 0.78, t.text)) } else { (icons::CIRCLE_CHECK, t.ok) };
    let title = if review { "Review mesh sensitivity" } else { "Within mesh tolerance" };
    y += details_card(ui, x, y, w, "sens", &mut open[0], icon, ic, title, Some(&sub), review, t, |ui, p, x, y, w| {
        let mut yy = y;
        if review {
            let g = wrap(ui, "The peak stress moved more than the 5% target between the last two meshes. Refine near the rail roots before relying on the peak; the margin away from supports is stable.", sans(12.0, 450), t.text2, w, 18.0);
            let gh = g.size().y;
            p.galley(pos2(x, yy), g, t.text2);
            yy += gh;
        }
        yy += 14.0;
        let cw = (w - 18.0) / 3.0;
        let cell = |i: usize, row: f32, s: &str, head: bool| {
            let cx = x + i as f32 * (cw + 9.0);
            let (font, color) = if head { (sans(11.0, 450), t.text2) } else { (mono(11.5, 550), t.text) };
            let (align, px) = if i == 0 { (Align2::LEFT_CENTER, cx) } else { (Align2::RIGHT_CENTER, cx + cw) };
            widgets::text(ui, p, pos2(px, row), align, s, font, color);
        };
        for (i, s) in ["Elements", "Travel · mm", "Peak · MPa"].iter().enumerate() {
            cell(i, yy + 8.0, s, true);
        }
        yy += 16.5 + 9.0;
        for row in [(coarse.0, coarse.1, coarse.2), (elements, disp, peak)] {
            cell(0, yy + 8.5, &thousands(row.0), false);
            cell(1, yy + 8.5, &prec(row.1, 4), false);
            cell(2, yy + 8.5, &prec(row.2, 4), false);
            yy += 17.0 + 9.0;
        }
        yy += 14.0 - 9.0;
        widgets::text(ui, p, pos2(x, yy + 9.0), Align2::LEFT_CENTER, "Maximum change across meshes", sans(12.0, 450), t.text2);
        yy += 18.0;
        let mut first = true;
        for (name, v) in [("Deflection", dc), ("Stress", sc)] {
            let caution = v > 5.0;
            yy += metric(ui, p, x, yy, w, name, &format!("{}%", prec(v, 4)), "", first, caution.then_some(t.warn), t);
            first = false;
        }
        yy - y
    });

    // Solver checks.
    y += 10.0;
    let (quality, load) = (r.quality, r.load);
    y += details_card(ui, x, y, w, "solver", &mut open[1], icons::SLIDERS_HORIZONTAL, t.text, "Solver checks", None, false, t, |ui, p, x, y, w| {
        let mut yy = y;
        let rows: [(&str, String, &str); 5] = [
            ("Mesh", "Balanced".into(), ""),
            ("Elements", thousands(elements), ""),
            ("Minimum quality", prec(quality, 4), ""),
            ("Below 0.1 minSICN", "0".into(), ""),
            ("Relative residual", "2.817e-10".into(), ""),
        ];
        for (i, (n, v, u)) in rows.iter().enumerate() {
            yy += metric(ui, p, x, yy, w, n, v, u, i == 0, None, t);
        }
        yy += vector(ui, p, x, yy, w, "Total reaction", [0.0003, -0.0012, -load], "N", t);
        yy += vector(ui, p, x, yy, w, "Moment about origin", [-1953.0, -1.874, 0.0181], "N·mm", t);
        yy += metric(ui, p, x, yy, w, "Force imbalance", "0.0011", "N", true, None, t);
        yy += vector(ui, p, x, yy, w, "Stress peak", [65.57, 0.0, 26.1], "mm", t);
        yy - y
    });

    // Compare runs.
    let sel = d.selected.unwrap_or(0);
    let other = d.history.iter().enumerate().find(|(i, _)| *i != sel).map(|(_, o)| o.clone());
    if let Some(other) = other {
        y += 10.0;
        let me = r.clone();
        y += details_card(ui, x, y, w, "compare", &mut open[2], icons::GIT_COMPARE, t.text, "Compare runs", None, false, t, |ui, p, x, y, w| {
            let mut yy = y;
            let g = wrap(ui, &format!("Comparing with {}", other.title), sans(12.0, 450), t.text2, w, 18.0);
            let gh = g.size().y;
            p.galley(pos2(x, yy), g, t.text2);
            yy += gh + 8.0;
            let c0 = w * 0.44;
            let cw = (w - c0) / 2.0;
            let cols = |yy: f32, a: &str, b: &str, c: &str, head: bool| {
                let f = if head { sans(11.0, 600) } else { sans(12.0, 450) };
                let g = widgets::galley_elide(ui, a, f.clone(), t.text2, c0 - 4.0);
                put(p, pos2(x, yy), Align2::LEFT_CENTER, g);
                widgets::text(ui, p, pos2(x + c0 + cw, yy), Align2::RIGHT_CENTER, b, f.clone(), t.text2);
                let (cf, cc) = if head { (f, t.text2) } else { (sans(12.0, 700), t.text) };
                widgets::text(ui, p, pos2(x + w, yy), Align2::RIGHT_CENTER, c, cf, cc);
            };
            cols(yy + 6.0 + 8.0, "Metric", "Other", "Selected", true);
            yy += 29.0;
            let rows = [
                ("Peak stress MPa", other.peak, me.peak),
                ("Displacement mm", other.disp, me.disp),
                ("Min strength ratio", other.ratio, me.ratio),
                ("Ratio away from supports", other.ratio, me.ratio),
                ("Mass g", other.mass, me.mass),
            ];
            for (n, a, b) in rows.iter() {
                widgets::hline(p, x, x + w, yy + 0.5, t.line);
                cols(yy + 1.0 + 6.0 + 9.0, n, &prec(*a, 4), &prec(*b, 4), false);
                yy += 31.0;
            }
            yy - y
        });
    }

    // Assumptions.
    y += 10.0;
    y += details_card(ui, x, y, w, "notes", &mut open[3], icons::INFO, t.text, "Assumptions", None, false, t, |ui, p, x, y, w| {
        let mut yy = y;
        for (i, n) in NOTES.iter().enumerate() {
            if i > 0 {
                widgets::hline(p, x, x + w, yy + 0.5, t.line);
            }
            yy += 9.0;
            let g = wrap(ui, n, sans(12.0, 450), t.text2, w, 12.0 * 1.55);
            let gh = g.size().y;
            p.galley(pos2(x, yy), g, t.text2);
            yy += gh + if i + 1 < NOTES.len() { 9.0 } else { 0.0 };
        }
        yy - y
    });
    d.open = open;
    y
}

fn setup_content(ui: &mut Ui, d: &mut Design, result: Option<&Run>, o: Pos2, w: f32, t: &Theme) -> f32 {
    let p = ui.painter().clone();
    let x = o.x;
    let mut y = o.y + 16.0;
    let iw = w - 26.0 - 2.0;
    let l = x + 14.0;
    let section = |p: &Painter, y: f32, h: f32, title: &str| {
        card(p, Rect::from_min_size(pos2(x, y), vec2(w, h)), 16.0, t.surface, Some(t.line), &t.shadow_sm());
        widgets::text(ui, p, pos2(l, y + 14.0 + 9.75), Align2::LEFT_CENTER, title, sans(13.0, 630), t.text);
    };

    // Loads & supports.
    {
        let rows = CONDITIONS.len() as f32;
        let h = 1.0 + 13.0 + 19.5 + 7.0 + rows * 42.0 + (rows - 1.0) * 7.0 + 7.0 + 13.0 + 1.0;
        section(&p, y, h, "Loads & supports");
        let mut yy = y + 14.0 + 19.5 + 7.0;
        for (i, c) in CONDITIONS.iter().enumerate() {
            let br = Rect::from_min_size(pos2(l, yy), vec2(iw, 42.0));
            let resp = ui.interact(br, ui.scope_id().with(("cond", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            // `.condition { transition: background .2s, box-shadow .2s }` (ease); the
            // selected ring is `inset 0 0 0 1.5px var(--text)`, grown from none.
            let bg = trc(ui, resp.id.with("bg"), if resp.hovered() { t.bg3 } else { t.bg1 }, 0.2, CSS_EASE);
            p.rect_filled(br, cr(15.0), bg);
            let ring = tr(ui, resp.id.with("ring"), if d.probe.is_some_and(|pr| pr.face == c.face) { 1.0 } else { 0.0 }, 0.2, CSS_EASE);
            if ring > 0.0 {
                p.rect_stroke(br, cr(15.0), Stroke::new(1.5 * ring, alpha(t.text, ring)), StrokeKind::Inside);
            }
            let ml = br.left() + 14.0;
            let g = rich(ui, &[Sp(c.kind, sans(13.0, 590), t.text, 0.0), Sp("\n", sans(13.0, 590), t.text, 0.0), Sp(&format!("Face {}", c.face), sans(12.0, 450), t.text2, 0.0)], 200.0, None, 2);
            let gr = put(&p, pos2(ml + 19.0, br.center().y), Align2::LEFT_CENTER, g);
            p.circle_filled(pos2(ml + 4.5, gr.top() + 4.0 + 4.5), 4.5, if c.fixture { hex(0x1baf83) } else { hex(0xf38b38) });
            widgets::text(ui, &p, pos2(br.right() - 14.0, br.center().y), Align2::RIGHT_CENTER, c.value, sans(12.0, 450), t.text);
            if resp.clicked() {
                d.probe = Some(Probe { face: c.face, value: 0.0, area: c.area });
            }
            yy += 42.0 + 7.0;
        }
        y += h;
    }

    // Material.
    y += 10.0;
    {
        let note = wrap(ui, "Your settings. Tell Panda your slicer settings to update them.", sans(12.0, 450), t.text2, iw, 18.0);
        let metrics: [(&str, &str, &str); 5] = [("Infill", "50% gyroid", ""), ("Walls · skins", "3 · 4", ""), ("Layer · nozzle", "0.2 · 0.4", "mm"), ("Printed", "+Z up", ""), ("Layer bond", "21.5 of 48", "MPa")];
        let h = 1.0 + 13.0 + 19.5 + 6.0 + 4.0 + 19.5 + 4.0 + metrics.len() as f32 * 28.0 + 4.0 + 8.0 + note.size().y + 13.0 + 1.0;
        section(&p, y, h, "Material");
        let mut yy = y + 14.0 + 19.5 + 6.0 + 4.0;
        icons::paint(&p, icons::BOX, pos2(l + 8.0, yy + 9.75), 16.0, t.text);
        widgets::text(ui, &p, pos2(l + 25.0, yy + 9.75), Align2::LEFT_CENTER, "PLA", sans(13.0, 590), t.text);
        if let Some(r) = result {
            widgets::text(ui, &p, pos2(l + iw, yy + 9.75), Align2::RIGHT_CENTER, &format!("{} g", prec(r.mass, 4)), sans(12.0, 450), t.text2);
        }
        yy += 19.5 + 4.0;
        for (i, (n, v, u)) in metrics.iter().enumerate() {
            yy += metric(ui, &p, l, yy, iw, n, v, u, i == 0, None, t);
        }
        yy += 8.0;
        p.galley(pos2(l, yy), note, t.text2);
        y += h;
    }

    // Mesh.
    y += 10.0;
    {
        let h = 1.0 + 13.0 + 19.5 + 6.0 + 28.0 + 13.0 + 1.0;
        section(&p, y, h, "Mesh");
        let els = result.map(|r| format!("{} elements", thousands(r.elements))).unwrap_or_default();
        metric(ui, &p, l, y + 14.0 + 19.5 + 6.0, iw, "Balanced · Quadratic", &els, "", true, None, t);
        y += h;
    }

    // Description.
    y += 10.0;
    {
        let g = wrap(ui, "Pull the sliding lid straight up with 50 N spread over both dovetail rails while the box is held by its base clips.", sans(12.0, 450), t.text2, iw, 18.0);
        let h = 1.0 + 13.0 + 19.5 + 8.0 + g.size().y + 13.0 + 1.0;
        section(&p, y, h, "Description");
        p.galley(pos2(l, y + 14.0 + 19.5 + 8.0), g, t.text2);
        y += h;
    }
    y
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
}
