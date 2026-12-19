//! Properties side pane (`Properties.svelte`): the design's name, theme colour
//! (swatches, custom picker, shade ramp) and edge toggle, the printer's build
//! volume with its isometric preview, the bill of materials, and design facts.

use std::sync::Arc;

use egui::{Align2, Color32, CursorIcon, FontId, Galley, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::data::{self, ModelKind};
use crate::icons;
use crate::theme::{SWATCHES, Theme, alpha, hex, mix, mono, sans, shades};
use crate::history::motion;
use crate::widgets::{self, Pill, cr, galley, galley_lh, put, theme};

#[derive(Default)]
pub struct PropertiesState {
    /// Design the drafts below belong to.
    for_project: Option<u32>,
    title: String,
    dims: [String; 3],
    /// Build-volume preview tweens (X, Y, Z).
    tween: [Tween; 3],
    /// A custom colour still being dragged in the picker, saved when it settles.
    pending_theme: Option<(Color32, f64)>,
    /// The custom colour picker is open, with the colour it shows.
    picker: Option<Color32>,
    /// The scroll content overflowed last frame (the scrollbar takes 10px).
    overflow: bool,
    scrolled_once: bool,
    /// When the pane (re)mounted, for `state-in` and the parts list `fade`.
    enter_at: f64,
    shown: Option<u32>,
    last_pass: u64,
}

/// svelte/motion `Tween` (280ms, cubicOut): a new target starts from the current value.
#[derive(Default, Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
}

impl Tween {
    fn value(&self, now: f64) -> f32 {
        let k = (motion::age(now, self.start) / 0.28).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * motion::cubic_out(k)
    }
    fn set(&mut self, to: f32, now: f64, initial: f32) {
        if self.to == 0.0 {
            // `new Tween(220)`: the preview starts from the default printer size.
            *self = Tween { from: initial, to: initial, start: f64::NEG_INFINITY };
        }
        if to != self.to {
            *self = Tween { from: self.value(now), to, start: now };
        }
    }
    fn busy(&self, now: f64) -> bool {
        motion::age(now, self.start) < 0.28 && (now - self.start) < 0.28
    }
}

// ---------------------------------------------------------------- dummy facts

struct Hardware {
    qty: u32,
    name: &'static str,
    spec: &'static str,
    note: &'static str,
}

fn hardware(kind: ModelKind) -> Vec<Hardware> {
    match kind {
        ModelKind::SensorBox => vec![Hardware {
            qty: 2,
            name: "20 mm hook-and-loop or nylon bike strap",
            spec: "20 mm wide",
            note: "Loops through the saddle slots and around the downtube",
        }],
        ModelKind::Enclosure => vec![Hardware { qty: 4, name: "M3 × 6 mm pan-head screw", spec: "ISO 7045", note: "Holds the lid on the base" }],
        _ => vec![],
    }
}

/// Created, and what the agent has spent on the design.
fn facts(kind: ModelKind) -> (&'static str, f32) {
    match kind {
        ModelKind::SensorBox => ("Dec 16, 2026, 2:50 PM", 1.16),
        ModelKind::Gearbox => ("Dec 17, 2026, 4:12 PM", 2.48),
        ModelKind::Empty => ("Dec 18, 2026, 9:05 AM", 0.0),
        _ => ("Dec 14, 2026, 11:12 AM", 0.42),
    }
}

// ---------------------------------------------------------------- pane

