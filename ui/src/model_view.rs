//! The Model tab (`ModelView.svelte` + `ViewCube.svelte`): the 3D viewport with
//! its floating toolbar (assembled or exploded, measure, section, motion), view cube
//! and parts list. For a design opened
//! from a `.weave` file, clicking a face selects it and names it as the
//! language does (`part.feature.role`). Measuring works on faces, as in CAD:
//! pick one for its area, perimeter and size, two for the distance and angle
//! between them.

mod measure;
mod reveal;

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{Vec3, vec3};

use crate::app::App;
use crate::data::{self, ModelKind};
use crate::icons;
use crate::theme::{Theme, alpha, hex, mix, mono, sans};
use crate::viewer::{self, Camera, RenderOpts};
use crate::widgets::{self, MenuItem, SegOpt, anim, cr, galley, galley_elide, lerp_color, put, theme};
use reveal::{Look, Target};
use measure::{MeasureKey, Measurement, draw_measure, measure, measure_card};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Section {
    /// 0 x, 1 y, 2 z
    pub axis: usize,
    pub at: f32,
    pub flip: bool,
}

impl Default for Section {
    fn default() -> Self {
        Self { axis: 2, at: f32::NAN, flip: false }
    }
}

/// `lengthUnits` in measure.js: symbol, label, mm per unit, decimals.
const UNITS: [(&str, &str, f32, usize); 5] = [
    ("mm", "Millimeters", 1.0, 2),
    ("cm", "Centimeters", 10.0, 3),
    ("m", "Meters", 1000.0, 5),
    ("in", "Inches", 25.4, 3),
    ("ft", "Feet", 304.8, 4),
];

/// The measure tool's orange.
const ORANGE: Color32 = hex(0xf0802e);
/// A picked face of a real part.
const PICK: Color32 = hex(0x3b82f6);

