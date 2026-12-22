//! Properties (`Properties.svelte`), in a window of their own opened from File: the design's name, the printer's
//! build volume with its isometric preview, the edge overlay, and, for a design opened from a
//! file, its source and last build. Part colours come from the design itself
//! (`color "#…"` on a part).

use std::sync::Arc;

use egui::{Align2, Color32, CursorIcon, FontId, Galley, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::data;
use crate::icons;
use crate::theme::{Theme, alpha, hex, mix, mono, sans};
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
    /// The scroll content overflowed last frame (the scrollbar takes 10px).
    overflow: bool,
    /// The content's height last frame (the window fits it).
    content_h: f32,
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
    // Debug pokes (PLOCEUS_ANIM_POKE): flip the switch, grow X, then focus the Y field.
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
        st.dims = project.canvas.map(|v| format!("{v}"));
        crate::properties::sync_printer(app, project.id);
    }
    let st = &mut app.editor.properties;
    // The preview only follows in-range values, so a half-typed number keeps the box.
    for i in 0..3 {
        if let Some(v) = valid(&st.dims[i]) {
            st.tween[i].set(v, now, [220.0, 220.0, 250.0][i]);
        }
    }
    if st.tween.iter().any(|tw| tw.busy(now)) {
        ui.ctx().request_repaint();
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
    app.editor.properties.content_h = out.content_size.y;
}


/// The Properties window: when it opened, and when its exit started (NaN while open).
pub struct Window {
    opened: f64,
    closing: f64,
}

impl Window {
    pub fn new() -> Self {
        Self { opened: f64::NAN, closing: f64::NAN }
    }
    pub fn close(&mut self, ctx: &egui::Context) {
        if self.closing.is_nan() {
            self.closing = ctx.input(|i| i.time);
        }
    }
}

/// The Properties window, drawn like Settings: over the blurred page, entering
/// 0.26s --ease from opacity 0, `scale(0.97) translateY(8px)`, leaving 0.16s.
pub fn window(app: &mut App, ctx: &egui::Context) {
    let t = theme(ctx);
    let now = ctx.input(|i| i.time);
    if app.current().is_none() {
        app.props_window = None;
        return;
    }
    let st = app.props_window.as_mut().unwrap();
    // Until the content has been measured once, the height snaps to it.
    let st_first = widgets::elapsed(ctx, st.opened) < 0.05 || st.opened.is_nan();
    if st.opened.is_nan() {
        st.opened = now;
    }
    let closing = !st.closing.is_nan();
    let (op, scale, dy) = if closing {
        let k = widgets::play(ctx, st.closing, 0.0, 0.16, widgets::ease);
        if k >= 1.0 && widgets::freeze().is_none() {
            app.props_window = None;
            return;
        }
        (1.0 - k, 1.0 - 0.02 * k, 0.0)
    } else {
        let k = widgets::play(ctx, st.opened, 0.0, 0.26, widgets::ease);
        (k, 0.97 + 0.03 * k, 8.0 * (1.0 - k))
    };
    let screen = ctx.content_rect();
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    egui::Area::new(Id::NULL.with("props-modal")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (_, back) = ui.allocate_exact_size(screen.size(), Sense::click());
        crate::backdrop::modal_backdrop(ui.painter(), screen, t.scrim);
        if back.clicked() {
            close = true;
        }
        let w = 600.0f32.min(screen.width() * 0.94);
        // The window fits its content (as it was last frame), easing when it
        // changes (the build-volume card opening), up to 90% of the window.
        let want = (62.0 + app.editor.properties.content_h + 4.0).min(screen.height() * 0.9);
        let hid = Id::NULL.with("props-window-h");
        if st_first {
            widgets::tween_set(ctx, hid, want);
        }
        let h = widgets::tween(ctx, hid, want, 0.28, widgets::ease);
        let rect = Rect::from_center_size(screen.center(), vec2(w, h));
        let c = rect.center().to_vec2();
        let tf = egui::emath::TSTransform::new(c * (1.0 - scale) + vec2(0.0, dy * scale), scale);
        ui.with_visual_transform(tf, |ui| {
            ui.set_opacity(op.clamp(0.0, 1.0));
            let p = ui.painter().clone();
            ui.interact(rect, Id::NULL.with("props-dialog"), Sense::click());
            widgets::card(&p, rect, 24.0, t.bg, Some(t.line2), &t.shadow_lg());
            let hy = rect.top() + 14.0 + 18.0;
            put(&p, pos2(rect.left() + 24.0, hy), Align2::LEFT_CENTER, widgets::galley_ls(ui, "Properties", sans(20.0, 700), t.text, -0.02));
            if widgets::IconBtn::new(icons::X).icon_size(17.0).show(ui, pos2(rect.right() - 16.0 - 17.0, hy), "props-close").clicked() {
                close = true;
            }
            // The pane under the title, inset from the card's rounded corners.
            let body = Rect::from_min_max(pos2(rect.left() + 6.0, rect.top() + 62.0), pos2(rect.right() - 6.0, rect.bottom() - 4.0));
            let mut bui = widgets::child(ui, body, "props-window-body");
            show(app, &mut bui, body);
        });
    });
    if close && let Some(st) = &mut app.props_window {
        st.close(ctx);
    }
}