const AX: [u32; 3] = [0xe5484d, 0x2f9e6a, 0x3b7cf6];
const H4: f32 = 13.5 * 1.5;
const SUB: f32 = 12.5 * 1.5;

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let now = widgets::now(ui);
    let st = &mut app.editor.properties;

    // Drafts follow the saved values while nothing is being typed.
    let title_id = Id::NULL.with(("props-title", project.id));
    let dim_ids: [Id; 3] = std::array::from_fn(|i| Id::NULL.with(("props-dim", project.id, i)));
    let focus = ui.ctx().memory(|m| m.focused());
    if st.for_project != Some(project.id) {
        st.for_project = Some(project.id);
        st.picker = None;
        st.pending_theme = None;
    }
    // `state-in` / `fade` play when the pane mounts (editor open, design switch),
    // not on a side-tab switch: the old panes stay mounted while hidden.
    let pass = ui.ctx().cumulative_pass_nr();
    let continuous = st.last_pass + 1 >= pass && st.last_pass != 0;
    let tab_fade = ui.opacity() < 0.999;
    let entered = match st.shown {
        Some(id) if id == project.id => !continuous && !tab_fade,
        Some(_) => continuous || !tab_fade,
        None => !tab_fade,
    };
    if entered || motion::debug_enter(ui) {
        st.enter_at = now;
    }
    st.shown = Some(project.id);
    st.last_pass = pass;
    // Debug pokes (PANDA_ANIM_POKE): flip the switch, grow X, then focus the Y field.
    if motion::poke_once(ui) {
        app.editor.edges = !app.editor.edges;
        if let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id) {
            pr.canvas[0] = 320.0;
        }
    }
    if motion::poke(ui) && pass == 12 {
        ui.ctx().memory_mut(|m| m.request_focus(dim_ids[1]));
    }
    let st = &mut app.editor.properties;
    if focus != Some(title_id) {
        st.title = project.title.clone();
    }
    if !dim_ids.iter().any(|id| focus == Some(*id)) {
        st.dims = project.canvas.map(|v| format!("{}", v.round() as i32));
    }
    // The preview only follows in-range values, so a half-typed number keeps the box.
    for i in 0..3 {
        if let Some(v) = valid(&st.dims[i]) {
            st.tween[i].set(v, now, [220.0, 220.0, 250.0][i]);
        }
    }
    if st.tween.iter().any(|tw| tw.busy(now)) {
        ui.ctx().request_repaint();
    }
    // A custom colour is saved once the picker settles.
    if let Some((c, at)) = st.pending_theme {
        if now - at > 0.12 {
            st.pending_theme = None;
            set_theme(app, project.id, c);
        } else {
            ui.ctx().request_repaint();
        }
    }

    let mut ui = widgets::child(ui, rect, "props-pane");
    let bottom = app.editor.scene.as_deref() == Some("editor-properties-bottom");
    let mut area = egui::ScrollArea::vertical().id_salt(("props-scroll", project.id)).auto_shrink([false, false]);
    if bottom && !app.editor.properties.scrolled_once {
        area = area.vertical_scroll_offset(100_000.0);
        app.editor.properties.scrolled_once = true;
    }
    let out = area.show(&mut ui, |ui| body(app, ui, &t, &project, rect, now));
    app.editor.properties.overflow = out.content_size.y > out.inner_rect.height() + 0.5;

    // Custom colour picker popup.
    if let Some(mut c) = app.editor.properties.picker {
        let anchor = ui.ctx().data(|d| d.get_temp::<Pos2>(Id::NULL.with("props-picker-at"))).unwrap_or(rect.center());
        let resp = egui::Area::new(Id::NULL.with("props-picker")).order(egui::Order::Foreground).fixed_pos(anchor).constrain(true).show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(t.surface)
                .stroke(Stroke::new(1.0, t.line2))
                .corner_radius(cr(16.0))
                .inner_margin(egui::Margin::same(12))
                .shadow(t.shadow_lg()[0])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    ui.spacing_mut().slider_width = 200.0;
                    if egui::widgets::color_picker::color_picker_color32(ui, &mut c, egui::widgets::color_picker::Alpha::Opaque) {
                        app.editor.properties.pending_theme = Some((c, now));
                    }
                });
        });
        app.editor.properties.picker = Some(c);
        // The custom swatch itself toggles the picker, so a press on it is not "outside".
        let swatch = Rect::from_min_size(anchor - vec2(0.0, 38.0), vec2(30.0, 30.0));
        let outside = ui.input(|i| i.pointer.any_pressed())
            && !ui.ctx().pointer_interact_pos().is_some_and(|p| resp.response.rect.contains(p) || swatch.contains(p));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let opened = ui.ctx().data(|d| d.get_temp::<f64>(Id::NULL.with("props-picker-opened"))).unwrap_or(0.0);
        if (outside && now - opened > 0.1) || esc {
            app.editor.properties.picker = None;
        }
    }
}

fn valid(s: &str) -> Option<f32> {
    let v: f32 = s.trim().parse().ok()?;
    (v.is_finite() && (20.0..=2000.0).contains(&v)).then_some(v)
}

fn set_theme(app: &mut App, id: u32, c: Color32) {
    if let Some(p) = app.projects.iter_mut().find(|p| p.id == id) {
        p.theme = c;
    }
}

/// `designTitle()`: collapse whitespace and keep it to a sane length.
fn clean_title(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(120).collect()
}

fn h4(ui: &Ui, p: &egui::Painter, t: &Theme, x: f32, y: f32, s: &str) {
    widgets::text(ui, p, pos2(x, y + H4 / 2.0), Align2::LEFT_CENTER, s, sans(13.5, 680), t.text);
}

fn sub(ui: &Ui, t: &Theme, s: &str, w: f32) -> Arc<Galley> {
    galley_lh(ui, s, sans(12.5, 400), t.muted, w, SUB, usize::MAX)
}

