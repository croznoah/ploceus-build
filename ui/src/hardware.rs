//! Hardware stage tab: a card per `hardware` line of the design (screws, nuts, inserts,
//! magnets...), as written and as the build checked it: the count, the size, where it goes
//! (`at lid.screws`), what the build found along it (how far a screw bites, where a nut
//! pocket opens) and the problems on its line with their fixes. Screws and nuts the standard
//! library models (`std.socket_head_screw`, `std.button_head_screw`, `std.hex_nut`) get a
//! preview of that model, built off the UI thread and drawn by a small software rasteriser;
//! other hardware gets none.

use std::collections::HashMap;
use std::sync::mpsc;

use egui::{Align2, Color32, ColorImage, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2};
use glam::{Mat3, Vec3, vec3};

use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::theme::{Theme, mono, sans};
use crate::widgets::{self, Pill, cr, galley, theme};

#[derive(Default)]
pub struct HardwareState {
    previews: HashMap<String, Preview>,
    /// Library models by their call (`std.hex_nut(M3)`): built, or being built.
    models: HashMap<String, Option<std::sync::Arc<Model>>>,
    pending: HashMap<String, mpsc::Receiver<Option<Model>>>,
}

struct Preview {
    rot: Mat3,
    tex: Option<TextureHandle>,
    /// What the texture was drawn for: size in device px and dark mode.
    drawn: Option<([usize; 2], bool, Mat3, bool)>,
}

/// Whether the design has hardware lines (the Hardware tab shows only then).
pub fn has_rows(kind: ModelKind) -> bool {
    crate::real::get(kind).is_some_and(|b| !b.hardware.is_empty())
}

// ---------------------------------------------------------------- rows

/// A hardware line as a card shows it.
struct Row {
    key: String,
    name: String,
    spec: String,
    qty: u32,
    /// The library model that stands for it, as a call (`std.hex_nut(M3)`).
    model: Option<String>,
    note: Option<String>,
    found: Option<String>,
    /// Problems on its line: error, message and fix.
    problems: Vec<(bool, String, Option<String>)>,
    /// Where the line is: file to open (`None`: the design's own) and byte offset.
    at: (Option<std::path::PathBuf>, usize),
    place: String,
}

/// `M3x14` -> (3, 14); `M3` -> (3, none).
fn size(words: &[String]) -> Option<(String, Option<String>)> {
    words.iter().find_map(|w| {
        let w = w.strip_prefix('M').or_else(|| w.strip_prefix('m'))?;
        match w.split_once(['x', 'X']) {
            Some((d, l)) => (d.parse::<f64>().is_ok() && l.parse::<f64>().is_ok()).then(|| (d.to_string(), Some(l.to_string()))),
            None => w.parse::<f64>().is_ok().then(|| (w.to_string(), None)),
        }
    })
}

/// The standard library's model of a line, when it has one.
fn library_call(words: &[String]) -> Option<String> {
    let (d, l) = size(words)?;
    let has = |s: &str| words.iter().any(|w| w.to_lowercase().contains(s));
    if has("nut") {
        return ["2", "2.5", "3", "4", "5"].contains(&d.as_str()).then(|| format!("std.hex_nut(M{d})"));
    }
    let l = l?;
    if has("socket") {
        return ["2", "2.5", "3", "4", "5"].contains(&d.as_str()).then(|| format!("std.socket_head_screw(M{d}, l: {l})"));
    }
    if has("button") {
        return ["3", "4", "5"].contains(&d.as_str()).then(|| format!("std.button_head_screw(M{d}, l: {l})"));
    }
    None
}

/// The size in words: "M3 thread, 14 mm long".
fn spec(words: &[String]) -> String {
    match size(words) {
        Some((d, Some(l))) => format!("M{d} thread · {l} mm long"),
        Some((d, None)) => format!("M{d}"),
        None => String::new(),
    }
}