fn valid(s: &str) -> Option<f32> {
    let v: f32 = s.trim().parse().ok()?;
    (v.is_finite() && (20.0..=2000.0).contains(&v)).then_some(v)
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

    // ------------------------------------------------ Design name
    y += 14.0;
    h4(ui, &p, t, left, y, "Design name");
    y += H4 + 8.0;
    let field = Rect::from_min_size(pos2(left, y), vec2(w, 38.0));
    title_field(app, ui, t, project, field);
    y += 38.0;
    section_end(&p, &mut y);

    // ------------------------------------------------ Printer
    y += 14.0;
    h4(ui, &p, t, left, y, "Printer");
    y += H4 + 4.0;
    let (src_line, check) = match app.docs.get(&project.id) {
        Some(doc) => {
            let fits = doc.latest.as_ref().and_then(|b| b.checks.iter().find(|c| c.text.contains("fits_bed")).map(|c| (c.pass, c.detail.clone())));
            let summary = doc.latest.as_ref().map(|b| b.printer.clone()).filter(|s| !s.is_empty());
            let mut line = match printer(&doc.text) {
                Some(pr) if pr.block => format!("From the `printer` block on line {} of {}: the build checks every made part fits this bed (W0620). A size typed here is written to that block.", pr.line, doc.file_name()),
                Some(pr) => format!("From `check fits_bed` on line {} of {}: the build checks the parts it lists fit this volume. A size typed here is written to that line.", pr.line, doc.file_name()),
                None => format!("Assumed: {} × {} × {} mm, the build's default bed. A size typed here writes a `printer {{ bed: size(…) }}` block.", ASSUMED[0], ASSUMED[1], ASSUMED[2]),
            };
            if let Some(sm) = summary {
                line = format!("{line}\n{}", sm.split("; ").next().unwrap_or(&sm));
            }
            (line, fits)
        }
        None => ("Assumed: the design has no file yet, so nothing checks its parts against a printer.".to_string(), None),
    };
    let g = sub(ui, t, &src_line, w);
    let gh = g.size().y;
    put(&p, pos2(left, y), Align2::LEFT_TOP, g);
    y += gh;
    if let Some((pass, detail)) = check {
        let (ic, col, txt) = match pass {
            Some(true) => (icons::CIRCLE_CHECK, t.ok, "Every listed part fits".to_string()),
            Some(false) => (icons::CIRCLE_X, t.bad, format!("Does not fit: {detail}")),
            None => (icons::CIRCLE_ALERT, t.muted, format!("Not checked: {detail}")),
        };
        y += 6.0;
        icons::paint(&p, ic, pos2(left + 7.0, y + 9.0), 14.0, col);
        let g = galley_lh(ui, &txt, sans(12.5, 500), col, w - 22.0, SUB, 3);
        let gh = g.size().y;
        put(&p, pos2(left + 22.0, y), Align2::LEFT_TOP, g);
        y += gh.max(18.0);
    }
    let full = 14.0 + card_height(w);
    canvas_card(app, ui, t, project, pos2(left, y + 8.0), w, now);
    y += full;
    section_end(&p, &mut y);

    // ------------------------------------------------ Bed in the view
    y += 14.0;
    let mut bed = project.bed;
    if switch_row(ui, t, Rect::from_min_size(pos2(left, y), vec2(w, H4)), "bed", "Show print bed", &mut bed)
        && let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id)
    {
        pr.bed = bed;
    }
    y += H4 + 4.0;
    let g = sub(ui, t, "Draw the printer's bed and build volume in the 3D view.", w);
    let gh = g.size().y;
    put(&p, pos2(left, y), Align2::LEFT_TOP, g);
    y += gh;
    section_end(&p, &mut y);

    // ------------------------------------------------ Appearance
    y += 14.0;
    switch_row(ui, t, Rect::from_min_size(pos2(left, y), vec2(w, H4)), "edges", "Show edges", &mut app.editor.edges);
    y += H4 + 4.0;
    let g = sub(ui, t, "Outline the edges between faces in the 3D view.", w);
    let gh = g.size().y;
    put(&p, pos2(left, y), Align2::LEFT_TOP, g);
    y += gh;
    section_end(&p, &mut y);

    // ------------------------------------------------ Source
    y += 14.0;
    h4(ui, &p, t, left, y, "Source");
    y += H4 + 4.0;
    if !app.docs.contains_key(&project.id) {
        let text = match &project.file {
            Some(f) => f.display().to_string(),
            None => "No file yet. The design gets its design.weave when Ploceus first builds it.".into(),
        };
        let g = sub(ui, t, &text, w);
        let gh = g.size().y;
        put(&p, pos2(left, y), Align2::LEFT_TOP, g);
        y += gh;
    }
    if let Some(doc) = app.docs.get(&project.id) {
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
            if let Some(w) = &mut app.props_window {
                w.close(ui.ctx());
            }
        }
        y += 34.0;
    }

    y += 18.0 + 20.0 - 3.0 * (1.0 - k);

    ui.allocate_rect(Rect::from_min_max(origin, pos2(pane.right() - bar, y)), Sense::hover());
}