fn body(app: &mut App, ui: &mut Ui, t: &Theme, project: &data::Project, pane: Rect, now: f64) {
    // `section { animation: state-in 200ms var(--ease) }`: opacity 0 → 1, translate 0 3px → 0.
    let k = motion::keyframe(ui, app.editor.properties.enter_at, 0.2, motion::ease);
    ui.multiply_opacity(k);
    let origin = ui.max_rect().min;
    let bar = if app.editor.properties.overflow { 10.0 } else { 0.0 };
    let left = origin.x + 18.0;
    let right = pane.right() - bar - 18.0;
    let w = right - left;
    let p = ui.painter().clone();
    let mut y = origin.y + 6.0 + 3.0 * (1.0 - k);
    let section_end = |p: &egui::Painter, y: &mut f32| {
        *y += 18.0;
        widgets::hline(p, left, right, *y + 0.5, t.line);
        *y += 1.0;
    };

    // ------------------------------------------------ Source (a design opened from a file)
    if let Some(doc) = app.docs.get(&project.id) {
        y += 14.0;
        h4(ui, &p, t, left, y, "Source");
        y += H4 + 4.0;
        let g = galley_lh(ui, &doc.path.display().to_string(), crate::theme::mono(11.5, 400), t.muted, w, SUB, 3);
        let gh = g.size().y;
        put(&p, pos2(left, y), Align2::LEFT_TOP, g);
        y += gh + 12.0;
        let latest = doc.latest.clone();
        let (ic, col, line) = match &latest {
            _ if doc.building().is_some() => (icons::LOADER_CIRCLE, t.muted, "Building…".to_string()),
            None => (icons::LOADER_CIRCLE, t.muted, "Building…".to_string()),
            Some(b) => {
                let parts = b.parts.len();
                let mut s = format!("Build {} · {:.0} ms · {parts} part{}", doc.builds_done, b.total_ms, if parts == 1 { "" } else { "s" });
                if b.errors > 0 {
                    s += &format!(" · {} error{}", b.errors, if b.errors == 1 { "" } else { "s" });
                }
                if b.warnings > 0 {
                    s += &format!(" · {} warning{}", b.warnings, if b.warnings == 1 { "" } else { "s" });
                }
                if b.errors > 0 {
                    (icons::CIRCLE_X, t.bad, s)
                } else if b.warnings > 0 {
                    (icons::TRIANGLE_ALERT, t.warn, s)
                } else {
                    (icons::CIRCLE_CHECK, t.ok, s)
                }
            }
        };
        icons::paint(&p, ic, pos2(left + 7.0, y + 10.0), 14.0, col);
        widgets::text(ui, &p, pos2(left + 22.0, y + 10.0), Align2::LEFT_CENTER, &line, sans(13.0, 560), t.text);
        y += 20.0 + 8.0;
        if let Some(b) = &latest {
            for d in b.diags.iter().take(4) {
                let file = d.file.map(|k| format!("{}:", b.files[k].0)).unwrap_or_default();
                let msg = format!("{file}{}:{} {}", d.line, d.col, d.message);
                let g = galley_lh(ui, &msg, sans(12.0, 400), if d.error { t.bad } else { t.warn }, w - 22.0, 18.0, 2);
                let gh = g.size().y;
                put(&p, pos2(left + 22.0, y), Align2::LEFT_TOP, g);
                y += gh + 6.0;
            }
            if b.diags.len() > 4 {
                widgets::text(ui, &p, pos2(left + 22.0, y + 9.0), Align2::LEFT_CENTER, &format!("and {} more", b.diags.len() - 4), sans(12.0, 400), t.muted);
                y += 18.0 + 6.0;
            }
        }
        y += 6.0;
        if Pill::new("Open code").icon(icons::FILE_CODE).icon_size(14.0).show_at(ui, pos2(left, y), Align2::LEFT_TOP).clicked() {
            app.editor.tab = "code";
        }
        y += 34.0;
        section_end(&p, &mut y);
    }

    // ------------------------------------------------ Design name
    y += 14.0;
    h4(ui, &p, t, left, y, "Design name");
    y += H4 + 8.0;
    let field = Rect::from_min_size(pos2(left, y), vec2(w, 38.0));
    title_field(app, ui, t, project, field);
    y += 38.0;
    section_end(&p, &mut y);

    // ------------------------------------------------ Theme
    y += 14.0;
    h4(ui, &p, t, left, y, "Theme");
    y += H4 + 4.0;
    let g = sub(ui, t, "Every part is drawn in a shade of this colour.", w);
    let gh = g.size().y;
    put(&p, pos2(left, y), Align2::LEFT_TOP, g);
    y += gh + 14.0;
    y = swatches(app, ui, t, project, pos2(left, y), w, now);
    y += 14.0;
    ramp(&p, t, project.theme, Rect::from_min_size(pos2(left, y), vec2(w, 14.0)));
    y += 14.0 + 16.0;
    edges_row(app, ui, t, Rect::from_min_size(pos2(left, y), vec2(w, H4)));
    y += H4;
    section_end(&p, &mut y);

    // ------------------------------------------------ Canvas
    y += 14.0;
    h4(ui, &p, t, left, y, "Canvas");
    y += H4 + 4.0;
    let text = if project.bed {
        "The build volume of your printer. Panda keeps every printed part inside it."
    } else {
        "Off by default. Turn on to show your printer's bed and build volume in the 3D view."
    };
    let g = sub(ui, t, text, w);
    let gh = g.size().y;
    put(&p, pos2(left, y), Align2::LEFT_TOP, g);
    y += gh + 14.0;
    let mut bed = project.bed;
    if switch_row(ui, t, Rect::from_min_size(pos2(left, y), vec2(w, H4)), "bed", "Show print bed", &mut bed)
        && let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id)
    {
        pr.bed = bed;
    }
    y += H4;
    if bed {
        y += 14.0;
        y = canvas_card(app, ui, t, project, pos2(left, y), w, now);
    }
    section_end(&p, &mut y);

    // ------------------------------------------------ Bill of materials
    let printed: Vec<data::Part> = data::parts(project.model).into_iter().filter(|p| !p.reference).collect();
    let hw = hardware(project.model);
    if !printed.is_empty() || !hw.is_empty() {
        y += 14.0;
        h4(ui, &p, t, left, y, "Bill of materials");
        y += H4 + 4.0;
        let count = printed.len();
        let volume: f32 = printed.iter().map(|p| p.volume_cm3).sum();
        let hw_count: u32 = hw.iter().map(|h| h.qty).sum();
        let mut s = format!("{count} printed part{}", if count == 1 { "" } else { "s" });
        if volume > 0.0 {
            s += &format!(" · {volume:.1} cm³ of plastic");
        }
        if !hw.is_empty() {
            s += &format!(" · {hw_count} hardware item{}", if hw_count == 1 { "" } else { "s" });
        }
        let g = sub(ui, t, &s, w);
        let gh = g.size().y;
        put(&p, pos2(left, y), Align2::LEFT_TOP, g);
        y += gh + 14.0;
        let fade = motion::keyframe(ui, app.editor.properties.enter_at, 0.18, motion::ease);
        y = bom(ui, t, &printed, &hw, left, y, w, fade);
        section_end(&p, &mut y);
    }

    // ------------------------------------------------ Design
    y += 14.0;
    h4(ui, &p, t, left, y, "Design");
    y += H4 + 10.0;
    let (created, spent) = facts(project.model);
    let rows = match app.docs.get(&project.id) {
        // A file's design: what the kernel did, not dummy facts.
        Some(d) => [
            ("File", d.file_name()),
            ("Built", d.latest.as_ref().map(|b| format!("in {:.0} ms (evaluate {:.0} ms)", b.total_ms, b.eval_ms)).unwrap_or_else(|| "not yet".into())),
        ],
        None => [("Created", created.to_string()), ("Spent", format!("${spent:.2}"))],
    };
    let dt_w = rows.iter().map(|(k, _)| widgets::text_width(ui, k, sans(13.0, 400))).fold(0.0, f32::max);
    for (i, (k, v)) in rows.iter().enumerate() {
        let cy = y + 19.5 / 2.0;
        widgets::text(ui, &p, pos2(left, cy), Align2::LEFT_CENTER, k, sans(13.0, 400), t.muted);
        widgets::text(ui, &p, pos2(left + dt_w + 16.0, cy), Align2::LEFT_CENTER, v, sans(13.0, 400), t.text);
        y += 19.5 + if i + 1 < rows.len() { 6.0 } else { 0.0 };
    }
    y += 14.0;
    if Pill::new("Show folder").icon(icons::FOLDER_OPEN).icon_size(14.0).show_at(ui, pos2(left, y), Align2::LEFT_TOP).clicked() {
        match project.file.as_ref().and_then(|f| f.parent()) {
            Some(dir) => {
                ui.ctx().copy_text(dir.display().to_string());
                app.notify(format!("Copied the folder's path: {}", dir.display()));
            }
            None => app.notify("Show folder isn't wired up yet: this build shows dummy data.".into()),
        }
    }
    y += 34.0 + 18.0 + 20.0 - 3.0 * (1.0 - k);

    ui.allocate_rect(Rect::from_min_max(origin, pos2(pane.right() - bar, y)), Sense::hover());
}

