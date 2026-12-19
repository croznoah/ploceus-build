//! History stage tab: the design's 3D view, with the saved versions in a panel
//! floating on the right (`History.svelte`: newest first, grouped by day, each
//! with its thumbnail, a rail connecting the dots, an optional simulation chip,
//! and hover shortcuts). Picking a version previews it in the view under a bar
//! (the old `Panel.svelte` preview: this version, the current design, or both
//! overlaid, and Restore). Dummy versions stand in for the version store.

use egui::{Align2, Color32, CursorIcon, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::theme::{Theme, hex, mix, sans};
use crate::viewer::{Camera, RenderOpts, View};
use crate::widgets::{self, MenuItem, SegOpt, cr, galley, galley_lh, put, theme};

#[derive(Default)]
pub struct HistoryState {
    /// The version picked for preview, per design (none: the current one).
    selected: Option<(u32, usize)>,
    /// While previewing: 0 this version, 1 the current design, 2 both overlaid.
    compare: usize,
    /// The 3D view, and what its camera was framed for (design, model, view size and panel inset).
    view: View,
    fit_key: Option<(u32, ModelKind, [i32; 3])>,
    /// View cube: its drag, and the turn to a face.
    cube_drag: Option<(Pos2, bool)>,
    tween: Option<(f64, Camera, Camera)>,
    /// What the view showed last frame, and the frame before a change fading out over it.
    shown: Option<(Option<usize>, usize, ModelKind, RenderOpts)>,
    prev: Option<(View, ModelKind, RenderOpts, f64)>,
    /// The version the preview bar shows (kept while it closes).
    bar_for: Option<usize>,
    /// The version the open context menu is for, with its actions.
    menu_for: Option<(usize, Vec<Act>)>,
    /// When the version list (re)mounted, for the rise animation.
    enter_at: f64,
    /// The design the list shows, and the pass it was last drawn in.
    list_for: Option<u32>,
    last_pass: u64,
    /// The thumbnail texture drawn, and since when (its fade-in).
    thumb: Option<(u32, Option<egui::TextureId>, f64)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Preview,
    Compare,
    OpenChat,
    CopyPrompt,
    CopySummary,
}

// ---------------------------------------------------------------- dummy versions

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Turn,
    BeforeRestore,
    Restore,
    Initial,
    Params,
}

#[derive(Clone, Copy, PartialEq)]
enum Level {
    Good,
    Fair,
    Bad,
}

struct Sim {
    level: Level,
    kind: &'static str,
    text: &'static str,
}

struct Version {
    day: &'static str,
    kind: Kind,
    headline: &'static str,
    prompt: &'static str,
    time: &'static str,
    sim: Option<Sim>,
    chat: bool,
    thumb: bool,
}

fn turn(day: &'static str, headline: &'static str, prompt: &'static str, time: &'static str) -> Version {
    Version { day, kind: Kind::Turn, headline, prompt, time, sim: None, chat: true, thumb: true }
}

fn system(day: &'static str, kind: Kind, headline: &'static str, time: &'static str) -> Version {
    Version { day, kind, headline, prompt: "", time, sim: None, chat: false, thumb: kind != Kind::Initial }
}

/// Newest first.
fn versions(kind: ModelKind) -> Vec<Version> {
    const WED: &str = "Wednesday, December 16";
    match kind {
        ModelKind::SensorBox => vec![
            Version {
                sim: Some(Sim { level: Level::Good, kind: "Static", text: "Holds · 7× margin" }),
                ..turn(
                    WED,
                    "Ran print-aware FEA studies on both the box (33.2 g printed) and lid (10.1 g printed) using PETG properties; both hold a 30 N strap load with a 7× safety margin.",
                    "Check that the box and lid survive the strap load when printed in PETG.",
                    "3:11 PM",
                )
            },
            turn(
                WED,
                "Designed a two-part bike downtube telemetry sensor enclosure with a full-length sliding top door and a saddle base for a 31.8 mm downtube.",
                "Design a sensor box that straps to a 31.8 mm bike downtube, with a sliding lid.",
                "3:03 PM",
            ),
        ],
        ModelKind::Gearbox => vec![
            system("Today", Kind::Params, "Update BOSS_R to 3.0 mm", "9:14 AM · 3 hours ago"),
            Version {
                sim: Some(Sim { level: Level::Fair, kind: "Static", text: "Holds · 1.6× margin" }),
                ..turn(
                    "Yesterday",
                    "Added M3 heat-set inserts to the housing bosses and a 2 mm lip on the cover so it seats before the screws go in.",
                    "Use heat-set inserts for the cover screws and add a locating lip.",
                    "4:52 PM",
                )
            },
            system("Yesterday", Kind::Restore, "Restored the version from 4:20 PM", "4:31 PM"),
            system("Yesterday", Kind::BeforeRestore, "Saved before restoring an earlier version", "4:31 PM"),
            Version {
                sim: Some(Sim { level: Level::Bad, kind: "Static", text: "Fails at the bosses · 0.8× margin" }),
                ..turn(
                    "Yesterday",
                    "Moved the output shaft 6 mm up and thinned the housing walls to 2 mm to save plastic.",
                    "Raise the output shaft by 6 mm and make the walls thinner.",
                    "4:25 PM",
                )
            },
            turn(
                "Yesterday",
                "Built a two-piece gearbox housing with seats for 608 bearings and a cover held by six screws.",
                "Make a gearbox housing for two 608 bearings with a screwed-on cover.",
                "4:20 PM",
            ),
            system("Yesterday", Kind::Initial, "Starting point", "4:12 PM"),
        ],
        ModelKind::Empty => vec![],
        _ => vec![
            turn("Monday, December 14", "Made the first draft of the design from the description.", "Make the first draft.", "11:20 AM"),
            system("Monday, December 14", Kind::Initial, "Starting point", "11:12 AM"),
        ],
    }
}