fn rows(b: &crate::real::Build, design: &std::path::Path) -> Vec<Row> {
    b.hardware
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let file_name = match h.file {
                Some(k) => b.files[k].0.clone(),
                None => design.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
            };
            Row {
                key: format!("{i}:{}", h.words.join(" ")),
                name: h.words.join(" "),
                spec: spec(&h.words),
                qty: h.count,
                model: library_call(&h.words),
                note: h.note.clone(),
                found: h.found.clone(),
                problems: h.diags.iter().filter_map(|&k| b.diags.get(k)).map(|d| (d.error, format!("{} {}", d.code, d.message), d.fix.clone())).collect(),
                at: (h.file.map(|k| b.files[k].1.clone()), h.span.0),
                place: match &h.at {
                    Some(a) => format!("at {a} · {file_name}:{}", h.line),
                    None => format!("not placed · {file_name}:{}", h.line),
                },
            }
        })
        .collect()
}

/// Build a library model off the UI thread: the part a one-line design makes of it.
fn build_model(call: &str) -> Option<Model> {
    let src = format!("part hw reference {{\n  s = {call}\n}}\n");
    let model = ploceus_eval::evaluate_in(&src, None);
    if model.errors() > 0 {
        return None;
    }
    let body = model.parts.first()?.body.as_ref()?;
    let mesh = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.12 });
    // The kernel is z up; the preview's camera is y up.
    let pos: Vec<Vec3> = mesh.positions.iter().map(|p| vec3(p.x as f32, p.z as f32, -p.y as f32)).collect();
    let mut m = Model::default();
    let steel = m.mat(0xbfc6d0, 0.32, 0.92);
    // Smooth normals inside a face, sharp between faces.
    let mut acc: HashMap<(u32, u32), Vec3> = HashMap::new();
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let n = (pos[t[1] as usize] - pos[t[0] as usize]).cross(pos[t[2] as usize] - pos[t[0] as usize]);
        for &i in t {
            *acc.entry((f.ix() as u32, i)).or_insert(Vec3::ZERO) += n;
        }
    }
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let p = t.map(|k| pos[k as usize]);
        let flat = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
        let n = t.map(|k| acc.get(&(f.ix() as u32, k)).map(|n| n.normalize_or(flat)).unwrap_or(flat));
        m.tris.push(Tri { p, n, m: steel });
    }
    Some(m)
}

// ---------------------------------------------------------------- layout

const PREVIEW_H: f32 = 172.0;

struct CardText {
    name: std::sync::Arc<egui::Galley>,
    spec: Option<std::sync::Arc<egui::Galley>>,
    lines: Vec<(f32, std::sync::Arc<egui::Galley>)>,
    height: f32,
}

fn card_text(ui: &Ui, row: &Row, w: f32, t: &Theme) -> CardText {
    let name = relayout_ls(ui, &row.name, w, t);
    let mut h = 16.0 + name.size().y;
    let spec = (!row.spec.is_empty()).then(|| galley(ui, &row.spec, mono(12.0, 400), t.text2));
    if let Some(s) = &spec {
        h += 5.0 + s.size().y.max(15.8);
    }
    let mut lines = vec![];
    let mut para = |text: &str, color: Color32, gap: f32, h: &mut f32| {
        let g = widgets::galley_lh(ui, text, sans(13.0, 400), color, w, 13.0 * 1.45, usize::MAX);
        *h += gap + g.size().y;
        lines.push((gap, g));
    };
    para(&row.place, t.muted, 5.0, &mut h);
    if let Some(n) = &row.note {
        para(n, t.text2, 5.0, &mut h);
    }
    if let Some(f) = &row.found {
        para(&format!("Build: {f}"), t.text2, 8.0, &mut h);
    }
    for (error, msg, fix) in &row.problems {
        para(msg, if *error { t.bad } else { t.warn }, 8.0, &mut h);
        if let Some(fix) = fix {
            para(&format!("Fix: {fix}"), t.text2, 3.0, &mut h);
        }
    }
    h += 14.0 + 32.0 + 16.0;
    CardText { name, spec, lines, height: h }
}