// ---------------------------------------------------------------- name

fn title_field(app: &mut App, ui: &mut Ui, t: &Theme, project: &data::Project, rect: Rect) {
    let id = Id::NULL.with(("props-title", project.id));
    let p = ui.painter().clone();
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    // `.title:focus` has no transition: the ring and fill switch at once.
    if focused {
        p.rect_filled(rect.expand(4.0), cr(14.0), t.accent_bg);
    }
    let (fill, border) = if focused { (t.surface, t.line2) } else { (t.bg1, t.line) };
    p.rect(rect, cr(10.0), fill, Stroke::new(1.0, border), StrokeKind::Inside);
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let st = &mut app.editor.properties;
    let edit = egui::TextEdit::singleline(&mut st.title)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(sans(14.0, 400))
        .text_color(t.text)
        .vertical_align(egui::Align::Center)
        .margin(egui::Margin::ZERO)
        .desired_width(inner.width());
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(id));
    c.set_clip_rect(inner.intersect(ui.clip_rect()));
    let resp = c.put(inner, edit);
    if resp.lost_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            st.title = project.title.clone();
        } else {
            let next = clean_title(&st.title);
            let next = if next.is_empty() { project.title.clone() } else { next };
            st.title = next.clone();
            if next != project.title {
                if let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id) {
                    pr.title = next;
                }
            }
        }
    }
}

// ---------------------------------------------------------------- theme