// ---------------------------------------------------------------- layout

const PAD: [f32; 3] = [6.0, 10.0, 16.0]; // top, sides, bottom
const HEAD_LH: f32 = 18.0;
const LINE: f32 = 13.5 * 1.4;

struct Laid {
    top: f32,
    h: f32,
    headline: std::sync::Arc<egui::Galley>,
    /// Followed by a later version of the same day (draws the connector).
    linked: bool,
}

/// The ghost colour of the current design overlaid on a version.
const GHOST: Color32 = hex(0x609aff);
const COMPARE: [&str; 3] = ["This version", "Current", "Overlay"];

/// End a version preview (leaving the History tab does).
pub fn end_preview(app: &mut App) {
    app.editor.history.selected = None;
}

/// Preview version `i` of design `id` (screenshot scenes).
pub fn preview(app: &mut App, id: u32, i: usize, compare: usize) {
    app.editor.history.selected = Some((id, i));
    app.editor.history.compare = compare;
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let list = versions(project.model);
    let now = widgets::now(ui);
    let width = 372f32.min(rect.width() * 0.42).round();
    let panel = widgets::floating_rect(rect, width);
    let free = Rect::from_min_max(rect.min, pos2(panel.left() - widgets::FLOAT_GAP, rect.bottom()));
    let right_inset = rect.right() - free.right();

    // Keys while previewing: Escape ends it, the arrows flip what is compared.
    let st = &mut app.editor.history;
    let mut selected = st.selected.filter(|(id, i)| *id == project.id && *i < list.len()).map(|(_, i)| i);
    let idle = app.menu.is_none() && app.settings.is_none() && ui.ctx().memory(|m| m.focused().is_none());
    if selected.is_some() && idle {
        let (esc, l, r) = ui.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight)));
        if esc {
            st.selected = None;
            selected = None;
        } else if l || r {
            st.compare = (st.compare + if r { 1 } else { 2 }) % 3;
        }
    }
    if selected.is_none() {
        st.compare = 0;
    }
    let compare = st.compare;

    // ---- the 3D view, under the whole stage
    // The starting point has no model yet; the overlay draws the current design as a ghost.
    let initial = selected.is_some_and(|i| list[i].kind == Kind::Initial);
    let kind = if initial && compare == 0 { ModelKind::Empty } else { project.model };
    let ghost = selected.is_some() && compare == 2;
    let bed = (project.canvas[0], project.canvas[1], project.canvas[2]);
    let resp = ui.interact(rect, ui.scope_id().with("history-viewport"), Sense::click_and_drag());
    if let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.clone()) {
        let st = &mut app.editor.history;
        renderer.model(&rs.device, kind, project.theme);
        let names: Vec<&'static str> = renderer.parts_info(&rs.device, kind, project.theme).iter().map(|p| p.0).collect();
        // Frame the design in the part of the view left of the panel.
        let frame = |renderer: &crate::viewer::Renderer, view: &View, dir: glam::Vec3| {
            let mut cam = view.framed(renderer, kind, project.theme, free.width() / free.height(), dir, bed);
            cam.pan(-right_inset / 2.0, 0.0, rect.height());
            cam
        };
        let key = (project.id, kind, [rect.width() as i32, rect.height() as i32, right_inset as i32]);
        if st.fit_key != Some(key) {
            let dir = if st.fit_key.is_some_and(|k| k.0 == project.id) { st.view.cam.dir() } else { Camera::iso().dir() };
            st.view.cam = frame(renderer, &st.view, dir);
            st.view.fitted = true;
            st.fit_key = Some(key);
            st.tween = None;
        }
        // View cube turns: 480 ms smoothstep to the face, ending framed.
        if let Some((t0, from, to)) = st.tween {
            let to = frame(renderer, &st.view, to.dir());
            let k = ((now - t0) as f32 / 0.48).min(1.0);
            let e = widgets::smoothstep(k);
            let pi = std::f32::consts::PI;
            let turn = (to.yaw - from.yaw + pi).rem_euclid(std::f32::consts::TAU) - pi;
            let cam = &mut st.view.cam;
            cam.yaw = from.yaw + turn * e;
            cam.pitch = from.pitch + (to.pitch - from.pitch) * e;
            cam.dist = from.dist + (to.dist - from.dist) * e;
            cam.target = from.target.lerp(to.target, e);
            if k >= 1.0 {
                st.tween = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        if resp.dragged() {
            st.tween = None;
        }
        let o = RenderOpts {
            background: Some((t.viewer_a, t.viewer_b)),
            grid: project.bed || kind == ModelKind::Empty,
            dark: t.dark,
            edges: app.editor.edges,
            tints: if ghost { names.iter().map(|n| (*n, GHOST, 0.45)).collect() } else { vec![] },
            opacity: if ghost { names.iter().map(|n| (*n, 0.7)).collect() } else { vec![] },
            bed,
            ..Default::default()
        };
        // A new version or comparison: the old frame stays on top and fades out (260 ms).
        if let Some((sel, cmp, k0, o0)) = st.shown.take()
            && (sel, cmp) != (selected, compare)
        {
            let mut prev = View::default();
            prev.cam = st.view.cam;
            prev.fitted = true;
            prev.backdrop = false;
            st.prev = Some((prev, k0, o0, now));
        }
        st.shown = Some((selected, compare, kind, o.clone()));
        st.view.show(ui, renderer, &rs, rect, &resp, kind, project.theme, o);
        if let Some((prev, k0, o0, t0)) = &mut st.prev {
            let k = ((now - *t0) as f32 / 0.26).min(1.0);
            if k < 1.0 {
                prev.cam = st.view.cam;
                let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                fui.multiply_opacity(1.0 - widgets::smoothstep(k));
                let none = fui.interact(Rect::NOTHING, fui.scope_id().with("history-prev"), Sense::hover());
                prev.show(&mut fui, renderer, &rs, rect, &none, *k0, project.theme, o0.clone());
                ui.ctx().request_repaint();
            } else {
                st.prev = None;
            }
        }
        // `.canvas { animation: fade 0.5s }` as the tab opens.
        let fade = widgets::play(ui.ctx(), app.editor.mounted_at, 0.0, 0.5, widgets::ease);
        if fade < 1.0 {
            ui.painter().rect_filled(rect, 0.0, t.bg.gamma_multiply(1.0 - fade));
        }
        // View cube, top right of the open part of the view.
        let st = &mut app.editor.history;
        let c = pos2(free.right() - 16.0 - 59.0, free.top() + 16.0 + 54.0);
        if let Some(face) = crate::simulation::view_cube(ui, &mut st.view.cam, c, &t, &mut st.cube_drag, &mut st.tween) {
            let mut to = st.view.cam;
            to.face(face);
            st.tween = Some((now, st.view.cam, to));
        }
    }

    // ---- preview bar, floating at the bottom of the view
    preview_bar(app, ui, free, &list, selected, &t);

    // ---- the versions, in the floating panel
    let mut pui = widgets::child(ui, panel, "history-panel");
    widgets::floating_panel(&mut pui, panel, &t, "history-panel-card");
    let inner = panel.shrink(1.0);
    let head = Rect::from_min_size(inner.min, vec2(inner.width(), 54.0));
    let p = pui.painter().clone();
    widgets::text(&pui, &p, pos2(head.left() + 18.0, head.center().y), Align2::LEFT_CENTER, "History", sans(15.0, 650), t.text);
    if !list.is_empty() {
        let n = list.len();
        let count = format!("{n} version{}", if n == 1 { "" } else { "s" });
        widgets::text(&pui, &p, pos2(head.right() - 18.0, head.center().y), Align2::RIGHT_CENTER, &count, sans(12.5, 510), t.muted);
    }
    widgets::hline(&p, inner.left(), inner.right(), head.bottom() + 0.5, t.line);
    let body = Rect::from_min_max(pos2(inner.left(), head.bottom() + 1.0), inner.max - vec2(0.0, 6.0));
    versions_list(app, &mut pui, body);
}

/// The bar over the view while a version is previewed (`Panel.svelte .preview`):
/// what is shown, the A/B/overlay switch, Restore and close. It floats at the
/// bottom of the view (clear of the view cube), rising and fading in, and back
/// out when the preview ends.
fn preview_bar(app: &mut App, ui: &mut Ui, free: Rect, list: &[Version], selected: Option<usize>, t: &Theme) {
    let st = &mut app.editor.history;
    if selected.is_some() {
        st.bar_for = selected;
    }
    let Some(k) = widgets::transition(ui.ctx(), ui.scope_id().with("history-bar"), selected.is_some(), 0.3, widgets::ease) else {
        st.bar_for = None;
        return;
    };
    let Some(i) = st.bar_for else { return };
    let v = &list[i];
    let time = v.time.split(" · ").next().unwrap_or(v.time);
    let mut compare = st.compare;

    let font = sans(13.0, 500);
    let bold = sans(13.0, 650);
    // Overlay names only the version: the swatch after it names the ghost.
    let lead = ["Previewing", "Current design vs.", ""][compare];
    let day = v.day.split(',').next().unwrap_or(v.day);
    let when = if (day == "Today" || day == "Yesterday") && !lead.is_empty() { format!("{} {}", day.to_lowercase(), time) } else { format!("{day} {time}") };
    let seg_font = sans(12.5, 560);
    let seg_w: f32 = COMPARE.iter().map(|l| widgets::text_width(ui, l, seg_font.clone()) + 22.0).sum::<f32>() + 6.0;
    let restore = widgets::Pill::new("Restore").primary().icon(icons::ROTATE_CCW).height(30.0).pad(13.0).font(sans(12.5, 600)).icon_size(13.0);
    let restore_w = restore.width(ui);
    let legend_w = if compare == 2 { 10.0 + 18.0 + widgets::text_width(ui, "Current design", sans(12.0, 510)) } else { 0.0 };
    let fixed = 16.0 + 15.0 + 9.0 + 6.0 + 14.0 + seg_w + 8.0 + restore_w + 6.0 + 30.0 + 6.0 + legend_w;
    let room = free.width() - 32.0;
    let text_w = widgets::text_width(ui, lead, font.clone()) + 4.0 + widgets::text_width(ui, &when, bold.clone()) + 6.0;
    let text_w = text_w.min((room - fixed).max(60.0));
    let w = (fixed + text_w).min(room);
    let h = 44.0;
    let dy = 10.0 * (1.0 - k);
    let bar = Rect::from_center_size(pos2(free.center().x, free.bottom() - 20.0 - h / 2.0 + dy), vec2(w, h));

    let mut bui = widgets::child(ui, bar.expand(24.0), "history-bar-ui");
    bui.multiply_opacity(k);
    bui.interact(bar, bui.scope_id().with("bar-bg"), Sense::click_and_drag());
    let p = bui.painter().clone();
    widgets::card_blur(&p, bar, h / 2.0, t.bg.gamma_multiply(0.9), Some(t.line), &t.shadow(), 24.0);
    let mut x = bar.left() + 16.0;
    let cy = bar.center().y;
    icons::paint(&p, icons::icon(icons::EYE).stroke(round_stroke(15.0)), pos2(x + 7.5, cy), 15.0, t.text2);
    x += 15.0 + 9.0;
    // "Previewing yesterday 4:25 PM", cut to fit.
    let mut job = egui::text::LayoutJob::default();
    job.append(lead, 0.0, egui::TextFormat::simple(font, t.text2));
    job.append(&when, if lead.is_empty() { 0.0 } else { 4.0 }, egui::TextFormat::simple(bold, t.text));
    job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
    let g = bui.fonts_mut(|f| f.layout_job(job));
    p.galley(pos2(x, cy - g.size().y / 2.0), g, t.text);
    x += text_w;
    if compare == 2 {
        x += 10.0;
        let sw = Rect::from_center_size(pos2(x + 5.0, cy), vec2(10.0, 10.0));
        p.rect(sw, cr(3.0), GHOST.gamma_multiply(0.4), Stroke::new(1.0, GHOST), StrokeKind::Inside);
        widgets::text(&bui, &p, pos2(x + 18.0, cy), Align2::LEFT_CENTER, "Current design", sans(12.0, 510), t.muted);
    }
    // Right to left: close, Restore, the switch.
    let close = Rect::from_center_size(pos2(bar.right() - 7.0 - 15.0, cy), vec2(30.0, 30.0));
    let cresp = bui.interact(close, bui.scope_id().with("bar-close"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("End preview (Esc)");
    let hov = widgets::tween(bui.ctx(), cresp.id.with("h"), if cresp.hovered() { 1.0 } else { 0.0 }, 0.18, widgets::ease);
    if hov > 0.0 {
        p.circle_filled(close.center(), 15.0, t.bg2.gamma_multiply(hov));
    }
    icons::paint(&p, icons::icon(icons::X).stroke(round_stroke(15.0)), close.center(), 15.0, mix(t.muted, hov, t.text));
    let rr = Rect::from_min_size(pos2(close.left() - 6.0 - restore_w, cy - 15.0), vec2(restore_w, 30.0));
    let restored = restore.show_in(&mut bui, rr).clicked();
    let opts: Vec<SegOpt> = COMPARE.iter().map(|l| SegOpt::label(l)).collect();
    widgets::segmented(&mut bui, pos2(rr.left() - 8.0, cy), Align2::RIGHT_CENTER, "history-compare", &opts, &mut compare, true);

    let st = &mut app.editor.history;
    if selected.is_some() {
        st.compare = compare;
    }
    if cresp.clicked() {
        st.selected = None;
    }
    if restored && selected.is_some() {
        st.selected = None;
        app.notify(format!("Restoring isn't wired up yet: this build shows dummy data (the version from {when})."));
    }
}

/// The 1.4-weight stroke used across the app's icons, for an icon drawn `size` points.
fn round_stroke(size: f32) -> f32 {
    ((1.4 * 24.0 / size) * 20.0).round() / 20.0
}

fn versions_list(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let list = versions(project.model);
    let now = widgets::now(ui);

    // `.version { animation: rise }` plays when the list mounts: when the editor
    // opens or the design changes, not when the user merely switches stage tabs
    // (the old panes stay mounted, so by then it has long finished).
    let st = &mut app.editor.history;
    let pass = ui.ctx().cumulative_pass_nr();
    let continuous = st.last_pass + 1 >= pass && st.last_pass != 0;
    let tab_fade = ui.opacity() < 0.999;
    let entered = match st.list_for {
        Some(id) if id == project.id => !continuous && !tab_fade,
        Some(_) => continuous || !tab_fade,
        None => !tab_fade,
    };
    if entered || motion::debug_enter(ui) {
        st.enter_at = now;
    }
    st.list_for = Some(project.id);
    st.last_pass = pass;
    let enter_at = st.enter_at;

    let mut ui = widgets::child(ui, rect, "history-pane");
    if list.is_empty() {
        empty(&ui, rect, &t);
        return;
    }

    // Thumbnails fade in (`img { animation: fade 0.3s }`) whenever a new one is drawn,
    // e.g. after the theme colour changes.
    let tex = crate::drive_thumbs::get(&project);
    let tex_id = tex.map(|(id, _)| id);
    match st.thumb {
        Some((p, id, _)) if p == project.id && id == tex_id => {}
        // Same design, new texture (theme colour changed): the new image fades in.
        Some((p, _, _)) if p == project.id => st.thumb = Some((project.id, tex_id, now)),
        // Another design: its thumbnails were drawn when the list mounted.
        _ => st.thumb = Some((project.id, tex_id, f64::NEG_INFINITY)),
    }
    let thumb_at = st.thumb.map_or(now, |(_, _, at)| at).max(enter_at);

    let selected = st.selected.filter(|(id, _)| *id == project.id).map(|(_, i)| i);
    let mut clicked: Option<(usize, Option<Act>)> = None;
    let mut menu_req: Option<(usize, Pos2)> = None;

    // rise: opacity 0 → 1, translateY(8px) → none, 0.35s --ease, fill both.
    let rise = motion::keyframe(&ui, enter_at, 0.35, motion::ease);
    let thumb_fade = motion::keyframe(&ui, thumb_at, 0.3, motion::ease);

    egui::ScrollArea::vertical().id_salt("history-scroll").auto_shrink([false, false]).show(&mut ui, |ui| {
        let width = rect.width();
        let left = ui.max_rect().left() + PAD[1];
        let vw = width - PAD[1] * 2.0;
        let mut y = ui.max_rect().top() + PAD[0];
        let dy = 8.0 * (1.0 - rise);

        // Layout pass.
        let mut heads: Vec<(f32, &str)> = vec![];
        let mut laid: Vec<Laid> = vec![];
        for (i, v) in list.iter().enumerate() {
            if i == 0 || list[i - 1].day != v.day {
                y += 16.0;
                heads.push((y, v.day));
                y += HEAD_LH + 6.0;
            }
            let sys = v.kind != Kind::Turn;
            let thumb = if sys { 44.0 } else { 64.0 };
            let body_w = vw - 8.0 - 14.0 - 10.0 - 10.0 - thumb - 10.0;
            let (font, color) = if sys { (sans(13.0, 500), t.text2) } else { (sans(13.5, 560), t.text) };
            let headline = clamp2(ui, v.headline, font, color, body_w);
            let mut body_h = headline.size().y.max(LINE) + 3.0 + 20.0;
            if v.sim.is_some() {
                body_h += 3.0 + 4.0 + 27.25;
            }
            let h = 10.0 + body_h.max(thumb) + 11.0;
            let linked = list.get(i + 1).is_some_and(|n| n.day == v.day);
            laid.push(Laid { top: y + dy, h, headline, linked });
            y += h;
        }
        y += PAD[2];
        let total = Rect::from_min_max(ui.max_rect().min, pos2(ui.max_rect().right(), y));
        ui.allocate_rect(total, Sense::hover());

        let p = ui.painter().clone();
        for (hy, day) in heads {
            widgets::text(ui, &p, pos2(left + 8.0, hy + HEAD_LH / 2.0), Align2::LEFT_CENTER, day, sans(12.0, 650), t.muted);
        }
        // Every version (with its connector and thumbnail) rises together.
        let mut p = p;
        p.multiply_opacity(rise);

        // Interaction + backgrounds first, so the connectors sit on top of every row.
        let mut hovers = vec![];
        for (i, l) in laid.iter().enumerate() {
            let r = Rect::from_min_size(pos2(left, l.top), vec2(vw, l.h));
            let id = ui.scope_id().with(("version", project.id, i));
            let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let current = i == 0;
            let chosen = selected.map_or(current, |s| s == i);
            let hovered = ui.rect_contains_pointer(r) || motion::debug_hover(ui, i);
            // background: transparent / --bg-1 on hover / --bg-2 chosen, 0.2s --ease.
            let target = if chosen { t.bg2 } else if hovered { t.bg1 } else { Color32::TRANSPARENT };
            let bg = motion::color(ui, id.with("bg"), target, 0.2, motion::ease);
            if bg.a() > 0 {
                p.rect_filled(r, cr(16.0), bg);
            }
            if resp.clicked() {
                clicked = Some((i, None));
            }
            if resp.secondary_clicked() {
                menu_req = Some((i, resp.interact_pointer_pos().unwrap_or(r.center())));
            }
            hovers.push((hovered, chosen));
        }
        for l in &laid {
            if l.linked {
                let x = left + 14.0;
                let seg = Rect::from_min_max(pos2(x, l.top + 30.0), pos2(x + 2.0, l.top + l.h + 11.0));
                p.rect_filled(seg, cr(1.0), t.line2);
            }
        }

        // Contents.
        for (i, (v, l)) in list.iter().zip(&laid).enumerate() {
            let (hovered, chosen) = hovers[i];
            let current = i == 0;
            let sys = v.kind != Kind::Turn;
            let r = Rect::from_min_size(pos2(left, l.top), vec2(vw, l.h));
            let top = r.top() + 10.0;
            let rail_c = r.left() + 8.0 + 7.0;
            // A plain dot on the rail: filled for the current version, a ring for the rest.
            let c = pos2(rail_c, top + 5.0 + 4.5);
            if current {
                p.circle_filled(c, 4.5, t.text);
            } else {
                p.circle(c, 3.5, t.bg, Stroke::new(2.0, t.muted));
            }

            // Body.
            let bx = r.left() + 8.0 + 14.0 + 10.0;
            put(&p, pos2(bx, top), Align2::LEFT_TOP, l.headline.clone());
            let sub_top = top + l.headline.size().y.max(LINE) + 3.0;
            let sub_c = sub_top + 10.0;
            let tr = widgets::text(ui, &p, pos2(bx, sub_c), Align2::LEFT_CENTER, v.time, sans(12.0, 500), t.muted);
            if current {
                let g = galley(ui, "Current", sans(11.0, 620), t.on_accent);
                let tag = Rect::from_min_size(pos2(tr.right() + 8.0, sub_top), vec2(g.size().x + 16.0, 20.0));
                p.rect_filled(tag, cr(10.0), t.accent);
                put(&p, pos2(tag.left() + 8.0, tag.center().y), Align2::LEFT_CENTER, g);
            }
            if let Some(sim) = &v.sim {
                let max_w = r.width() - 8.0 - 14.0 - 10.0 - 10.0 - 64.0 - 10.0;
                sim_chip(ui, &p, &t, pos2(bx, sub_top + 20.0 + 3.0 + 4.0), max_w, sim);
            }

            // Thumbnail: its background has no transition, it switches with the hover.
            let ts = if sys { 44.0 } else { 64.0 };
            let th = Rect::from_min_size(pos2(r.right() - 10.0 - ts, top), vec2(ts, ts));
            let tbg = if chosen || hovered { t.bg } else { t.bg1 };
            let mut pt = p.with_clip_rect(th.intersect(p.clip_rect()));
            if sys {
                pt.multiply_opacity(0.85);
            }
            pt.rect(th, cr(if sys { 10.0 } else { 12.0 }), tbg, Stroke::new(1.0, t.line), StrokeKind::Inside);
            if v.thumb {
                let inner = th.shrink(6.0);
                match tex {
                    Some((tid, size)) => {
                        let mut pi = pt.clone();
                        pi.multiply_opacity(thumb_fade);
                        let s = (inner.width() / size.x).min(inner.height() / size.y);
                        let ir = Rect::from_center_size(inner.center(), size * s);
                        pi.image(tid, ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => shimmer(ui, &pt, th.shrink(1.0), &t, now),
                }
            }

            // Hover shortcuts over the thumbnail: opacity and translateY(-2px), 0.15s --ease.
            let acts: Vec<Act> = [(!current).then_some(Act::Compare), v.chat.then_some(Act::OpenChat)].into_iter().flatten().collect();
            if !acts.is_empty() {
                let shown = motion::scalar(ui, ui.scope_id().with(("acts", project.id, i)), if hovered { 1.0 } else { 0.0 }, 0.15, motion::ease);
                if shown > 0.0 {
                    let n = acts.len() as f32;
                    let w = 1.0 + 2.0 + n * 26.0 + (n - 1.0) * 2.0 + 2.0 + 1.0;
                    let bar = Rect::from_min_size(pos2(r.right() - 8.0 - w, r.top() + 8.0 - 2.0 * (1.0 - shown)), vec2(w, 32.0));
                    let mut pa = p.clone();
                    pa.multiply_opacity(shown);
                    widgets::shadows(&pa, bar, cr(10.0), &t.shadow_sm());
                    pa.rect(bar, cr(10.0), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
                    for (k, a) in acts.iter().enumerate() {
                        let b = Rect::from_min_size(pos2(bar.left() + 3.0 + k as f32 * 28.0, bar.top() + 3.0), vec2(26.0, 26.0));
                        let (ic, tip) = match a {
                            Act::Compare => (icons::GIT_COMPARE_ARROWS, "Compare with current"),
                            _ => (icons::MESSAGE_SQUARE, "Open in chat"),
                        };
                        // pointer-events only while the row is hovered; `.act:hover` has no transition.
                        let sense = if hovered { Sense::click() } else { Sense::hover() };
                        let bresp = ui.interact(b, ui.scope_id().with(("act", project.id, i, k)), sense);
                        let bh = hovered && bresp.hovered();
                        let bresp = if hovered { bresp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip) } else { bresp };
                        if bh {
                            pa.rect_filled(b, cr(8.0), t.bg2);
                        }
                        icons::paint(&pa, ic, b.center(), 14.0, if bh { t.text } else { t.text2 });
                        if bresp.clicked() {
                            clicked = Some((i, Some(*a)));
                        }
                    }
                }
            }
        }
    });

    // Context menu.
    if let Some((i, pos)) = menu_req {
        let v = &list[i];
        let mut acts = vec![];
        if i != 0 {
            acts.push(Act::Preview);
            acts.push(Act::Compare);
        }
        if v.chat {
            acts.push(Act::OpenChat);
        }
        if v.kind == Kind::Turn {
            acts.push(Act::CopyPrompt);
            acts.push(Act::CopySummary);
        }
        let items = acts
            .iter()
            .map(|a| match a {
                Act::Preview => MenuItem::new(icons::EYE, "Preview"),
                Act::Compare => MenuItem::new(icons::GIT_COMPARE_ARROWS, "Compare with current"),
                Act::OpenChat => MenuItem::new(icons::MESSAGE_SQUARE, "Open in chat"),
                Act::CopyPrompt => MenuItem::new(icons::COPY, "Copy prompt"),
                Act::CopySummary => MenuItem::new(icons::COPY, "Copy summary"),
            })
            .collect();
        if !acts.is_empty() {
            app.open_custom_menu(ui.ctx(), "history-version", items, pos, false);
            app.editor.history.menu_for = Some((i, acts));
        }
    }
    if let Some(k) = app.take_pick("history-version") {
        if let Some((i, acts)) = app.editor.history.menu_for.take() {
            match acts.get(k) {
                Some(Act::CopyPrompt) => ui.ctx().copy_text(list[i].prompt.to_string()),
                Some(Act::CopySummary) => ui.ctx().copy_text(list[i].headline.to_string()),
                Some(a) => clicked = Some((i, Some(*a))),
                None => {}
            }
        }
    }

    if let Some((i, act)) = clicked {
        let st = &mut app.editor.history;
        match act {
            None | Some(Act::Preview) => st.selected = if i == 0 { None } else { Some((project.id, i)) },
            Some(Act::Compare) => {
                st.selected = if i == 0 { None } else { Some((project.id, i)) };
                st.compare = 2;
            }
            Some(Act::OpenChat) => {
                app.editor.side_open = true;
                app.editor.chat.list = false;
            }
            _ => {}
        }
    }
}

/// `-webkit-line-clamp: 2`: two rows, the second cut at a word with an ellipsis.
fn clamp2(ui: &Ui, text: &str, font: egui::FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let full = galley_lh(ui, text, font.clone(), color, width, LINE, usize::MAX);
    if full.rows.len() <= 2 {
        return full;
    }
    // Break opportunities as the browser sees them: before a space, after a hyphen.
    let mut cuts: Vec<usize> = text.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).collect();
    cuts.extend(text.char_indices().filter(|(_, c)| *c == '-').map(|(i, _)| i + 1));
    cuts.sort_unstable();
    let cand = |n: usize| format!("{}…", text[..cuts[n]].trim_end());
    let fits = |n: usize| galley_lh(ui, &cand(n), font.clone(), color, width, LINE, usize::MAX).rows.len() <= 2;
    let (mut lo, mut hi) = (0usize, cuts.len());
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    galley_lh(ui, &cand(lo), font, color, width, LINE, 2)
}

/// `.sim`: Activity icon, the study type in bold, then its verdict (cut to fit).
fn sim_chip(ui: &Ui, p: &egui::Painter, t: &Theme, at: Pos2, max_w: f32, sim: &Sim) {
    let (c, bg) = match sim.level {
        Level::Good => (t.ok, t.ok_bg),
        Level::Fair => (t.warn, t.warn_bg),
        Level::Bad => (t.bad, t.bad_bg),
    };
    let tg = galley(ui, sim.kind, sans(11.5, 640), t.text2);
    let fixed = 1.0 + 9.0 + 12.0 + 6.0 + tg.size().x + 6.0 + 9.0 + 1.0;
    let xg = widgets::galley_elide(ui, sim.text, sans(11.5, 500), t.text2, (max_w - fixed).max(10.0));
    let w = fixed + xg.size().x;
    let r = Rect::from_min_size(at, vec2(w, 27.25));
    p.rect(r, cr(10.0), bg, Stroke::new(1.0, mix(c, 0.35, Color32::TRANSPARENT)), StrokeKind::Inside);
    let cy = r.center().y;
    let mut x = r.left() + 10.0;
    icons::paint(p, icons::ACTIVITY, pos2(x + 6.0, cy), 12.0, c);
    x += 12.0 + 6.0;
    let tw = tg.size().x;
    put(p, pos2(x, cy), Align2::LEFT_CENTER, tg);
    x += tw + 6.0;
    put(p, pos2(x, cy), Align2::LEFT_CENTER, xg);
}

/// `.empty`: what History is for, before the first version.
fn empty(ui: &Ui, rect: Rect, t: &Theme) {
    let p = ui.painter();
    let top = rect.top() + 6.0 + 50.0;
    icons::paint(p, icons::icon(icons::HISTORY).stroke(1.5), pos2(rect.center().x, top + 13.0), 26.0, t.muted);
    let text = "Each time Panda finishes working, the design is saved here. Pick a version to preview it, compare it with the current design, then restore it or save it as a copy.";
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, egui::TextFormat { font_id: sans(13.0, 500), color: t.muted, line_height: Some(13.0 * 1.55), ..Default::default() });
    job.wrap.max_width = rect.width() - 20.0 - 36.0;
    job.halign = egui::Align::Center;
    let g = ui.fonts_mut(|f| f.layout_job(job));
    p.galley(pos2(rect.center().x, top + 26.0 + 10.0), g, t.muted);
}

/// `.placeholder`: a light band sweeping across while a thumbnail renders
/// (`linear-gradient(100deg, transparent 30%, --bg-2 50%, transparent 70%) 0 0 / 300% 100%`,
/// `background-position` 0 → -150% over 1.4s, linear, infinite).
fn shimmer(ui: &Ui, p: &egui::Painter, r: Rect, t: &Theme, now: f64) {
    let phase = ((now % 1.4) / 1.4) as f32;
    let bw = r.width() * 3.0;
    // The gradient box is 3× wide; its left edge moves from 0 to -1.5 × the box's
    // overflow, i.e. -1.5 × (bw - w).
    let x0 = r.left() - phase * 1.5 * (bw - r.width());
    let stops = [(0.3, Color32::TRANSPARENT), (0.5, t.bg2), (0.7, Color32::TRANSPARENT)];
    let mut mesh = egui::Mesh::default();
    let n = 24;
    // Sampled along x; the 10° tilt of the 100deg gradient is ignored on a 44–64px tile.
    for k in 0..=n {
        let f = 0.3 + 0.4 * k as f32 / n as f32;
        let x = x0 + bw * f;
        let col = if f <= 0.5 { mix(stops[1].1, (f - 0.3) / 0.2, stops[0].1) } else { mix(stops[2].1, (f - 0.5) / 0.2, stops[1].1) };
        mesh.colored_vertex(pos2(x, r.top()), col);
        mesh.colored_vertex(pos2(x, r.bottom()), col);
        if k > 0 {
            let b = (k * 2) as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    p.with_clip_rect(r.intersect(p.clip_rect())).add(egui::Shape::mesh(mesh));
    ui.ctx().request_repaint();
}

/// CSS timing: cubic-bezier curves, transitions (retargeting from the current
/// value, with the CSS reversing-shortening rule) and keyframe progress.
/// `PANDA_ANIM_FREEZE=<secs>` stops every animation that many seconds in, for
/// screenshots mid-animation; `PANDA_ANIM_ENTER=1` replays the mount animations
/// and `PANDA_ANIM_POKE=1` hovers/toggles things a few frames in.
pub(crate) mod motion {
    use egui::{Color32, Id, Ui};
    use std::sync::OnceLock;

    /// `cubic-bezier(x1, y1, x2, y2)` at progress `x`.
    pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let c = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s;
        let dc = |a: f32, b: f32, s: f32| 3.0 * a * (1.0 - s) * (1.0 - s) + 6.0 * (b - a) * s * (1.0 - s) + 3.0 * (1.0 - b) * s * s;
        // Newton, falling back to bisection.
        let mut s = x;
        for _ in 0..8 {
            let d = dc(x1, x2, s);
            if d.abs() < 1e-6 {
                break;
            }
            s -= (c(x1, x2, s) - x) / d;
        }
        if !(0.0..=1.0).contains(&s) || (c(x1, x2, s) - x).abs() > 1e-4 {
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            for _ in 0..30 {
                s = (lo + hi) / 2.0;
                if c(x1, x2, s) < x {
                    lo = s;
                } else {
                    hi = s;
                }
            }
        }
        c(y1, y2, s)
    }

    /// `--ease`: cubic-bezier(0.22, 1, 0.36, 1).
    pub fn ease(x: f32) -> f32 {
        bezier(0.22, 1.0, 0.36, 1.0, x)
    }
    /// CSS `ease`: cubic-bezier(0.25, 0.1, 0.25, 1).
    pub fn css_ease(x: f32) -> f32 {
        bezier(0.25, 0.1, 0.25, 1.0, x)
    }
    /// `--spring`: cubic-bezier(0.34, 1.4, 0.64, 1), overshoots.
    pub fn spring(x: f32) -> f32 {
        bezier(0.34, 1.4, 0.64, 1.0, x)
    }
    /// svelte/easing `cubicOut`.
    pub fn cubic_out(x: f32) -> f32 {
        let f = x.clamp(0.0, 1.0) - 1.0;
        f * f * f + 1.0
    }

    fn env_f(name: &str) -> Option<f32> {
        std::env::var(name).ok().and_then(|v| v.parse().ok())
    }
    fn freeze() -> Option<f32> {
        static F: OnceLock<Option<f32>> = OnceLock::new();
        *F.get_or_init(|| env_f("PANDA_ANIM_FREEZE"))
    }
    /// The time the first debug trigger fired; only animations started since freeze.
    static EPOCH: std::sync::Mutex<Option<f64>> = std::sync::Mutex::new(None);
    fn mark(now: f64) {
        let mut e = EPOCH.lock().unwrap();
        if e.is_none() {
            *e = Some(now);
        }
    }
    /// Seconds since `start` (held at the freeze point for debug-triggered animations).
    pub fn age(now: f64, start: f64) -> f32 {
        let a = (now - start) as f32;
        match (freeze(), *EPOCH.lock().unwrap()) {
            (Some(f), Some(e)) if start >= e => a.min(f),
            _ => a,
        }
    }
    /// Whether a debug freeze (`PANDA_ANIM_FREEZE`) holds this animation still.
    /// (Comparing `age` with the f64 elapsed time instead misfired about half
    /// the time from f32 rounding, so animations stopped asking for frames and
    /// stalled mid-way until the next input.)
    fn frozen(now: f64, start: f64) -> bool {
        match (freeze(), *EPOCH.lock().unwrap()) {
            (Some(f), Some(e)) if start >= e => (now - start) as f32 >= f,
            _ => false,
        }
    }
    fn flag(name: &str) -> bool {
        std::env::var(name).is_ok()
    }
    /// Debug (`PANDA_ANIM_ENTER`): replay the mount animations on frame 3.
    pub fn debug_enter(ui: &Ui) -> bool {
        static E: OnceLock<bool> = OnceLock::new();
        let on = *E.get_or_init(|| flag("PANDA_ANIM_ENTER")) && ui.ctx().cumulative_pass_nr() == 3;
        if on {
            mark(ui.input(|i| i.time));
        }
        on
    }
    /// Debug (`PANDA_ANIM_POKE`): from frame 10 on, hover/toggle things.
    pub fn poke(ui: &Ui) -> bool {
        static P: OnceLock<bool> = OnceLock::new();
        let on = *P.get_or_init(|| flag("PANDA_ANIM_POKE")) && ui.ctx().cumulative_pass_nr() >= 10;
        if on {
            mark(ui.input(|i| i.time));
        }
        on
    }
    /// The frame the pokes start.
    pub fn poke_once(ui: &Ui) -> bool {
        poke(ui) && ui.ctx().cumulative_pass_nr() == 10
    }
    pub fn debug_hover(ui: &Ui, i: usize) -> bool {
        poke(ui) && i == 1
    }

    /// Keyframe progress (0 → 1, eased by `curve`) of an animation started at `start`.
    pub fn keyframe(ui: &Ui, start: f64, dur: f32, curve: fn(f32) -> f32) -> f32 {
        let a = age(ui.input(|i| i.time), start);
        if a < dur {
            if !frozen(ui.input(|i| i.time), start) {
                ui.ctx().request_repaint();
            }
            return curve((a / dur).max(0.0));
        }
        1.0
    }

    #[derive(Clone)]
    struct Tr {
        from: Vec<f32>,
        to: Vec<f32>,
        start: f64,
        dur: f32,
        /// CSS "reversing-adjusted start value" and "reversing shortening factor".
        rev_start: Vec<f32>,
        factor: f32,
    }

    impl Tr {
        fn at(&self, now: f64, curve: fn(f32) -> f32) -> (Vec<f32>, f32, bool) {
            let a = age(now, self.start);
            let p = if self.dur <= 0.0 { 1.0 } else { (a / self.dur).clamp(0.0, 1.0) };
            let e = curve(p);
            let v = self.from.iter().zip(&self.to).map(|(f, t)| f + (t - f) * e).collect();
            (v, e, p < 1.0)
        }
    }

    /// A CSS `transition` of a value with any number of channels towards `target`.
    pub fn transition(ui: &Ui, id: Id, target: &[f32], dur: f32, curve: fn(f32) -> f32) -> Vec<f32> {
        let now = ui.input(|i| i.time);
        let ctx = ui.ctx();
        let Some(mut tr) = ctx.data(|d| d.get_temp::<Tr>(id)) else {
            let tr = Tr { from: target.to_vec(), to: target.to_vec(), start: now - 1e3, dur, rev_start: target.to_vec(), factor: 1.0 };
            ctx.data_mut(|d| d.insert_temp(id, tr));
            return target.to_vec();
        };
        if tr.to != target {
            let (cur, e, running) = tr.at(now, curve);
            let (factor, rev) = if running && tr.rev_start == target {
                (((e * tr.factor) + (1.0 - tr.factor)).clamp(0.0, 1.0), tr.to.clone())
            } else {
                (1.0, cur.clone())
            };
            tr = Tr { from: cur, to: target.to_vec(), start: now, dur: dur * factor, rev_start: rev, factor };
            ctx.data_mut(|d| d.insert_temp(id, tr.clone()));
        }
        let (v, _, running) = tr.at(now, curve);
        if running && !frozen(now, tr.start) {
            ctx.request_repaint();
        }
        v
    }

    pub fn scalar(ui: &Ui, id: Id, target: f32, dur: f32, curve: fn(f32) -> f32) -> f32 {
        transition(ui, id, &[target], dur, curve)[0]
    }

    /// Colours interpolate premultiplied, as CSS does (so fading from transparent keeps the hue).
    pub fn color(ui: &Ui, id: Id, target: Color32, dur: f32, curve: fn(f32) -> f32) -> Color32 {
        let c = target.to_array().map(|v| v as f32);
        let v = transition(ui, id, &c, dur, curve);
        let b = |x: f32| x.round().clamp(0.0, 255.0) as u8;
        Color32::from_rgba_premultiplied(b(v[0]), b(v[1]), b(v[2]), b(v[3]))
    }
}