/// The card title: 17px/650 with -0.3px letter spacing, wrapped at line-height 1.5.
fn relayout_ls(ui: &Ui, text: &str, w: f32, t: &Theme) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, egui::TextFormat { font_id: sans(17.0, 650), color: t.text, line_height: Some(25.5), extra_letter_spacing: -0.3, ..Default::default() });
    job.wrap = egui::text::TextWrapping { max_width: w, ..Default::default() };
    ui.fonts_mut(|f| f.layout_job(job))
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let kind = app.current().map(|p| p.model).unwrap_or(ModelKind::Empty);
    let design = app.active.and_then(|id| app.docs.get(&id)).map(|d| d.path.clone()).unwrap_or_default();
    let build = crate::real::get(kind);
    let rows = build.as_ref().map(|b| rows(b, &design)).unwrap_or_default();
    ui.painter().rect_filled(rect, 0.0, t.bg1);
    let mut c = widgets::child(ui, rect, "hardware");
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    let vw = ui.ctx().content_rect().width();
    let pad = (vw * 0.03).clamp(16.0, 36.0);
    let mut goto = None;
    let st = &mut app.editor.hardware;
    // Library models: start the missing ones, collect the finished ones.
    for call in rows.iter().filter_map(|r| r.model.clone()) {
        if !st.models.contains_key(&call) && !st.pending.contains_key(&call) {
            let (tx, rx) = mpsc::channel();
            let ctx = ui.ctx().clone();
            let c2 = call.clone();
            std::thread::spawn(move || {
                let m = std::panic::catch_unwind(|| build_model(&c2)).ok().flatten();
                let _ = tx.send(m);
                ctx.request_repaint();
            });
            st.pending.insert(call, rx);
        }
    }
    st.pending.retain(|call, rx| match rx.try_recv() {
        Ok(m) => {
            st.models.insert(call.clone(), m.map(std::sync::Arc::new));
            false
        }
        Err(mpsc::TryRecvError::Empty) => true,
        Err(mpsc::TryRecvError::Disconnected) => {
            st.models.insert(call.clone(), None);
            false
        }
    });
    let pieces: u32 = rows.iter().map(|r| r.qty).sum();
    let flagged = rows.iter().filter(|r| !r.problems.is_empty()).count();
    egui::ScrollArea::vertical().id_salt("hardware-scroll").auto_shrink([false, false]).show_viewport(&mut c, |ui, _vp| {
        let avail = ui.available_width();
        let section_w = avail.min(1240.0);
        let left = ui.max_rect().left() + (avail - section_w) / 2.0 + pad;
        let inner_w = section_w - pad * 2.0;
        let top = ui.max_rect().top() + pad;
        // h2: 25px bold, -0.7px letter spacing, line-height 1.5.
        let mut job = egui::text::LayoutJob::default();
        job.append("Hardware", 0.0, egui::TextFormat { font_id: sans(25.0, 700), color: t.text, extra_letter_spacing: -0.7, ..Default::default() });
        let h2 = ui.fonts_mut(|f| f.layout_job(job));
        let h2w = h2.size().x;
        widgets::put(ui.painter(), pos2(left, top + 37.5 / 2.0), Align2::LEFT_CENTER, h2);
        let mut sum = format!("{} line{} · {pieces} piece{} to buy", rows.len(), if rows.len() == 1 { "" } else { "s" }, if pieces == 1 { "" } else { "s" });
        if flagged > 0 {
            sum += &format!(" · {flagged} with problems");
        }
        widgets::text(ui, ui.painter(), pos2(left + h2w + 14.0, top + 37.5 / 2.0 + 2.0), Align2::LEFT_CENTER, &sum, sans(13.0, 500), if flagged > 0 { t.warn } else { t.muted });
        let grid_top = top + 37.5 + 20.0;
        if rows.is_empty() {
            let msg = if build.is_none() { "The design has not built yet." } else { "This design lists no hardware. Bought parts go in `hardware` lines: `hardware M3x8 socket_head x4 at lid.screws`." };
            widgets::text(ui, ui.painter(), pos2(left, grid_top + 10.0), Align2::LEFT_CENTER, msg, sans(13.0, 400), t.muted);
        }
        // grid-template-columns: repeat(auto-fill, minmax(min(260px, 100%), 1fr)); gap 16px
        let min = 260f32.min(inner_w);
        let cols = (((inner_w + 16.0) / (min + 16.0)).floor() as usize).max(1);
        let col_w = (inner_w - 16.0 * (cols - 1) as f32) / cols as f32;
        let texts: Vec<CardText> = rows.iter().map(|r| card_text(ui, r, col_w - 32.0, &t)).collect();
        let mut y = grid_top;
        for (ri, chunk) in rows.chunks(cols).enumerate() {
            let row_h = (0..chunk.len()).map(|k| PREVIEW_H + texts[ri * cols + k].height).fold(0.0, f32::max) + 2.0;
            for (k, row) in chunk.iter().enumerate() {
                let i = ri * cols + k;
                let card = Rect::from_min_size(pos2(left + k as f32 * (col_w + 16.0), y), vec2(col_w, row_h));
                let model = row.model.as_ref().and_then(|c| st.models.get(c).cloned().flatten());
                let loading = row.model.as_ref().is_some_and(|c| st.pending.contains_key(c));
                if card_ui(ui, &mut st.previews, card, row, model.as_deref(), loading, &texts[i], &t) {
                    goto = Some(row.at.clone());
                }
            }
            y += row_h + 16.0;
        }
        let bottom = y - 16.0 + pad;
        ui.allocate_exact_size(vec2(avail, bottom - ui.max_rect().top()), Sense::hover());
    });
    if let Some((file, at)) = goto {
        app.editor.code.show_at(file, at);
        app.editor.tab = "code";
    }
}