fn swatches(app: &mut App, ui: &mut Ui, t: &Theme, project: &data::Project, at: Pos2, w: f32, now: f64) -> f32 {
    let p = ui.painter().clone();
    let theme_c = app.editor.properties.pending_theme.map(|(c, _)| c).unwrap_or(project.theme);
    let custom = !SWATCHES.iter().any(|(_, h)| hex(*h) == theme_c);
    let (mut x, mut y) = (at.x, at.y);
    let n = SWATCHES.len() + 1;
    for i in 0..n {
        if x + 30.0 > at.x + w + 0.5 {
            x = at.x;
            y += 38.0;
        }
        let r = Rect::from_min_size(pos2(x, y), vec2(30.0, 30.0));
        let is_custom = i == SWATCHES.len();
        let (name, c) = if is_custom { ("Custom colour", theme_c) } else { (SWATCHES[i].0, hex(SWATCHES[i].1)) };
        let id = ui.scope_id().with(("swatch", i));
        let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name);
        // transform: scale(1.08) on hover, 0.18s --ease, both ways.
        let hovered = resp.hovered() || (motion::poke(ui) && i == 1);
        let scale = motion::scalar(ui, id.with("scale"), if hovered { 1.08 } else { 1.0 }, 0.18, motion::ease);
        let checked = if is_custom { custom } else { c == theme_c };
        let center = r.center();
        let rad = 15.0 * scale;
        // The checked ring replaces the inset hairline; box-shadow can't interpolate
        // between an inset and an outset list, so it switches at once.
        if checked {
            p.circle_filled(center, (15.0 + 4.0) * scale, c);
            p.circle_filled(center, (15.0 + 2.0) * scale, t.bg);
        }
        if is_custom && !custom {
            conic(&p, center, rad);
        } else {
            p.circle_filled(center, rad, c);
        }
        if !checked {
            p.circle_stroke(center, rad - 0.5 * scale, Stroke::new(scale, Color32::from_rgba_unmultiplied(0, 0, 0, 20)));
        }
        if checked {
            icons::paint(&p, icons::icon(icons::CHECK).stroke(3.0), center, 14.0 * scale, Color32::WHITE);
        } else if is_custom {
            icons::paint(&p, icons::PIPETTE, center, 14.0 * scale, Color32::WHITE);
        }
        if resp.clicked() {
            let st = &mut app.editor.properties;
            if is_custom {
                if st.picker.is_some() {
                    st.picker = None;
                } else {
                    st.picker = Some(theme_c);
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(Id::NULL.with("props-picker-at"), pos2(r.left(), r.bottom() + 8.0));
                        d.insert_temp(Id::NULL.with("props-picker-opened"), now);
                    });
                }
            } else {
                st.picker = None;
                st.pending_theme = None;
                set_theme(app, project.id, c);
            }
        }
        x += 38.0;
    }
    y + 30.0
}

/// `conic-gradient(#e5484d, #d4a22b, #33a36b, #2aa5a0, #4f7fe0, #8b62d9, #e0607e, #e5484d)`.
fn conic(p: &egui::Painter, c: Pos2, r: f32) {
    const STOPS: [u32; 8] = [0xe5484d, 0xd4a22b, 0x33a36b, 0x2aa5a0, 0x4f7fe0, 0x8b62d9, 0xe0607e, 0xe5484d];
    let mut mesh = egui::Mesh::default();
    let n = 120;
    let at = |f: f32| {
        let seg = f * (STOPS.len() - 1) as f32;
        let k = (seg.floor() as usize).min(STOPS.len() - 2);
        mix(hex(STOPS[k + 1]), seg - k as f32, hex(STOPS[k]))
    };
    // CSS conic gradients start at the top and run clockwise; each wedge has its
    // own centre vertex so the hub stays crisp.
    let pt = |f: f32| {
        let a = f * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        c + vec2(a.cos(), a.sin()) * r
    };
    for i in 0..n {
        let (f0, f1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(c, at((f0 + f1) / 2.0));
        mesh.colored_vertex(pt(f0), at(f0));
        mesh.colored_vertex(pt(f1), at(f1));
        mesh.add_triangle(base, base + 1, base + 2);
    }
    p.add(Shape::mesh(mesh));
}

/// The shades parts are drawn in, light to dark.
fn ramp(p: &egui::Painter, _t: &Theme, theme_c: Color32, rect: Rect) {
    let bright = |c: &Color32| c.r() as u32 + c.g() as u32 + c.b() as u32;
    let mut list = shades(theme_c, 6);
    list.sort_by_key(|c| std::cmp::Reverse(bright(c)));
    let n = list.len() as f32;
    let seg = rect.width() / n;
    let rad = rect.height() / 2.0;
    for (i, c) in list.iter().enumerate() {
        let r = Rect::from_min_max(pos2(rect.left() + seg * i as f32, rect.top()), pos2(rect.left() + seg * (i as f32 + 1.0), rect.bottom()));
        let corners = egui::CornerRadius {
            nw: if i == 0 { rad as u8 } else { 0 },
            sw: if i == 0 { rad as u8 } else { 0 },
            ne: if i + 1 == list.len() { rad as u8 } else { 0 },
            se: if i + 1 == list.len() { rad as u8 } else { 0 },
        };
        // Overlap by a hair so no seam shows between segments.
        let r = if i + 1 < list.len() { r.with_max_x(r.right() + 0.5) } else { r };
        p.rect_filled(r, corners, *c);
    }
}

/// `.edges`: the "Show edges" switch row, bound to the editor's edge overlay.
fn edges_row(app: &mut App, ui: &mut Ui, t: &Theme, rect: Rect) {
    switch_row(ui, t, rect, "edges", "Show edges", &mut app.editor.edges);
}

/// A label with a switch at the right; clicking anywhere on the row flips `on`.
/// Returns whether it flipped.
fn switch_row(ui: &mut Ui, t: &Theme, rect: Rect, salt: &str, label: &str, on: &mut bool) -> bool {
    let id = ui.scope_id().with(salt);
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
    }
    let on = *on;
    let p = ui.painter();
    widgets::text(ui, p, pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, label, sans(13.5, 600), t.text);
    let track = Rect::from_min_size(pos2(rect.right() - 26.0, rect.center().y - 8.0), vec2(26.0, 16.0));
    // Track: background 0.25s --ease. Knob: transform 0.3s --spring (overshoots);
    // its fill has no transition and switches with the state.
    let bg = motion::color(ui, id.with("bg"), if on { t.accent } else { t.bg3 }, 0.25, motion::ease);
    let kx = motion::scalar(ui, id.with("knob"), if on { 10.0 } else { 0.0 }, 0.3, motion::spring);
    p.rect_filled(track, cr(8.0), bg);
    let knob = Rect::from_min_size(pos2(track.left() + 2.0 + kx, track.top() + 2.0), vec2(12.0, 12.0));
    widgets::shadows(p, knob, cr(6.0), &t.shadow_sm());
    p.circle_filled(knob.center(), 6.0, if on { t.on_accent } else { t.surface });
    resp.clicked()
}