#[derive(Default)]
pub struct ModelState {
    /// 0 assembled, 1 exploded
    pub layout: usize,
    pub measuring: bool,
    pub section: Option<Section>,
    pub motion_open: bool,
    pub assembly: crate::assembly::AssemblyState,
    /// The parts card: None follows the default (open unless a tool is busy).
    parts_expanded: Option<bool>,
    hidden: HashMap<u32, HashSet<&'static str>>,
    open_features: HashSet<(u32, &'static str)>,
    /// The faces picked to measure, in order: part and face.
    measured: Vec<(&'static str, u32)>,
    /// What `measured` measures, and what it was worked out for.
    measure_cache: Option<(MeasureKey, Measurement)>,
    /// The measure card's height last drawn (it slides to the next one).
    measure_h: f32,
    /// The picked face (project, part, face) and the one under the pointer.
    selected: Option<(u32, &'static str, u32)>,
    hovered: Option<(&'static str, u32)>,
    /// Designs framed with their parts in view (a file's first build refits).
    pub(crate) framed_parts: HashSet<u32>,
    unit: usize,
    pub(crate) views: HashMap<u32, viewer::View>,
    pub(crate) framed_for: HashMap<u32, usize>,
    previews: HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>,
    preview_targets: Vec<((ModelKind, u32, &'static str), viewer::Target)>,
    pick_cache: HashMap<ModelKind, Vec<PickPart>>,
    /// The camera glide (`viewOrbit`): from, to, start.
    glide: HashMap<u32, (Camera, Camera, f64)>,
    /// Each part's opacity: eases down for one to see through (`reveal::Plan::faint`), and back.
    faint: HashMap<&'static str, f32>,
    /// What the pointer is on in the parts list.
    listed: Option<Target>,
    /// The same by hand, for screenshots (`PLOCEUS_ACT=hover:part.feature`).
    held: Option<Target>,
    /// What is being made visible, and how; with what it was worked out for.
    revealed: Option<(RevealKey, reveal::Plan)>,
    /// What to make visible next, and since when: passing over a row moves nothing.
    reveal_next: (Option<RevealKey>, f64),
    /// Parts slid out of the way, or on the way there or back: from, to, start.
    slides: HashMap<&'static str, (Vec3, Vec3, f64)>,
    /// What is lit, and how much: the one under the pointer, and those fading after it.
    lit: Vec<(Target, f32)>,
    /// The section as it was last shown, for the card's outro.
    section_last: Option<Section>,
}

/// What a reveal depends on: another build, layout, set of shown parts or side seen needs another.
#[derive(Clone, PartialEq)]
struct RevealKey {
    target: Target,
    kind: ModelKind,
    layout: usize,
    hidden: Vec<&'static str>,
    look: Look,
}

/// A part is in the way once it hides this share of what the list points at, or of a part under
/// the pointer in the view: there most of it is in sight already, and little should move.
const HIDES: f32 = 0.05;
const HIDES_OVER: f32 = 0.3;

/// How long a part takes to slide out of the way.
const SLIDE: f32 = 0.42;

/// Where a slide is now.
fn slide_at(&(from, to, start): &(Vec3, Vec3, f64), now: f64) -> Vec3 {
    from.lerp(to, widgets::cubic_in_out((((now - start) as f32) / SLIDE).clamp(0.0, 1.0)))
}

/// The faces a feature made, and those it was merged into.
fn faces_of(part: &crate::real::Part, feature: &str) -> Vec<u32> {
    let own = |n: &str| n.split('.').next() == Some(feature);
    let made: Vec<u32> = part.faces.iter().enumerate().filter(|(_, f)| f.feature == feature).map(|(i, _)| i as u32).collect();
    // (One with no face left of its own: where it went.)
    if made.is_empty() { part.faces.iter().enumerate().filter(|(_, f)| f.merged.iter().any(|m| own(m))).map(|(i, _)| i as u32).collect() } else { made }
}

impl ModelState {
    /// A file was rebuilt: keep the picked and measured faces if the new build
    /// has faces of the same name.
    pub fn rebuilt(&mut self, old: ModelKind, new: ModelKind) {
        self.measure_cache = None;
        let (Some(a), Some(b)) = (crate::real::get(old), crate::real::get(new)) else {
            self.selected = None;
            self.measured.clear();
            return;
        };
        let map = |part: &'static str, face: u32| -> Option<u32> {
            let f = a.part(part)?.faces.get(face as usize)?;
            let np = b.part(part)?;
            np.faces.iter().position(|g| g.feature == f.feature && g.role == f.role && g.instance == f.instance).map(|i| i as u32)
        };
        self.selected = self.selected.and_then(|(pid, part, face)| map(part, face).map(|f| (pid, part, f)));
        self.measured = self.measured.iter().filter_map(|&(part, face)| map(part, face).map(|f| (part, f))).collect();
        self.hovered = None;
    }

    /// Free the previews and pick data of a model no longer shown.
    pub fn forget(&mut self, kind: ModelKind, rs: &egui_wgpu::RenderState) {
        self.pick_cache.remove(&kind);
        self.previews.retain(|k, _| k.0 != kind);
        let mut r = rs.renderer.write();
        self.preview_targets.retain(|(k, t)| {
            if k.0 == kind {
                if let Some(id) = t.tex {
                    r.free_texture(&id);
                }
                false
            } else {
                true
            }
        });
    }
}

/// `viewOrbit`: 480ms, smoothstep; azimuth the short way round, polar angle,
/// distance and target linearly.
const GLIDE: f32 = 0.48;

fn glide_at(from: &Camera, to: &Camera, k: f32) -> Camera {
    let e = widgets::smoothstep(k);
    let mut c = *to;
    c.target = from.target.lerp(to.target, e);
    c.dist = from.dist + (to.dist - from.dist) * e;
    c.pitch = from.pitch + (to.pitch - from.pitch) * e;
    let dy = (to.yaw - from.yaw).sin().atan2((to.yaw - from.yaw).cos());
    c.yaw = from.yaw + dy * e;
    c
}

/// `PLOCEUS_ACT` actions in the model view.
pub fn act(app: &mut App, ctx: &egui::Context, name: &str, arg: &str) {
    let now = ctx.input(|i| i.time);
    let id = app.active.unwrap_or(0);
    let st = &mut app.editor.model;
    match name {
        "measure" => st.measuring = !st.measuring,
        // `measure-faces:a.3+b.0`: measure those faces (part.face).
        "measure-faces" => {
            st.measuring = true;
            st.measured = arg
                .split('+')
                .filter_map(|x| x.rsplit_once('.'))
                .filter_map(|(p, f)| Some((crate::real::intern(p), f.parse().ok()?)))
                .collect();
        }
        // `plan:<parts.json>`: the agent's plan_parts with that list, on the open design.
        "plan" => {
            if let Some(doc) = app.docs.get(&id) {
                let parts = std::fs::read_to_string(arg).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
                eprintln!("[act] plan: {}", crate::agent_tools::set_plan(&doc.path, &parts).text);
            }
            return;
        }
        "section" => st.section = if st.section.is_some() { None } else { Some(Section::default()) },
        "parts" => st.parts_expanded = Some(!st.parts_expanded.unwrap_or(true)),
        "layout" => st.layout = 1 - st.layout,
        "motion" => st.motion_open = !st.motion_open,
        // `hover:lid`, `hover:box.cavity`: as pointing at that row of the parts list.
        "hover" => {
            let (part, feature) = arg.split_once('.').map_or((arg, None), |(p, f)| (p, Some(f.to_string())));
            st.held = (!part.is_empty()).then(|| Target { part: crate::real::intern(part), feature });
        }
        "features" => {
            let part: &'static str = match arg {
                "lid" => "lid",
                "housing" => "housing",
                "cover" => "cover",
                "base" => "base",
                _ => "box",
            };
            if !st.open_features.remove(&(id, part)) {
                st.open_features.insert((id, part));
            }
        }
        // `joint:lid=60`: open the motion card with a joint moved.
        "joint" => {
            st.motion_open = true;
            if let Some((j, v)) = arg.split_once('=') {
                st.assembly.values.insert(j.to_string(), v.parse().unwrap_or(0.0));
            }
        }
        "explode" => st.layout = 1,
        "cube" => {
            if let Some(v) = st.views.get(&id) {
                let mut to = v.cam;
                let (yaw, pitch) = match arg {
                    "top" => (-std::f32::consts::FRAC_PI_2, 1.55),
                    "front" => (-std::f32::consts::FRAC_PI_2, 0.0),
                    "right" => (0.0, 0.0),
                    _ => (std::f32::consts::FRAC_PI_2, 0.0),
                };
                to.yaw = yaw;
                to.pitch = pitch;
                st.glide.insert(id, (v.cam, to, now));
            }
        }
        _ => {}
    }
}

/// A part as the model view lists it.
struct PartRow {
    name: &'static str,
    label: String,
    reference: bool,
    lo: Vec3,
    hi: Vec3,
    dims: [f32; 3],
    /// The part's features (the list under its chevron).
    features: Vec<String>,
}

enum Action {
    UnitMenu(Pos2),
    /// Show the Code tab (a build's errors).
    OpenCode,
}

/// `fmt` in ModelView: one decimal below 100.
fn fmt(v: f32) -> String {
    if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }
}

/// `mm()` in measure.js: two decimals below 100, one above.
fn mm(v: f32) -> String {
    if v.abs() >= 100.0 { format!("{v:.1}") } else { format!("{v:.2}") }
}

fn length_text(d: f32, unit: usize) -> String {
    let (sym, _, scale, dec) = UNITS[unit];
    if sym == "mm" {
        return mm(d);
    }
    let s = format!("{:.*}", dec, d / scale);
    // Number(x.toFixed(n)) drops trailing zeros.
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    // The bed drawn is the printer the design is checked against (Properties).
    if let Some(id) = app.current().map(|p| p.id) {
        crate::properties::sync_printer(app, id);
    }
    let Some(project) = app.current().cloned() else { return };
    let now = ui.input(|i| i.time);
    let kind = project.model;

    let ws = rect;
    ui.painter().rect_filled(ws, 0.0, t.viewer);
    let mounted = app.editor.mounted_at;
    let ctx = ui.ctx().clone();
    let edges = app.editor.edges;
    // A design opened from a file: its build on screen and the newest one.
    let real = crate::real::get(kind);
    let built = app.docs.get(&project.id).is_some_and(|d| d.builds_done > 0);
    // The agent's plan (`plan_parts`): boxes for the parts it has not built yet.
    let plan = app.docs.get(&project.id).map(|d| crate::agent_tools::plan_for(&d.path)).unwrap_or_default();
    let doc_status = app.docs.get(&project.id).map(|d| DocStatus {
        latest: d.latest.clone(),
        building: d.building(),
        // A good build on screen that is not the latest (a first build with errors has none).
        shown: d.shown.and_then(|rev| crate::real::get(ModelKind::File { id: d.id, rev })).is_some_and(|b| b.errors == 0 && d.latest.as_ref().is_none_or(|l| !std::sync::Arc::ptr_eq(l, &b))),
        conflict: d.conflict,
    });
    let (Some(rs), Some(renderer)) = (app.rs.clone(), app.renderer.as_mut()) else { return };
    let st = &mut app.editor.model;
    let mut actions = vec![];

    let infos = renderer.parts_info(&rs.device, kind, project.theme);
    let listed = data::parts(kind);
    let rows: Vec<PartRow> = infos
        .iter()
        .map(|(name, reference, lo, hi)| {
            let d = listed.iter().find(|p| p.name == *name);
            let features = real.as_ref().and_then(|b| b.part(name)).map(|p| p.features.iter().map(|f| f.name.clone()).collect()).unwrap_or_default();
            PartRow {
                name,
                label: capitalized(&d.map(|d| d.label.to_string()).unwrap_or_else(|| name.replace('_', " "))),
                reference: *reference,
                lo: *lo,
                hi: *hi,
                dims: d.map(|d| d.dims).unwrap_or((*hi - *lo).to_array()),
                features,
            }
        })
        .collect();
    let has_parts = !rows.is_empty();
    let printed = rows.iter().filter(|r| !r.reference).count();
    let refs = rows.len() - printed;

    if st.selected.is_some_and(|s| s.0 != project.id || real.as_ref().is_none_or(|b| b.part(s.1).is_none())) {
        st.selected = None;
    }
    // Joints to move in the motion card; parts to pull apart in the exploded view.
    let can_move = real.as_ref().is_some_and(|b| !b.joints.is_empty());
    let can_explode = printed > 1;
    if !can_move {
        st.motion_open = false;
    }
    // (Once the parts are in: a file's first build lands after the view opens.)
    if has_parts && !can_explode {
        st.layout = 0;
    }

    // ------------------------------------------------ keys
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    if !typing && has_parts {
        ui.input(|i| {
            if i.modifiers.command || i.modifiers.alt {
                return;
            }
            if i.key_pressed(egui::Key::M) {
                st.measuring = !st.measuring;
                st.measured.clear();
                if st.measuring {
                    st.motion_open = false;
                }
            }
            if i.key_pressed(egui::Key::Escape) {
                if !st.measuring && st.selected.is_some() {
                    st.selected = None;
                } else if st.measuring && !st.measured.is_empty() {
                    st.measured.clear();
                } else {
                    st.measuring = false;
                }
            }
        });
    }

    // ------------------------------------------------ scene
    let hidden = st.hidden.entry(project.id).or_default().clone();
    // `motionWeight`: the explode applies only while the motion card is open,
    // easing in and out over 220ms (cubicOut).
    let weight = widgets::tween(&ctx, ui.scope_id().with("motion-weight"), if st.motion_open && can_move { 1.0 } else { 0.0 }, 0.22, widgets::cubic_out);
    // The exploded view: the printed parts glide apart from the middle and back
    // (650ms, ease in and out), the camera gliding to frame where they end up.
    let ek = widgets::tween(&ctx, ui.scope_id().with(("explode", project.id)), if st.layout == 1 { 1.0 } else { 0.0 }, 0.65, widgets::cubic_in_out);
    let explode_now = explode_offsets(&rows, ek);
    // Joint poses from the motion card: a rotation per moved part, its translation added to the offset.
    let poses = crate::assembly::poses(&st.assembly, kind, weight);
    let add_poses = |mut offs: Vec<(&'static str, Vec3)>| {
        for (n, _, tr) in &poses {
            match offs.iter_mut().find(|o| o.0 == *n) {
                Some(o) => o.1 += *tr,
                None => offs.push((*n, *tr)),
            }
        }
        offs
    };
    let mut offsets = add_poses(explode_now.clone());
    // Where the parts are headed, for framing, the section's span and the view cube.
    let target_offsets = add_poses(explode_offsets(&rows, if st.layout == 1 { 1.0 } else { 0.0 }));
    // Measurements are of the design as assembled (posed, not pulled apart).
    let pose_offsets = add_poses(vec![]);
    let rotations: Vec<(&'static str, glam::Quat)> = poses.iter().map(|(n, q, _)| (*n, *q)).collect();
    let shown = |r: &PartRow| !hidden.contains(r.name);
    let (clo, chi) = content_box(&rows, &target_offsets, |_| true);
    // The bed stays under the parts as they move.
    let (dlo, dhi) = content_box(&rows, &offsets, |_| true);
    let bed_at = Some(vec3((dlo.x + dhi.x) / 2.0, (dlo.y + dhi.y) / 2.0, dlo.z - 0.02));

    let view = st.views.entry(project.id).or_default();
    let aspect = ws.width() / ws.height().max(1.0);
    // A file's first build lands after the (empty) view was framed: frame its parts.
    if has_parts && view.fitted && !st.framed_parts.contains(&project.id) && matches!(kind, ModelKind::File { .. }) {
        view.fitted = false;
    }
    if has_parts {
        st.framed_parts.insert(project.id);
    }
    if !view.fitted {
        view.cam = if has_parts { frame_box(clo, chi, Camera::iso().dir()) } else { view.framed(renderer, kind, project.theme, aspect, Camera::iso().dir(), bed3(&project)) };
        view.fitted = true;
        st.framed_for.insert(project.id, st.layout);
    } else if has_parts && st.framed_for.get(&project.id).is_some_and(|l| *l != st.layout) {
        // Switching layouts frames the new layout from the iso direction, gliding there.
        st.glide.insert(project.id, (view.cam, frame_box(clo, chi, Camera::iso().dir()), now));
        st.framed_for.insert(project.id, st.layout);
    }
    // The camera glide (`viewOrbit`); dragging or zooming stops it.
    if let Some((from, to, start)) = st.glide.get(&project.id).copied() {
        let k = (widgets::elapsed(&ctx, start) / GLIDE).clamp(0.0, 1.0);
        view.stop_tween();
        view.cam = glide_at(&from, &to, k);
        if k >= 1.0 {
            st.glide.remove(&project.id);
        } else {
            ctx.request_repaint();
        }
    }

    let section_span = st.section.map(|s| (clo[s.axis], chi[s.axis]));
    if let (Some(s), Some((lo, hi))) = (st.section.as_mut(), section_span) {
        if s.at.is_nan() {
            s.at = ((lo + hi) / 2.0 * 100.0).round() / 100.0;
        }
    }
    let clip = st.section.map(|s| {
        let mut n = Vec3::ZERO;
        n[s.axis] = 1.0;
        if s.flip { (-n, -s.at) } else { (n, s.at) }
    });
    let mut hidden_list: Vec<&'static str> = rows.iter().filter(|r| !shown(r)).map(|r| r.name).collect();
    hidden_list.sort();

    // ------------------------------------------------ what the parts list points at
    st.pick_cache.entry(kind).or_insert_with(|| pick_parts(kind));
    let pointed = st.held.clone().or_else(|| st.listed.clone()).filter(|p| rows.iter().any(|r| r.name == p.part && shown(r)));
    // In the view the whole part comes into sight, not each feature the pointer passes over.
    let over = (!st.measuring).then_some(st.hovered).flatten().filter(|(p, _)| rows.iter().any(|r| r.name == *p && shown(r)));
    let (in_list, look) = (pointed.is_some(), |share| Look { cam: view.cam, size: ws.size(), clip, share });
    let mut next = pointed
        .clone()
        .map(|t| (t, look(HIDES)))
        .or(over.map(|(part, _)| (Target { part, feature: None }, look(HIDES_OVER))))
        .map(|(target, look)| RevealKey { target, kind, layout: st.layout, hidden: hidden_list.clone(), look });
    // Turning the view keeps what is in sight in sight.
    if ui.input(|i| i.pointer.any_down()) {
        next = st.revealed.as_ref().map(|r| r.0.clone());
    }
    if st.reveal_next.0 != next {
        st.reveal_next = (next.clone(), now);
    }
    if st.revealed.as_ref().map(|r| &r.0) != next.as_ref() {
        // A moment's rest first, and a longer one before all goes back: the way from one row to
        // the next is not a reason to.
        let wait = st.reveal_next.1 + if next.is_none() { 0.2 } else if in_list { 0.09 } else { 0.4 } - now;
        if wait > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        } else {
            st.revealed = next.map(|key| {
                let picks = &st.pick_cache[&kind];
                let bodies: Vec<reveal::Body> = rows
                    .iter()
                    .filter(|r| shown(r))
                    .filter_map(|r| {
                        let p = picks.iter().find(|p| p.name == r.name)?;
                        let find = |l: &[(&'static str, Vec3)]| l.iter().find(|o| o.0 == r.name).map_or(Vec3::ZERO, |o| o.1);
                        let rot = rotations.iter().find(|o| o.0 == r.name).map_or(glam::Quat::IDENTITY, |o| o.1);
                        Some(reveal::Body { name: r.name, reference: r.reference, tris: &p.tris, lo: r.lo, hi: r.hi, rot, off: find(&target_offsets) })
                    })
                    .collect();
                let of: Option<HashSet<usize>> = key.target.feature.as_ref().and_then(|f| {
                    let faces: HashSet<u32> = faces_of(real.as_ref()?.part(key.target.part)?, f).into_iter().collect();
                    let p = picks.iter().find(|p| p.name == key.target.part)?;
                    Some(p.face.iter().enumerate().filter(|(_, f)| faces.contains(f)).map(|(i, _)| i).collect())
                });
                let plan = reveal::plan(key.target.part, of.as_ref(), &bodies, &key.look);
                (key, plan)
            });
            for r in &rows {
                let to = st.revealed.as_ref().and_then(|(_, p)| p.moves.iter().find(|m| m.0 == r.name)).map_or(Vec3::ZERO, |m| m.1);
                let was = st.slides.get(r.name).copied().unwrap_or((Vec3::ZERO, Vec3::ZERO, 0.0));
                if was.1 != to {
                    st.slides.insert(r.name, (slide_at(&was, now), to, now));
                }
            }
        }
    }
    st.slides.retain(|_, s| s.1 != Vec3::ZERO || now - s.2 < SLIDE as f64);
    for (name, s) in &st.slides {
        let by = slide_at(s, now);
        match offsets.iter_mut().find(|o| o.0 == *name) {
            Some(o) => o.1 += by,
            None => offsets.push((name, by)),
        }
        if now - s.2 < SLIDE as f64 {
            ctx.request_repaint();
        }
    }
    // Easing 22% of the way per 60th of a second, snapping within 0.005: how much of a part to
    // see through shows, and what is lit.
    let step = 1.0 - 0.78f32.powf(ui.input(|i| i.stable_dt).clamp(0.0, 0.1) * 60.0);
    let ease = |v: &mut f32, target: f32| {
        if *v != target {
            let next = *v + (target - *v) * step;
            *v = if (next - target).abs() < 0.005 { target } else { next };
            ctx.request_repaint();
        }
    };
    let mut opacity: Vec<(&'static str, f32)> = vec![];
    for r in &rows {
        let through = st.revealed.as_ref().is_some_and(|(_, p)| p.faint.contains(&r.name));
        let v = st.faint.entry(r.name).or_insert(1.0);
        ease(v, if through { 0.2 } else { 1.0 });
        if *v < 1.0 {
            opacity.push((r.name, *v));
        }
    }
    // Lit: the row pointed at, else the feature under the pointer in the view.
    let over = over.map(|(part, face)| {
        let feature = real.as_ref().and_then(|b| b.part(part)?.faces.get(face as usize)).map(|f| f.feature.clone()).filter(|f| !f.is_empty());
        Target { part, feature }
    });
    let light = pointed.or(over);
    if let Some(l) = &light
        && !st.lit.iter().any(|x| x.0 == *l)
    {
        st.lit.push((l.clone(), 0.0));
    }
    for (what, k) in &mut st.lit {
        // (Stronger from the list, where the eye still has to find it.)
        ease(k, if light.as_ref() != Some(what) { 0.0 } else if in_list { 1.0 } else { 0.5 });
    }
    st.lit.retain(|(what, k)| *k > 0.0 || light.as_ref() == Some(what));
    let (mut tints, mut glows) = (vec![], vec![]);
    // (The newest first: there is room for a few at once.)
    for (what, k) in st.lit.iter().rev() {
        let faces = what.feature.as_ref().and_then(|f| Some(faces_of(real.as_ref()?.part(what.part)?, f))).unwrap_or_default();
        if faces.is_empty() {
            tints.push((what.part, PICK, 0.5 * k));
            // (A reference is too pale for a tint alone to show.)
            if rows.iter().any(|r| r.name == what.part && r.reference)
                && let Some(p) = real.as_ref().and_then(|b| b.part(what.part))
            {
                glows.push((what.part, (0..p.faces.len() as u32).collect(), PICK, 0.75 * k));
            }
        } else {
            glows.push((what.part, faces, PICK, 0.75 * k));
        }
    }
    // Faces of real parts drawn highlighted: the picked one, or the measured ones and the one
    // under the pointer.
    let mut highlights: Vec<(&'static str, u32, Color32, f32)> = vec![];
    if st.measuring {
        highlights.extend(st.measured.iter().map(|(p, f)| (*p, *f, ORANGE, 0.55)));
    } else if let Some((_, p, f)) = st.selected {
        highlights.push((p, f, PICK, 0.62));
    }
    if let Some((p, f)) = st.hovered.filter(|_| st.measuring)
        && !highlights.iter().any(|h| h.0 == p && h.1 == f)
    {
        highlights.push((p, f, ORANGE, 0.22));
    }
    let o = RenderOpts {
        background: Some(t.viewer),
        // The print bed only when the design turned it on.
        grid: project.bed,
        dark: t.dark,
        edges,
        hidden: hidden_list,
        clip,
        offsets: offsets.clone(),
        rotations: rotations.clone(),
        bed: bed3(&project),
        bed_at,
        opacity,
        highlights,
        tints,
        glows,
        ..Default::default()
    };
    let resp = ui.interact(ws, ui.scope_id().with("viewport"), Sense::click_and_drag());
    if resp.dragged() || (resp.hovered() && ui.input(crate::viewer::gesturing)) {
        st.glide.remove(&project.id);
    }
    view.show(ui, renderer, &rs, ws, &resp, kind, project.theme, o);
    let cam = view.cam;
    // `.canvas { animation: fade 0.5s var(--ease) }` as the editor mounts: the
    // picture fades in from the card's background.
    let fade = widgets::play(&ctx, mounted, 0.0, 0.5, widgets::ease);
    if fade < 1.0 {
        ui.painter().rect_filled(ws, 0.0, t.bg.gamma_multiply(1.0 - fade));
    }

    // Parts' 34×32 previews, rendered once per design colour.
    for r in &rows {
        let key = (kind, u32::from_be_bytes(project.theme.to_array()), r.name);
        if !st.previews.contains_key(&key) {
            let (target, size) = renderer.thumbnail_of(&rs, kind, project.theme, 96.0, ui.ctx().pixels_per_point().max(1.0), Some(r.name));
            st.previews.insert(key, (target.tex.unwrap(), size));
            st.preview_targets.push((key, target));
        }
    }

    // ------------------------------------------------ measuring
    // What is under the pointer (not while orbiting).
    let picks = &st.pick_cache[&kind];
    let hit = resp.hover_pos().filter(|_| !resp.dragged()).and_then(|pos| {
        let (o, d) = cam.ray(pos - ws.min.to_vec2(), ws.size());
        pick(picks, &offsets, &rotations, |n| rows.iter().any(|r| r.name == n && shown(r)), clip, o, d)
    });
    let hit_face = hit.as_ref().and_then(|h| h.face.map(|f| (h.part, f)));
    let picking = !st.measuring && real.is_some();
    st.hovered = if st.measuring || picking { hit_face } else { None };
    if picking && resp.clicked() {
        st.selected = hit_face.map(|(p, f)| (project.id, p, f));
    }
    let mut measurement = None;
    if st.measuring {
        // A click adds a face to the measurement or takes it out again; a click
        // on nothing starts over.
        if resp.clicked() {
            match hit_face {
                Some(f) => match st.measured.iter().position(|m| *m == f) {
                    Some(i) => {
                        st.measured.remove(i);
                    }
                    None => st.measured.push(f),
                },
                None => st.measured.clear(),
            }
        }
        st.measured.retain(|(p, _)| rows.iter().any(|r| r.name == *p && shown(r)));
        let key = MeasureKey::new(kind, &st.measured, &rotations, &pose_offsets);
        if st.measure_cache.as_ref().is_none_or(|(k, _)| *k != key) {
            let m = measure(picks, real.as_deref(), &st.measured, &rotations, &pose_offsets);
            st.measure_cache = Some((key, m));
        }
        measurement = st.measure_cache.as_ref().map(|c| c.1.clone());
        if let Some(m) = &measurement {
            let explode_of = |n: &str| explode_now.iter().find(|o| o.0 == n).map_or(Vec3::ZERO, |o| o.1) + st.slides.get(n).map_or(Vec3::ZERO, |s| slide_at(s, now));
            draw_measure(ui, &t, ws, &cam, m, &explode_of, st.unit);
        }
    }

    let unbuilt: Vec<&crate::agent_tools::Planned> = plan.iter().filter(|p| !rows.iter().any(|r| r.name == p.name)).collect();
    if !unbuilt.is_empty() {
        draw_plan(ui, &t, ws, &cam, &unbuilt);
    }

    // ------------------------------------------------ cursor
    // `viewer.js`: OrbitControls' `cursorStyle = "grab"` shows grab over the view
    // and grabbing while it orbits or pans. A face that can be picked (or
    // measured) shows the pointer. The cards and tools drawn over the view
    // below set their own cursors after this one.
    if resp.dragged() || resp.is_pointer_button_down_on() {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() && (picking || st.measuring) && hit_face.is_some() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    } else if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::Grab);
    }

    // ------------------------------------------------ toolbar
    // `.toolbar { animation: rise 0.4s var(--ease) }` and the blank-canvas hint's
    // `rise 0.5s`, as the editor mounts: up 8px and in.
    let rise_ui = |ui: &mut Ui, salt: &str, dur: f32| {
        let k = widgets::play(&ctx, mounted, 0.0, dur, widgets::ease);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt(salt));
        c.multiply_opacity(k);
        (c, egui::emath::TSTransform::from_translation(vec2(0.0, 8.0 * (1.0 - k))))
    };
    if has_parts {
        let (mut tui, tf) = rise_ui(ui, "toolbar", 0.4);
        tui.with_visual_transform(tf, |ui| {
            toolbar(ui, &t, ws, st, can_explode, can_move);
            match view_cube(ui, &t, ws, st.views.get_mut(&project.id).unwrap(), (clo, chi)) {
                Cube::Turn(to) => {
                    let from = st.views[&project.id].cam;
                    st.glide.insert(project.id, (from, to, now));
                }
                Cube::Dragged => {
                    st.glide.remove(&project.id);
                }
                Cube::Idle => {}
            }
        });
    } else if !built {
        // Blank canvas hint (a file that built with nothing to show has the error card instead).
        let (mut hui, tf) = rise_ui(ui, "hint", 0.5);
        hui.with_visual_transform(tf, |ui| {
            let text = if project.bed { format!("Blank canvas · {} × {} × {} mm", project.canvas[0], project.canvas[1], project.canvas[2]) } else { "Blank canvas".to_string() };
            let g = galley(ui, text, sans(12.5, 500), t.muted);
            let r = Rect::from_center_size(pos2(ws.center().x, ws.bottom() - 22.0 - 16.0), vec2(g.size().x + 32.0, 32.0));
            // `.hint { background: var(--raised); backdrop-filter: blur(12px) }`.
            widgets::backdrop_blur(ui.painter(), r, 16.0, 12.0);
            ui.painter().rect(r, cr(16.0), t.raised, Stroke::new(1.0, t.line), StrokeKind::Inside);
            put(ui.painter(), r.center(), Align2::CENTER_CENTER, g);
        });
    }

    // ------------------------------------------------ instructions
    // Cards stacked under the toolbar: the build status, the picked face, the
    // measure card (sliding open and shut, `slide` 200ms cubicOut, fading in as
    // it mounts) and the section card (flying from y−5 and back, `fly` 180ms
    // cubicOut). Each plays its outro with the state it had.
    let mut iy = ws.top() + 60.0;
    if let Some(ds) = &doc_status
        && let Some(h) = status_card(ui, &t, ws, iy, ds, &mut actions)
    {
        iy += h + 8.0;
    }
    if let (Some((_, part, face)), Some(b), false) = (st.selected, real.as_ref(), st.measuring)
        && let Some(p) = b.part(part)
    {
        let h = face_card(ui, &t, ws, iy, p, face, &mut st.selected);
        iy += h + 8.0;
    }
    let sid = ui.scope_id();
    let appear = |id: &str, on: bool| widgets::appeared(&ctx, sid.with(id), on);
    let card_ui = |ui: &mut Ui, salt: &str, op: f32, dy: f32, clip: Option<f32>| {
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt(salt));
        c.multiply_opacity(op);
        if let Some(bottom) = clip {
            let mut r = c.clip_rect();
            r.max.y = r.max.y.min(bottom);
            c.set_clip_rect(r);
        }
        (c, egui::emath::TSTransform::from_translation(vec2(0.0, dy)))
    };
    let bar_at = appear("measure-bar", st.measuring);
    if let Some(k) = widgets::transition(&ctx, sid.with("measure-wrap"), st.measuring, 0.2, widgets::cubic_out) {
        let fade = bar_at.map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.16, widgets::ease));
        let h = st.measure_h;
        // slide: the height (clipping the card while it runs) and opacity min(t·20, 1) together.
        let (mut cui, _) = card_ui(ui, "measure-wrap", fade * widgets::slide_opacity(k), 0.0, (k < 1.0).then_some(iy + h * k));
        let shown_m = if st.measuring { measurement.as_ref() } else { None };
        // At the left under the toolbar, clear of the model (the parts card
        // folds away while measuring).
        let h = measure_card(&mut cui, &t, ws, iy, st, shown_m, &mut actions);
        st.measure_h = h;
    }
    section_overlay(ui, &t, ws, iy, &mut st.section, &mut st.section_last, (clo, chi));

    // ------------------------------------------------ parts
    let parts_open = st.parts_expanded.unwrap_or(!st.motion_open && !st.measuring && st.section.is_none() && ws.width() >= 720.0);
    // The parts card rises (`rise 240ms var(--ease)`), as the editor mounts.
    if has_parts {
        let k = widgets::play(&ctx, mounted, 0.0, 0.24, widgets::ease);
        let (mut cui, tf) = card_ui(ui, "parts", k, 8.0 * (1.0 - k), None);
        let hid = st.hidden.entry(project.id).or_default();
        let mut on = None;
        cui.with_visual_transform(tf, |ui| {
            on = parts_card(ui, &t, ws, &rows, printed, refs, parts_open, &mut st.parts_expanded, hid, &mut st.open_features, &st.previews, &project, light.as_ref());
        });
        if on != st.listed {
            st.listed = on;
            ctx.request_repaint();
        }
    }

    if ((app.editor.model.motion_open && can_move) || app.editor.model.assembly.shown()) && crate::assembly::show(app, ui, ws) {
        app.editor.model.motion_open = false;
    }
    for a in actions {
        match a {
            Action::UnitMenu(pos) => {
                let unit = app.editor.model.unit;
                let items = UNITS.iter().enumerate().map(|(i, u)| MenuItem::plain(format!("{} ({})", u.1, u.0)).checked(i == unit)).collect();
                app.open_custom_menu(ui.ctx(), "length-unit", items, pos, false);
            }
            Action::OpenCode => app.editor.tab = "code",
        }
    }
    if let Some(i) = app.take_pick("length-unit") {
        app.editor.model.unit = i;
    }
}

/// The agent's planned parts as labelled wire boxes (reference objects in gray).
fn draw_plan(ui: &Ui, t: &Theme, ws: Rect, cam: &crate::viewer::Camera, plan: &[&crate::agent_tools::Planned]) {
    let p = ui.painter_at(ws);
    let at = |v: Vec3| cam.project(v, ws.size()).map(|q| q + ws.min.to_vec2());
    for b in plan {
        let (c, h) = (Vec3::from(b.center), Vec3::from(b.size) / 2.0);
        let colour = if b.reference { t.muted } else { t.accent };
        let corner = |i: usize| c + h * vec3(if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 });
        // Faint faces first, then the twelve edges.
        for (a, b2, c2, d) in [(0, 1, 3, 2), (4, 5, 7, 6), (0, 1, 5, 4), (2, 3, 7, 6), (0, 2, 6, 4), (1, 3, 7, 5)] {
            if let (Some(a), Some(b2), Some(c2), Some(d)) = (at(corner(a)), at(corner(b2)), at(corner(c2)), at(corner(d))) {
                p.add(Shape::convex_polygon(vec![a, b2, c2, d], alpha(colour, 0.05), Stroke::NONE));
            }
        }
        for i in 0..8usize {
            for bit in [1, 2, 4] {
                if i & bit == 0
                    && let (Some(a), Some(b2)) = (at(corner(i)), at(corner(i | bit)))
                {
                    p.add(Shape::dashed_line(&[a, b2], Stroke::new(1.5, alpha(colour, 0.85)), 6.0, 4.0));
                }
            }
        }
        if let Some(top) = at(c + vec3(0.0, 0.0, h.z)) {
            let g = crate::widgets::galley(ui, b.label.clone(), sans(12.0, 550), colour);
            let r = Rect::from_center_size(top - vec2(0.0, 12.0), g.size() + vec2(12.0, 6.0));
            p.rect_filled(r, cr(6.0), alpha(t.raised, 0.9));
            p.galley(r.min + vec2(6.0, 3.0), g, colour);
        }
    }
}

