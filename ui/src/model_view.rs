//! The Model tab (`ModelView.svelte` + `ViewCube.svelte`): the 3D viewport with
//! its floating toolbar (assembled or exploded, section), view cube and parts menu
//! (`menu.rs`). Clicking a part opens its page in the menu, with the other parts out of
//! the way; clicking one of its features there, or a side of it here, measures that.

pub(crate) mod measure;
pub(crate) mod menu;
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
use measure::{MeasureKey, Measurement, draw_measure, measure, measure_feature};
use menu::{Ask, Menu, Place};
pub(crate) use menu::pretty;
use reveal::{Look, Target};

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

/// Length units: symbol, label, mm per unit, decimals.
pub(crate) const UNITS: [(&str, &str, f32, usize); 5] = [
    ("mm", "Millimeters", 1.0, 2),
    ("cm", "Centimeters", 10.0, 3),
    ("m", "Meters", 1000.0, 5),
    ("in", "Inches", 25.4, 3),
    ("ft", "Feet", 304.8, 4),
];

/// What the parts menu is on: its dimensions and the edges round it, and the faces themselves.
pub(crate) const ORANGE: Color32 = hex(0xf0802e);
/// A bought part's picture in the parts menu: the thing itself is in the middle of it.
const THUMB: egui::Vec2 = vec2(53.0, 30.0);
pub(crate) const PEACH: Color32 = hex(0xffb88a);

