//! The Model tab (`ModelView.svelte` + `ViewCube.svelte`): the 3D viewport with
//! its floating toolbar, view cube, parts list, build strip, and the measure,
//! push/pull and section tools. For a design opened from a `.weave` file,
//! clicking a face selects it and names it as the language does
//! (`part.feature.role`), and measuring between two faces gives their gap.

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{Vec3, vec3};

use crate::app::App;
use crate::data::{self, ModelKind};
use crate::icons;
use crate::params;
use crate::theme::{Theme, alpha, hex, mix, mono, sans};
use crate::viewer::{self, Camera, RenderOpts};
use crate::widgets::{self, MenuItem, SegOpt, anim, cr, galley, galley_elide, lerp_color, put, theme};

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

/// What the last build changed shows in this colour.
const CHANGE: Color32 = hex(0xf59e0b);
/// The measure tool's orange.
const ORANGE: Color32 = hex(0xf0802e);
/// A picked face of a real part.
const PICK: Color32 = hex(0x3b82f6);

#[derive(Default)]
pub struct ModelState {
    /// 0 assembled, 1 print layout
    pub layout: usize,
    pub measuring: bool,
    pub pushing: bool,
    pub section: Option<Section>,
    pub params_open: bool,
    pub motion_open: bool,
    pub show_changes: bool,
    pub params: params::ParamsState,
    pub assembly: crate::assembly::AssemblyState,
    /// The parts card: None follows the default (open unless a tool is busy).
    parts_expanded: Option<bool>,
    hidden: HashMap<u32, HashSet<&'static str>>,
    open_features: HashSet<(u32, &'static str)>,
    marks: Vec<Vec3>,
    /// The face each mark is on (real parts): part and B-rep face.
    mark_faces: Vec<Option<(&'static str, u32)>>,
    /// The picked face (project, part, face) and the one under the pointer.
    selected: Option<(u32, &'static str, u32)>,
    hovered: Option<(&'static str, u32)>,
    /// Designs framed with their parts in view (a file's first build refits).
    pub(crate) framed_parts: HashSet<u32>,
    unit: usize,
    build_open: bool,
    /// Viewing an earlier build (its number), or the latest.
    viewing: Option<u32>,
    pub(crate) views: HashMap<u32, viewer::View>,
    pub(crate) framed_for: HashMap<u32, usize>,
    previews: HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>,
    preview_targets: Vec<((ModelKind, u32, &'static str), viewer::Target)>,
    pick_cache: HashMap<ModelKind, Vec<PickPart>>,
    /// The camera glide (`viewOrbit`): from, to, start.
    glide: HashMap<u32, (Camera, Camera, f64)>,
    /// Switching layout glides each part between its places (`startMorph`):
    /// offsets and bed where they were drawn, and when it started.
    morph: Option<(u32, Vec<(&'static str, Vec3)>, Vec3, f64)>,
    /// Offsets and bed drawn last frame.
    drawn: (Vec<(&'static str, Vec3)>, Vec3),
    shown_layout: HashMap<u32, usize>,
    /// The last change tint strength (fades with the highlights, 220ms smoothstep).
    tint: f32,
    /// Each part's focus opacity (`setFocus`/`stepFocus`): eases to 0.12 for the
    /// parts the hovered parameter doesn't shape, and back to 1.
    focus_fade: HashMap<&'static str, f32>,
    /// Which bar shows (and plays its outro): the ruler, or push/pull.
    bar_measure: bool,
    /// The section as it was last shown, for the card's outro.
    section_last: Option<Section>,
}

impl ModelState {
    /// A file was rebuilt: keep the picked and measured faces if the new build
    /// has faces of the same name.
    pub fn rebuilt(&mut self, old: ModelKind, new: ModelKind) {
        let (Some(a), Some(b)) = (crate::real::get(old), crate::real::get(new)) else {
            self.selected = None;
            self.mark_faces.iter_mut().for_each(|f| *f = None);
            return;
        };
        let map = |part: &'static str, face: u32| -> Option<u32> {
            let f = a.part(part)?.faces.get(face as usize)?;
            let np = b.part(part)?;
            np.faces.iter().position(|g| g.feature == f.feature && g.role == f.role && g.instance == f.instance).map(|i| i as u32)
        };
        self.selected = self.selected.and_then(|(pid, part, face)| map(part, face).map(|f| (pid, part, f)));
        for m in &mut self.mark_faces {
            *m = m.and_then(|(part, face)| map(part, face).map(|f| (part, f)));
        }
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
        "push" => st.pushing = !st.pushing,
        "section" => st.section = if st.section.is_some() { None } else { Some(Section::default()) },
        "changes" => st.show_changes = !st.show_changes,
        "parts" => st.parts_expanded = Some(!st.parts_expanded.unwrap_or(true)),
        "build" => st.build_open = !st.build_open,
        // The builds card showing an earlier build of this session.
        "earlier" => st.viewing = Some(arg.parse().unwrap_or(1)),
        "layout" => st.layout = 1 - st.layout,
        "motion" => st.motion_open = !st.motion_open,
        "params" => st.params_open = !st.params_open,
        "focus" => st.params.hover_param(arg),
        "param" => {
            st.params_open = true;
            st.params.act(arg);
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
        "explode" => {
            st.motion_open = true;
            st.assembly.explode = arg.parse().unwrap_or(0.6);
        }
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

    // The parameters panel docks at the right: `min(330px, 48%)` plus a 14px gap;
    // the workspace's right edge eases (`right 240ms var(--ease)`).
    let (ws, params_panel) = params::workspace(app, ui, rect);
    let mounted = app.editor.mounted_at;
    let ctx = ui.ctx().clone();
    let edges = app.editor.edges;
    let live = app.editor.chat.running_on(project.id);
    // A design opened from a file: its build on screen and the newest one.
    let real = crate::real::get(kind);
    let doc_log = app.docs.get(&project.id).map(|d| d.log.clone()).unwrap_or_default();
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
    // This session's builds of the open file, oldest first.
    let builds: Vec<crate::real::BuildLog> = doc_log;
    // Ploceus working, or a build running: the strip pulses its next step.
    let live = live || doc_status.as_ref().is_some_and(|d| d.building.is_some());
    let latest = builds.last().cloned();
    let changed: Vec<&'static str> = latest.as_ref().map(|b| b.changed.iter().map(|c| c.0).collect()).unwrap_or_default();

    if st.selected.is_some_and(|s| s.0 != project.id || real.as_ref().is_none_or(|b| b.part(s.1).is_none())) {
        st.selected = None;
    }
    let can_push = st.layout == 0;
    let can_move = st.layout == 0 && (printed > 1 || real.as_ref().is_some_and(|b| !b.joints.is_empty()));
    if !can_push {
        st.pushing = false;
    }
    if !can_move {
        st.motion_open = false;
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
                st.marks.clear();
                    st.mark_faces.clear();
                if st.measuring {
                    st.pushing = false;
                    st.motion_open = false;
                }
            }
            if i.key_pressed(egui::Key::D) && can_push {
                st.pushing = !st.pushing;
                if st.pushing {
                    st.measuring = false;
                    st.motion_open = false;
                }
            }
            if i.key_pressed(egui::Key::P) {
                st.params_open = !st.params_open;
            }
            if i.key_pressed(egui::Key::Escape) {
                if !st.measuring && st.selected.is_some() {
                    st.selected = None;
                } else if st.measuring && !st.marks.is_empty() {
                    st.marks.clear();
                    st.mark_faces.clear();
                } else {
                    st.measuring = false;
                    st.pushing = false;
                }
            }
        });
    }

    // ------------------------------------------------ scene
    let hidden = st.hidden.entry(project.id).or_default().clone();
    // `motionWeight`: the explode applies only while the motion card is open,
    // easing in and out over 220ms (cubicOut).
    let weight = widgets::tween(&ctx, ui.scope_id().with("motion-weight"), if st.motion_open && can_move { 1.0 } else { 0.0 }, 0.22, widgets::cubic_out);
    let mut target_offsets = offsets(st, &rows, weight);
    // Joint poses from the motion card: a rotation per moved part, its translation added to the offset.
    let poses = if st.layout == 0 { crate::assembly::poses(&st.assembly, kind, weight) } else { vec![] };
    for (n, _, tr) in &poses {
        match target_offsets.iter_mut().find(|o| o.0 == *n) {
            Some(o) => o.1 += *tr,
            None => target_offsets.push((*n, *tr)),
        }
    }
    let rotations: Vec<(&'static str, glam::Quat)> = poses.iter().map(|(n, q, _)| (*n, *q)).collect();
    let print = st.layout == 1;
    let shown = |r: &PartRow| !hidden.contains(r.name) && !(print && r.reference);
    let (clo, chi) = content_box(&rows, &target_offsets, |r| !(print && r.reference));
    let target_bed = if print { vec3((clo.x + chi.x) / 2.0, (clo.y + chi.y) / 2.0, clo.z - 0.02) } else { assembled_bed(&rows) };

    // Switching layout morphs (`startMorph`: 650ms easeInOutCubic) every part
    // from where it was drawn to its new place, and the bed with them.
    let prev_layout = *st.shown_layout.entry(project.id).or_insert(st.layout);
    if prev_layout != st.layout {
        st.shown_layout.insert(project.id, st.layout);
        let (from, bed) = st.drawn.clone();
        st.morph = Some((project.id, from, bed, now));
    }
    let mut offsets = target_offsets.clone();
    let mut bed_now = target_bed;
    // Parts with no place in the other layout (references) cross-fade instead.
    let mut morph_e = None;
    if let Some((pid, from, fbed, start)) = &st.morph {
        let k = (widgets::elapsed(&ctx, *start) / 0.65).clamp(0.0, 1.0);
        if *pid != project.id || k >= 1.0 {
            st.morph = None;
        } else {
            ctx.request_repaint();
            let e = widgets::cubic_in_out(k);
            let get = |l: &[(&'static str, Vec3)], n: &str| l.iter().find(|o| o.0 == n).map(|o| o.1).unwrap_or(Vec3::ZERO);
            offsets = rows.iter().map(|r| (r.name, get(from, r.name).lerp(get(&target_offsets, r.name), e))).collect();
            bed_now = fbed.lerp(target_bed, e);
            morph_e = Some(e);
        }
    }
    st.drawn = (offsets.clone(), bed_now);
    let bed_at = Some(bed_now);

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
    // A reference leaving for the print layout (or coming back) stays drawn while it fades.
    let drawn = |r: &PartRow| shown(r) || (morph_e.is_some() && r.reference && !hidden.contains(r.name));
    let mut hidden_list: Vec<&'static str> = rows.iter().filter(|r| !drawn(r)).map(|r| r.name).collect();
    hidden_list.sort();
    // Focus dimming (`stepFocus`: 22% of the way per 60th of a second, snapping
    // within 0.005): with the parameters open, a hovered parameter fades the
    // parts it doesn't shape to 12%.
    let focus = if st.params_open { st.params.focus.clone() } else { None };
    let step = 1.0 - 0.78f32.powf(ui.input(|i| i.stable_dt).clamp(0.0, 0.1) * 60.0);
    let mut opacity: Vec<(&'static str, f32)> = vec![];
    for r in &rows {
        let target = if focus.as_ref().is_some_and(|f| !f.contains(&r.name)) { 0.12 } else { 1.0 };
        let v = st.focus_fade.entry(r.name).or_insert(1.0);
        if *v != target {
            let next = *v + (target - *v) * step;
            *v = if (next - target).abs() < 0.005 { target } else { next };
            ctx.request_repaint();
        }
        let mut a = *v;
        if let (Some(e), true) = (morph_e, r.reference) {
            a *= if print { 1.0 - e } else { e };
        }
        if a < 1.0 {
            opacity.push((r.name, a));
        }
    }
    // Change highlights fade in and out (`setHighlights`: 220ms smoothstep).
    let tinting = st.show_changes && st.viewing.is_none();
    let tk = widgets::tween(&ctx, ui.scope_id().with("change-tint"), if tinting { 1.0 } else { 0.0 }, 0.22, widgets::smoothstep);
    st.tint = tk;
    let tints = if tk > 0.0 { changed.iter().map(|n| (*n, CHANGE, 0.55 * tk)).collect() } else { vec![] };
    // Faces of real parts drawn highlighted: the measured ones, the picked one,
    // and the one under the pointer.
    let mut highlights: Vec<(&'static str, u32, Color32, f32)> = vec![];
    if st.measuring {
        highlights.extend(st.mark_faces.iter().flatten().map(|(p, f)| (*p, *f, ORANGE, 0.6)));
    } else if let Some((_, p, f)) = st.selected {
        highlights.push((p, f, PICK, 0.62));
    }
    if let Some((p, f)) = st.hovered
        && !highlights.iter().any(|h| h.0 == p && h.1 == f)
    {
        highlights.push((p, f, if st.measuring { ORANGE } else { PICK }, 0.22));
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
        tints,
        bed: bed3(&project),
        bed_at,
        opacity,
        highlights,
        ..Default::default()
    };
    let resp = ui.interact(ws, ui.scope_id().with("viewport"), Sense::click_and_drag());
    if resp.dragged() || (resp.hovered() && ui.input(crate::viewer::wheel_y) != 0.0) {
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
    let picks = st.pick_cache.entry(kind).or_insert_with(|| pick_parts(kind));
    let hit = resp.hover_pos().filter(|_| !resp.dragged()).and_then(|pos| {
        let (o, d) = cam.ray(pos - ws.min.to_vec2(), ws.size());
        pick(picks, &offsets, &rotations, |n| rows.iter().any(|r| r.name == n && shown(r)), clip, o, d)
    });
    let hit_face = hit.as_ref().and_then(|h| h.face.map(|f| (h.part, f)));
    let picking = !st.measuring && !st.pushing && real.is_some();
    st.hovered = if st.measuring || picking { hit_face } else { None };
    if picking && resp.clicked() {
        st.selected = hit_face.map(|(p, f)| (project.id, p, f));
    }
    if st.measuring {
        let target = hit.as_ref().map(|h| {
            // Snap to a corner within ~10px (real parts: B-rep vertices only).
            let local = resp.hover_pos().unwrap_or_default() - ws.min.to_vec2();
            let mut best = (h.p, false);
            let mut best_d = 10.0;
            for (k, v) in h.tri.iter().enumerate() {
                if !h.corner[k] {
                    continue;
                }
                if let Some(sp) = cam.project(*v, ws.size()) {
                    let dd = (sp - local).length();
                    if dd < best_d {
                        best_d = dd;
                        best = (*v, true);
                    }
                }
            }
            best
        });
        if resp.clicked() {
            if let Some((p, _)) = target {
                if st.marks.len() >= 2 {
                    st.marks.clear();
                    st.mark_faces.clear();
                }
                st.marks.push(p);
                st.mark_faces.push(hit_face);
            }
        }
        draw_measure(ui, &t, ws, &cam, &st.marks, target, st.unit);
    }

    // ------------------------------------------------ cursor
    // `viewer.js`: OrbitControls' `cursorStyle = "grab"` shows grab over the view
    // and grabbing while it orbits or pans. Measuring sets `cursorStyle` to
    // crosshair, which OrbitControls leaves alone through a drag. Push/pull
    // (`setDragging`) clears the style and hovers faces: a linked face is grab,
    // another part a pointer, nothing the default. No face links to a parameter
    // without the kernel, so a part here is always the pointer. The cards and
    // tools drawn over the view below set their own cursors after this one.
    if st.measuring {
        if resp.hovered() || resp.dragged() {
            ctx.set_cursor_icon(CursorIcon::Crosshair);
        }
    } else if resp.dragged() || resp.is_pointer_button_down_on() {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() && picking && hit_face.is_some() {
        // A face of a real part can be picked.
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    } else if resp.hovered() && !st.pushing {
        ctx.set_cursor_icon(CursorIcon::Grab);
    } else if resp.hovered() && hit.is_some() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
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
            toolbar(ui, &t, ws, st, can_push, can_move, &changed);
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
    } else if builds.is_empty() {
        // Blank canvas hint (a file that built with nothing to show has the builds card and
        // the error card instead).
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
    // `.instructions` stacks (column-reverse, gap 8) the ruler/push bar, the
    // changes card and the section card. The bars and the changes card sit in a
    // `.measure-wrap` that slides open and shut (`slide` 200ms cubicOut) and fade
    // in as they mount (`fade 160ms`); the section card flies from y−5 and back
    // (`fly` 180ms cubicOut). Each plays its outro with the state it had.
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
    let bars_on = st.measuring || st.pushing;
    if bars_on {
        st.bar_measure = st.measuring;
    }
    let bar_at = appear("measure-bar", bars_on);
    if let Some(k) = widgets::transition(&ctx, sid.with("measure-wrap"), bars_on, 0.2, widgets::cubic_out) {
        let fade = bar_at.map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.16, widgets::ease));
        let h = if st.bar_measure { 50.0 } else { 42.0 };
        // slide: the height (clipping the bar, `overflow: hidden` while it runs)
        // and opacity min(t·20, 1) together.
        let (mut cui, _) = card_ui(ui, "measure-wrap", fade * widgets::slide_opacity(k), 0.0, (k < 1.0).then_some(iy + h * k));
        if st.bar_measure {
            ruler_bar(&mut cui, &t, ws, iy, st, &mut actions);
        } else {
            push_bar(&mut cui, &t, ws, iy, st);
        }
        iy += h * k + 8.0;
    }
    // Between faces of real parts: which faces, and their gap or angle.
    if st.measuring
        && let Some(b) = &real
        && st.mark_faces.iter().any(|f| f.is_some())
    {
        let h = measure_card(ui, &t, ws, iy, b, &st.marks, &st.mark_faces, st.unit);
        iy += h + 8.0;
    }
    let changes_on = st.show_changes && !st.measuring && !st.pushing && latest.as_ref().is_some_and(|b| !b.changed.is_empty());
    let changes_at = appear("changes-card", changes_on);
    if let (Some(k), Some(b)) = (widgets::transition(&ctx, sid.with("changes-wrap"), changes_on, 0.2, widgets::cubic_out), &latest) {
        let fade = changes_at.map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.16, widgets::ease));
        let h = changes_height(&rows);
        let (mut cui, _) = card_ui(ui, "changes", fade * widgets::slide_opacity(k), 0.0, (k < 1.0).then_some(iy + h * k));
        changes_card(&mut cui, &t, ws, iy, st, b, &rows);
        iy += h * k + 8.0;
    }
    if let Some(s) = st.section {
        st.section_last = Some(s);
    }
    let sec_k = widgets::transition(&ctx, sid.with("section"), st.section.is_some(), 0.18, widgets::cubic_out);
    let span_of = |s: Section| (clo[s.axis], chi[s.axis]);
    if let (Some(k), Some(last)) = (sec_k, st.section_last) {
        let (mut cui, tf) = card_ui(ui, "section", k, -5.0 * (1.0 - k), None);
        if st.section.is_some() {
            cui.with_visual_transform(tf, |ui| section_card(ui, &t, ws, iy, &mut st.section, span_of(last)));
        } else {
            // Flying out: the card as it was, its controls inert.
            let mut gone = Some(last);
            cui.with_visual_transform(tf, |ui| section_card(ui, &t, ws, iy, &mut gone, span_of(last)));
        }
    }

    // ------------------------------------------------ builds, parts
    let parts_open = st.parts_expanded.unwrap_or(!st.params_open && !st.motion_open && !st.measuring && !st.pushing && st.section.is_none() && ws.width() >= 720.0);
    // The builds card flies up 12px (`fly` 260ms cubicOut); the parts card rises
    // (`rise 240ms var(--ease)`), as the editor mounts.
    if latest.is_some() {
        let k = widgets::play(&ctx, mounted, 0.0, 0.26, widgets::cubic_out);
        let (mut cui, tf) = card_ui(ui, "builds", k, 12.0 * (1.0 - k), None);
        cui.with_visual_transform(tf, |ui| builds_card(ui, &t, ws, st, &builds, &rows, parts_open, &project, &changed, live));
    }
    if has_parts {
        let k = widgets::play(&ctx, mounted, 0.0, 0.24, widgets::ease);
        let (mut cui, tf) = card_ui(ui, "parts", k, 8.0 * (1.0 - k), None);
        let hid = st.hidden.entry(project.id).or_default();
        cui.with_visual_transform(tf, |ui| {
            parts_card(ui, &t, ws, &rows, printed, refs, parts_open, &mut st.parts_expanded, hid, &mut st.open_features, &st.previews, &project)
        });
    }

    if let Some(panel) = params_panel {
        params::show(app, ui, panel);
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

pub fn bed3(p: &data::Project) -> (f32, f32, f32) {
    (p.canvas[0], p.canvas[1], p.canvas[2])
}

/// Print layout lays parts flat in a row; the exploded view pushes them apart.
fn offsets(st: &ModelState, rows: &[PartRow], weight: f32) -> Vec<(&'static str, Vec3)> {
    let printed: Vec<&PartRow> = rows.iter().filter(|r| !r.reference).collect();
    if printed.is_empty() {
        return vec![];
    }
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for r in &printed {
        lo = lo.min(r.lo);
        hi = hi.max(r.hi);
    }
    let center = (lo + hi) / 2.0;
    if st.layout == 1 {
        let gap = 10.0;
        let total: f32 = printed.iter().map(|r| r.hi.x - r.lo.x).sum::<f32>() + gap * (printed.len() - 1) as f32;
        let mut x = center.x - total / 2.0;
        return printed
            .iter()
            .map(|r| {
                let w = r.hi.x - r.lo.x;
                let c = (r.lo + r.hi) / 2.0;
                let off = vec3(x + w / 2.0 - c.x, center.y - c.y, lo.z - r.lo.z);
                x += w + gap;
                (r.name, off)
            })
            .collect();
    }
    let e = st.assembly.explode * weight;
    if e <= 0.0 {
        return vec![];
    }
    let diag = (hi - lo).length();
    printed
        .iter()
        .map(|r| {
            let c = (r.lo + r.hi) / 2.0;
            let d = c - center;
            let d = if d.length() < 1.0 { Vec3::ZERO } else { d.normalize() };
            (r.name, d * e * diag * 0.45)
        })
        .collect()
}

/// Where the viewer puts the bed for the assembled model (under the content).
fn assembled_bed(rows: &[PartRow]) -> Vec3 {
    let (lo, hi) = content_box(rows, &[], |_| true);
    let c = (lo + hi) / 2.0;
    vec3(c.x, c.y, lo.z - 0.02)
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

/// A part's triangles for picking; real parts also map each to its B-rep face
/// and flag which corners are B-rep vertices.
struct PickPart {
    name: &'static str,
    reference: bool,
    tris: Vec<[Vec3; 3]>,
    face: Vec<u32>,
    corner: Vec<[bool; 3]>,
}

fn pick_parts(kind: ModelKind) -> Vec<PickPart> {
    if let Some(b) = crate::real::get(kind) {
        return b.parts.iter().map(|p| PickPart { name: p.name, reference: p.reference, tris: p.tris.clone(), face: p.tri_face.clone(), corner: p.corner.clone() }).collect();
    }
    crate::models::build(kind)
        .into_iter()
        .map(|p| PickPart { name: p.name, reference: p.reference, tris: p.meshes.iter().flat_map(|(m, _)| m.tris.clone()).collect(), face: vec![], corner: vec![] })
        .collect()
}

/// A ray's hit: the part, the point, the triangle (moved with the part), which
/// of its corners snap, and the B-rep face (real parts).
struct Hit {
    part: &'static str,
    p: Vec3,
    tri: [Vec3; 3],
    corner: [bool; 3],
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
            let corner = pp.corner.get(ti).copied().unwrap_or([true; 3]);
            best = Some((rank, Hit { part: pp.name, p: hit, tri: [a, b, c], corner, face: pp.face.get(ti).copied() }));
        }
    }
    best.map(|(_, h)| h)
}

// ---------------------------------------------------------------- toolbar

#[derive(Clone, Copy, PartialEq)]
enum ToolKind {
    Measure,
    Push,
    Changes,
    Section,
    Move,
    Params,
}

fn toolbar(ui: &mut Ui, t: &Theme, ws: Rect, st: &mut ModelState, can_push: bool, can_move: bool, changed: &[&str]) {
    let top = ws.top() + 14.0;
    let mut layout = st.layout;
    let seg = widgets::segmented_with(ui, pos2(ws.left() + 14.0, top), Align2::LEFT_TOP, "layout", &[SegOpt::label("Assembled"), SegOpt::label("Print layout")], &mut layout, true, true);
    if layout != st.layout {
        st.layout = layout;
        st.marks.clear();
                    st.mark_faces.clear();
    }

    // Tools pill: 3px padding, 28px round tools, 3px gaps; None is the divider.
    let mut tools: Vec<Option<(ToolKind, &'static str, bool, &'static str)>> = vec![Some((ToolKind::Measure, icons::RULER, st.measuring, "Measure (M)"))];
    if can_push {
        tools.push(Some((ToolKind::Push, icons::GRAB, st.pushing, "Push/pull faces to change dimensions (D)")));
    }
    if !changed.is_empty() {
        tools.push(Some((ToolKind::Changes, icons::GIT_COMPARE_ARROWS, st.show_changes, "What the last build changed")));
    }
    tools.push(Some((ToolKind::Section, icons::SCISSORS, st.section.is_some(), if st.section.is_some() { "Remove section" } else { "Section view" })));
    tools.push(None);
    if can_move {
        tools.push(Some((ToolKind::Move, icons::MOVE3D, st.motion_open, "Exploded view")));
    }
    tools.push(Some((ToolKind::Params, icons::SLIDERS_HORIZONTAL, st.params_open, "Parameters (P)")));

    let n_tools = tools.iter().filter(|x| x.is_some()).count();
    let w = 6.0 + n_tools as f32 * 28.0 + 5.0 + (tools.len() - 1) as f32 * 3.0;
    let pill = Rect::from_min_size(pos2(seg.right() + 8.0, top), vec2(w, 34.0));
    let p = ui.painter().clone();
    // `.tools { background: var(--raised); backdrop-filter: blur(12px); box-shadow: var(--shadow-sm) }`.
    widgets::shadows(&p, pill, cr(17.0), &t.shadow_sm());
    cover(ui, pill, "tools");
    widgets::backdrop_blur(&p, pill, 17.0, 12.0);
    p.rect_filled(pill, cr(17.0), t.raised);
    let mut x = pill.left() + 3.0;
    let cy = pill.center().y;
    for (i, tool) in tools.iter().enumerate() {
        let Some((kind, ic, on, tip)) = *tool else {
            p.line_segment([pos2(x + 2.5, cy - 8.0), pos2(x + 2.5, cy + 8.0)], Stroke::new(1.0, t.line2));
            x += 5.0 + 3.0;
            continue;
        };
        let r = Rect::from_min_size(pos2(x, cy - 14.0), vec2(28.0, 28.0));
        let id = ui.scope_id().with(("tool", i));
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
        if kind == ToolKind::Changes {
            let g = galley(ui, changed.len().to_string(), mono(9.0, 600), Color32::WHITE);
            let bw = (g.size().x + 6.0).max(13.0);
            let br = Rect::from_min_size(pos2(r.right() - 1.0 - bw, r.top() + 1.0), vec2(bw, 13.0));
            p.rect_filled(br, cr(6.5), CHANGE);
            put(&p, br.center(), Align2::CENTER_CENTER, g);
        }
        if resp.clicked() {
            match kind {
                ToolKind::Measure => {
                    st.measuring = !st.measuring;
                    st.marks.clear();
                    st.mark_faces.clear();
                    if st.measuring {
                        st.pushing = false;
                        st.motion_open = false;
                    }
                }
                ToolKind::Push => {
                    st.pushing = !st.pushing;
                    if st.pushing {
                        st.measuring = false;
                        st.motion_open = false;
                    }
                }
                ToolKind::Changes => st.show_changes = !st.show_changes,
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
                        st.pushing = false;
                        st.section = None;
                    }
                }
                ToolKind::Params => st.params_open = !st.params_open,
            }
        }
        x += 28.0 + 3.0;
    }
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

fn draw_measure(ui: &Ui, t: &Theme, ws: Rect, cam: &Camera, marks: &[Vec3], target: Option<(Vec3, bool)>, unit: usize) {
    let p = ui.painter().with_clip_rect(ws.intersect(ui.clip_rect()));
    // `.measure-label { animation: fade 140ms var(--ease) }` as each label mounts.
    let label_fade = |salt: &str, on: bool| {
        let at = widgets::appeared(ui.ctx(), ui.scope_id().with(salt), on);
        let mut lp = p.clone();
        if let Some(at) = at {
            lp.multiply_opacity(widgets::play(ui.ctx(), at, 0.0, 0.14, widgets::ease));
        }
        lp
    };
    let to = |v: Vec3| cam.project(v, ws.size()).map(|q| q + ws.min.to_vec2());
    let projected: Vec<Option<Pos2>> = marks.iter().map(|m| to(*m)).collect();
    let hover = target.and_then(|(v, s)| to(v).map(|q| (q, s, v)));
    let a = projected.first().copied().flatten();
    let (b, b_world) = if marks.len() >= 2 { (projected[1], Some(marks[1])) } else { (hover.map(|h| h.0), hover.map(|h| h.2)) };
    let measured = !marks.is_empty() && b.is_some();
    if let (true, Some(a), Some(b)) = (measured, a, b) {
        if marks.len() == 1 {
            p.extend(Shape::dashed_line(&[a, b], Stroke::new(4.0, Color32::WHITE), 6.0, 4.0));
            p.extend(Shape::dashed_line(&[a, b], Stroke::new(2.0, ORANGE), 6.0, 4.0));
        } else {
            p.line_segment([a, b], Stroke::new(4.0, Color32::WHITE));
            p.line_segment([a, b], Stroke::new(2.0, ORANGE));
        }
    }
    for q in projected.iter().flatten() {
        p.circle(*q, 5.0, ORANGE, Stroke::new(2.0, Color32::WHITE));
    }
    let corner_p = label_fade("corner-label", hover.is_some_and(|h| h.1));
    if let Some((q, snapped, _)) = hover {
        let (r0, r1, r2) = if snapped { (13.0, 9.0, 4.0) } else { (10.0, 7.0, 2.5) };
        p.circle_filled(q, r0, alpha(ORANGE, 0.2));
        p.circle_stroke(q, r1, Stroke::new(3.5, Color32::WHITE));
        p.circle_stroke(q, r1, Stroke::new(if snapped { 2.5 } else { 1.5 }, ORANGE));
        p.circle_filled(q, r2, ORANGE);
        if snapped {
            let g = galley(ui, "Corner", sans(12.0, 600), t.text);
            let r = Rect::from_min_size(pos2(q.x - g.size().x / 2.0 - 9.0, q.y + 18.0), g.size() + vec2(18.0, 8.0));
            widgets::shadows(&corner_p, r, cr(7.0), &t.shadow_sm());
            corner_p.rect_filled(r, cr(7.0), t.raised);
            put(&corner_p, r.center(), Align2::CENTER_CENTER, g);
        }
    }
    let label_p = label_fade("measure-label", measured && a.is_some() && b.is_some());
    if let (true, Some(a), Some(b), Some(bw)) = (measured, a, b, b_world) {
        let p = &label_p;
        let d = marks[0].distance(bw);
        let g = galley(ui, format!("{} {}", length_text(d, unit), UNITS[unit].0), mono(11.5, 650), t.on_accent);
        let mid = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let size = g.size() + vec2(18.0, 8.0);
        let vertical = (a.y - b.y).abs() > (a.x - b.x).abs();
        let r = if vertical { Rect::from_min_size(pos2(mid.x + 16.0, mid.y - size.y / 2.0), size) } else { Rect::from_min_size(pos2(mid.x - size.x / 2.0, mid.y - size.y - 16.0), size) };
        widgets::shadows(&p, r, cr(7.0), &t.shadow_sm());
        p.rect_filled(r, cr(7.0), t.accent);
        put(&p, r.center(), Align2::CENTER_CENTER, g);
    }
}

/// The ruler card: icon, readout, unit picker, Done.
fn ruler_bar(ui: &mut Ui, t: &Theme, ws: Rect, top: f32, st: &mut ModelState, actions: &mut Vec<Action>) -> f32 {
    let w = 288f32.min(ws.width() - 28.0);
    let r = Rect::from_min_size(pos2(ws.center().x - w / 2.0, top), vec2(w, 50.0));
    let p = ui.painter().clone();
    // `.measure-bar`: backdrop-filter blur(14px).
    widgets::card_blur(&p, r, 16.0, t.raised, Some(t.line), &t.shadow(), 14.0);
    cover(ui, r, "ruler");
    let cy = r.center().y;
    let icon = Rect::from_min_size(pos2(r.left() + 8.0, cy - 17.0), vec2(34.0, 34.0));
    p.rect_filled(icon, cr(10.0), Color32::from_rgba_unmultiplied(0xf0, 0x80, 0x2e, 0x1a));
    icons::paint(&p, icons::RULER, icon.center(), 17.0, hex(0xef7925));
    let mut x = icon.right() + 8.0;
    if st.marks.len() >= 2 {
        let d = st.marks[0].distance(st.marks[1]);
        let g = widgets::galley_ls(ui, &length_text(d, st.unit), sans(23.0, 700), t.text, -0.035);
        let gw = g.size().x;
        put(&p, pos2(x, cy), Align2::LEFT_CENTER, g);
        x += gw + 8.0;
    } else {
        let s = if st.marks.is_empty() { "Select start" } else { "Select end" };
        let g = galley(ui, s, sans(13.0, 560), t.text);
        let gw = g.size().x;
        put(&p, pos2(x, cy), Align2::LEFT_CENTER, g);
        x += gw + 8.0;
    }
    // Unit button.
    let g = galley(ui, UNITS[st.unit].0, sans(14.0, 600), t.text2);
    let gw = g.size().x;
    let uw = (gw + 4.0 + 13.0 + 10.0).max(44.0);
    let ur = Rect::from_min_size(pos2(x, cy - 15.0), vec2(uw, 30.0));
    let resp = ui.interact(ur, ui.scope_id().with("unit"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = widgets::hover_css(ui, &resp);
    if h > 0.0 {
        p.rect_filled(ur, cr(9.0), alpha(t.accent_bg, h));
    }
    let sx = ur.center().x - (gw + 4.0 + 13.0) / 2.0;
    put(&p, pos2(sx, cy), Align2::LEFT_CENTER, g);
    icons::paint(&p, icons::CHEVRON_DOWN, pos2(sx + gw + 4.0 + 6.5, cy), 13.0, t.muted);
    if resp.clicked() {
        actions.push(Action::UnitMenu(pos2(ur.left(), ur.bottom() + 6.0)));
    }
    // Done.
    let g = galley(ui, "Done", sans(12.5, 600), t.text);
    let dr = Rect::from_min_size(pos2(r.right() - 8.0 - g.size().x - 28.0, cy - 15.0), vec2(g.size().x + 28.0, 30.0));
    let resp = ui.interact(dr, ui.scope_id().with("measure-done"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Stop measuring (Esc)");
    let h = widgets::hover_css(ui, &resp);
    p.rect_filled(dr, cr(10.0), lerp_color(t.accent_bg, t.line2, h));
    put(&p, dr.center(), Align2::CENTER_CENTER, g);
    if resp.clicked() {
        st.measuring = false;
        st.marks.clear();
                    st.mark_faces.clear();
    }
    r.bottom()
}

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

fn push_bar(ui: &mut Ui, t: &Theme, ws: Rect, top: f32, st: &mut ModelState) -> f32 {
    let hint = "Drag a highlighted face or click another to find its dimension.";
    let tw = widgets::text_width(ui, hint, sans(12.5, 500));
    let w = (14.0 + 14.0 + 8.0 + tw + 8.0 + 70.0 + 6.0).min(680f32.min(ws.width() - 28.0));
    let r = Rect::from_min_size(pos2(ws.center().x - w / 2.0, top), vec2(w, 42.0));
    let p = ui.painter().clone();
    widgets::card_blur(&p, r, 14.0, t.raised, Some(t.line), &t.shadow(), 14.0);
    cover(ui, r, "push");
    let cy = r.center().y;
    icons::paint(&p, icons::GRAB, pos2(r.left() + 14.0 + 7.0, cy), 14.0, t.text);
    let g = galley_elide(ui, hint, sans(12.5, 500), t.text, w - 14.0 - 22.0 - 8.0 - 76.0);
    put(&p, pos2(r.left() + 14.0 + 22.0, cy), Align2::LEFT_CENTER, g);
    if done_pill(ui, t, r.right() - 6.0, cy, "Done", "push-done") {
        st.pushing = false;
    }
    r.bottom()
}

/// The changes card's height: head and one line per printed part.
fn changes_height(rows: &[PartRow]) -> f32 {
    6.0 + 28.0 + 4.0 + rows.iter().filter(|r| !r.reference).count() as f32 * 20.0 + 6.0
}

fn changes_card(ui: &mut Ui, t: &Theme, ws: Rect, top: f32, st: &mut ModelState, b: &crate::real::BuildLog, rows: &[PartRow]) -> f32 {
    let lines: Vec<(String, String, bool)> = rows
        .iter()
        .filter(|r| !r.reference)
        .map(|r| match b.changed.iter().find(|c| c.0 == r.name) {
            Some(c) => (r.label.clone(), c.1.clone(), true),
            None => (r.label.clone(), "unchanged".into(), false),
        })
        .collect();
    let h = changes_height(rows);
    let w = 340f32.min(ws.width() - 28.0);
    let r = Rect::from_min_size(pos2(ws.center().x - w / 2.0, top), vec2(w, h));
    let p = ui.painter().clone();
    // `.changes-card`: backdrop-filter blur(14px).
    widgets::card_blur(&p, r, 14.0, t.raised, Some(t.line), &t.shadow(), 14.0);
    cover(ui, r, "changes");
    let hy = r.top() + 6.0 + 14.0;
    icons::paint(&p, icons::GIT_COMPARE_ARROWS, pos2(r.left() + 14.0 + 7.0, hy), 14.0, t.text);
    let g = galley(ui, "Changed", sans(12.5, 700), t.text);
    let gw = g.size().x;
    put(&p, pos2(r.left() + 14.0 + 22.0, hy), Align2::LEFT_CENTER, g);
    let g = galley(ui, format!("in build {}", b.n), sans(12.5, 500), t.muted);
    put(&p, pos2(r.left() + 14.0 + 22.0 + gw + 4.0, hy), Align2::LEFT_CENTER, g);
    if done_pill(ui, t, r.right() - 6.0, hy, "Done", "changes-done") {
        st.show_changes = false;
    }
    let mut y = r.top() + 6.0 + 28.0 + 4.0 + 10.0;
    for (label, what, changed) in lines {
        let op = if changed { 1.0 } else { 0.6 };
        p.circle_filled(pos2(r.left() + 14.0 + 3.5, y - 1.0), 3.5, alpha(if changed { CHANGE } else { t.line2 }, op));
        let g = galley(ui, &label, sans(12.5, 700), alpha(t.text, op));
        let gw = g.size().x;
        put(&p, pos2(r.left() + 14.0 + 15.0, y), Align2::LEFT_CENTER, g);
        let g = galley(ui, what, sans(12.5, 500), alpha(t.muted, op));
        put(&p, pos2(r.left() + 14.0 + 15.0 + gw + 8.0, y), Align2::LEFT_CENTER, g);
        y += 20.0;
    }
    r.bottom()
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

// ---------------------------------------------------------------- builds

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn builds_card(ui: &mut Ui, t: &Theme, ws: Rect, st: &mut ModelState, builds: &[crate::real::BuildLog], rows: &[PartRow], parts_open: bool, project: &data::Project, changed: &[&str], live: bool) {
    let Some(latest) = builds.last() else { return };
    let shown = st.viewing.and_then(|n| builds.iter().find(|b| b.n == n)).unwrap_or(latest);
    let open = st.build_open;
    let ctx = ui.ctx().clone();
    let bid = ui.scope_id().with("builds");
    let w = if ws.width() < 720.0 {
        365f32.min(ws.width() - 160.0)
    } else if open {
        460f32.min(ws.width() - 300.0)
    } else {
        380f32.min(ws.width() - 300.0)
    }
    .max(200.0);
    // `.builds { transition: bottom 240ms, width 280ms, box-shadow 280ms (--ease) }`.
    let w = widgets::tween(&ctx, bid.with("w"), w, 0.28, widgets::ease);
    let lg = widgets::tween(&ctx, bid.with("shadow"), if open { 1.0 } else { 0.0 }, 0.28, widgets::ease);
    let stack = parts_open && ws.width() < 720.0;
    let p = ui.painter().clone();
    let pad = if open { vec2(14.0, 12.0) } else { vec2(12.0, 9.0) };
    // `.build-detail` slides open and shut (`slide` 320ms cubicOut); its contents
    // come in staggered from when it opened.
    let full_detail = 12.0 + 100.0 + 6.0 + 18.0 + 16.0 + 10.0 + 10.0 + 30.0 + 4.0;
    let dk = widgets::tween(&ctx, bid.with("detail"), if open { 1.0 } else { 0.0 }, 0.32, widgets::cubic_out);
    let opened_at = widgets::appeared(&ctx, bid.with("detail-at"), open);
    let detail_h = full_detail * dk;
    // `.earlier { transition:slide 180ms cubicOut }` (its 18px row and the 4px gap).
    let ek = widgets::transition_local(&ctx, bid.with(("earlier", project.id)), st.viewing.is_some(), 0.18, widgets::cubic_out);
    let earlier_h = 22.0 * ek.unwrap_or(0.0);
    let head_h = if open { 40.0 } else { 34.0 };
    let h = pad.y * 2.0 + earlier_h + head_h + detail_h;
    let bottom = if stack { ws.center().y - 24.0 } else { ws.bottom() - 14.0 };
    let bottom = widgets::tween(&ctx, bid.with("bottom"), bottom, 0.24, widgets::ease);
    let r = Rect::from_min_size(pos2(ws.right() - 14.0 - w, bottom - h), vec2(w, h));
    let fade = |v: Vec<egui::epaint::Shadow>, a: f32| -> Vec<egui::epaint::Shadow> { v.into_iter().map(|mut s| { s.color = s.color.gamma_multiply(a); s }).collect() };
    if lg < 1.0 {
        widgets::shadows(&p, r, cr(16.0), &fade(t.shadow(), 1.0 - lg));
    }
    if lg > 0.0 {
        widgets::shadows(&p, r, cr(16.0), &fade(t.shadow_lg(), lg));
    }
    // `.builds`: backdrop-filter blur(12px).
    widgets::card_blur(&p, r, 16.0, t.raised, Some(t.line), &[], 12.0);
    cover(ui, r, "builds");
    let inner = r.shrink2(pad);
    let mut y = inner.top();
    if let Some(ek) = ek {
        let rr = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 18.0));
        let mut ep = p.with_clip_rect(Rect::from_min_max(rr.min, pos2(rr.right(), rr.top() + 18.0 * ek)).intersect(p.clip_rect()));
        ep.multiply_opacity(widgets::slide_opacity(ek));
        if st.viewing.is_some() {
            let resp = ui.interact(rr, ui.scope_id().with("back-latest"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                st.viewing = None;
            }
        }
        icons::paint(&ep, icons::HISTORY, pos2(inner.left() + 6.5, rr.center().y), 13.0, t.text);
        widgets::text(ui, &ep, pos2(inner.left() + 19.0, rr.center().y), Align2::LEFT_CENTER, "Back to latest", sans(12.0, 600), t.text);
        y += earlier_h;
    }
    // Text column and the step strip (36%).
    let strip_w = if open { 0.0 } else { inner.width() * 0.36 };
    let text_r = Rect::from_min_size(pos2(inner.left() - 4.0, y - 2.0), vec2(inner.width() - strip_w - 8.0 + 4.0, head_h + 4.0));
    let resp = ui.interact(text_r, ui.scope_id().with("build-text"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if open { "Show less" } else { "Show the whole build" });
    let hv = widgets::hover_css(ui, &resp);
    if hv > 0.0 {
        p.rect_filled(text_r, cr(9.0), alpha(t.accent_bg, hv));
    }
    if resp.clicked() {
        st.build_open = !st.build_open;
    }
    let tw = text_r.width() - 4.0 - 18.0;
    let mut job = egui::text::LayoutJob::default();
    job.append(&format!("Build {}", shown.n), 0.0, egui::TextFormat::simple(sans(12.5, 650), t.text));
    if !shown.caption.is_empty() {
        job.append(&format!(" · {}", shown.caption), 0.0, egui::TextFormat::simple(sans(12.5, 400), t.text));
    }
    job.wrap = egui::text::TextWrapping { max_width: tw, max_rows: if open { 2 } else { 1 }, break_anywhere: false, overflow_character: Some('…') };
    // `{#key shownBuild.n}` remounts the text, replaying `state-in 180ms var(--ease)`
    // (from opacity 0, 3px down).
    let key_id = bid.with("text-key");
    let now = ctx.input(|i| i.time);
    let text_at = match ctx.data(|d| d.get_temp::<(u32, f64)>(key_id)) {
        Some((n, at)) if n == shown.n => at,
        Some(_) => now,
        None => now,
    };
    ctx.data_mut(|d| d.insert_temp(key_id, (shown.n, text_at)));
    let sk = widgets::play(&ctx, text_at, 0.0, 0.18, widgets::ease);
    let dy = 3.0 * (1.0 - sk);
    let mut tp = p.clone();
    tp.multiply_opacity(sk);
    let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
    let gh = g.size().y;
    let ty = if open { text_r.center().y - gh / 2.0 } else { y + 1.0 } + dy;
    tp.galley(pos2(inner.left(), ty), g, t.text);
    // `.build-change { transition:slide 200ms cubicOut }`: shut as the build opens.
    let ck = widgets::transition_local(&ctx, bid.with(("change", project.id)), !open, 0.2, widgets::cubic_out);
    if let Some(ck) = ck {
        // "<change> · ✓ 5/5 checks", the check an icon, elided as one line.
        let line_top = y + 1.0 + gh + 2.0 + dy;
        let mut tp = tp.with_clip_rect(Rect::from_min_max(pos2(r.left(), line_top), pos2(r.right(), line_top + 15.0 * ck)).intersect(tp.clip_rect()));
        tp.multiply_opacity(widgets::slide_opacity(ck));
        let cy2 = line_top + 7.5;
        let mut x = inner.left();
        let right = inner.left() + tw;
        let lead = if shown.checks.is_some() { format!("{} · ", shown.change) } else { shown.change.clone() };
        let g = galley_elide(ui, &lead, sans(11.5, 400), t.muted, right - x);
        let gw = g.size().x;
        put(&tp, pos2(x, cy2), Align2::LEFT_CENTER, g);
        x += gw;
        if let Some((a, b)) = shown.checks {
            if x + 30.0 < right {
                let c = if a >= b { t.ok } else { t.warn };
                let ic = if a >= b { icons::icon(icons::CHECK).stroke(2.6) } else { icons::icon(icons::CIRCLE_ALERT).stroke(2.4) };
                icons::paint(&tp, ic, pos2(x + 5.5, cy2), 11.0, c);
                let g = galley_elide(ui, &format!("{a}/{b} checks"), sans(11.5, 400), c, right - x - 14.0);
                // `.check-count { cursor: default }` inside the build-text button.
                let count = Rect::from_min_max(pos2(x, cy2 - 7.5), pos2(x + 14.0 + g.size().x, cy2 + 7.5));
                if resp.hovered() && ck >= 1.0 && ui.ctx().pointer_hover_pos().is_some_and(|q| count.contains(q)) {
                    ui.ctx().set_cursor_icon(CursorIcon::Default);
                }
                put(&tp, pos2(x + 14.0, cy2), Align2::LEFT_CENTER, g);
            }
        }
    }
    let chev_c = pos2(text_r.right() - 3.0 - 6.5, text_r.center().y);
    // `.build-chev { transition: transform 260ms var(--ease), color 0.15s }`.
    let rot = widgets::tween(ui.ctx(), ui.scope_id().with("build-chev"), if open { -1.0 } else { 0.0 }, 0.26, widgets::ease);
    let chev = widgets::tween_color(ui.ctx(), ui.scope_id().with("build-chev-c"), if resp.hovered() { t.text } else { t.muted }, 0.15, widgets::css_ease);
    icons::paint_rotated(&p, icons::icon(icons::CHEVRON_RIGHT).stroke(2.4), chev_c, 13.0, chev, rot * std::f32::consts::FRAC_PI_2);
    if !open {
        let sr = Rect::from_min_max(pos2(inner.right() - strip_w, y), pos2(inner.right(), y + head_h));
        let n_steps = builds.len() + live as usize;
        let sw = sr.width() / n_steps as f32;
        // Steps there when the card mounted don't play their intro (Svelte
        // transitions are local); one that lands later scales in.
        let known_id = bid.with(("steps-known", project.id));
        let known = ctx.data(|d| d.get_temp::<u32>(known_id));
        let max_n = builds.iter().map(|b| b.n).max().unwrap_or(0);
        if known.is_none_or(|k| max_n > k) {
            ctx.data_mut(|d| d.insert_temp(known_id, max_n));
        }
        for (i, b) in builds.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(sr.left() + i as f32 * sw, sr.center().y - 14.0), vec2(sw, 28.0));
            // `in:scale={{ start: 0.6, duration: 220 }}` (cubicOut; opacity from 0).
            let born = known.filter(|k| b.n > *k).map(|_| ctx.input(|i| i.time));
            let born_id = bid.with(("step-born", b.n));
            if let Some(at) = born {
                ctx.data_mut(|d| d.insert_temp(born_id, at));
            }
            let sk = ctx.data(|d| d.get_temp::<f64>(born_id)).map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.22, widgets::cubic_out));
            let mut p = p.clone();
            p.multiply_opacity(sk);
            let scale = 0.6 + 0.4 * sk;
            let resp = ui.interact(cell, ui.scope_id().with(("step", b.n)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("Build {}: {}\n{}", b.n, b.caption, b.change));
            // `.step::before { transition: background 0.18s, transform 0.18s var(--ease) }`.
            let on = b.n == shown.n || resp.hovered();
            let k = anim(ui, resp.id.with("on"), on, 0.18);
            let bar_h = 5.0 * (1.0 + 0.4 * k) * scale;
            let bar = Rect::from_center_size(cell.center(), vec2((sw - 4.0) * scale, bar_h));
            let base = if b.n < shown.n { t.muted } else { t.bg3 };
            let c = widgets::tween_color(ui.ctx(), resp.id.with("bg"), if on { t.accent } else { base }, 0.18, widgets::css_ease);
            p.rect_filled(bar, cr(bar_h / 2.0), c);
            if resp.clicked() {
                st.viewing = if b.n == latest.n { None } else { Some(b.n) };
            }
        }
        if live {
            // `.step.next::before { background: var(--muted); animation: pulse 1.4s infinite }`
            // (opacity 1 → 0.4 at 50% → 1, `ease` per half).
            let cell = Rect::from_min_size(pos2(sr.left() + builds.len() as f32 * sw, sr.center().y - 14.0), vec2(sw, 28.0));
            let _ = ui.interact(cell, bid.with("next"), Sense::hover()).on_hover_text("Ploceus is working on the next build");
            let now = ctx.input(|i| i.time);
            let born = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(bid.with("next-born"), || now));
            let ph = (widgets::elapsed(&ctx, born) / 1.4).fract();
            let half = if ph < 0.5 { ph * 2.0 } else { 2.0 - ph * 2.0 };
            let a = 1.0 - 0.6 * widgets::css_ease(half);
            let bar = Rect::from_center_size(cell.center(), vec2(sw - 4.0, 5.0));
            p.rect_filled(bar, cr(2.5), t.muted.gamma_multiply(a));
            ctx.request_repaint();
        } else {
            ctx.data_mut(|d| d.remove::<f64>(bid.with("next-born")));
        }
    }
    y += head_h;
    if dk > 0.0 {
        // Detail: changed parts with pictures, then the checks. Clipped to the
        // part of it slid open; while it closes the old contents stay.
        let mut dui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("build-detail"));
        let mut clip = r.intersect(ui.clip_rect());
        clip.max.y = clip.max.y.min(y + detail_h);
        dui.set_clip_rect(clip);
        let ui = &mut dui;
        let p = ui.painter().clone();
        let at = opened_at.unwrap_or(f64::NEG_INFINITY);
        // `.bd-inner { in:fade 160ms }`.
        let inner_k = if open { widgets::play(&ctx, at, 0.0, 0.16, widgets::linear) } else { 1.0 };
        let pk = |delay: f32, dur: f32, curve: fn(f32) -> f32| if open { widgets::play(&ctx, at, delay, dur, curve) } else { 1.0 };
        let mut p = p;
        p.multiply_opacity(inner_k);
        widgets::hline(&p, inner.left(), inner.right(), y + 0.5, t.line);
        y += 12.0;
        let mut x = inner.left();
        for (i, (name, what)) in shown.changed.iter().enumerate() {
            let Some(row) = rows.iter().find(|r| r.name == *name) else { continue };
            // `.bd-part { in:fly y 12, delay 60 + i·80ms, 320ms cubicOut }`.
            let fk = pk(0.06 + i as f32 * 0.08, 0.32, widgets::cubic_out);
            let mut pp = p.clone();
            pp.multiply_opacity(fk);
            let dy = 12.0 * (1.0 - fk);
            let pic = Rect::from_min_size(pos2(x, y + dy), vec2(140.0, 100.0));
            pp.rect(pic, cr(12.0), t.viewer, Stroke::new(1.0, t.line), StrokeKind::Inside);
            if let Some((tex, size)) = st.previews.get(&(project.model, u32::from_be_bytes(project.theme.to_array()), *name)) {
                // `pic-in 500ms var(--ease)`: from opacity 0 and scale 1.12.
                let ik = pk(0.0, 0.5, widgets::ease);
                let s = ((pic.width() - 16.0) / size.x).min((pic.height() - 16.0) / size.y) * (1.12 - 0.12 * ik);
                pp.with_clip_rect(pic.intersect(clip)).image(*tex, Rect::from_center_size(pic.center(), *size * s), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(ik));
            }
            widgets::text(ui, &pp, pos2(x, pic.bottom() + 6.0 + 9.0), Align2::LEFT_CENTER, &row.label, sans(13.0, 650), t.text);
            widgets::text(ui, &pp, pos2(x, pic.bottom() + 6.0 + 18.0 + 8.0), Align2::LEFT_CENTER, what, sans(12.0, 400), t.text2);
            x += 150.0;
        }
        if shown.changed.is_empty() {
            // No part pictures (the first build, an error, nothing changed): what it did and
            // the problems it reported, in the same space.
            let (n, first) = &shown.problems;
            let mut lines = vec![(shown.change.clone(), t.text, sans(13.0, 650))];
            lines.push((if *n == 0 { "No errors or warnings".to_string() } else { format!("{n} problem{}", if *n == 1 { "" } else { "s" }) }, t.text2, sans(12.0, 500)));
            for l in first {
                lines.push((l.clone(), if l.starts_with("error") { t.bad } else { t.warn }, sans(12.0, 400)));
            }
            let mut ly = y;
            for (s, c, f) in lines {
                let g = ui.painter().layout(s, f, c, inner.width());
                let gh = g.size().y;
                if ly + gh > y + 150.0 {
                    break;
                }
                p.galley(pos2(inner.left(), ly), g, c);
                ly += gh + 4.0;
            }
        }
        y += 100.0 + 6.0 + 18.0 + 16.0 + 10.0;
        widgets::hline(&p, inner.left(), inner.right(), y + 0.5, t.line);
        y += 10.0;
        // `.bd-foot { in:fade delay 160ms, 240ms }`.
        let mut p = p.clone();
        p.multiply_opacity(pk(0.16, 0.24, widgets::linear));
        if let Some((passed, total)) = shown.checks {
            let c = pos2(inner.left() + 13.0, y + 15.0);
            let rr = 11.0 * 26.0 / 30.0;
            p.circle_stroke(c, rr, Stroke::new(4.0 * 26.0 / 30.0, t.bg3));
            // `ring-in 700ms var(--ease) 200ms`: the arc draws itself.
            let frac = passed as f32 / total as f32 * pk(0.2, 0.7, widgets::ease);
            let pts: Vec<Pos2> = (0..=48)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 / 48.0 * frac * std::f32::consts::TAU;
                    c + vec2(a.cos(), a.sin()) * rr
                })
                .collect();
            if frac > 0.0 {
                p.add(Shape::line(pts, Stroke::new(4.0 * 26.0 / 30.0, if passed < total { t.warn } else { t.ok })));
            }
            let txt = if passed < total { format!("{passed} of {total} checks pass") } else { format!("All {total} checks pass") };
            widgets::text(ui, &p, pos2(inner.left() + 36.0, c.y), Align2::LEFT_CENTER, &txt, sans(12.5, 600), t.text);
        }
        if st.viewing.is_none() && !changed.is_empty() {
            let label = if st.show_changes { "Hide on model" } else { "Show on model" };
            let fg = if st.show_changes { t.on_accent } else { t.text };
            let g = galley(ui, label, sans(12.0, 600), fg);
            let bw = 11.0 + 13.0 + 6.0 + g.size().x + 11.0;
            let br = Rect::from_min_size(pos2(inner.right() - bw, y + 1.0), vec2(bw, 28.0));
            let resp = ui.interact(br, ui.scope_id().with("bd-show"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let h = widgets::hover_css(ui, &resp);
            if st.show_changes {
                p.rect_filled(br, cr(14.0), t.accent);
            } else {
                p.rect(br, cr(14.0), alpha(t.accent_bg, h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
            }
            icons::paint(&p, icons::GIT_COMPARE_ARROWS, pos2(br.left() + 11.0 + 6.5, br.center().y), 13.0, fg);
            put(&p, pos2(br.left() + 11.0 + 13.0 + 6.0, br.center().y), Align2::LEFT_CENTER, g);
            if resp.clicked() && open {
                st.show_changes = !st.show_changes;
            }
        }
    }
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
) {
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
        return;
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
        let hv = widgets::anim_with(&lui, resp.id.with("bg"), resp.hovered(), 0.15, widgets::css_ease);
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
                let fh = widgets::hover_css(&lui, &fresp);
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

/// The build state of a file over the view: building, errors (the last good
/// build stays shown), or the file changed under unsaved edits. Returns its height.
fn status_card(ui: &mut Ui, t: &Theme, ws: Rect, top: f32, ds: &DocStatus, actions: &mut Vec<Action>) -> Option<f32> {
    let now = ui.input(|i| i.time);
    let errors = ds.latest.as_ref().map(|b| b.errors).unwrap_or(0);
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
        let title = format!("{errors} error{}{}", if errors == 1 { "" } else { "s" }, if ds.shown { " · showing the last good build" } else { " · nothing built yet" });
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

/// The faces two marks are on, and between two flat faces their gap along the
/// normal (parallel) or their angle.
#[allow(clippy::too_many_arguments)]
fn measure_card(ui: &mut Ui, t: &Theme, ws: Rect, top: f32, b: &crate::real::Build, marks: &[Vec3], faces: &[Option<(&'static str, u32)>], unit: usize) -> f32 {
    let face = |i: usize| faces.get(i).copied().flatten().and_then(|(part, f)| b.part(part).map(|p| (p, f)));
    let mut lines: Vec<(Option<&str>, String, Color32)> = vec![];
    for (i, label) in ["A", "B"].iter().enumerate() {
        if let Some((p, f)) = face(i) {
            lines.push((Some(label), p.face_name(f), t.text));
        }
    }
    let plane = |i: usize| face(i).and_then(|(p, f)| p.faces.get(f as usize)).and_then(|f| f.plane);
    if let (Some((_, n1)), Some((_, n2)), 2) = (plane(0), plane(1), marks.len()) {
        let c = n1.dot(n2).clamp(-1.0, 1.0);
        if c.abs() > 0.9999 {
            let gap = (marks[1] - marks[0]).dot(n1).abs();
            lines.push((None, format!("Parallel faces · gap {} {} along {}", length_text(gap, unit), UNITS[unit].0, direction(n1).trim_start_matches(['+', '-'])), ORANGE));
        } else {
            lines.push((None, format!("Angle between faces {:.1}°", c.acos().to_degrees()), ORANGE));
        }
    }
    let w = 420f32.min(ws.width() - 28.0);
    let h = 10.0 + lines.len() as f32 * 20.0 + 8.0;
    let r = Rect::from_min_size(pos2(ws.center().x - w / 2.0, top), vec2(w, h));
    let p = ui.painter().clone();
    widgets::card_blur(&p, r, 14.0, t.raised, Some(t.line), &t.shadow(), 14.0);
    cover(ui, r, "measure-faces");
    let mut y = r.top() + 10.0 + 10.0;
    for (label, text, color) in lines {
        let mut x = r.left() + 14.0;
        if let Some(l) = label {
            let g = galley(ui, l, sans(11.5, 700), ORANGE);
            put(&p, pos2(x, y), Align2::LEFT_CENTER, g);
            x += 16.0;
            let g = galley_elide(ui, &text, mono(12.0, 600), color, r.right() - 14.0 - x);
            put(&p, pos2(x, y), Align2::LEFT_CENTER, g);
        } else {
            let g = galley_elide(ui, &text, sans(12.5, 650), color, w - 28.0);
            put(&p, pos2(x, y), Align2::LEFT_CENTER, g);
        }
        y += 20.0;
    }
    h
}