pub fn bed3(p: &data::Project) -> (f32, f32, f32) {
    (p.canvas[0], p.canvas[1], p.canvas[2])
}

/// How far apart the exploded view pulls the parts, as a share of the
/// assembly's diagonal.
const EXPLODE: f32 = 0.27;

/// The exploded view, `k` of the way there (0 assembled, 1 exploded): each
/// printed part moves out from the middle of the assembly, along the line
/// from the middle to its own centre. References stay where they are.
fn explode_offsets(rows: &[PartRow], k: f32) -> Vec<(&'static str, Vec3)> {
    let printed: Vec<&PartRow> = rows.iter().filter(|r| !r.reference).collect();
    if printed.len() < 2 || k <= 0.0 {
        return vec![];
    }
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for r in &printed {
        lo = lo.min(r.lo);
        hi = hi.max(r.hi);
    }
    let center = (lo + hi) / 2.0;
    let diag = (hi - lo).length();
    printed
        .iter()
        .map(|r| {
            let c = (r.lo + r.hi) / 2.0;
            let d = c - center;
            // A part sitting in the middle goes up out of the others.
            let d = if d.length() < 1.0 { Vec3::Z } else { d.normalize() };
            (r.name, d * k * diag * EXPLODE)
        })
        .collect()
}

fn content_box(rows: &[PartRow], offsets: &[(&'static str, Vec3)], include: impl Fn(&PartRow) -> bool) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for r in rows.iter().filter(|r| include(r)) {
        let off = offsets.iter().find(|o| o.0 == r.name).map(|o| o.1).unwrap_or(Vec3::ZERO);
        lo = lo.min(r.lo + off);
        hi = hi.max(r.hi + off);
    }
    if lo.x > hi.x {
        return (vec3(-110.0, -110.0, 0.0), vec3(110.0, 110.0, 250.0));
    }
    (lo, hi)
}

/// `frameAll` for a box: centre it, distance from its bounding sphere (fov 32°, ×1.18).
pub fn frame_box(lo: Vec3, hi: Vec3, dir: Vec3) -> Camera {
    let mut cam = Camera::iso();
    let d = dir.normalize();
    cam.yaw = d.y.atan2(d.x);
    cam.pitch = d.z.clamp(-1.0, 1.0).asin().clamp(-1.55, 1.55);
    cam.target = (lo + hi) / 2.0;
    let radius = ((hi - lo).length() / 2.0).max(15.0);
    cam.dist = radius / 16f32.to_radians().sin() * 1.18;
    cam
}

/// A part's triangles for picking and measuring, each mapped to its face (a
/// B-rep face for real parts, a flat face of the mesh otherwise).
struct PickPart {
    name: &'static str,
    reference: bool,
    tris: Vec<[Vec3; 3]>,
    face: Vec<u32>,
}

fn pick_parts(kind: ModelKind) -> Vec<PickPart> {
    if let Some(b) = crate::real::get(kind) {
        return b.parts.iter().map(|p| PickPart { name: p.name, reference: p.reference, tris: p.tris.clone(), face: p.tri_face.clone() }).collect();
    }
    crate::models::build(kind)
        .into_iter()
        .map(|p| {
            let tris: Vec<[Vec3; 3]> = p.meshes.iter().flat_map(|(m, _)| m.tris.clone()).collect();
            // No B-rep faces: the flat faces of the mesh stand in for them.
            let face = measure::plane_groups(&tris);
            PickPart { name: p.name, reference: p.reference, tris, face }
        })
        .collect()
}

/// A ray's hit: the part and the face.
struct Hit {
    part: &'static str,
    face: Option<u32>,
}

/// A file's build state, for the status card over the view.
struct DocStatus {
    latest: Option<std::sync::Arc<crate::real::Build>>,
    building: Option<f64>,
    shown: bool,
    conflict: bool,
}

/// Closest hit of a ray with the shown parts' triangles (section-clipped).
fn pick(parts: &[PickPart], offsets: &[(&'static str, Vec3)], rotations: &[(&'static str, glam::Quat)], shown: impl Fn(&str) -> bool, clip: Option<(Vec3, f32)>, o: Vec3, d: Vec3) -> Option<Hit> {
    let mut best: Option<(f32, Hit)> = None;
    for pp in parts.iter().filter(|p| shown(p.name)) {
        let name = &pp.name;
        let off = offsets.iter().find(|x| x.0 == *name).map(|x| x.1).unwrap_or(Vec3::ZERO);
        let rot = rotations.iter().find(|x| x.0 == *name).map(|x| x.1).unwrap_or(glam::Quat::IDENTITY);
        for (ti, tri) in pp.tris.iter().enumerate() {
            let (a, b, c) = (rot * tri[0] + off, rot * tri[1] + off, rot * tri[2] + off);
            let e1 = b - a;
            let e2 = c - a;
            let p = d.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1e-9 {
                continue;
            }
            let inv = 1.0 / det;
            let s = o - a;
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
            // Reference parts are see-through: a click goes through them to the
            // printed parts, and picks a reference only where nothing else is.
            let rank = dist + if pp.reference { 1e9 } else { 0.0 };
            if dist <= 0.0 || best.as_ref().is_some_and(|b| b.0 <= rank) {
                continue;
            }
            let hit = o + d * dist;
            if let Some((n, k)) = clip {
                if hit.dot(n) > k {
                    continue;
                }
            }
            best = Some((rank, Hit { part: pp.name, face: pp.face.get(ti).copied() }));
        }
    }
    best.map(|(_, h)| h)
}

// ---------------------------------------------------------------- toolbar

#[derive(Clone, Copy, PartialEq)]
enum ToolKind {
    Measure,
    Section,
    Move,
}

fn toolbar(ui: &mut Ui, t: &Theme, ws: Rect, st: &mut ModelState, can_explode: bool, can_move: bool) {
    let top = ws.top() + 14.0;
    // Assembled or exploded, for designs of more than one part. The segmented
    // control's thumb slides over (and the parts glide) as it changes; with one
    // part it fades and shrinks away and the tools slide into its place.
    let ctx = ui.ctx().clone();
    let sid = ui.scope_id().with("layout-seg");
    let sk = widgets::tween(&ctx, sid, if can_explode { 1.0 } else { 0.0 }, 0.24, widgets::ease);
    let mut x0 = ws.left() + 14.0;
    if sk > 0.0 {
        let mut layout = st.layout;
        let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt("layout-seg-ui"));
        sui.multiply_opacity(sk);
        if !can_explode {
            sui.disable();
        }
        let seg = widgets::segmented_with(&mut sui, pos2(x0, top), Align2::LEFT_TOP, "layout", &[SegOpt::label("Assembled"), SegOpt::label("Exploded")], &mut layout, true, true);
        if layout != st.layout && can_explode {
            st.layout = layout;
        }
        x0 += (seg.width() + 8.0) * sk;
    }

    // Tools pill: 3px padding, 28px round tools, 3px gaps; None is the divider.
    let mut tools: Vec<Option<(ToolKind, &'static str, bool, &'static str)>> = vec![Some((ToolKind::Measure, icons::RULER, st.measuring, "Measure faces (M)"))];
    tools.push(Some((ToolKind::Section, icons::SCISSORS, st.section.is_some(), if st.section.is_some() { "Remove section" } else { "Section view" })));
    if can_move {
        tools.push(None);
        tools.push(Some((ToolKind::Move, icons::MOVE3D, st.motion_open, "Move joints")));
    }

    let pill_tools: Vec<Option<(&'static str, bool, &'static str)>> = tools.iter().map(|x| x.map(|(_, ic, on, tip)| (ic, on, tip))).collect();
    let (_, clicked) = tools_pill(ui, t, pos2(x0, top), &pill_tools, "tools");
    let Some(kind) = clicked.and_then(|i| tools[i]).map(|x| x.0) else { return };
    match kind {
        ToolKind::Measure => {
            st.measuring = !st.measuring;
            st.measured.clear();
            if st.measuring {
                st.motion_open = false;
            }
        }
        ToolKind::Section => {
            if st.section.is_some() {
                st.section = None;
            } else {
                st.motion_open = false;
                st.section = Some(Section::default());
            }
        }
        ToolKind::Move => {
            st.motion_open = !st.motion_open;
            if st.motion_open {
                st.measuring = false;
                st.section = None;
            }
        }
    }
}