// ---------------------------------------------------------------- printer

/// The printer a design is checked against: its `check fits_bed(…, bed: size(x, y, z))` line.
pub struct Printer {
    /// The text inside `size(…)` (what an edit replaces).
    pub range: std::ops::Range<usize>,
    pub dims: [f32; 3],
    pub line: usize,
    /// From the design's `printer { bed: size(…) }` block (else a `fits_bed` line).
    pub block: bool,
}

/// The printer every design is drawn with when it names none (labelled as assumed).
pub const ASSUMED: [f32; 3] = [220.0, 220.0, 250.0];

/// The `printer { … }` block: its `{` offset, its `}` offset and its line.
fn printer_block(src: &str) -> Option<(usize, usize, usize)> {
    let mut at = 0;
    for line in src.split_inclusive('\n') {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("printer")
            && rest.trim_start().starts_with('{')
        {
            let open = at + (line.len() - t.len()) + 7 + (rest.len() - rest.trim_start().len());
            let close = open + src[open..].find('}')?;
            return Some((open, close, src[..at].matches('\n').count() + 1));
        }
        at += line.len();
    }
    None
}

/// `size(x, y, z)` at the start of `s` (after `bed:`): the inner text's range and the numbers.
fn size_at(s: &str) -> Option<(std::ops::Range<usize>, [f32; 3])> {
    let lead = s.len() - s.trim_start().len();
    let args = s.trim_start().strip_prefix("size(")?;
    let close = args.find(')')?;
    let nums: Vec<f32> = args[..close].split(',').filter_map(|a| a.trim().trim_end_matches("mm").trim().parse().ok()).collect();
    if nums.len() != 3 || args[..close].split(',').count() != 3 {
        return None;
    }
    Some((lead + 5..lead + 5 + close, [nums[0], nums[1], nums[2]]))
}

/// The design's printer: the `bed: size(x, y, z)` of its `printer` block, else of its
/// `fits_bed` check.
pub fn printer(src: &str) -> Option<Printer> {
    if let Some((open, close, line)) = printer_block(src)
        && let Some(b) = src[open..close].find("bed:")
        && let Some((r, dims)) = size_at(&src[open + b + 4..close])
    {
        let base = open + b + 4;
        return Some(Printer { range: base + r.start..base + r.end, dims, line, block: true });
    }
    let mut from = 0;
    while let Some(k) = src[from..].find("fits_bed(") {
        let i = from + k;
        from = i + 9;
        let line_start = src[..i].rfind('\n').map_or(0, |j| j + 1);
        if src[line_start..i].contains("//") {
            continue;
        }
        let line_end = src[i..].find('\n').map_or(src.len(), |j| i + j);
        let call = &src[i..line_end];
        let Some(b) = call.find("bed:") else { continue };
        let rest = &call[b + 4..];
        let lead = rest.len() - rest.trim_start().len();
        let Some(args) = rest.trim_start().strip_prefix("size(") else { continue };
        let Some(close) = args.find(')') else { continue };
        let start = i + b + 4 + lead + 5;
        let nums: Vec<f32> = args[..close].split(',').filter_map(|a| a.trim().trim_end_matches("mm").trim().parse().ok()).collect();
        if nums.len() != 3 || args[..close].split(',').count() != 3 {
            continue;
        }
        return Some(Printer { range: start..start + close, dims: [nums[0], nums[1], nums[2]], line: src[..i].matches('\n').count() + 1, block: false });
    }
    None
}