// ---------------------------------------------------------------- canvas

fn canvas_card(app: &mut App, ui: &mut Ui, t: &Theme, project: &data::Project, at: Pos2, w: f32, now: f64) -> f32 {
    let p = ui.painter().clone();
    let inner_w = w - 2.0 - 24.0;
    let svg_h = (inner_w * 210.0 / 300.0).min(219.0);
    let label_h = 18.0 + 6.0 + 38.0;
    let h = 1.0 + 6.0 + svg_h + 4.0 + label_h + 12.0 + 1.0;
    let card = Rect::from_min_size(at, vec2(w, h));
    p.rect(card, cr(18.0), t.bg1, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let svg = Rect::from_min_size(pos2(card.left() + 13.0, card.top() + 7.0), vec2(inner_w, svg_h));
    let tw = app.editor.properties.tween.map(|tw| tw.value(now));
    build_volume(ui, &p, t, svg, tw);

    // Width X / Depth Y / Height Z.
    let names = [("Width", "X"), ("Depth", "Y"), ("Height", "Z")];
    let col_w = (inner_w - 16.0) / 3.0;
    let top = svg.bottom() + 4.0;
    for (i, (name, axis)) in names.iter().enumerate() {
        let x = svg.left() + i as f32 * (col_w + 8.0);
        let ax = hex(AX[i]);
        let cy = top + 9.0;
        p.circle_filled(pos2(x + 3.5, cy - 0.5), 3.5, ax);
        let r = widgets::text(ui, &p, pos2(x + 13.0, cy), Align2::LEFT_CENTER, name, sans(12.0, 600), t.text2);
        let sp = widgets::text_width(ui, " ", sans(12.0, 600));
        widgets::text(ui, &p, pos2(r.right() + sp + 2.0, cy), Align2::LEFT_CENTER, axis, sans(12.0, 500), t.muted);
        let field = Rect::from_min_size(pos2(x, top + 24.0), vec2(col_w, 38.0));
        dim_field(app, ui, t, project, i, field, ax);
    }
    card.bottom()
}

/// The isometric build-volume drawing (an SVG with a 300×210 viewBox, drawn to scale).
fn build_volume(ui: &Ui, p: &egui::Painter, t: &Theme, svg: Rect, [x, y, z]: [f32; 3]) {
    const VW: f32 = 300.0;
    const VH: f32 = 210.0;
    let c = (std::f32::consts::PI / 6.0).cos();
    let s = 0.5;
    let (x, y, z) = (x.max(1.0), y.max(1.0), z.max(1.0));
    let k = 0.3f32.min((VW - 90.0) / ((x + y) * c)).min((VH - 44.0) / ((x + y) * s + z));
    let raw = |px: f32, py: f32, pz: f32| [(px - py) * c * k, (px + py) * s * k - pz * k];
    let (l, r) = (raw(0.0, y, 0.0)[0], raw(x, 0.0, 0.0)[0]);
    let (tp, bt) = (raw(0.0, 0.0, z)[1], raw(x, y, 0.0)[1]);
    let (ox, oy) = (VW / 2.0 - (l + r) / 2.0, VH / 2.0 - (tp + bt) / 2.0 + 4.0);
    // viewBox → screen (preserveAspectRatio: xMidYMid meet).
    let sc = (svg.width() / VW).min(svg.height() / VH);
    let off = svg.center() - vec2(VW, VH) * sc / 2.0;
    let to = |q: [f32; 2]| off + vec2(q[0], q[1]) * sc;
    let pt = |px: f32, py: f32, pz: f32| {
        let q = raw(px, py, pz);
        to([q[0] + ox, q[1] + oy])
    };
    let v_o = pt(0.0, 0.0, 0.0);
    let v_x = pt(x, 0.0, 0.0);
    let v_y = pt(0.0, y, 0.0);
    let v_xy = pt(x, y, 0.0);
    let v_z = pt(0.0, 0.0, z);
    let v_xz = pt(x, 0.0, z);
    let v_yz = pt(0.0, y, z);
    let v_xyz = pt(x, y, z);

    let edge = Stroke::new(sc, t.line2);
    let poly = |pts: Vec<Pos2>, fill: Color32| {
        p.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
        let mut closed = pts;
        closed.push(closed[0]);
        p.add(Shape::line(closed, edge));
    };
    poly(vec![v_o, v_x, v_xy, v_y], t.bg2);
    for b in [v_z, v_x, v_y] {
        p.extend(Shape::dashed_line(&[v_o, b], edge, 3.0 * sc, 3.0 * sc));
    }
    poly(vec![v_y, v_xy, v_xyz, v_yz], mix(t.surface, 0.55, Color32::TRANSPARENT));
    poly(vec![v_x, v_xy, v_xyz, v_xz], mix(t.bg2, 0.60, Color32::TRANSPARENT));
    poly(vec![v_z, v_xz, v_xyz, v_yz], mix(t.surface, 0.80, Color32::TRANSPARENT));
    let axis = |a: Pos2, b: Pos2, col: Color32| {
        let st = Stroke::new(2.5 * sc, col);
        p.line_segment([a, b], st);
        p.circle_filled(a, 1.25 * sc, col);
        p.circle_filled(b, 1.25 * sc, col);
    };
    let (ax, ay, az) = (hex(AX[0]), hex(AX[1]), hex(AX[2]));
    axis(v_y, v_xy, ax);
    axis(v_x, v_xy, ay);
    axis(v_y, v_yz, az);
    let mid = |a: Pos2, b: Pos2, dx: f32, dy: f32| pos2((a.x + b.x) / 2.0 + dx * sc, (a.y + b.y) / 2.0 + dy * sc);
    let font = mono(11.5 * sc, 600);
    label(ui, p, mid(v_y, v_xy, -10.0, 16.0), &format!("{}", x.round() as i32), font.clone(), ax, true);
    label(ui, p, mid(v_x, v_xy, 10.0, 16.0), &format!("{}", y.round() as i32), font.clone(), ay, false);
    label(ui, p, mid(v_y, v_yz, -10.0, 4.0), &format!("{}", z.round() as i32), font, az, true);
}

/// SVG `<text>`: `at` is on the baseline, anchored at its end or start.
fn label(ui: &Ui, p: &egui::Painter, at: Pos2, s: &str, font: FontId, color: Color32, end: bool) {
    let g = galley(ui, s, font, color);
    let base = g.rows.first().and_then(|r| r.row.glyphs.first().map(|gl| r.pos.y + gl.pos.y)).unwrap_or(g.size().y * 0.8);
    let x = if end { at.x - g.size().x } else { at.x };
    p.galley(pos2(x, at.y - base), g, color);
}

fn dim_field(app: &mut App, ui: &mut Ui, t: &Theme, project: &data::Project, i: usize, rect: Rect, ax: Color32) {
    let id = Id::NULL.with(("props-dim", project.id, i));
    let p = ui.painter().clone();
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    // border-color and box-shadow (0 → 0 0 0 4px axis 14%), 0.2s --ease, both ways.
    let f = motion::scalar(ui, id.with("focus"), if focused { 1.0 } else { 0.0 }, 0.2, motion::ease);
    if f > 0.0 {
        p.rect_filled(rect.expand(4.0 * f), cr(19.0 + 4.0 * f), alpha(mix(ax, 0.14, Color32::TRANSPARENT), f));
    }
    p.rect(rect, cr(19.0), t.surface, Stroke::new(1.0, widgets::lerp_color(t.line2, ax, f)), StrokeKind::Inside);
    let mm = widgets::text(ui, &p, pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, "mm", sans(11.5, 400), t.muted);
    let inner = Rect::from_min_max(pos2(rect.left() + 14.0, rect.top()), pos2(mm.left() - 2.0, rect.bottom()));
    let st = &mut app.editor.properties;
    let edit = egui::TextEdit::singleline(&mut st.dims[i])
        .id(id)
        .frame(egui::Frame::NONE)
        .font(mono(13.0, 500))
        .text_color(t.text)
        .vertical_align(egui::Align::Center)
        .margin(egui::Margin::ZERO)
        .char_limit(6)
        .desired_width(inner.width());
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(id));
    c.set_clip_rect(inner.intersect(ui.clip_rect()));
    let resp = c.put(inner, edit);
    if resp.changed() {
        st.dims[i].retain(|ch| ch.is_ascii_digit() || ch == '.');
        // Save in-range values as they are typed; anything else waits for blur.
        if let (Some(a), Some(b), Some(c)) = (valid(&st.dims[0]), valid(&st.dims[1]), valid(&st.dims[2])) {
            if let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id) {
                pr.canvas = [a.round(), b.round(), c.round()];
            }
        }
    }
    if resp.lost_focus() {
        let fix = |s: &str, fallback: f32| s.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(20.0, 2000.0).round()).unwrap_or(fallback);
        let st = &mut app.editor.properties;
        let cur = app.projects.iter().find(|p| p.id == project.id).map(|p| p.canvas).unwrap_or(project.canvas);
        let next = [fix(&st.dims[0], cur[0]), fix(&st.dims[1], cur[1]), fix(&st.dims[2], cur[2])];
        st.dims = next.map(|v| format!("{}", v as i32));
        if let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id) {
            pr.canvas = next;
        }
    }
}