/// The view's tools pill (`.tools`): round 28px tools on a raised, blurred
/// pill, 3px padding and gaps; `None` is a divider. Shared by the model and
/// simulation views. Returns the pill and the index of the tool clicked.
pub(crate) fn tools_pill(ui: &mut Ui, t: &Theme, at: Pos2, tools: &[Option<(&'static str, bool, &'static str)>], salt: &str) -> (Rect, Option<usize>) {
    let n_tools = tools.iter().filter(|x| x.is_some()).count();
    let w = 6.0 + n_tools as f32 * 28.0 + (tools.len() - n_tools) as f32 * 5.0 + (tools.len().max(1) - 1) as f32 * 3.0;
    let pill = Rect::from_min_size(at, vec2(w, 34.0));
    let p = ui.painter().clone();
    // `.tools { background: var(--raised); backdrop-filter: blur(12px); box-shadow: var(--shadow-sm) }`.
    widgets::shadows(&p, pill, cr(17.0), &t.shadow_sm());
    cover(ui, pill, salt);
    widgets::backdrop_blur(&p, pill, 17.0, 12.0);
    p.rect_filled(pill, cr(17.0), t.raised);
    let mut x = pill.left() + 3.0;
    let cy = pill.center().y;
    let mut clicked = None;
    for (i, tool) in tools.iter().enumerate() {
        let Some((ic, on, tip)) = *tool else {
            p.line_segment([pos2(x + 2.5, cy - 8.0), pos2(x + 2.5, cy + 8.0)], Stroke::new(1.0, t.line2));
            x += 5.0 + 3.0;
            continue;
        };
        let r = Rect::from_min_size(pos2(x, cy - 14.0), vec2(28.0, 28.0));
        let id = ui.scope_id().with((salt, "tool", i));
        let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
        // `.tool { transition: color 150ms, background-color 150ms, scale 160ms var(--ease) }`,
        // `:active { scale: .9 }`.
        let bg = if on { t.accent } else if resp.hovered() { t.bg2 } else { alpha(t.bg2, 0.0) };
        let bg = widgets::tween_color(ui.ctx(), id.with("bg"), bg, 0.15, widgets::css_ease);
        let fg = if on { t.on_accent } else if resp.hovered() { t.text } else { t.text2 };
        let fg = widgets::tween_color(ui.ctx(), id.with("fg"), fg, 0.15, widgets::css_ease);
        let press = anim(ui, id.with("press"), resp.is_pointer_button_down_on(), 0.16);
        widgets::scaled(ui, r.center(), 1.0 - 0.1 * press, |ui| {
            ui.painter().rect_filled(r, cr(14.0), bg);
            icons::paint(ui.painter(), ic, r.center(), 15.0, fg);
        });
        if resp.clicked() {
            clicked = Some(i);
        }
        x += 28.0 + 3.0;
    }
    (pill, clicked)
}