#[derive(Default)]
pub struct ModelState {
    /// 0 assembled, 1 exploded
    pub layout: usize,
    pub section: Option<Section>,
    /// The Motion tab is up: this view with its joints to move, and none of the Model tab's tools.
    motion: bool,
    /// Its joints or its exploded parts are on their way somewhere.
    moving: bool,
    /// The other tab's layout and section, for when it comes back.
    aside: (usize, Option<Section>),
    pub assembly: crate::assembly::AssemblyState,
    menu: Menu,
    hidden: HashMap<u32, HashSet<&'static str>>,
    /// What the menu's feature or faces measure, and what it was worked out for.
    measure_cache: Option<(MeasureKey, Measurement)>,
    /// The part and face under the pointer.
    hovered: Option<(&'static str, u32)>,
    /// The parts shown alone (none: all of them), and the camera's target and distance to go
    /// back to.
    alone: Vec<&'static str>,
    home: Option<(Vec3, f32)>,
    /// Designs framed with their parts in view (a file's first build refits).
    pub(crate) framed_parts: HashSet<u32>,
    pub(crate) unit: usize,
    pub(crate) views: HashMap<u32, viewer::View>,
    pub(crate) framed_for: HashMap<u32, usize>,
    pub(crate) previews: HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>,
    preview_targets: Vec<((ModelKind, u32, &'static str), viewer::Target)>,
    pick_cache: HashMap<ModelKind, Vec<PickPart>>,
    /// The camera glide (`viewOrbit`): from, to, start.
    glide: HashMap<u32, (Camera, Camera, f64)>,
    /// Each part's opacity: eases down for one to see through (`reveal::plan`), and back.
    faint: HashMap<&'static str, f32>,
    /// What the pointer is on in the parts menu.
    pub listed: Option<Target>,
    /// The same by hand, for screenshots (`PLOCEUS_ACT=hover:part.feature`).
    held: Option<Target>,
    /// What is being made visible, and the parts seen through for it.
    revealed: Option<(RevealKey, Vec<&'static str>)>,
    /// What to make visible next, and since when: passing over a row changes nothing.
    reveal_next: (Option<RevealKey>, f64),
    /// What is lit, and how much: what the menu is on, what is under the pointer, and those
    /// fading after them.
    lit: Vec<(Target, f32)>,
    /// Bought parts, drawn where they go; hidden from the toolbar.
    bought: crate::hardware::Bought,
    no_bought: bool,
    /// A `hardware` line shown by itself, the parts round it faint (and still to be framed).
    spot: Option<(usize, bool)>,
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

/// A part is in the way once it hides this share of what the menu is on.
const HIDES: f32 = 0.05;

/// The faces a feature made, and those it was merged into.
fn faces_of(part: &crate::real::Part, feature: &str) -> Vec<u32> {
    let own = |n: &str| n.split('.').next() == Some(feature);
    let made: Vec<u32> = part.faces.iter().enumerate().filter(|(_, f)| f.feature == feature).map(|(i, _)| i as u32).collect();
    // (One with no face left of its own: where it went.)
    if made.is_empty() { part.faces.iter().enumerate().filter(|(_, f)| f.merged.iter().any(|m| own(m))).map(|(i, _)| i as u32).collect() } else { made }
}

impl ModelState {
    /// The view of `design`, once its camera has stopped moving.
    pub fn at_rest(&self, design: u32) -> Option<&crate::viewer::View> {
        self.views.get(&design).filter(|v| v.still() && !self.moving && !self.glide.contains_key(&design))
    }

    /// Show where a `hardware` line's things are (none: back to all of it).
    pub fn spot(&mut self, line: Option<usize>) {
        self.spot = line.map(|l| (l, true));
        if line.is_some() {
            self.no_bought = false;
            self.layout = 0;
            self.menu.at = Place::default();
        }
    }

    /// A file was rebuilt: the menu stays where it is as far as the new build has the same
    /// part, feature and faces.
    pub fn rebuilt(&mut self, old: ModelKind, new: ModelKind) {
        self.measure_cache = None;
        self.spot = None;
        let (Some(a), Some(b)) = (crate::real::get(old), crate::real::get(new)) else {
            self.menu.at = Place::default();
            return;
        };
        let map = |part: &'static str, face: u32| -> Option<u32> {
            let f = a.part(part)?.faces.get(face as usize)?;
            let np = b.part(part)?;
            np.faces.iter().position(|g| g.feature == f.feature && g.role == f.role && g.instance == f.instance).map(|i| i as u32)
        };
        let at = &mut self.menu.at;
        at.faces = at.faces.iter().filter_map(|&(part, face)| map(part, face).map(|f| (part, f))).collect();
        at.comparing &= at.faces.len() == 1;
        match at.part.and_then(|p| b.part(p)) {
            Some(p) => at.feature = at.feature.take().filter(|f| p.feature(f).is_some()),
            None => *at = Place::default(),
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
pub(crate) const GLIDE: f32 = 0.48;

pub(crate) fn glide_at(from: &Camera, to: &Camera, k: f32) -> Camera {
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
        // `part:lid`, `part:lid.screws`: that part's page, with a feature measured.
        // `face:lid.3`, `face:lid.3+box.0`: what that face measures, or the two.
        "part" => {
            let (part, feature) = arg.split_once('.').map_or((arg, None), |(p, f)| (p, Some(f.to_string())));
            st.menu.go(Place { feature, ..Place::part(crate::real::intern(part)) }, now);
        }
        "face" => {
            let faces: Vec<(&'static str, u32)> = arg.split('+').filter_map(|x| x.rsplit_once('.')).filter_map(|(p, f)| Some((crate::real::intern(p), f.parse().ok()?))).collect();
            let kind = app.projects.iter().find(|p| p.id == id).map(|p| p.model);
            if let (Some(&(part, face)), Some(b)) = (faces.first(), kind.and_then(crate::real::get)) {
                st.menu.go(Place { faces, ..Place::face(&b, part, face) }, now);
            }
        }
        "back" => st.menu.escape(now),
        "compare" => st.menu.go(Place { comparing: true, ..st.menu.at.clone() }, now),
        "search" => st.menu.search = Some(arg.to_string()),
        "section" => st.section = if st.section.is_some() { None } else { Some(Section::default()) },
        "parts" => st.menu.open = Some(!st.menu.open.unwrap_or(true)),
        "layout" => st.layout = 1 - st.layout,
        "motion" => app.editor.tab = if app.editor.tab == "motion" { "model" } else { "motion" },
        // `hover:lid`, `hover:box.cavity`: as pointing at that row of the parts menu.
        "hover" => {
            let (part, feature) = arg.split_once('.').map_or((arg, None), |(p, f)| (p, Some(f.to_string())));
            st.held = (!part.is_empty()).then(|| Target { feature, ..Target::part(crate::real::intern(part)) });
        }
        // `joint:lid=60`: open the Motion tab with a joint moved.
        "joint" => {
            app.editor.tab = "motion";
            if let Some((j, v)) = arg.split_once('=') {
                st.assembly.values.insert(j.to_string(), v.parse().unwrap_or(0.0));
            }
        }
        // `moves:axle`: with the parts it moves folded out.
        "moves" => {
            app.editor.tab = "motion";
            st.assembly.unfolded = Some(arg.to_string());
        }
        // `play:axle`: open the Motion tab with a joint turning by itself.
        "play" => {
            app.editor.tab = "motion";
            st.assembly.playing.insert(arg.to_string(), true);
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
    /// The part's features, by name.
    features: Vec<String>,
}

enum Action {
    /// Show the Code tab (a build's errors).
    OpenCode,
}

/// `fmt` in ModelView: one decimal below 100.
fn fmt(v: f32) -> String {
    if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }
}

/// Millimetres: two decimals below 100, one above.
fn mm(v: f32) -> String {
    if v.abs() >= 100.0 { format!("{v:.1}") } else { format!("{v:.2}") }
}

pub(crate) fn length_text(d: f32, unit: usize) -> String {
    let (sym, _, scale, dec) = UNITS[unit];
    let s = trimmed(if sym == "mm" { mm(d) } else { format!("{:.*}", dec, d / scale) });
    if s == "-0" { "0".into() } else { s }
}

/// Without the zeros at its end: "7.20" → "7.2", "11.00" → "11".
pub(crate) fn trimmed(s: String) -> String {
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
    let doc_status = app.docs.get(&project.id).map(|d| DocStatus {
        latest: d.latest.clone(),
        building: d.building(),
        // A good build on screen that is not the latest (a first build with errors has none).
        shown: d.shown.and_then(|rev| crate::real::get(ModelKind::File { id: d.id, rev })).is_some_and(|b| b.errors == 0 && d.latest.as_ref().is_none_or(|l| !std::sync::Arc::ptr_eq(l, &b))),
        conflict: d.conflict,
    });
    let menu_up = app.menu.is_some() || app.details.is_some();
    let (Some(rs), Some(renderer)) = (app.rs.clone(), app.renderer.as_mut()) else { return };
    let st = &mut app.editor.model;
    // (Fading out for another tab, the view stays the one it was.)
    let motion = match app.editor.tab {
        "motion" => true,
        "model" => false,
        _ => st.motion,
    };
    if st.motion != motion {
        st.motion = motion;
        std::mem::swap(&mut st.layout, &mut st.aside.0);
        std::mem::swap(&mut st.section, &mut st.aside.1);
    }
    let mut actions = vec![];
    let bought_rows: Vec<(crate::hardware::Row, crate::hardware::Picture)> = real
        .as_ref()
        .map(|b| crate::hardware::rows(b))
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let pic = app.editor.hardware.picture(&ctx, &r, THUMB, 0.2, Color32::TRANSPARENT);
            (r, pic)
        })
        .collect();

    let infos = renderer.parts_info(&rs.device, kind, project.theme);
    let listed = data::parts(kind);
    let rows: Vec<PartRow> = infos
        .iter()
        .map(|(name, reference, lo, hi)| {
            let d = listed.iter().find(|p| p.name == *name);
            let features = real.as_ref().and_then(|b| b.part(name)).map(|p| p.features.iter().map(|f| f.name.clone()).collect()).unwrap_or_default();
            PartRow {
                name,
                label: pretty(name),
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
    if has_parts && !st.menu.at.parts().iter().all(|p| rows.iter().any(|r| r.name == *p)) {
        st.menu.at = Place::default();
    }
    // Parts to pull apart in the exploded view.
    let can_explode = printed > 1;
    // (Once the parts are in: a file's first build lands after the view opens.)
    if has_parts && !can_explode {
        st.layout = 0;
    }

    // ------------------------------------------------ keys
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    // The cards and tools over the view leave for a screenshot, by the edge each is at.
    let away = app.editor.away;
    let here = 1.0 - away;
    if !typing && has_parts && !motion && !menu_up && ui.input(|i| i.key_pressed(egui::Key::Escape) && !i.modifiers.any()) {
        st.menu.escape(now);
    }

    // ------------------------------------------------ scene
    let hidden = st.hidden.entry(project.id).or_default().clone();
    // `motionWeight`: the joints are posed only in the Motion tab (Model shows the
    // design at rest), easing in and out over 220ms (cubicOut).
    let weight = widgets::tween(&ctx, ui.scope_id().with("motion-weight"), if motion { 1.0 } else { 0.0 }, 0.22, widgets::cubic_out);
    // The exploded view: the printed parts glide apart from the middle and back
    // (650ms, ease in and out), the camera gliding to frame where they end up.
    let ek = widgets::tween(&ctx, ui.scope_id().with(("explode", project.id)), if st.layout == 1 { 1.0 } else { 0.0 }, 0.65, widgets::cubic_in_out);
    let explode_now = explode_offsets(&rows, ek);
    st.moving = [(weight, motion), (ek, st.layout == 1)].iter().any(|(k, on)| *k != if *on { 1.0 } else { 0.0 });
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
    let offsets = add_poses(explode_now.clone());
    // Where the parts are headed, for framing, the section's span and the view cube.
    let target_offsets = add_poses(explode_offsets(&rows, if st.layout == 1 { 1.0 } else { 0.0 }));
    // Measurements are of the design as assembled (posed, not pulled apart).
    let pose_offsets = add_poses(vec![]);
    let rotations: Vec<(&'static str, glam::Quat)> = poses.iter().map(|(n, q, _)| (*n, *q)).collect();
    // The part the menu is on is shown alone, with the one it is compared to: the rest fade
    // out, and back in, thin, while a face to compare to is picked.
    let alone: Vec<&'static str> = if motion || rows.len() < 2 { vec![] } else { st.menu.at.parts() };
    let alone = if alone.iter().any(|p| hidden.contains(p)) { vec![] } else { alone };
    let comparing = st.menu.at.comparing && !motion;
    let shown = |r: &PartRow| !hidden.contains(r.name) && (alone.is_empty() || comparing || alone.contains(&r.name));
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
        let to = if alone.is_empty() { frame_box(clo, chi, Camera::iso().dir()) } else { frame_parts(&rows, &target_offsets, &alone, &view.cam) };
        st.glide.insert(project.id, (view.cam, to, now));
        st.framed_for.insert(project.id, st.layout);
        st.home = None;
    }
    // A part shown alone is framed too, from the side it is seen from; going back to all of
    // them, so is what was in view before.
    if st.alone != alone && has_parts {
        let to = if alone.is_empty() {
            let (target, dist) = st.home.take().unwrap_or_else(|| {
                let all = frame_box(clo, chi, view.cam.dir());
                (all.target, all.dist)
            });
            Camera { target, dist, ..view.cam }
        } else {
            if st.alone.is_empty() {
                let c = st.glide.get(&project.id).map_or(view.cam, |g| g.1);
                st.home = Some((c.target, c.dist));
            }
            frame_parts(&rows, &target_offsets, &alone, &view.cam)
        };
        st.glide.insert(project.id, (view.cam, to, now));
        st.alone = alone.clone();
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

    // ------------------------------------------------ what the parts menu points at
    st.pick_cache.entry(kind).or_insert_with(|| pick_parts(kind));
    let pointed = st.held.clone().or_else(|| st.listed.clone()).filter(|p| rows.iter().any(|r| r.name == p.part && shown(r)));
    let over = st.hovered.filter(|(p, _)| rows.iter().any(|r| r.name == *p && shown(r)));
    let depth = if motion { 0 } else { st.menu.at.depth() };
    // What the menu is on stays in sight while the pointer is elsewhere. (Its own part turns
    // see-through only if it hides it whole: the edges of a hole show where it is.)
    let on: Vec<Target> = match &st.menu.at {
        _ if motion => vec![],
        at if !at.faces.is_empty() => at.faces.iter().map(|&(part, face)| Target { face: Some(face), ..Target::part(part) }).collect(),
        Place { part: Some(part), feature: Some(f), .. } => vec![Target { feature: Some(f.clone()), ..Target::part(part) }],
        _ => vec![],
    };
    // (Only on a part's page: among all the parts nothing gives way, they just light up.)
    let (in_list, look) = (pointed.is_some(), |own| Look { cam: view.cam, clip, share: HIDES, own });
    let mut next = pointed
        .clone()
        .map(|t| (t, look(0.15)))
        .or(on.first().map(|t| (t.clone(), look(0.03))))
        .filter(|_| depth > 0)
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
                        Some(reveal::Body { name: r.name, reference: r.reference || (!alone.is_empty() && !alone.contains(&r.name)), tris: &p.tris, lo: r.lo, hi: r.hi, rot, off: find(&target_offsets) })
                    })
                    .collect();
                let of: Option<HashSet<usize>> = lit_faces(real.as_deref(), &key.target).and_then(|faces| {
                    let faces: HashSet<u32> = faces.into_iter().collect();
                    let p = picks.iter().find(|p| p.name == key.target.part)?;
                    Some(p.face.iter().enumerate().filter(|(_, f)| faces.contains(f)).map(|(i, _)| i).collect())
                });
                let faint = reveal::plan(key.target.part, of.as_ref(), &bodies, &key.look);
                (key, faint)
            });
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
        let through = st.revealed.as_ref().is_some_and(|(_, faint)| faint.contains(&r.name));
        let v = st.faint.entry(r.name).or_insert(1.0);
        ease(v, if through { 0.2 } else { 1.0 });
        // The parts not shown alone go, and come back, with the camera's glide.
        let aside = !alone.is_empty() && !alone.contains(&r.name);
        let there: f32 = if aside && comparing { 0.22 } else if aside { 0.0 } else { 1.0 };
        let there = if st.spot.is_some() { there.min(0.16) } else { there };
        let v = *v * widgets::tween(&ctx, ui.scope_id().with(("aside", project.id, r.name)), there, 0.36, widgets::cubic_in_out);
        if v < 1.0 {
            opacity.push((r.name, v));
        }
    }
    // Lit: what the menu is on, and what is pointed at, in it or in the view: a part among the
    // others, a face on a page further in.
    let over = over.map(|(part, face)| {
        let feature = real.as_ref().and_then(|b| b.part(part)?.faces.get(face as usize)).map(|f| f.feature.clone()).filter(|f| !f.is_empty());
        if depth == 0 { Target::part(part) } else { Target { part, feature, face: Some(face) } }
    });
    let mut light: Vec<(Target, f32)> = vec![];
    // (A face of the measured feature stands out from the rest of it.)
    let within = pointed.as_ref().or(over.as_ref()).is_some_and(|p| p.face.is_some());
    light.extend(on.into_iter().map(|t| {
        let k = if within && t.face.is_none() { 0.45 } else { 1.0 };
        (t, k)
    }));
    // (Stronger from the menu, where the eye still has to find it.)
    if let Some((t, k)) = pointed.clone().map(|t| (t, 1.0)).or(over.clone().map(|t| (t, 0.65)))
        && !light.iter().any(|l| l.0.part == t.part && l.0.face == t.face && (t.face.is_some() || l.0.feature == t.feature))
    {
        light.push((t, k));
    }
    for (l, _) in &light {
        if !st.lit.iter().any(|x| x.0 == *l) {
            st.lit.push((l.clone(), 0.0));
        }
    }
    for (what, k) in &mut st.lit {
        ease(k, light.iter().find(|l| l.0 == *what).map_or(0.0, |l| l.1));
    }
    st.lit.retain(|(what, k)| *k > 0.0 || light.iter().any(|l| l.0 == *what));
    let (mut tints, mut glows, mut outlines) = (vec![], vec![], vec![]);
    // (Faces over the features they are in. The newest last: there is room for a few at once.)
    let mut order: Vec<&(Target, f32)> = st.lit.iter().collect();
    order.sort_by_key(|(what, _)| what.face.is_some());
    for (what, k) in order.into_iter().rev().take(8).rev() {
        match lit_faces(real.as_deref(), what).filter(|f| !f.is_empty()) {
            None => {
                tints.push((what.part, PEACH, 0.75 * k));
                // (A reference is too pale for a tint alone to show.)
                if rows.iter().any(|r| r.name == what.part && r.reference)
                    && let Some(p) = real.as_ref().and_then(|b| b.part(what.part))
                {
                    glows.push((what.part, (0..p.faces.len() as u32).collect(), PEACH, 0.75 * k));
                }
            }
            Some(faces) => {
                outlines.push((what.part, faces.clone(), ORANGE, *k));
                glows.push((what.part, faces, PEACH, 0.85 * k));
            }
        }
    }
    let has_bought = real.as_deref().is_some_and(crate::hardware::has_placed);
    let bought = match &real {
        Some(b) if has_bought && !st.no_bought => {
            let lit = st.spot.map(|s| s.0).or(st.menu.line.filter(|_| depth == 0 && !motion));
            st.bought.surfaces(&rs.device, &ctx, kind, b, lit.map(|l| (l, ORANGE)), |i| bought_rows.iter().any(|(r, _)| r.line == i && hidden.contains(r.part.unwrap_or(r.key))))
        }
        _ => vec![],
    };
    if let (Some((line, true)), Some(b)) = (st.spot, &real) {
        if let Some((lo, hi)) = crate::hardware::bounds(b, line) {
            let to = frame_box(lo, hi, view.cam.dir());
            st.glide.insert(project.id, (view.cam, to, now));
        }
        st.spot = Some((line, false));
    }
    let o = RenderOpts {
        bought,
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
        tints,
        glows,
        outlines,
        pixels: ctx.pixels_per_point(),
        ..Default::default()
    };
    let resp = ui.interact(ws, ui.scope_id().with("viewport"), Sense::click_and_drag());
    if resp.dragged() || (resp.hovered() && ui.input(crate::viewer::gesturing)) {
        st.glide.remove(&project.id);
    }
    if resp.clicked() || (st.spot.is_some() && !menu_up && ui.input(|i| i.key_pressed(egui::Key::Escape))) {
        st.spot = None;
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

    // ------------------------------------------------ picking and measuring
    // What is under the pointer (not while orbiting).
    let picks = &st.pick_cache[&kind];
    let hit = resp.hover_pos().filter(|_| !resp.dragged() && !motion).and_then(|pos| {
        let (o, d) = cam.ray(pos - ws.min.to_vec2(), ws.size());
        // (Of the parts left thin while comparing, only what shows past the ones in view.)
        let behind = |n: &str| !alone.is_empty() && !alone.contains(&n);
        pick(picks, &offsets, &rotations, |n| rows.iter().any(|r| r.name == n && shown(r)), behind, clip, o, d).map(|(part, face, _)| (part, face))
    });
    if st.hovered != hit {
        st.hovered = hit;
        ctx.request_repaint();
    }
    // A click opens the part, then measures its sides; on nothing, it goes back.
    if resp.clicked()
        && !motion
        && let Some(b) = real.as_deref()
    {
        let to = st.menu.at.clicked(b, hit);
        if hit.is_some() {
            st.menu.open = Some(true);
        }
        st.menu.go(to, now);
    }
    let mut measurement = None;
    let at = &st.menu.at;
    // The whole feature, when none of its faces is picked.
    let feature = at.part.zip(at.feature.clone()).filter(|_| at.faces.is_empty());
    if !motion && (!at.faces.is_empty() || feature.is_some()) {
        let key = MeasureKey::new(kind, &at.faces, feature.clone(), &rotations, &pose_offsets);
        if st.measure_cache.as_ref().is_none_or(|(k, _)| *k != key) {
            let m = match &feature {
                Some((part, f)) => real.as_deref().and_then(|b| measure_feature(picks, b, part, &faces_of(b.part(part)?, f), &rotations, &pose_offsets)).unwrap_or_default(),
                None => measure(picks, real.as_deref(), &at.faces, &rotations, &pose_offsets),
            };
            st.measure_cache = Some((key, m));
        }
        measurement = st.measure_cache.as_ref().map(|c| c.1.clone());
    }
    // Its dimensions fade in on the model with each new measurement, and out with the last.
    // (Not where the part itself is hidden.)
    let drawn = measurement.is_some() && !st.menu.at.parts().iter().any(|p| hidden.contains(p));
    let dims_at = widgets::appeared(&ctx, ui.scope_id().with(("dims", &st.menu.at.faces, &feature)), drawn);
    let dims = widgets::transition(&ctx, ui.scope_id().with("dims"), drawn, 0.18, widgets::cubic_out);
    if let (Some(k), Some((_, m))) = (dims, &st.measure_cache) {
        let explode_of = |n: &str| explode_now.iter().find(|o| o.0 == n).map_or(Vec3::ZERO, |o| o.1);
        let k = k * dims_at.map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.2, widgets::ease));
        draw_measure(ui, &t, ws, &cam, m, &explode_of, st.unit, k * here);
    }

    // ------------------------------------------------ cursor
    // `viewer.js`: OrbitControls' `cursorStyle = "grab"` shows grab over the view
    // and grabbing while it orbits or pans. A part shows the pointer: it opens. The cards
    // and tools drawn over the view below set their own cursors after this one.
    if resp.dragged() || resp.is_pointer_button_down_on() {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() && hit.is_some() {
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
        c.multiply_opacity(k * here);
        (c, vec2(0.0, 8.0 * (1.0 - k)))
    };
    // Out past the view's edge for a screenshot, `by` that far, and no further over what is beside it.
    let leave = |ui: &mut Ui, rise: egui::Vec2, by: egui::Vec2| {
        let to = rise + by * away;
        if away > 0.0 {
            ui.set_clip_rect(ws.intersect(ui.clip_rect()).translate(-to));
        }
        egui::emath::TSTransform::from_translation(to)
    };
    // The Model tab's tools fade out for the Motion tab, and back.
    let tools = widgets::tween(&ctx, ui.scope_id().with("model-tools"), if motion { 0.0 } else { 1.0 }, 0.22, widgets::ease);
    // The parts menu is at the top left, and the cube at the top right: the toolbar and the cards
    // under it are in the middle of the view, or as near to it as clears them.
    let (menu_w, menu_k) = st.menu.beside;
    let menu_w = if has_parts { (14.0 + menu_w) * tools } else { 0.0 };
    let bar_w = toolbar_width(ui, can_explode, has_bought);
    let bar_x = between(ws, menu_w, 14.0 + 118.0, bar_w);
    // (With no room for it up there, it is at the bottom, and the menu stops short of it.)
    let low = has_parts && bar_x.is_none();
    let bar_at = match bar_x {
        Some(x) => pos2(x - bar_w / 2.0, ws.top() + 14.0),
        // Down and out for a screenshot, as the rest of the tools go up.
        None => pos2(ws.center().x - bar_w / 2.0, ws.bottom() - 14.0 - 34.0 + 210.0 * away),
    };
    // (Folded, the menu is over the cards, not beside them.)
    let card_room = |w: f32| match between(ws, menu_w * menu_k, 0.0, w) {
        Some(x) => Rect::from_center_size(pos2(x, ws.center().y), vec2(w + 28.0, ws.height())),
        None if ws.width() - menu_w * menu_k > 300.0 => Rect::from_min_max(pos2(ws.left() + menu_w * menu_k, ws.top()), ws.max),
        None => ws,
    };
    if away >= 1.0 {
        // All of it is out of the way.
    } else if has_parts {
        let (mut tui, rise) = rise_ui(ui, "toolbar", 0.4);
        let tf = leave(&mut tui, rise, vec2(0.0, -150.0));
        tui.with_visual_transform(tf, |ui| {
            if tools > 0.0 {
                let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt("model-tools"));
                bar.multiply_opacity(tools);
                if motion {
                    bar.disable();
                }
                toolbar(&mut bar, &t, bar_at, st, can_explode, has_bought);
            }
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
        let (mut hui, rise) = rise_ui(ui, "hint", 0.5);
        let tf = leave(&mut hui, rise, vec2(0.0, 60.0));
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
    // Cards stacked under the toolbar: the build status and the section card (flying from
    // y−5 and back, `fly` 180ms cubicOut, playing its outro with the state it had).
    let mut iy = ws.top() + 60.0;
    let mut motion_top = 14.0;
    let mut cards = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt("cards"));
    cards.multiply_opacity(here);
    if away < 1.0
        && let Some(ds) = &doc_status
        && let Some(h) = status_card(&mut cards, &t, card_room(396.0), iy, ds, &mut actions)
    {
        iy += h + 8.0;
        // Where the build status, in the middle, would run into the motion card, that goes under it.
        if ws.width() < 1040.0 {
            motion_top = iy - ws.top();
        }
    }
    if away < 1.0 {
        section_overlay(&mut cards, &t, card_room(388.0), iy, &mut st.section, &mut st.section_last, (clo, chi));
    }

    // ------------------------------------------------ the parts menu
    let menu_open = st.menu.open.unwrap_or(st.section.is_none() && ws.width() >= 720.0);
    // It rises (`rise 240ms var(--ease)`), as the editor mounts.
    let (mut asks, mut custom, mut details) = (vec![], None, None);
    if tools == 0.0 || away >= 1.0 {
        if !motion {
            st.listed = None;
        }
    } else if has_parts {
        let k = widgets::play(&ctx, mounted, 0.0, 0.24, widgets::ease);
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt("parts"));
        cui.multiply_opacity(k * tools * here);
        if motion {
            cui.disable();
        }
        let room = if low { ws.with_max_y(ws.bottom() - 34.0 - 14.0) } else { ws };
        let none = HashSet::new();
        let shown = menu::Shown {
            t: &t,
            project: &project,
            rows: &rows,
            hardware: &bought_rows,
            build: real.as_deref(),
            previews: &st.previews,
            hidden: st.hidden.get(&project.id).unwrap_or(&none),
            lit: over.as_ref(),
            measured: measurement.as_ref(),
            unit: st.unit,
        };
        let tf = leave(&mut cui, vec2(0.0, 8.0 * (1.0 - k)), vec2(-340.0, 0.0));
        let (on, asked) = cui.with_visual_transform(tf, |ui| menu::show(ui, &shown, room, &mut st.menu, menu_open)).inner;
        asks = asked;
        if on != st.listed {
            st.listed = on;
            ctx.request_repaint();
        }
    }
    for a in asks {
        ctx.request_repaint();
        match a {
            Ask::Go(to) => {
                // (Opening a hidden part from the list shows it.)
                if st.menu.at.depth() == 0
                    && let Some(p) = to.part
                {
                    st.hidden.entry(project.id).or_default().remove(p);
                }
                st.menu.go(to, now);
            }
            Ask::Eye(part) => {
                let hidden = st.hidden.entry(project.id).or_default();
                if !hidden.remove(part) {
                    hidden.insert(part);
                }
            }
            Ask::Details(line, at) => details = bought_rows.iter().find(|r| r.0.line == line).map(|r| (r.0.clone(), at)),
            Ask::Unit(pos) => {
                let unit = st.unit;
                let items = UNITS.iter().enumerate().map(|(i, u)| MenuItem::plain(format!("{} ({})", u.1, u.0)).checked(i == unit)).collect();
                custom = Some(("length-unit", items, pos));
            }
        }
    }
    if let Some((row, at)) = details {
        crate::hardware::detail::open(app, ui.ctx(), row, at, at);
    }
    if let Some((key, items, pos)) = custom {
        app.open_custom_menu(ui.ctx(), key, items, pos, false);
    }

    if motion || app.editor.model.assembly.shown() {
        // A part pointed at in the motion card lights up, as in the parts menu.
        let on = crate::assembly::show(app, ui, ws, motion, motion_top).map(Target::part);
        if motion && app.editor.model.listed != on {
            app.editor.model.listed = on;
            ctx.request_repaint();
        }
    }
    for a in actions {
        match a {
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

/// The camera of `cam`'s side that frames `parts` where `offsets` puts them, with room for their
/// dimensions round them.
fn frame_parts(rows: &[PartRow], offsets: &[(&'static str, Vec3)], parts: &[&'static str], cam: &Camera) -> Camera {
    let (lo, hi) = content_box(rows, offsets, |r| parts.contains(&r.name));
    let radius = ((hi - lo).length() / 2.0).max(1.5);
    Camera { target: (lo + hi) / 2.0, dist: (radius / 16f32.to_radians().sin() * 1.35).max(5.0), ..*cam }
}

/// The faces to light for `what`; none for a whole part.
fn lit_faces(build: Option<&crate::real::Build>, what: &Target) -> Option<Vec<u32>> {
    match (what.face, &what.feature) {
        (Some(f), _) => Some(vec![f]),
        (None, Some(f)) => Some(faces_of(build?.part(what.part)?, f)),
        (None, None) => None,
    }
}

/// A part's triangles for picking and measuring, each mapped to its B-rep face.
pub(crate) struct PickPart {
    pub name: &'static str,
    pub reference: bool,
    pub tris: Vec<[Vec3; 3]>,
    pub face: Vec<u32>,
}

fn pick_parts(kind: ModelKind) -> Vec<PickPart> {
    let Some(b) = crate::real::get(kind) else { return vec![] };
    b.parts.iter().map(|p| PickPart { name: p.name, reference: p.reference, tris: p.tris.clone(), face: p.tri_face.clone() }).collect()
}

/// A file's build state, for the status card over the view.
struct DocStatus {
    latest: Option<std::sync::Arc<crate::real::Build>>,
    building: Option<f64>,
    shown: bool,
    conflict: bool,
}

/// Closest hit of a ray with the shown parts' triangles (section-clipped): the part, the face and
/// how far off. Those `behind` are only hit where no other is.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pick(parts: &[PickPart], offsets: &[(&'static str, Vec3)], rotations: &[(&'static str, glam::Quat)], shown: impl Fn(&str) -> bool, behind: impl Fn(&str) -> bool, clip: Option<(Vec3, f32)>, o: Vec3, d: Vec3) -> Option<(&'static str, u32, f32)> {
    let mut best: Option<((bool, bool, f32), (&'static str, u32))> = None;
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
            let rank = (behind(name), pp.reference, dist);
            if dist <= 0.0 || best.as_ref().is_some_and(|b| b.0 <= rank) {
                continue;
            }
            let hit = o + d * dist;
            if let Some((n, k)) = clip {
                if hit.dot(n) > k {
                    continue;
                }
            }
            best = Some((rank, (pp.name, pp.face[ti])));
        }
    }
    best.map(|((.., dist), (part, face))| (part, face, dist))
}

// ---------------------------------------------------------------- toolbar

/// The middle of something `w` wide in the view: the view's own middle, or as near to it as clears
/// what takes `left` and `right` of its sides. None if it does not fit between them.
fn between(ws: Rect, left: f32, right: f32, w: f32) -> Option<f32> {
    const GAP: f32 = 6.0;
    let (lo, hi) = (ws.left() + left + GAP + w / 2.0, ws.right() - right - GAP - w / 2.0);
    (lo <= hi).then(|| ws.center().x.clamp(lo, hi))
}

const LAYOUTS: [SegOpt; 2] = [SegOpt::label("Assembled"), SegOpt::label("Exploded")];

/// How far the layout control is shown: it goes for a design of one part.
fn layout_shown(ui: &Ui, can_explode: bool) -> f32 {
    widgets::tween(ui.ctx(), egui::Id::NULL.with("layout-seg"), if can_explode { 1.0 } else { 0.0 }, 0.24, widgets::ease)
}

/// The layout control's room in the toolbar's pill, with the rule after it.
fn layout_width(ui: &Ui, can_explode: bool) -> f32 {
    (widgets::segmented_width(ui, &LAYOUTS, true) + 3.0) * layout_shown(ui, can_explode)
}

fn toolbar_width(ui: &Ui, can_explode: bool, bought: bool) -> f32 {
    layout_width(ui, can_explode) + if bought { 34.0 + 31.0 } else { 34.0 }
}

/// One pill: assembled or exploded, for designs of more than one part, then the section tool and,
/// for designs with bought parts to draw, whether those show.
fn toolbar(ui: &mut Ui, t: &Theme, at: Pos2, st: &mut ModelState, can_explode: bool, bought: bool) {
    let lead = layout_width(ui, can_explode);
    let on = st.section.is_some();
    let mut tools = vec![Some((icons::SCISSORS, on, if on { "Remove section" } else { "Section view" }))];
    if bought {
        tools.push(Some((icons::SCREW, st.no_bought, if st.no_bought { "Show hardware" } else { "Hide hardware" })));
    }
    let (pill, clicked) = tools_pill(ui, t, at, lead, &tools, "tools");
    match clicked {
        Some(0) => st.section = if on { None } else { Some(Section::default()) },
        Some(_) => st.no_bought = !st.no_bought,
        None => {}
    }
    // The control's thumb slides over (and the parts glide) as it changes; with one part it fades
    // and the pill shrinks to the tool.
    let sk = layout_shown(ui, can_explode);
    if sk > 0.0 {
        let mut layout = st.layout;
        let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt("layout-seg-ui"));
        sui.multiply_opacity(sk);
        if !can_explode {
            sui.disable();
        }
        if sk < 1.0 {
            sui.set_clip_rect(pill.intersect(ui.clip_rect()));
        }
        let x = pill.left() + lead - 2.0;
        sui.painter().line_segment([pos2(x, pill.center().y - 8.0), pos2(x, pill.center().y + 8.0)], Stroke::new(1.0, t.line2));
        widgets::segmented_with(&mut sui, at, Align2::LEFT_TOP, "layout", &LAYOUTS, &mut layout, true, true);
        if can_explode {
            st.layout = layout;
        }
    }
}

/// The view's tools pill (`.tools`): round 28px tools on a raised, blurred
/// pill, 3px padding and gaps; `None` is a divider. Shared by the model and
/// simulation views. `lead` is left free before the tools. Returns the pill and the index of the tool clicked.
pub(crate) fn tools_pill(ui: &mut Ui, t: &Theme, at: Pos2, lead: f32, tools: &[Option<(&'static str, bool, &'static str)>], salt: &str) -> (Rect, Option<usize>) {
    let n_tools = tools.iter().filter(|x| x.is_some()).count();
    let w = lead + 6.0 + n_tools as f32 * 28.0 + (tools.len() - n_tools) as f32 * 5.0 + (tools.len().max(1) - 1) as f32 * 3.0;
    let pill = Rect::from_min_size(at, vec2(w, 34.0));
    let p = ui.painter().clone();
    // `.tools { background: var(--raised); backdrop-filter: blur(12px); box-shadow: var(--shadow-sm) }`.
    widgets::shadows(&p, pill, cr(17.0), &t.shadow_sm());
    cover(ui, pill, salt);
    widgets::backdrop_blur(&p, pill, 17.0, 12.0);
    p.rect_filled(pill, cr(17.0), t.raised);
    let mut x = pill.left() + lead + 3.0;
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
    let to2 = |v: Vec3| c + vec2(v.x, v.y) * crate::simulation::CUBE;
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
    let font = sans(14.0, 650);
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

// ---------------------------------------------------------------- cards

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
    let w = 4.0 + seg_w + 8.0 + 150.0 + 8.0 + at_w + 8.0 + 28.0 + 2.0 + 28.0 + 8.0;
    let r = Rect::from_min_size(pos2(ws.center().x - w / 2.0, top), vec2(w, 44.0));
    let p = ui.painter().clone();
    // `.section-card`: backdrop-filter blur(14px).
    widgets::card_blur(&p, r, 22.0, t.raised, Some(t.line), &t.shadow(), 14.0);
    cover(ui, r, "section");
    let cy = r.center().y;
    // X / Y / Z: a small segmented with 26px square options.
    let seg = Rect::from_min_size(pos2(r.left() + 5.0, cy - 17.0), vec2(seg_w, 34.0));
    p.rect(seg, cr(17.0), t.track(), Stroke::new(1.0, t.line), StrokeKind::Inside);
    let tx = widgets::tween(ui.ctx(), ui.scope_id().with("sec-axis"), s.axis as f32, 0.32, widgets::ease);
    let thumb = Rect::from_min_size(pos2(seg.left() + 4.0 + tx * 26.0, seg.top() + 4.0), vec2(26.0, 26.0));
    widgets::shadows(&p, thumb, cr(13.0), &t.shadow_sm());
    p.rect(thumb, cr(13.0), t.thumb(), Stroke::new(1.0, t.line2), StrokeKind::Inside);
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
    p.rect_filled(Rect::from_min_max(track.min, pos2(kx, track.max.y)), cr(2.0), t.slider);
    p.circle(pos2(kx, cy), 8.0, t.slider, Stroke::new(2.0, t.surface));
    widgets::text(ui, &p, pos2(sl.right() + 8.0, cy), Align2::LEFT_CENTER, &at_text, mono(11.5, 500), t.muted);
    // Flip and remove.
    let fx = sl.right() + 8.0 + at_w + 8.0 + 14.0;
    for (i, (ic, tip)) in [(icons::FLIP_VERTICAL2, "Keep the other side"), (icons::X, "Remove section")].iter().enumerate() {
        let c = pos2(fx + i as f32 * 30.0, cy);
        let br = Rect::from_center_size(c, vec2(28.0, 28.0));
        let resp = ui.interact(br, ui.scope_id().with(("sec-btn", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(*tip);
        let h = widgets::hover_css(ui, &resp);
        // The cross is on a faint round of its own, stronger under the pointer.
        p.rect_filled(br, cr(14.0), if i == 0 { alpha(t.bg2, h) } else { alpha(t.text, 0.07 + 0.05 * h) });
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
        // (A part with no material is built all the same.)
        let whole = b.diags.iter().filter(|d| d.error).all(|d| d.code == "E0622");
        let title = format!("{errors} error{}{}", if errors == 1 { "" } else { "s" }, if whole { "" } else { " · what failed is missing" });
        (icons::TRIANGLE_ALERT, t.bad, title, first)
    } else if ds.conflict {
        (icons::CIRCLE_ALERT, t.warn, "File changed on disk".to_string(), "Your unsaved edits are kept; revert in the Code tab to take the file.".to_string())
    } else {
        (icons::LOADER_CIRCLE, t.muted, "Building…".to_string(), String::new())
    };
    let w = 396f32.min(ws.width() - 28.0);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_toolbar_clears_what_is_beside_it() {
        let view = |w: f32| Rect::from_min_size(pos2(100.0, 50.0), vec2(w, 800.0));
        // In the middle where there is room, against the menu where there is less, else not there.
        assert_eq!(between(view(1000.0), 314.0, 132.0, 220.0), Some(600.0));
        assert_eq!(between(view(700.0), 314.0, 132.0, 220.0), Some(100.0 + 314.0 + 6.0 + 110.0));
        assert_eq!(between(view(600.0), 314.0, 132.0, 220.0), None);
    }
}