/// Draw the bed the design is checked against (or the assumed one) in the 3D view.
pub fn sync_printer(app: &mut App, id: u32) {
    let dims = app.docs.get(&id).map(|d| printer(&d.text).map_or(ASSUMED, |p| p.dims));
    if let Some(dims) = dims
        && let Some(pr) = app.projects.iter_mut().find(|p| p.id == id)
    {
        pr.canvas = dims;
    }
}

/// A size typed in Properties, written into the design: its `fits_bed` line, or a new one
/// checking every printed part.
pub(crate) fn write_printer(app: &mut App, id: u32, dims: [f32; 3], now: f64) {
    let Some(doc) = app.docs.get_mut(&id) else { return };
    let size = format!("{}, {}, {}", dims[0], dims[1], dims[2]);
    let r = match printer(&doc.text) {
        Some(p) if p.dims == dims => return,
        Some(p) => doc.apply_edit(p.range, &size, now),
        // A `printer` block without a bed gets one; otherwise a new block. The build checks
        // every made part against the printer's bed (W0620).
        None => match printer_block(&doc.text) {
            Some((open, _, _)) => doc.apply_edit(open + 1..open + 1, &format!(" bed: size({size}),"), now),
            None => {
                let sep = if doc.text.ends_with('\n') || doc.text.is_empty() { "" } else { "\n" };
                let line = format!("{sep}printer {{ bed: size({size}) }}\n");
                let end = doc.text.len();
                doc.apply_edit(end..end, &line, now)
            }
        },
    };
    if let Err(e) = r {
        app.notify(format!("Could not save the printer size: {e}"));
    }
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
                    pr.title = next.clone();
                }
                // Into the file's `design` line, so the title is the file's.
                let now = ui.input(|i| i.time);
                if let Some(doc) = app.docs.get_mut(&project.id) {
                    let _ = doc.set_description(&next, now);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- switch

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
    widgets::text(ui, p, pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, label, sans(13.5, 680), t.text);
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

/// The build-volume card's height at width `w`.
fn card_height(w: f32) -> f32 {
    let inner_w = w - 2.0 - 24.0;
    let svg_h = (inner_w * 210.0 / 300.0).min(219.0);
    let label_h = 18.0 + 6.0 + 38.0;
    1.0 + 6.0 + svg_h + 4.0 + label_h + 12.0 + 1.0
}

fn canvas_card(app: &mut App, ui: &mut Ui, t: &Theme, project: &data::Project, at: Pos2, w: f32, now: f64) -> f32 {
    let p = ui.painter().clone();
    let inner_w = w - 2.0 - 24.0;
    let svg_h = (inner_w * 210.0 / 300.0).min(219.0);
    let h = card_height(w);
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
                pr.canvas = [a, b, c];
            }
        }
    }
    if resp.lost_focus() {
        let fix = |s: &str, fallback: f32| s.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| (v.clamp(20.0, 2000.0) * 10.0).round() / 10.0).unwrap_or(fallback);
        let st = &mut app.editor.properties;
        let cur = app.projects.iter().find(|p| p.id == project.id).map(|p| p.canvas).unwrap_or(project.canvas);
        let next = [fix(&st.dims[0], cur[0]), fix(&st.dims[1], cur[1]), fix(&st.dims[2], cur[2])];
        st.dims = next.map(|v| format!("{v}"));
        if let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id) {
            pr.canvas = next;
        }
        // Into the design's source, so the build checks it and the agent sees it.
        write_printer(app, project.id, next, widgets::now(ui));
    }
}

#[cfg(test)]
mod tests {
    use super::printer;

    #[test]
    fn printer_block_wins_over_fits_bed() {
        let src = "part a = box(10, 10, 10)\nprinter { nozzle: 0.4 mm, bed: size(256, 256, 250) }\ncheck fits_bed(a, bed: size(100, 100, 100))\n";
        let p = printer(src).unwrap();
        assert!(p.block);
        assert_eq!((p.dims, p.line), ([256.0, 256.0, 250.0], 2));
        assert_eq!(&src[p.range], "256, 256, 250");
        let p = printer("part a = box(10, 10, 10)\ncheck fits_bed(a, bed: size(100, 90, 80))\n").unwrap();
        assert!(!p.block);
        assert_eq!(p.dims, [100.0, 90.0, 80.0]);
        assert!(printer("printer { nozzle: 0.6 mm }\n").is_none());
    }
}