// ---------------------------------------------------------------- view cube

/// The orbiting cube at the top right (`ViewCube.svelte`): CSS 3D faces,
/// projected orthographically, labels drawn on each face.
enum Cube {
    Idle,
    Dragged,
    /// A face was clicked: glide to this camera.
    Turn(Camera),
}

fn view_cube(ui: &mut Ui, t: &Theme, ws: Rect, view: &mut viewer::View, (lo, hi): (Vec3, Vec3)) -> Cube {
    let widget = Rect::from_min_size(pos2(ws.right() - 14.0 - 118.0, ws.top() + 14.0), vec2(118.0, 108.0));
    let c = widget.center();
    let cam = view.cam;
    // Cube rotation: rotateX(-pitch) rotateY(-(yaw + 90°)), CSS axes (y down, z to the viewer).
    let rx = -cam.pitch;
    let ry = -(cam.yaw + std::f32::consts::FRAC_PI_2);
    let rot_x = |a: f32, v: Vec3| vec3(v.x, v.y * a.cos() - v.z * a.sin(), v.y * a.sin() + v.z * a.cos());
    let rot_y = |a: f32, v: Vec3| vec3(v.x * a.cos() + v.z * a.sin(), v.y, -v.x * a.sin() + v.z * a.cos());
    let d90 = std::f32::consts::FRAC_PI_2;
    // (label, face rotation axis and angle), in CSS child order.
    let faces: [(&str, char, f32); 6] = [("Front", 'y', 0.0), ("Right", 'y', d90), ("Back", 'y', 2.0 * d90), ("Left", 'y', -d90), ("Top", 'x', d90), ("Bottom", 'x', -d90)];
    let xf = |axis: char, a: f32, v: Vec3| {
        let v = if axis == 'y' { rot_y(a, v) } else { rot_x(a, v) };
        rot_x(rx, rot_y(ry, v))
    };
    let mut drawn: Vec<(f32, usize, [Vec3; 4])> = vec![];
    for (i, (_, axis, a)) in faces.iter().enumerate() {
        let corners = [vec3(-30.0, -30.0, 30.0), vec3(30.0, -30.0, 30.0), vec3(30.0, 30.0, 30.0), vec3(-30.0, 30.0, 30.0)].map(|v| xf(*axis, *a, v));
        let n = xf(*axis, *a, vec3(0.0, 0.0, 1.0));
        if n.z > 0.01 {
            let zc = corners.iter().map(|v| v.z).sum::<f32>() / 4.0;
            drawn.push((zc, i, corners));
        }
    }
    drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
    let to2 = |v: Vec3| pos2(c.x + v.x, c.y + v.y);
    let p = ui.painter().clone();
    // drop-shadow(0 4px 5px rgb(0 0 0 / .1)) of the silhouette, approximated by grown copies.
    for (_, _, corners) in &drawn {
        let pts: Vec<Pos2> = corners.iter().map(|v| to2(*v) + vec2(0.0, 4.0)).collect();
        let cc = pts.iter().fold(vec2(0.0, 0.0), |s, q| s + q.to_vec2()) / 4.0;
        for k in 0..3 {
            let grow = 1.0 + (k as f32 * 2.0) / 30.0;
            let ps: Vec<Pos2> = pts.iter().map(|q| (cc + (q.to_vec2() - cc) * grow).to_pos2()).collect();
            p.add(Shape::convex_polygon(ps, Color32::from_black_alpha(8), Stroke::NONE));
        }
    }
    let id = ui.scope_id().with("viewcube");
    let resp = ui.interact(Rect::from_center_size(c, vec2(100.0, 100.0)), id, Sense::click_and_drag());
    let mut hovered_face = None;
    if let Some(pp) = resp.hover_pos() {
        for (_, i, corners) in drawn.iter().rev() {
            let pts: Vec<Pos2> = corners.iter().map(|v| to2(*v)).collect();
            if point_in_quad(pp, &pts) {
                hovered_face = Some(*i);
                break;
            }
        }
    }
    // `.face { cursor: grab }`, `:active` grabbing; around the faces the canvas
    // shows through, which is grab too.
    if resp.hovered() || resp.dragged() {
        let held = resp.dragged() || resp.is_pointer_button_down_on();
        ui.ctx().set_cursor_icon(if held { CursorIcon::Grabbing } else { CursorIcon::Grab });
    }
    if let Some(i) = hovered_face {
        resp.clone().on_hover_text(format!("{} view · Drag to orbit", faces[i].0));
    }
    let border = mix(t.surface, 0.79, t.text);
    let font = sans(12.0, 650);
    let atlas = ui.ctx().fonts(|f| f.font_image_resolution());
    let dir = vec2(145f32.to_radians().sin(), -(145f32.to_radians().cos()));
    let local = [vec2(-30.0, -30.0), vec2(30.0, -30.0), vec2(30.0, 30.0), vec2(-30.0, 30.0)];
    for (_, i, corners) in &drawn {
        let label = faces[*i].0;
        let pts: Vec<Pos2> = corners.iter().map(|v| to2(*v)).collect();
        // `.face { transition: background 120ms }` (CSS `ease`). Only the colour
        // interpolates: the gradient image goes at once, so a face's hover colour
        // fades in from transparent over what is behind it, and on leave the
        // gradient is back on top at once. The Top face is a plain colour, so it
        // eases both ways. The label colour switches at once.
        let lit = hovered_face == Some(*i);
        let hv = widgets::anim_with(ui, id.with(("face", *i)), lit, 0.12, widgets::css_ease);
        // linear-gradient(145deg, a, b) per face; Top is plain surface.
        let (ga, gb) = match i {
            4 => (t.surface, t.surface),
            1 | 3 | 5 => (t.bg2, t.bg3),
            _ => (t.surface, t.bg2),
        };
        let hover_c = mix(t.surface, 0.8, hex(0x609aff));
        let mut mesh = egui::Mesh::default();
        for (k, q) in pts.iter().enumerate() {
            let tt = (local[k].dot(dir) / (30.0 * (dir.x.abs() + dir.y.abs())) * 0.5 + 0.5).clamp(0.0, 1.0);
            let c = if *i == 4 {
                lerp_color(t.surface, hover_c, hv)
            } else if lit {
                hover_c.gamma_multiply(hv)
            } else {
                lerp_color(ga, gb, tt)
            };
            mesh.colored_vertex(*q, c);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(mesh);
        let mut outline = pts.clone();
        outline.push(pts[0]);
        p.add(Shape::line(outline, Stroke::new(1.0, border)));
        // The label, mapped onto the face's plane.
        let fg = if lit { t.text } else { t.text2 };
        let g = widgets::galley_ls(ui, label, font.clone(), fg, -0.01);
        let o = to2(corners[0]);
        let ex = (to2(corners[1]) - o) / 60.0;
        let ey = (to2(corners[3]) - o) / 60.0;
        let gs = g.size();
        let start = vec2(30.0 - gs.x / 2.0, 30.0 - gs.y / 2.0);
        let mut tm = egui::Mesh::default();
        for row in &g.rows {
            let base = tm.vertices.len() as u32;
            for v in &row.visuals.mesh.vertices {
                let lp = start + row.pos.to_vec2() + v.pos.to_vec2();
                let sp = o + ex * lp.x + ey * lp.y;
                tm.vertices.push(egui::epaint::Vertex { pos: sp, uv: pos2(v.uv.x / atlas[0] as f32, v.uv.y / atlas[1] as f32), color: fg });
            }
            for ix in &row.visuals.mesh.indices {
                tm.indices.push(base + ix);
            }
        }
        p.add(tm);
    }
    // Drag orbits (0.018 rad/px); a click turns to the face.
    if resp.dragged() {
        view.stop_tween();
        let d = resp.drag_delta();
        view.cam.yaw -= d.x * 0.018;
        view.cam.pitch = (view.cam.pitch + d.y * 0.018).clamp(-1.55, 1.55);
        return Cube::Dragged;
    }
    if resp.clicked() {
        if let Some(i) = hovered_face {
            let dir = match faces[i].0 {
                "Front" => vec3(0.0, -1.0, 0.0),
                "Back" => vec3(0.0, 1.0, 0.0),
                "Left" => vec3(-1.0, 0.0, 0.0),
                "Right" => vec3(1.0, 0.0, 0.0),
                "Top" => vec3(0.0, -0.001, 1.0),
                _ => vec3(0.0, -0.001, -1.0),
            };
            return Cube::Turn(frame_box(lo, hi, dir));
        }
    }
    Cube::Idle
}

fn point_in_quad(p: Pos2, q: &[Pos2]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..q.len() {
        let a = q[i];
        let b = q[(i + 1) % q.len()];
        let cross = (b - a).x * (p - a).y - (b - a).y * (p - a).x;
        if cross.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------- measure

/// A card or tool over the view takes the pointer, as one over the canvas does
/// in the DOM: its padding shows the default cursor rather than the view's grab.
/// It senses drags so egui's hit test picks it over the view (a click-only
/// widget on top of a drag widget leaves both hovered).
fn cover(ui: &Ui, r: Rect, salt: &str) {
    let _ = ui.interact(r, ui.scope_id().with(("cover", salt)), Sense::click_and_drag());
}

fn done_pill(ui: &mut Ui, t: &Theme, right: f32, cy: f32, label: &str, salt: &str) -> bool {
    let g = galley(ui, label, sans(12.5, 600), t.on_accent);
    let r = Rect::from_min_size(pos2(right - g.size().x - 28.0, cy - 15.0), vec2(g.size().x + 28.0, 30.0));
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = widgets::hover_css(ui, &resp);
    ui.painter().rect_filled(r, cr(15.0), lerp_color(t.accent, t.accent_hover, h));
    put(ui.painter(), r.center(), Align2::CENTER_CENTER, g);
    resp.clicked()
}

/// The section card centred over the view at `top`, flying in from 5px up and
/// back out (`fly` 180ms cubicOut) with the state it had. `last` keeps that
/// state for the outro; `(lo, hi)` is what the cut spans. Shared by the model
/// and simulation views.
pub(crate) fn section_overlay(ui: &mut Ui, t: &Theme, ws: Rect, top: f32, section: &mut Option<Section>, last: &mut Option<Section>, (lo, hi): (Vec3, Vec3)) {
    if let Some(s) = section.as_mut() {
        if s.at.is_nan() && lo.is_finite() && hi.is_finite() {
            s.at = ((lo[s.axis] + hi[s.axis]) / 2.0 * 100.0).round() / 100.0;
        }
        *last = Some(*s);
    }
    let ctx = ui.ctx().clone();
    let k = widgets::transition(&ctx, ui.scope_id().with("section"), section.is_some(), 0.18, widgets::cubic_out);
    let (Some(k), Some(was)) = (k, *last) else { return };
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt("section"));
    cui.multiply_opacity(k);
    let tf = egui::emath::TSTransform::from_translation(vec2(0.0, -5.0 * (1.0 - k)));
    let span = (lo[was.axis], hi[was.axis]);
    if section.is_some() {
        cui.with_visual_transform(tf, |ui| section_card(ui, t, ws, top, section, span));
    } else {
        // Flying out: the card as it was, its controls inert.
        let mut gone = Some(was);
        cui.with_visual_transform(tf, |ui| section_card(ui, t, ws, top, &mut gone, span));
    }
}

/// Where a section cuts: the plane's normal and offset (what is past it is cut away).
pub(crate) fn section_clip(s: Section) -> Option<(Vec3, f32)> {
    if s.at.is_nan() {
        return None;
    }
    let mut n = Vec3::ZERO;
    n[s.axis] = 1.0;
    Some(if s.flip { (-n, -s.at) } else { (n, s.at) })
}

fn section_card(ui: &mut Ui, t: &Theme, ws: Rect, top: f32, section: &mut Option<Section>, (lo, hi): (f32, f32)) {
    let Some(mut s) = *section else { return };
    let at_text = format!("{} mm", mm(s.at));
    let at_w = widgets::text_width(ui, &at_text, mono(11.5, 500));
    let seg_w = 3.0 * 26.0 + 8.0;
    let w = 4.0 + seg_w + 8.0 + 150.0 + 8.0 + at_w + 8.0 + 28.0 + 8.0 + 28.0 + 6.0;
    let r = Rect::from_min_size(pos2(ws.center().x - w / 2.0, top), vec2(w, 44.0));
    let p = ui.painter().clone();
    // `.section-card`: backdrop-filter blur(14px).
    widgets::card_blur(&p, r, 22.0, t.raised, Some(t.line), &t.shadow(), 14.0);
    cover(ui, r, "section");
    let cy = r.center().y;
    // X / Y / Z: a small segmented with 26px square options.
    let seg = Rect::from_min_size(pos2(r.left() + 5.0, cy - 17.0), vec2(seg_w, 34.0));
    p.rect(seg, cr(17.0), t.bg2, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let tx = widgets::tween(ui.ctx(), ui.scope_id().with("sec-axis"), s.axis as f32, 0.32, widgets::ease);
    let thumb = Rect::from_min_size(pos2(seg.left() + 4.0 + tx * 26.0, seg.top() + 4.0), vec2(26.0, 26.0));
    widgets::shadows(&p, thumb, cr(13.0), &t.shadow_sm());
    p.rect(thumb, cr(13.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    for (i, l) in ["X", "Y", "Z"].iter().enumerate() {
        let br = Rect::from_min_size(pos2(seg.left() + 4.0 + i as f32 * 26.0, seg.top() + 4.0), vec2(26.0, 26.0));
        let resp = ui.interact(br, ui.scope_id().with(("sec-ax", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let on = i == s.axis;
        let fg = if on || resp.hovered() { t.text } else { mix(t.text2, 0.5, t.muted) };
        widgets::text(ui, &p, br.center(), Align2::CENTER_CENTER, l, sans(12.5, 560), fg);
        if resp.clicked() && !on {
            s.axis = i;
            s.at = f32::NAN;
        }
    }
    // Slider.
    let sl = Rect::from_min_size(pos2(seg.right() + 8.0, cy - 10.0), vec2(150.0, 20.0));
    // A range input keeps the UA's default cursor.
    let resp = ui.interact(sl, ui.scope_id().with("sec-slider"), Sense::click_and_drag());
    if let (Some(pos), true) = (resp.interact_pointer_pos(), resp.dragged() || resp.clicked()) {
        let k = ((pos.x - sl.left() - 8.0) / (sl.width() - 16.0)).clamp(0.0, 1.0);
        let step = 0.05f32.max((hi - lo) / 400.0);
        s.at = ((lo + k * (hi - lo)) / step).round() * step;
    }
    let k = if hi > lo && !s.at.is_nan() { ((s.at - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.5 };
    let track = Rect::from_min_max(pos2(sl.left() + 2.0, cy - 2.0), pos2(sl.right() - 2.0, cy + 2.0));
    p.rect_filled(track, cr(2.0), t.bg3);
    let kx = sl.left() + 8.0 + k * (sl.width() - 16.0);
    p.rect_filled(Rect::from_min_max(track.min, pos2(kx, track.max.y)), cr(2.0), t.accent);
    p.circle(pos2(kx, cy), 8.0, t.accent, Stroke::new(2.0, t.surface));
    widgets::text(ui, &p, pos2(sl.right() + 8.0, cy), Align2::LEFT_CENTER, &at_text, mono(11.5, 500), t.muted);
    // Flip and remove.
    let fx = sl.right() + 8.0 + at_w + 8.0 + 14.0;
    for (i, (ic, tip)) in [(icons::FLIP_VERTICAL2, "Keep the other side"), (icons::X, "Remove section")].iter().enumerate() {
        let c = pos2(fx + i as f32 * 36.0, cy);
        let br = Rect::from_center_size(c, vec2(28.0, 28.0));
        let resp = ui.interact(br, ui.scope_id().with(("sec-btn", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(*tip);
        let h = widgets::hover_css(ui, &resp);
        p.rect_filled(br, cr(14.0), alpha(t.bg2, h));
        let fg = lerp_color(t.text2, t.text, h);
        if i == 0 {
            // `.section-card .tool svg { transition: rotate 220ms var(--ease) }`.
            let rot = widgets::tween(ui.ctx(), ui.scope_id().with("flip-rot"), if s.flip { 1.0 } else { 0.0 }, 0.22, widgets::ease);
            icons::paint_rotated(&p, *ic, c, 14.0, fg, rot * std::f32::consts::PI);
        } else {
            icons::paint(&p, *ic, c, 14.0, fg);
        }
        if resp.clicked() {
            if i == 0 {
                s.flip = !s.flip;
            } else {
                *section = None;
                return;
            }
        }
    }
    *section = Some(s);
}

// ---------------------------------------------------------------- parts

/// The gap holding the rule between the printed parts and the references.
const SEP: f32 = 9.0;

/// "phone mount" → "Phone mount".
fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn parts_card(
    ui: &mut Ui,
    t: &Theme,
    ws: Rect,
    rows: &[PartRow],
    printed: usize,
    refs: usize,
    open: bool,
    expanded: &mut Option<bool>,
    hidden: &mut HashSet<&'static str>,
    open_features: &mut HashSet<(u32, &'static str)>,
    previews: &HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>,
    project: &data::Project,
    lit: Option<&Target>,
) -> Option<Target> {
    let mut on = None;
    let id = ui.scope_id().with("parts");
    // `.parts`: width 240ms, padding and radius 200ms (`--ease`); the list's
    // height 240ms `--ease` and opacity 160ms ease-out opening, 220ms and 100ms
    // closing; the chevron 220ms.
    let k = anim(ui, id.with("open"), open, 0.24);
    let kp = anim(ui, id.with("pad"), open, 0.2);
    let kh = widgets::tween(ui.ctx(), id.with("list-h"), if open { 1.0 } else { 0.0 }, if open { 0.24 } else { 0.22 }, widgets::ease);
    let ko = widgets::tween(ui.ctx(), id.with("list-op"), if open { 1.0 } else { 0.0 }, if open { 0.16 } else { 0.1 }, widgets::ease_out);
    let kc = anim(ui, id.with("chev"), open, 0.22);
    let head_text = format!("{} Part{}{}", printed, if printed == 1 { "" } else { "s" }, if refs > 0 { format!(" · {refs} Reference{}", if refs == 1 { "" } else { "s" }) } else { String::new() });
    let head_font = sans(12.5, 600);
    let head_w = 8.0 + 13.0 + 6.0 + widgets::text_width(ui, &head_text, head_font.clone()) + 6.0 + 14.0 + 8.0;
    let with_features = rows.iter().any(|r| !r.features.is_empty());
    // Printed parts on top; the references under a rule.
    let rows: Vec<&PartRow> = rows.iter().filter(|r| !r.reference).chain(rows.iter().filter(|r| r.reference)).collect();
    let split = rows.iter().position(|r| r.reference).filter(|&i| i > 0);

    // Rows are 49px, plus any open feature lists; each list slides open and
    // shut (`ul.features { transition:slide 180ms cubicOut }`).
    let feat_k: Vec<Option<f32>> = rows
        .iter()
        .map(|r| widgets::transition_local(ui.ctx(), id.with(("feats", project.id, r.name)), open_features.contains(&(project.id, r.name)), 0.18, widgets::cubic_out))
        .collect();
    let mut list_h = if split.is_some() { SEP } else { 0.0 };
    for (r, fk) in rows.iter().zip(&feat_k) {
        list_h += 49.0;
        if let Some(fk) = fk {
            list_h += (r.features.len() as f32 * 26.0 + 4.0) * fk;
        }
    }
    let full_h = list_h;
    let list_h = list_h.min(ws.height() * 0.5 - 46.0).max(0.0);
    let open_w = 264f32.min(ws.width() - 28.0);
    let folded_w = (head_w + 6.0).min(if ws.width() < 720.0 { 122.0 } else { f32::MAX });
    let w = folded_w + (open_w - folded_w) * k;
    let pad = 3.0 + 5.0 * kp;
    let h = pad * 2.0 + 30.0 + list_h * kh;
    let r = Rect::from_min_size(pos2(ws.left() + 14.0, ws.bottom() - 14.0 - h), vec2(w, h));
    let radius = 24.0 - 6.0 * kp;
    let p = ui.painter().clone();
    // `.parts`: backdrop-filter blur(12px).
    widgets::card_blur(&p, r, radius, t.raised, Some(t.line), &t.shadow(), 12.0);
    cover(ui, r, "parts");

    // Head.
    let head = Rect::from_min_size(r.min + vec2(pad, pad), vec2(w - pad * 2.0, 30.0));
    let resp = ui.interact(head, id.with("head"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hv = widgets::hover_css(ui, &resp);
    if hv > 0.0 {
        p.rect_filled(head, cr(10.0 + 5.0 * (1.0 - kp)), alpha(t.accent_bg, hv));
    }
    icons::paint(&p, icons::LAYERS, pos2(head.left() + 8.0 + 6.5, head.center().y), 13.0, t.text);
    let g = galley_elide(ui, &head_text, head_font, t.text, head.width() - 8.0 - 13.0 - 6.0 - 28.0);
    put(&p, pos2(head.left() + 8.0 + 13.0 + 6.0, head.center().y), Align2::LEFT_CENTER, g);
    icons::paint_rotated(&p, icons::CHEVRON_RIGHT, pos2(head.right() - 8.0 - 7.0, head.center().y), 14.0, t.muted, kc * std::f32::consts::FRAC_PI_2);
    if resp.clicked() {
        *expanded = Some(!open);
    }
    if kh <= 0.0 && ko <= 0.0 {
        return None;
    }

    // The list scrolls past half the workspace's height.
    let list = Rect::from_min_size(pos2(r.left() + pad, head.bottom()), vec2(open_w - pad * 2.0, list_h));
    let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("parts-list"));
    lui.set_clip_rect(list.intersect(r).intersect(ui.clip_rect()));
    lui.set_opacity(ko);
    let scroll_id = id.with("scroll");
    let mut scroll: f32 = ui.ctx().data(|d| d.get_temp(scroll_id)).unwrap_or(0.0);
    if lui.rect_contains_pointer(list) {
        scroll -= ui.input(|i| i.smooth_scroll_delta.y);
    }
    scroll = scroll.clamp(0.0, (full_h - list_h).max(0.0));
    ui.ctx().data_mut(|d| d.insert_temp(scroll_id, scroll));
    let lp = lui.painter().clone();
    let mut y = list.top() - scroll;
    let key_theme = u32::from_be_bytes(project.theme.to_array());
    for (n, (row, fk)) in rows.iter().zip(&feat_k).enumerate() {
        if split == Some(n) {
            lp.hline(list.left() + 8.0..=list.right() - 8.0, y + SEP / 2.0, Stroke::new(1.0, t.line2));
            y += SEP;
        }
        let rr = Rect::from_min_size(pos2(list.left(), y), vec2(list.width(), 49.0));
        let off = hidden.contains(row.name);
        let feats = &row.features;
        let resp = lui.interact(rr, id.with(("row", row.name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if off { "Show part" } else { "Hide part" });
        // `.part { transition: background 0.15s, opacity 0.2s }`.
        if resp.hovered() && !off {
            on = Some(Target { part: row.name, feature: None });
        }
        // (Its row shows too when it is what the pointer is on in the view.)
        let mine = lit.is_some_and(|l| l.part == row.name && (l.feature.is_none() || !open_features.contains(&(project.id, row.name))));
        let hv = widgets::anim_with(&lui, resp.id.with("bg"), resp.hovered() || mine, 0.15, widgets::css_ease);
        if hv > 0.0 {
            lp.rect_filled(rr.shrink2(vec2(0.0, 1.5)), cr(14.0), alpha(t.accent_bg, hv));
        }
        let fade = 1.0 - 0.55 * widgets::anim_with(&lui, id.with(("off", row.name)), off, 0.2, widgets::css_ease);
        // Preview 34×32.
        let pr = Rect::from_min_size(pos2(rr.left() + 6.0, rr.center().y - 16.0), vec2(34.0, 32.0));
        if let Some((tex, size)) = previews.get(&(project.model, key_theme, row.name)) {
            let s = (pr.width() / size.x).min(pr.height() / size.y);
            lp.image(*tex, Rect::from_center_size(pr.center(), *size * s), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(fade));
        }
        let tx = pr.right() + 12.0;
        let right_pad = if with_features { 40.0 } else { 12.0 };
        let eye_c = pos2(rr.right() - right_pad - 6.5, rr.center().y);
        let text_w = eye_c.x - 6.5 - 12.0 - tx;
        // Name, clipped like the old nowrap overflow.
        let tp = lp.with_clip_rect(Rect::from_min_max(pos2(tx, rr.top()), pos2(tx + text_w, rr.bottom())).intersect(lp.clip_rect()));
        let ny = rr.center().y - 8.5;
        let g = galley(&lui, &row.label, sans(13.0, 600), alpha(t.text, fade));
        put(&tp, pos2(tx, ny), Align2::LEFT_CENTER, g);
        let dims = format!("{} mm", row.dims.iter().map(|v| fmt(*v)).collect::<Vec<_>>().join(" × "));
        // Dimensions overflow visibly (only the name clips).
        let g = galley(&lui, dims, mono(11.0, 400), alpha(t.muted, fade));
        put(&lp, pos2(tx, rr.center().y + 9.0), Align2::LEFT_CENTER, g);
        icons::paint(&lp, if off { icons::EYE_OFF } else { icons::EYE }, eye_c, 13.0, alpha(t.muted, fade));
        // Features chevron.
        let mut chev_clicked = false;
        if !feats.is_empty() {
            let cr_ = Rect::from_center_size(pos2(rr.right() - 9.0 - 11.0, rr.center().y), vec2(22.0, 22.0));
            let cresp = lui.interact(cr_, id.with(("fchev", row.name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let ch = widgets::hover_css(&lui, &cresp);
            if ch > 0.0 {
                lp.rect_filled(cr_, cr(7.0), alpha(t.bg2, ch));
            }
            let is_open = open_features.contains(&(project.id, row.name));
            let rot = anim(&lui, id.with(("frot", row.name)), is_open, 0.2);
            icons::paint_rotated(&lp, icons::CHEVRON_RIGHT, cr_.center(), 13.0, lerp_color(t.muted, t.text, ch), rot * std::f32::consts::FRAC_PI_2);
            if cresp.clicked() {
                chev_clicked = true;
                if is_open {
                    open_features.remove(&(project.id, row.name));
                } else {
                    open_features.insert((project.id, row.name));
                }
            }
        }
        if resp.clicked() && !chev_clicked {
            if off {
                hidden.remove(row.name);
            } else {
                hidden.insert(row.name);
            }
        }
        y += 49.0;
        if let Some(fk) = *fk {
            let full = feats.len() as f32 * 26.0 + 4.0;
            // Clipped to the part slid open, fading in with it (`slide`).
            let clip = Rect::from_min_max(pos2(list.left(), y), pos2(list.right(), y + full * fk)).intersect(lp.clip_rect());
            let mut fp = lp.with_clip_rect(clip);
            fp.multiply_opacity(widgets::slide_opacity(fk));
            fp.line_segment([pos2(list.left() + 40.0, y + 2.0), pos2(list.left() + 40.0, y + feats.len() as f32 * 26.0 - 2.0)], Stroke::new(1.0, t.line2));
            let mut fy = y;
            for (i, f) in feats.iter().enumerate() {
                let fr = Rect::from_min_size(pos2(list.left() + 52.0, fy), vec2(list.width() - 52.0, 26.0));
                let fresp = lui.interact(fr.intersect(clip), id.with(("feat", row.name, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if fresp.hovered() && !off {
                    on = Some(Target { part: row.name, feature: Some(f.clone()) });
                }
                let mine = lit.is_some_and(|l| l.part == row.name && l.feature.as_deref() == Some(f));
                let fh = widgets::anim_with(&lui, fresp.id.with("bg"), fresp.hovered() || mine, 0.15, widgets::css_ease);
                if fh > 0.0 {
                    fp.rect_filled(fr, cr(9.0), alpha(t.accent_bg, fh));
                }
                widgets::text(&lui, &fp, pos2(fr.left() + 6.0 + 14.0, fr.center().y), Align2::RIGHT_CENTER, &(i + 1).to_string(), mono(10.5, 500), t.muted);
                let g = galley_elide(&lui, &f.replace('_', " "), sans(12.0, 560), lerp_color(t.text2, t.text, fh), fr.width() - 40.0);
                put(&fp, pos2(fr.left() + 6.0 + 14.0 + 8.0, fr.center().y), Align2::LEFT_CENTER, g);
                fy += 26.0;
            }
            y += full * fk;
        }
    }
    on
}

// ---------------------------------------------------------------- real files

/// Thousands separators for areas and volumes.
fn thousands(v: f64, dec: usize) -> String {
    let s = format!("{:.*}", dec, v.abs());
    let (int, frac) = s.split_once('.').map(|(a, b)| (a.to_string(), format!(".{b}"))).unwrap_or((s.clone(), String::new()));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out}{frac}", if v < 0.0 { "-" } else { "" })
}

/// A direction as an axis when it is one (`+Z`), else its components.
fn direction(n: Vec3) -> String {
    for (i, a) in ["X", "Y", "Z"].iter().enumerate() {
        if n[i].abs() > 0.9999 {
            return format!("{}{a}", if n[i] > 0.0 { "+" } else { "-" });
        }
    }
    format!("({:.2}, {:.2}, {:.2})", n.x, n.y, n.z)
}

/// The build state of a file over the view: building, a first build with errors, or the
/// file changed under unsaved edits. Errors with a good build on screen say nothing here: the
/// Code tab has them. Returns its height.
fn status_card(ui: &mut Ui, t: &Theme, ws: Rect, top: f32, ds: &DocStatus, actions: &mut Vec<Action>) -> Option<f32> {
    let now = ui.input(|i| i.time);
    let errors = if ds.shown { 0 } else { ds.latest.as_ref().map(|b| b.errors).unwrap_or(0) };
    let building = ds.building.filter(|at| now - at > 0.25);
    if let Some(at) = ds.building {
        if now - at <= 0.25 {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(0.26 - (now - at)));
        }
    }
    if errors == 0 && building.is_none() && !ds.conflict {
        return None;
    }
    let (icon, color, title, detail) = if errors > 0 {
        let b = ds.latest.as_ref().unwrap();
        let first = b.diags.iter().find(|d| d.error).map(|d| match d.file {
            Some(k) => format!("{}:{}: {}", b.files[k].0, d.line, d.message),
            None => format!("line {}: {}", d.line, d.message),
        }).unwrap_or_default();
        let title = format!("{errors} error{} · what failed is missing", if errors == 1 { "" } else { "s" });
        (icons::TRIANGLE_ALERT, t.bad, title, first)
    } else if ds.conflict {
        (icons::CIRCLE_ALERT, t.warn, "File changed on disk".to_string(), "Your unsaved edits are kept; revert in the Code tab to take the file.".to_string())
    } else {
        (icons::LOADER_CIRCLE, t.muted, "Building…".to_string(), String::new())
    };
    let w = 420f32.min(ws.width() - 28.0);
    let h = if detail.is_empty() { 40.0 } else { 54.0 };
    let r = Rect::from_min_size(pos2(ws.center().x - w / 2.0, top), vec2(w, h));
    let p = ui.painter().clone();
    widgets::card_blur(&p, r, 14.0, t.raised, Some(t.line), &t.shadow(), 14.0);
    cover(ui, r, "build-status");
    let ic = pos2(r.left() + 14.0 + 8.0, r.top() + 20.0);
    if errors == 0 && !ds.conflict {
        icons::paint_rotated(&p, icon, ic, 15.0, color, (now as f32 * 5.0) % std::f32::consts::TAU);
        ui.ctx().request_repaint();
    } else {
        icons::paint(&p, icon, ic, 15.0, color);
    }
    let text_w = w - 14.0 - 26.0 - 84.0;
    let g = galley_elide(ui, &title, sans(12.5, 650), t.text, text_w);
    put(&p, pos2(r.left() + 14.0 + 24.0, r.top() + 20.0), Align2::LEFT_CENTER, g);
    if !detail.is_empty() {
        let g = galley_elide(ui, &detail, mono(11.0, 400), t.muted, w - 14.0 - 24.0 - 14.0);
        put(&p, pos2(r.left() + 14.0 + 24.0, r.top() + 38.0), Align2::LEFT_CENTER, g);
    }
    if errors > 0 || ds.conflict {
        if done_pill(ui, t, r.right() - 6.0, r.top() + 20.0, "Code", "status-code") {
            actions.push(Action::OpenCode);
        }
    }
    Some(h)
}

/// The picked face: its Ploceus name, what made it, its surface and area.
fn face_card(ui: &mut Ui, t: &Theme, ws: Rect, top: f32, part: &crate::real::Part, face: u32, selected: &mut Option<(u32, &'static str, u32)>) -> f32 {
    let Some(f) = part.faces.get(face as usize) else { return 0.0 };
    let name = part.face_name(face);
    let feat = part.feature(&f.feature);
    let summary = feat.map(|x| if x.status.is_empty() { x.summary.clone() } else { format!("{} ({})", x.summary, x.status) }).unwrap_or_default();
    let mut facts = vec![];
    let kind = f.surface[..1].to_uppercase() + &f.surface[1..];
    match (f.plane, f.radius) {
        (Some((_, n)), _) => facts.push(format!("{kind} · normal {}", direction(n))),
        (None, Some(r)) => facts.push(format!("{kind} · r {} mm", mm(r as f32))),
        _ => facts.push(kind),
    }
    facts.push(format!("{} mm²", thousands(f.area, if f.area >= 100.0 { 1 } else { 2 })));
    if f.instance > 0 {
        let n = part.faces.iter().filter(|g| g.feature == f.feature && g.role == f.role).map(|g| g.instance).max().unwrap_or(f.instance);
        facts.push(format!("instance {} of {n}", f.instance));
    }
    if !f.merged.is_empty() {
        facts.push(format!("also {}", f.merged.join(", ")));
    }
    let facts = facts.join(" · ");
    let w = 520f32.min(ws.width() - 28.0);
    let summary_g = (!summary.is_empty()).then(|| widgets::galley_lh(ui, &summary, mono(11.5, 400), t.text2, w - 28.0, 17.0, 2));
    let h = 58.0 + summary_g.as_ref().map_or(0.0, |g| g.size().y + 4.0);
    let r = Rect::from_min_size(pos2(ws.center().x - w / 2.0, top), vec2(w, h));
    let p = ui.painter().clone();
    widgets::card_blur(&p, r, 14.0, t.raised, Some(t.line), &t.shadow(), 14.0);
    cover(ui, r, "face-card");
    let x = r.left() + 14.0;
    let cy = r.top() + 20.0;
    p.circle_filled(pos2(x + 4.0, cy), 4.0, PICK);
    let g = galley_elide(ui, &name, mono(13.0, 650), t.text, w - 14.0 - 16.0 - 76.0);
    put(&p, pos2(x + 16.0, cy), Align2::LEFT_CENTER, g);
    // Copy the name (what an edit would write) and close.
    for (i, (ic, tip)) in [(icons::COPY, "Copy the face's name"), (icons::X, "Clear (Esc)")].iter().enumerate() {
        let c = pos2(r.right() - 22.0 - (1 - i) as f32 * 32.0, cy);
        let br = Rect::from_center_size(c, vec2(28.0, 28.0));
        let resp = ui.interact(br, ui.scope_id().with(("face-btn", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(*tip);
        let hv = widgets::hover_css(ui, &resp);
        p.rect_filled(br, cr(14.0), alpha(t.bg2, hv));
        icons::paint(&p, *ic, c, 14.0, lerp_color(t.text2, t.text, hv));
        if resp.clicked() {
            if i == 0 {
                ui.ctx().copy_text(name.clone());
            } else {
                *selected = None;
            }
        }
    }
    let mut y = r.top() + 33.0;
    if let Some(g) = summary_g {
        let gh = g.size().y;
        put(&p, pos2(x, y), Align2::LEFT_TOP, g);
        y += gh + 4.0;
    }
    let g = galley_elide(ui, &facts, sans(12.0, 500), t.muted, w - 28.0);
    put(&p, pos2(x, y + 8.0), Align2::LEFT_CENTER, g);
    h
}