#[allow(clippy::too_many_arguments)]
fn card_ui(ui: &mut Ui, previews: &mut HashMap<String, Preview>, card: Rect, row: &Row, model: Option<&Model>, loading: bool, text: &CardText, t: &Theme) -> bool {
    if !ui.is_rect_visible(card.expand(8.0)) {
        return false;
    }
    let p = ui.painter().clone();
    widgets::shadows(&p, card, cr(16.0), &t.shadow_sm());
    p.rect_filled(card, cr(16.0), t.surface);
    // Preview.
    let prev = Rect::from_min_size(card.min + vec2(1.0, 1.0), vec2(card.width() - 2.0, PREVIEW_H));
    preview_ui(ui, previews, prev, row, model, loading, t);
    // Quantity badge.
    let qty = format!("× {}", row.qty);
    let g = galley(ui, qty, sans(13.0, 650), t.text);
    let br = Rect::from_min_size(card.min + vec2(12.0, 12.0), vec2(g.size().x + 18.0, 19.5 + 8.0));
    p.rect_filled(br, cr(br.height() / 2.0), t.raised);
    widgets::put(&p, br.center(), Align2::CENTER_CENTER, g);
    // Info.
    let x = card.left() + 16.0;
    let mut y = prev.bottom() + 16.0;
    let h = text.name.size().y;
    p.galley(pos2(x, y), text.name.clone(), t.text);
    y += h;
    if let Some(s) = &text.spec {
        y += 5.0;
        let lh = s.size().y.max(15.8);
        widgets::put(&p, pos2(x, y + lh / 2.0), Align2::LEFT_CENTER, s.clone());
        y += lh;
    }
    for (gap, g) in &text.lines {
        y += gap;
        let h = g.size().y;
        p.galley(pos2(x, y), g.clone(), t.text2);
        y += h;
    }
    let b = Pill::new("Show in code").icon(icons::FILE_CODE).height(32.0).pad(13.0);
    let clicked = crate::files::motion::btn(ui, b, pos2(x, card.bottom() - 1.0 - 16.0 - 16.0), Align2::LEFT_CENTER).clicked();
    p.rect_stroke(card, cr(16.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
    clicked
}

// ---------------------------------------------------------------- preview

fn preview_ui(ui: &mut Ui, previews: &mut HashMap<String, Preview>, rect: Rect, row: &Row, model: Option<&Model>, loading: bool, t: &Theme) {
    let ppp = ui.ctx().pixels_per_point();
    let size = [(rect.width() * ppp).round().max(1.0) as usize, (rect.height() * ppp).round().max(1.0) as usize];
    let nut = row.model.as_deref().is_some_and(|c| c.contains("nut"));
    let pv = previews.entry(row.key.clone()).or_insert_with(|| Preview {
        rot: euler_zxy(0.67, if nut { -0.48 } else { 0.0 }, if nut { 0.18 } else { 1.04 }),
        tex: None,
        drawn: None,
    });
    let resp = ui.interact(rect, ui.scope_id().with(("hw-preview", &row.key)), if model.is_some() { Sense::click_and_drag() } else { Sense::hover() });
    if model.is_some() {
        // The canvas takes focus (tabindex 0); arrow keys turn it 0.2 rad a press.
        if resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }
        if resp.has_focus() {
            // Keep the arrows for rotating rather than moving focus.
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
            let (mut dx, mut dy) = (0.0, 0.0);
            ui.input(|i| {
                for (k, x, y) in [(egui::Key::ArrowLeft, -0.2, 0.0), (egui::Key::ArrowRight, 0.2, 0.0), (egui::Key::ArrowUp, 0.0, -0.2), (egui::Key::ArrowDown, 0.0, 0.2)] {
                    if i.key_pressed(k) {
                        dx += x;
                        dy += y;
                    }
                }
            });
            if dx != 0.0 || dy != 0.0 {
                pv.rot = Mat3::from_rotation_x(dy) * Mat3::from_rotation_y(dx) * pv.rot;
            }
        }
        if resp.dragged() {
            let d = resp.drag_delta();
            pv.rot = Mat3::from_rotation_x(d.y * 0.016) * Mat3::from_rotation_y(d.x * 0.016) * pv.rot;
        }
        // `canvas { cursor: grab }`, `:active` grabbing.
        if resp.dragged() || resp.is_pointer_button_down_on() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        resp.on_hover_text(format!("{} (the standard library's model). Drag to rotate", row.model.as_deref().unwrap_or("")));
    }
    let key = (size, t.dark, pv.rot, model.is_some());
    if pv.drawn != Some(key) || pv.tex.is_none() {
        let img = render(size, ppp, model, pv.rot, t);
        match &mut pv.tex {
            Some(tex) => tex.set(img, TextureOptions::LINEAR),
            None => pv.tex = Some(ui.ctx().load_texture(format!("hw-{}", row.key), img, TextureOptions::LINEAR)),
        }
        pv.drawn = Some(key);
    }
    let p = ui.painter();
    if let Some(tex) = &pv.tex {
        top_rounded_image(p, tex.id(), rect, 15.0);
    }
    if model.is_some() {
        icons::paint(p, icons::ROTATE3D, pos2(rect.right() - 14.0 - 8.0, rect.bottom() - 10.0 - 8.0), 16.0, t.muted);
    } else if loading {
        icons::paint(p, icons::LOADER_CIRCLE, rect.center(), 22.0, t.muted);
    } else {
        // No library model for this hardware: its size in words instead of a picture.
        icons::paint(p, icons::icon(icons::PACKAGE).stroke(1.2), rect.center() - vec2(0.0, 10.0), 40.0, t.muted);
        widgets::text(ui, p, rect.center() + vec2(0.0, 26.0), Align2::CENTER_CENTER, "No library model", sans(12.0, 500), t.muted);
    }
}

/// An image whose top corners are rounded (the card clips its preview).
fn top_rounded_image(p: &egui::Painter, tex: egui::TextureId, rect: Rect, r: f32) {
    let mut mesh = egui::Mesh::with_texture(tex);
    let uv = |q: Pos2| pos2((q.x - rect.left()) / rect.width(), (q.y - rect.top()) / rect.height());
    let mut pts = vec![];
    for (c, a0) in [(pos2(rect.left() + r, rect.top() + r), 180.0f32), (pos2(rect.right() - r, rect.top() + r), 270.0)] {
        for k in 0..=10 {
            let a = (a0 + k as f32 * 9.0).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
    pts.push(rect.right_bottom());
    pts.push(rect.left_bottom());
    let c = rect.center();
    mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: uv(c), color: Color32::WHITE });
    for q in &pts {
        mesh.vertices.push(egui::epaint::Vertex { pos: *q, uv: uv(*q), color: Color32::WHITE });
    }
    let n = pts.len() as u32;
    for k in 0..n {
        mesh.add_triangle(0, 1 + k, 1 + (k + 1) % n);
    }
    p.add(mesh);
}

/// three.js `rotation.set(x, y, z, "ZXY")`.
fn euler_zxy(x: f32, y: f32, z: f32) -> Mat3 {
    Mat3::from_rotation_z(z) * Mat3::from_rotation_x(x) * Mat3::from_rotation_y(y)
}

// ---------------------------------------------------------------- geometry

#[derive(Clone, Copy)]
struct Mat {
    color: Vec3,
    rough: f32,
    metal: f32,
}

struct Tri {
    p: [Vec3; 3],
    n: [Vec3; 3],
    m: usize,
}

#[derive(Default)]
struct Model {
    tris: Vec<Tri>,
    mats: Vec<Mat>,
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

impl Model {
    fn mat(&mut self, hex: u32, rough: f32, metal: f32) -> usize {
        let ch = |s: u32| srgb_to_linear(((hex >> s) & 255) as f32 / 255.0);
        self.mats.push(Mat { color: vec3(ch(16), ch(8), ch(0)), rough, metal });
        self.mats.len() - 1
    }

}

// ---------------------------------------------------------------- rendering

/// three.js ACESFilmicToneMapping.
fn aces(c: Vec3, exposure: f32) -> Vec3 {
    let input = Mat3::from_cols_array(&[0.59719, 0.07600, 0.02840, 0.35458, 0.90834, 0.13383, 0.04823, 0.01566, 0.83777]);
    let output = Mat3::from_cols_array(&[1.60475, -0.10208, -0.00327, -0.53108, 1.10813, -0.07276, -0.07367, -0.00605, 1.07602]);
    let c = input * (c * exposure / 0.6);
    let fit = |v: f32| (v * (v + 0.0245786) - 0.000090537) / (v * (0.983729 * v + 0.432951) + 0.238081);
    let c = vec3(fit(c.x), fit(c.y), fit(c.z));
    (output * c).clamp(Vec3::ZERO, Vec3::ONE)
}

/// A stand-in for three's RoomEnvironment: a grey room lit by bright panels.
fn environment(d: Vec3, rough: f32) -> f32 {
    let lights = [(vec3(0.0, 1.0, 0.0), 6.0), (vec3(-0.75, 0.45, 0.5), 4.0), (vec3(0.8, 0.35, 0.45), 3.0), (vec3(0.1, 0.25, 1.0), 2.2), (vec3(0.0, 0.2, -1.0), 2.0)];
    let mut v = 0.42 + 0.38 * (d.y * 0.5 + 0.5);
    let sharp = 4.0 + (1.0 - rough) * 22.0;
    for (l, w) in lights {
        let k = d.dot(l.normalize()).max(0.0);
        v += w * k.powf(sharp) * 0.45;
    }
    v
}

fn shade(n: Vec3, m: &Mat) -> Vec3 {
    let v = Vec3::Z;
    let ndv = n.dot(v).max(0.0);
    let r = (2.0 * ndv * n - v).normalize_or(Vec3::Z);
    let light = vec3(-3.0, 5.0, 2.0).normalize();
    let ndl = n.dot(light).max(0.0);
    let spec_light = r.dot(light).max(0.0).powf(2.0 / (m.rough * m.rough * m.rough * m.rough).max(0.002) * 0.08 + 6.0);
    let env_i = 0.85;
    // Metal: the environment tinted by the base colour, with a little Fresnel lift.
    let f0 = Vec3::splat(0.04).lerp(m.color, m.metal);
    let fres = f0 + (Vec3::ONE - f0) * (1.0 - ndv).powi(5) * (1.0 - m.rough) * 0.6;
    let spec = fres * (environment(r, m.rough) * env_i + spec_light * 1.2 * 2.0);
    let diffuse = m.color * (1.0 - m.metal) * ((0.55 + 0.3 * n.y) * env_i + ndl * 1.2 * 0.6);
    diffuse + spec
}

fn render(size: [usize; 2], ppp: f32, model: Option<&Model>, rot: Mat3, t: &Theme) -> ColorImage {
    let [w, h] = size;
    // Background: the theme's solid viewer colour.
    let bg = t.viewer.to_array().map(|v| v as f32 / 255.0);
    let mut out = vec![[bg[0], bg[1], bg[2]]; w * h];
    if let Some(model) = model {
        let ss = 2usize;
        let (sw, sh) = (w * ss, h * ss);
        let (col, alpha) = raster(model, rot, sw, sh);
        // Downsample, then the CSS drop-shadow(0 9px 7px #0002) under the part.
        let mut a_small = vec![0f32; w * h];
        let mut c_small = vec![Vec3::ZERO; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut ac = 0.0;
                let mut cc = Vec3::ZERO;
                for j in 0..ss {
                    for i in 0..ss {
                        let k = (y * ss + j) * sw + x * ss + i;
                        ac += alpha[k];
                        cc += col[k] * alpha[k];
                    }
                }
                a_small[y * w + x] = ac / (ss * ss) as f32;
                c_small[y * w + x] = cc / (ss * ss) as f32;
            }
        }
        let shadow = blur_shift(&a_small, w, h, (9.0 * ppp).round() as i64, 7.0 * ppp / 2.0);
        for k in 0..w * h {
            let sa = shadow[k] * (0x22 as f32 / 255.0);
            let o = &mut out[k];
            for ch in 0..3 {
                o[ch] *= 1.0 - sa;
            }
            let pa = a_small[k];
            let pc = c_small[k];
            o[0] = o[0] * (1.0 - pa) + pc.x;
            o[1] = o[1] * (1.0 - pa) + pc.y;
            o[2] = o[2] * (1.0 - pa) + pc.z;
        }
    }
    let px: Vec<Color32> = out.iter().map(|c| Color32::from_rgb((c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8)).collect();
    ColorImage::new([w, h], px)
}

/// Gaussian-ish blur (three box passes) of an alpha mask moved down by `dy`.
fn blur_shift(a: &[f32], w: usize, h: usize, dy: i64, sigma: f32) -> Vec<f32> {
    let mut m = vec![0f32; w * h];
    for y in 0..h as i64 {
        let sy = y - dy;
        if sy < 0 || sy >= h as i64 {
            continue;
        }
        m[y as usize * w..(y as usize + 1) * w].copy_from_slice(&a[sy as usize * w..(sy as usize + 1) * w]);
    }
    let r = ((sigma * sigma * 4.0 + 1.0).sqrt() / 2.0).round().max(1.0) as i64;
    for _ in 0..3 {
        m = box_pass(&m, w, h, r, true);
        m = box_pass(&m, w, h, r, false);
    }
    m
}

fn box_pass(src: &[f32], w: usize, h: usize, r: i64, horiz: bool) -> Vec<f32> {
    let mut out = vec![0f32; w * h];
    let (n, lines) = if horiz { (w, h) } else { (h, w) };
    let idx = |line: usize, i: usize| if horiz { line * w + i } else { i * w + line };
    let norm = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        let mut acc = 0.0;
        for i in -r..=r {
            if i >= 0 && (i as usize) < n {
                acc += src[idx(line, i as usize)];
            }
        }
        for i in 0..n {
            out[idx(line, i)] = acc * norm;
            let add = i as i64 + r + 1;
            let sub = i as i64 - r;
            if add < n as i64 {
                acc += src[idx(line, add as usize)];
            }
            if sub >= 0 {
                acc -= src[idx(line, sub as usize)];
            }
        }
    }
    out
}

/// Z-buffered rasterisation of the model: shaded colour (tone mapped, sRGB) and coverage.
fn raster(model: &Model, rot: Mat3, w: usize, h: usize) -> (Vec<Vec3>, Vec<f32>) {
    // Centre on the bounding box, scale its bounding sphere to radius 1.
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for t in &model.tris {
        for p in t.p {
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    let centre = (lo + hi) / 2.0;
    let scale = 1.0 / ((hi - lo).length() / 2.0).max(1e-6);
    // Orthographic camera: 3.6 × 2.025 units on a 16:9 canvas, fitted inside the preview.
    let fit = (w as f32 / 640.0).min(h as f32 / 360.0);
    let unit = 640.0 * fit / 3.6;
    let (ox, oy) = (w as f32 / 2.0, h as f32 / 2.0);
    let mut depth = vec![f32::MIN; w * h];
    let mut col = vec![Vec3::ZERO; w * h];
    let mut alpha = vec![0f32; w * h];
    for tri in &model.tris {
        let p: [Vec3; 3] = tri.p.map(|q| rot * ((q - centre) * scale));
        let n: [Vec3; 3] = tri.n.map(|q| rot * q);
        let s: [Vec3; 3] = p.map(|q| vec3(ox + q.x * unit, oy - q.y * unit, q.z));
        let area = (s[1].x - s[0].x) * (s[2].y - s[0].y) - (s[2].x - s[0].x) * (s[1].y - s[0].y);
        if area.abs() < 1e-9 {
            continue;
        }
        let x0 = s.iter().map(|q| q.x).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let x1 = s.iter().map(|q| q.x).fold(f32::MIN, f32::max).ceil().min(w as f32 - 1.0);
        let y0 = s.iter().map(|q| q.y).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let y1 = s.iter().map(|q| q.y).fold(f32::MIN, f32::max).ceil().min(h as f32 - 1.0);
        if x1 < 0.0 || y1 < 0.0 {
            continue;
        }
        let mat = &model.mats[tri.m];
        for y in y0..=y1 as usize {
            for x in x0..=x1 as usize {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((s[1].x - px) * (s[2].y - py) - (s[2].x - px) * (s[1].y - py)) / area;
                let w1 = ((s[2].x - px) * (s[0].y - py) - (s[0].x - px) * (s[2].y - py)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-5 || w1 < -1e-5 || w2 < -1e-5 {
                    continue;
                }
                let z = w0 * s[0].z + w1 * s[1].z + w2 * s[2].z;
                let k = y * w + x;
                if z <= depth[k] {
                    continue;
                }
                depth[k] = z;
                let mut nn = (n[0] * w0 + n[1] * w1 + n[2] * w2).normalize_or(Vec3::Z);
                // DoubleSide: back faces are lit from the viewer's side.
                if nn.z < 0.0 {
                    nn = -nn;
                }
                let c = aces(shade(nn, mat), 0.85);
                col[k] = vec3(linear_to_srgb(c.x), linear_to_srgb(c.y), linear_to_srgb(c.z));
                alpha[k] = 1.0;
            }
        }
    }
    (col, alpha)
}