// ---------------------------------------------------------------- bill of materials

fn fmt_size(d: [f32; 3]) -> String {
    d.iter().map(|v| if *v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }).collect::<Vec<_>>().join(" × ")
}

#[allow(clippy::too_many_arguments)]
fn bom(ui: &mut Ui, t: &Theme, printed: &[data::Part], hw: &[Hardware], left: f32, mut y: f32, w: f32, fade: f32) -> f32 {
    // `li { animation: fade 180ms var(--ease) }` as the list mounts.
    let mut p = ui.painter().clone();
    p.multiply_opacity(fade);
    let inner = w - 16.0;
    let row = |ui: &mut Ui, y: &mut f32, key: (usize, usize), qty: String, label: &str, pn: Option<String>, meta: String, tip: &str| {
        let meta_max = (inner * 0.48).max(0.0);
        let mg = galley_lh(ui, &meta, sans(11.5, 400), t.muted, meta_max, 11.5 * 1.5, usize::MAX);
        let item_w = inner - 23.0 - 6.0 - 6.0 - mg.size().x;
        let lg = galley_lh(ui, label, sans(12.5, 550), t.text, item_w, 12.5 * 1.5, usize::MAX);
        let pg = pn.map(|s| galley(ui, s, mono(10.5, 400), t.muted));
        let item_h = lg.size().y + pg.as_ref().map_or(0.0, |_| 1.0 + 10.5 * 1.5);
        let h = item_h.max(mg.size().y).max(12.5 * 1.5) + 10.0;
        let r = Rect::from_min_size(pos2(left, *y), vec2(w, h));
        let mut resp = ui.interact(r, ui.scope_id().with(("bom", key)), Sense::hover());
        if !tip.is_empty() {
            resp = resp.on_hover_text(tip);
        }
        // background-color 150ms (CSS `ease`), both ways.
        let hovered = resp.hovered() || (motion::poke(ui) && key == (0, 1));
        let bg = motion::color(ui, resp.id.with("bg"), if hovered { t.bg2 } else { Color32::TRANSPARENT }, 0.15, motion::css_ease);
        if bg.a() > 0 {
            p.rect_filled(r, cr(8.0), bg);
        }
        let cy = r.center().y;
        widgets::text(ui, &p, pos2(r.left() + 8.0, cy), Align2::LEFT_CENTER, &qty, mono(11.5, 400), t.muted);
        let ix = r.left() + 8.0 + 23.0 + 6.0;
        let iy = cy - item_h / 2.0;
        let lh = lg.size().y;
        put(&p, pos2(ix, iy), Align2::LEFT_TOP, lg);
        if let Some(pg) = pg {
            put(&p, pos2(ix, iy + lh + 1.0 + 10.5 * 1.5 / 2.0), Align2::LEFT_CENTER, pg);
        }
        // Right-aligned, possibly wrapped meta.
        let mw = mg.size().x;
        let mh = mg.size().y;
        let mut job = (*mg.job).clone();
        job.halign = egui::Align::RIGHT;
        let mg = ui.fonts_mut(|f| f.layout_job(job));
        let _ = mw;
        p.galley(pos2(r.right() - 8.0, cy - mh / 2.0), mg, t.muted);
        *y += h;
    };
    let group = |ui: &mut Ui, y: &mut f32, key: usize, label: &str| {
        let r = Rect::from_min_size(pos2(left, *y), vec2(w, 30.0));
        let resp = ui.interact(r, ui.scope_id().with(("bomg", key)), Sense::hover());
        let bg = motion::color(ui, resp.id.with("bg"), if resp.hovered() { t.bg2 } else { t.bg1 }, 0.15, motion::css_ease);
        p.rect_filled(r, cr(8.0), bg);
        widgets::text(ui, &p, pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, label, sans(12.0, 600), t.text2);
        *y += 30.0;
    };
    let mut first = true;
    let mut gap = |y: &mut f32| {
        if !first {
            *y += 2.0;
        }
        first = false;
    };
    for (i, part) in printed.iter().enumerate() {
        gap(&mut y);
        let pn = (!part.number.is_empty()).then(|| format!("{} {}", part.number, part.rev));
        row(ui, &mut y, (0, i), "1×".into(), part.label, pn, format!("{} mm", fmt_size(part.dims)), "");
    }
    if !hw.is_empty() {
        gap(&mut y);
        group(ui, &mut y, 0, "Hardware");
    }
    for (i, h) in hw.iter().enumerate() {
        gap(&mut y);
        row(ui, &mut y, (1, i), format!("{}×", h.qty), h.name, None, h.spec.to_string(), h.note);
    }
    y
}
