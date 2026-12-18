//! Hardware stage tab (`Hardware.svelte`, `HardwarePreview.svelte`,
//! `hardware-preview.js`): a card per bought part (screws, inserts, magnets,
//! straps) with a small 3D preview you can drag to turn. The previews are built
//! from the same lathe/extrude recipes as the old three.js code and drawn by a
//! small software rasteriser into a texture.

use std::collections::HashMap;

use egui::{Align2, Color32, ColorImage, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2};
use glam::{Mat3, Mat4, Vec2, Vec3, vec3};

use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::theme::{Theme, mono, sans};
use crate::widgets::{self, Pill, cr, galley, theme};

#[derive(Default)]
pub struct HardwareState {
    previews: HashMap<&'static str, Preview>,
}

struct Preview {
    rot: Mat3,
    tex: Option<TextureHandle>,
    /// What the texture was drawn for: size in device px and dark mode.
    drawn: Option<([usize; 2], bool, Mat3)>,
}

/// Whether the design has hardware rows (the Hardware tab shows only then).
pub fn has_rows(kind: ModelKind) -> bool {
    matches!(kind, ModelKind::SensorBox | ModelKind::Enclosure | ModelKind::Latch)
}

// ---------------------------------------------------------------- dummy rows

#[derive(Clone, Copy, PartialEq)]
enum Family {
    SocketHead,
    ButtonHead,
    HexBolt,
    HexNut,
    Washer,
    Insert,
    Magnet,
}

#[derive(Clone, Copy, Default)]
struct Dims {
    thread: f32,
    length: f32,
    head: f32,
    height: f32,
    key: f32,
    diameter: f32,
    width: f32,
    bore: f32,
    flats: f32,
}

struct Row {
    key: &'static str,
    name: &'static str,
    spec: &'static str,
    qty: u32,
    family: Option<Family>,
    dims: Dims,
    note: &'static str,
    parts: &'static [&'static str],
}

fn rows(kind: ModelKind) -> Vec<Row> {
    let d = Dims::default();
    match kind {
        ModelKind::SensorBox => vec![
            Row { key: "strap", name: "20 mm hook-and-loop or nylon bike strap", spec: "20 mm wide", qty: 2, family: None, dims: d, note: "", parts: &[] },
            Row {
                key: "m3x8",
                name: "M3 × 8 socket head cap screw",
                spec: "ISO 4762 · A2 stainless",
                qty: 2,
                family: Some(Family::SocketHead),
                dims: Dims { thread: 3.0, length: 8.0, head: 5.5, height: 3.0, key: 2.5, ..d },
                note: "Holds the lid stop at the open end.",
                parts: &["box", "lid"],
            },
            Row {
                key: "insert",
                name: "M3 heat-set insert",
                spec: "M3 × 4.0 × 5.0 · brass",
                qty: 2,
                family: Some(Family::Insert),
                dims: Dims { thread: 3.0, diameter: 5.0, length: 4.0, ..d },
                note: "Press in with a soldering iron at 220 °C.",
                parts: &["box"],
            },
            Row {
                key: "magnet",
                name: "6 × 3 mm neodymium disc magnet",
                spec: "N52 · nickel plated",
                qty: 2,
                family: Some(Family::Magnet),
                dims: Dims { diameter: 6.0, width: 3.0, ..d },
                note: "Glue into the lid pockets with opposite poles facing; keeps the lid shut on rough ground.",
                parts: &["box", "lid"],
            },
        ],
        ModelKind::Enclosure => vec![
            Row {
                key: "m25",
                name: "M2.5 × 6 button head screw",
                spec: "ISO 7380 · black oxide",
                qty: 4,
                family: Some(Family::ButtonHead),
                dims: Dims { thread: 2.5, length: 6.0, head: 4.4, height: 1.4, key: 1.5, ..d },
                note: "",
                parts: &["base", "lid"],
            },
            Row {
                key: "insert",
                name: "M2.5 heat-set insert",
                spec: "M2.5 × 3.5 × 4.0 · brass",
                qty: 4,
                family: Some(Family::Insert),
                dims: Dims { thread: 2.5, diameter: 4.0, length: 3.5, ..d },
                note: "",
                parts: &["base"],
            },
            Row { key: "feet", name: "8 × 2 mm adhesive rubber feet", spec: "Black · 3M backing", qty: 4, family: None, dims: d, note: "", parts: &[] },
        ],
        ModelKind::Latch => vec![
            Row {
                key: "bolt",
                name: "M5 × 30 hex head bolt",
                spec: "ISO 4017 · zinc plated",
                qty: 2,
                family: Some(Family::HexBolt),
                dims: Dims { thread: 5.0, length: 30.0, head: 8.0, height: 3.5, ..d },
                note: "",
                parts: &["keeper"],
            },
            Row {
                key: "nut",
                name: "M5 hex nut",
                spec: "ISO 4032 · zinc plated",
                qty: 2,
                family: Some(Family::HexNut),
                dims: Dims { thread: 5.0, flats: 8.0, width: 4.0, ..d },
                note: "",
                parts: &["keeper"],
            },
            Row {
                key: "washer",
                name: "M5 flat washer",
                spec: "ISO 7089",
                qty: 4,
                family: Some(Family::Washer),
                dims: Dims { thread: 5.0, bore: 5.3, diameter: 10.0, width: 1.0, ..d },
                note: "",
                parts: &["keeper"],
            },
        ],
        _ => vec![],
    }
}

// ---------------------------------------------------------------- layout

const PREVIEW_H: f32 = 172.0;

struct CardText {
    name: std::sync::Arc<egui::Galley>,
    spec: Option<std::sync::Arc<egui::Galley>>,
    lines: Vec<(f32, std::sync::Arc<egui::Galley>)>,
    button: bool,
    height: f32,
}

fn card_text(ui: &Ui, row: &Row, w: f32, t: &Theme) -> CardText {
    let name = relayout_ls(ui, row.name, w, t);
    let mut h = 16.0 + name.size().y;
    let spec = (!row.spec.is_empty()).then(|| galley(ui, row.spec, mono(12.0, 400), t.text2));
    if let Some(s) = &spec {
        h += 5.0 + s.size().y.max(15.8);
    }
    let mut lines = vec![];
    let para = |text: &str| widgets::galley_lh(ui, text, sans(13.0, 400), t.text2, w, 13.0 * 1.45, usize::MAX);
    let bore = matches!(row.family, None | Some(Family::Washer)) && row.dims.bore > 0.0 && row.dims.diameter > 0.0 && row.dims.width > 0.0;
    if bore {
        let s = format!("Ø{} inside · Ø{} outside · {} mm thick", fmt(row.dims.bore), fmt(row.dims.diameter), fmt(row.dims.width));
        let g = para(&s);
        h += 5.0 + g.size().y;
        lines.push((5.0, g));
    }
    if !row.note.is_empty() {
        let g = para(row.note);
        h += 5.0 + g.size().y;
        lines.push((5.0, g));
    }
    if !row.parts.is_empty() {
        let s = format!("Used in {}", row.parts.join(", ").replace('_', " "));
        let g = para(&s);
        h += 8.0 + g.size().y;
        lines.push((8.0, g));
    }
    h += 14.0;
    let button = !row.parts.is_empty();
    if button {
        h += 32.0;
    }
    h += 16.0;
    CardText { name, spec, lines, button, height: h }
}

/// The card title: 17px/650 with -0.3px letter spacing, wrapped at line-height 1.5.
fn relayout_ls(ui: &Ui, text: &str, w: f32, t: &Theme) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, egui::TextFormat { font_id: sans(17.0, 650), color: t.text, line_height: Some(25.5), extra_letter_spacing: -0.3, ..Default::default() });
    job.wrap = egui::text::TextWrapping { max_width: w, ..Default::default() };
    ui.fonts_mut(|f| f.layout_job(job))
}

fn fmt(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let kind = app.current().map(|p| p.model).unwrap_or(ModelKind::Empty);
    let rows = rows(kind);
    ui.painter().rect_filled(rect, 0.0, t.bg1);
    let mut c = widgets::child(ui, rect, "hardware");
    c.style_mut().spacing.scroll.bar_outer_margin = 3.0;
    let vw = ui.ctx().content_rect().width();
    let pad = (vw * 0.03).clamp(16.0, 36.0);
    let mut locate = false;
    let st = &mut app.editor.hardware;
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
        widgets::put(ui.painter(), pos2(left, top + 37.5 / 2.0), Align2::LEFT_CENTER, h2);
        let grid_top = top + 37.5 + 20.0;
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
                if card_ui(ui, st, card, row, &texts[i], &t) {
                    locate = true;
                }
            }
            y += row_h + 16.0;
        }
        let bottom = y - 16.0 + pad;
        ui.allocate_exact_size(vec2(avail, bottom - ui.max_rect().top()), Sense::hover());
    });
    if locate {
        app.editor.tab = "model";
    }
}

fn card_ui(ui: &mut Ui, st: &mut HardwareState, card: Rect, row: &Row, text: &CardText, t: &Theme) -> bool {
    if !ui.is_rect_visible(card.expand(8.0)) {
        return false;
    }
    let p = ui.painter().clone();
    widgets::shadows(&p, card, cr(16.0), &t.shadow_sm());
    p.rect_filled(card, cr(16.0), t.surface);
    // Preview.
    let prev = Rect::from_min_size(card.min + vec2(1.0, 1.0), vec2(card.width() - 2.0, PREVIEW_H));
    preview_ui(ui, st, prev, row, t);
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
    let mut clicked = false;
    if text.button {
        let b = Pill::new("Show on model").icon(icons::LOCATE_FIXED).height(32.0).pad(13.0);
        clicked = crate::files::motion::btn(ui, b, pos2(x, card.bottom() - 1.0 - 16.0 - 16.0), Align2::LEFT_CENTER).clicked();
    }
    p.rect_stroke(card, cr(16.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
    clicked
}

// ---------------------------------------------------------------- preview

fn preview_ui(ui: &mut Ui, st: &mut HardwareState, rect: Rect, row: &Row, t: &Theme) {
    let ppp = ui.ctx().pixels_per_point();
    let size = [(rect.width() * ppp).round().max(1.0) as usize, (rect.height() * ppp).round().max(1.0) as usize];
    let model = row.family.map(|f| build(f, &row.dims));
    let fastener = matches!(row.family, Some(Family::SocketHead | Family::ButtonHead | Family::HexBolt));
    let pv = st.previews.entry(row.key).or_insert_with(|| Preview {
        rot: euler_zxy(0.67, if fastener { 0.0 } else { -0.48 }, if fastener { 1.04 } else { 0.18 }),
        tex: None,
        drawn: None,
    });
    let resp = ui.interact(rect, ui.scope_id().with(("hw-preview", row.key)), if model.is_some() { Sense::click_and_drag() } else { Sense::hover() });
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
        resp.on_hover_text("Drag to rotate");
    }
    let key = (size, t.dark, pv.rot);
    if pv.drawn != Some(key) || pv.tex.is_none() {
        let img = render(size, ppp, model.as_ref(), pv.rot, t);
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
    } else {
        icons::paint(p, icons::icon(icons::PACKAGE).stroke(1.2), rect.center(), 46.0, t.muted);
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

    /// Indexed triangles with area-weighted vertex normals (`computeVertexNormals`).
    fn indexed(&mut self, v: &[Vec3], idx: &[[usize; 3]], m: usize, xf: Mat4) {
        let v: Vec<Vec3> = v.iter().map(|p| xf.transform_point3(*p)).collect();
        let mut n = vec![Vec3::ZERO; v.len()];
        for t in idx {
            let f = (v[t[1]] - v[t[0]]).cross(v[t[2]] - v[t[0]]);
            for &k in t {
                n[k] += f;
            }
        }
        for t in idx {
            let nn = |k: usize| n[k].normalize_or(Vec3::Y);
            self.tris.push(Tri { p: [v[t[0]], v[t[1]], v[t[2]]], n: [nn(t[0]), nn(t[1]), nn(t[2])], m });
        }
    }

    /// Flat-shaded triangles.
    fn flat(&mut self, v: &[Vec3], idx: &[[usize; 3]], m: usize, xf: Mat4) {
        for t in idx {
            let p = [xf.transform_point3(v[t[0]]), xf.transform_point3(v[t[1]]), xf.transform_point3(v[t[2]])];
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
            self.tris.push(Tri { p, n: [n; 3], m });
        }
    }

    /// `LatheGeometry`: a profile of (radius, y) points spun about Y, with smooth normals
    /// along the profile as three.js computes them.
    fn lathe(&mut self, profile: &[(f32, f32)], sides: usize, y: f32, m: usize) {
        let np = profile.len();
        // Per-point normals in the (r, y) plane: the average of the neighbouring segments'.
        let seg_n: Vec<Vec2> = (0..np - 1)
            .map(|j| {
                let (r0, y0) = profile[j];
                let (r1, y1) = profile[j + 1];
                Vec2::new(y1 - y0, -(r1 - r0)).normalize_or(Vec2::X)
            })
            .collect();
        let pt_n: Vec<Vec2> = (0..np)
            .map(|j| {
                let a = if j > 0 { seg_n[j - 1] } else { seg_n[0] };
                let b = if j < np - 1 { seg_n[j] } else { seg_n[np - 2] };
                // Corners sharper than ~60° keep their own segment normals.
                if a.dot(b) < 0.5 { Vec2::ZERO } else { (a + b).normalize_or(a) }
            })
            .collect();
        for i in 0..sides {
            let a0 = i as f32 / sides as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / sides as f32 * std::f32::consts::TAU;
            for j in 0..np - 1 {
                let (r0, y0) = profile[j];
                let (r1, y1) = profile[j + 1];
                let at = |r: f32, yy: f32, a: f32| vec3(r * a.sin(), yy + y, r * a.cos());
                let nrm = |nn: Vec2, a: f32| vec3(nn.x * a.sin(), nn.y, nn.x * a.cos());
                let n0 = if pt_n[j] == Vec2::ZERO { seg_n[j] } else { pt_n[j] };
                let n1 = if pt_n[j + 1] == Vec2::ZERO { seg_n[j] } else { pt_n[j + 1] };
                let (p00, p01, p10, p11) = (at(r0, y0, a0), at(r0, y0, a1), at(r1, y1, a0), at(r1, y1, a1));
                let (n00, n01, n10, n11) = (nrm(n0, a0), nrm(n0, a1), nrm(n1, a0), nrm(n1, a1));
                self.tris.push(Tri { p: [p00, p10, p11], n: [n00, n10, n11], m });
                self.tris.push(Tri { p: [p00, p11, p01], n: [n00, n11, n01], m });
            }
        }
    }

    /// `ring()` from hardware-preview.js: a bevelled tube, or a bevelled disc when inner = 0.
    fn ring(&mut self, outer: f32, inner: f32, height: f32, y: f32, m: usize, sides: usize) {
        let b = (height * 0.09).min((outer - inner) * 0.14).min(outer * 0.045);
        let h = height / 2.0;
        let profile: Vec<(f32, f32)> = if inner == 0.0 {
            vec![(0.0, -h), (outer - b, -h), (outer, -h + b), (outer, h - b), (outer - b, h), (0.0, h)]
        } else {
            vec![
                (inner, -h + b),
                (inner + b, -h),
                (outer - b, -h),
                (outer, -h + b),
                (outer, h - b),
                (outer - b, h),
                (inner + b, h),
                (inner, h - b),
                (inner, -h + b),
            ]
        };
        self.lathe(&profile, sides, y, m);
    }

    /// `CylinderGeometry(top, bottom, height, sides)` centred at `y`, with caps.
    fn cylinder(&mut self, top: f32, bottom: f32, height: f32, sides: usize, y: f32, rot_y: f32, m: usize) {
        let h = height / 2.0;
        let mut v = vec![];
        let mut idx = vec![];
        for i in 0..sides {
            let a0 = i as f32 / sides as f32 * std::f32::consts::TAU + rot_y;
            let a1 = (i + 1) as f32 / sides as f32 * std::f32::consts::TAU + rot_y;
            let at = |r: f32, yy: f32, a: f32| vec3(r * a.sin(), yy + y, r * a.cos());
            let base = v.len();
            v.extend([at(bottom, -h, a0), at(bottom, -h, a1), at(top, h, a1), at(top, h, a0)]);
            idx.push([base, base + 1, base + 2]);
            idx.push([base, base + 2, base + 3]);
            // Caps (flat).
            self.flat(&[vec3(0.0, y + h, 0.0), at(top, h, a0), at(top, h, a1)], &[[0, 1, 2]], m, Mat4::IDENTITY);
            self.flat(&[vec3(0.0, y - h, 0.0), at(bottom, -h, a1), at(bottom, -h, a0)], &[[0, 1, 2]], m, Mat4::IDENTITY);
        }
        if sides <= 8 {
            self.flat(&v, &idx, m, Mat4::IDENTITY);
        } else {
            self.indexed(&v, &idx, m, Mat4::IDENTITY);
        }
    }

    /// `BoxGeometry(w, h, d)` under a transform.
    fn cuboid(&mut self, w: f32, h: f32, d: f32, xf: Mat4, m: usize) {
        let (x, y, z) = (w / 2.0, h / 2.0, d / 2.0);
        let v: Vec<Vec3> = (0..8).map(|i| vec3(if i & 1 == 0 { -x } else { x }, if i & 2 == 0 { -y } else { y }, if i & 4 == 0 { -z } else { z })).collect();
        let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let idx: Vec<[usize; 3]> = faces.iter().flat_map(|f| [[f[0], f[1], f[2]], [f[0], f[2], f[3]]]).collect();
        self.flat(&v, &idx, m, xf);
    }

    /// A prism between y0 and y1: outer outline given by `outer(angle)` and a hole
    /// outline by `hole(angle)`, both sampled at the same angles (an extruded shape
    /// with a hole, as `ExtrudeGeometry` makes).
    #[allow(clippy::too_many_arguments)]
    fn holed_prism(&mut self, outer: &dyn Fn(f32) -> f32, outer_sides: Option<usize>, hole: &dyn Fn(f32) -> f32, hole_sides: Option<usize>, y0: f32, y1: f32, m: usize, top_only_hole: Option<usize>) {
        let n = 96;
        let at = |r: f32, yy: f32, a: f32| vec3(r * a.sin(), yy, r * a.cos());
        let mut ov = vec![];
        let mut oi = vec![];
        let mut iv = vec![];
        let mut ii = vec![];
        for i in 0..n {
            let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
            let (ro0, ro1, ri0, ri1) = (outer(a0), outer(a1), hole(a0), hole(a1));
            // Top and bottom faces between the outlines.
            self.flat(&[at(ro0, y1, a0), at(ro1, y1, a1), at(ri1, y1, a1), at(ri0, y1, a0)], &[[0, 1, 2], [0, 2, 3]], m, Mat4::IDENTITY);
            self.flat(&[at(ro0, y0, a0), at(ri0, y0, a0), at(ri1, y0, a1), at(ro1, y0, a1)], &[[0, 1, 2], [0, 2, 3]], m, Mat4::IDENTITY);
            let b = ov.len();
            ov.extend([at(ro0, y0, a0), at(ro1, y0, a1), at(ro1, y1, a1), at(ro0, y1, a0)]);
            oi.push([b, b + 1, b + 2]);
            oi.push([b, b + 2, b + 3]);
            let b = iv.len();
            iv.extend([at(ri0, y0, a0), at(ri0, y1, a0), at(ri1, y1, a1), at(ri1, y0, a1)]);
            ii.push([b, b + 1, b + 2]);
            ii.push([b, b + 2, b + 3]);
        }
        let _ = top_only_hole;
        // Polygon walls are flat, round walls smooth.
        if outer_sides.is_some() {
            self.flat(&ov, &oi, m, Mat4::IDENTITY);
        } else {
            self.smooth_radial(&ov, &oi, m);
        }
        if hole_sides.is_some() {
            self.flat(&iv, &ii, m, Mat4::IDENTITY);
        } else {
            self.smooth_radial(&iv, &ii, m);
        }
    }

    /// Triangles on a round wall: normals point away from (or towards) the axis.
    fn smooth_radial(&mut self, v: &[Vec3], idx: &[[usize; 3]], m: usize) {
        for t in idx {
            let p = [v[t[0]], v[t[1]], v[t[2]]];
            let face = (p[1] - p[0]).cross(p[2] - p[0]);
            let n = p.map(|q| {
                let r = vec3(q.x, 0.0, q.z).normalize_or(Vec3::X);
                if r.dot(face) < 0.0 { -r } else { r }
            });
            self.tris.push(Tri { p, n, m });
        }
    }
}

/// Distance from the centre to a regular polygon's edge (circumradius `r`, a corner at angle 0).
fn polygon_r(r: f32, sides: usize, a: f32, phase: f32) -> f32 {
    let seg = std::f32::consts::TAU / sides as f32;
    let local = (a - phase).rem_euclid(seg) - seg / 2.0;
    r * (seg / 2.0).cos() / local.cos()
}

/// `hardwareModel()` for the families the dummy rows use. Y is the shaft axis.
fn build(family: Family, s: &Dims) -> Model {
    use std::f32::consts::{PI, TAU};
    let mut m = Model::default();
    let steel = m.mat(if family == Family::ButtonHead { 0x45464c } else { 0xbfc6d0 }, 0.32, 0.92);
    let dark = m.mat(0x22242a, 0.49, 0.35);
    let d = if s.thread > 0.0 { s.thread } else { 3.0 };
    match family {
        Family::Washer => m.ring(if s.diameter > 0.0 { s.diameter } else { d * 2.3 } / 2.0, if s.bore > 0.0 { s.bore } else { d * 1.07 } / 2.0, if s.width > 0.0 { s.width } else { d * 0.17 }, 0.0, steel, 96),
        Family::Magnet => m.ring(s.diameter / 2.0, s.bore / 2.0, s.width, 0.0, steel, 96),
        Family::HexNut => {
            let r = if s.flats > 0.0 { s.flats } else { d * 1.8 } / 3f32.sqrt();
            let h = if s.width > 0.0 { s.width } else { d * 0.8 };
            // ExtrudeGeometry's shape has a corner on +x; after rotateX the hexagon lies in XZ.
            m.holed_prism(&|a| polygon_r(r, 6, a, PI / 2.0), Some(6), &|_| d * 0.45, None, -h * 0.45, h * 0.45, steel, None);
            for i in -2..=2 {
                m.ring(d * 0.46, d * 0.41, h * 0.12, h * i as f32 / 6.0, steel, 96);
            }
        }
        Family::Insert => {
            let brass = m.mat(0xdca14c, 0.32, 0.92);
            let r = if s.diameter > 0.0 { s.diameter } else { d * 1.5 } / 2.0;
            let h = if s.length > 0.0 { s.length } else { d * 1.7 };
            m.ring(r * 0.85, d * 0.43, h, 0.0, brass, 96);
            for sign in [-1.0f32, 1.0] {
                m.ring(r * 0.96, r * 0.84, h * 0.36, sign * h * 0.27, brass, 96);
                for i in 0..34 {
                    let xf = Mat4::from_translation(vec3(0.0, sign * h * 0.27, 0.0))
                        * Mat4::from_rotation_y(i as f32 * TAU / 34.0)
                        * Mat4::from_translation(vec3(0.0, 0.0, r * 0.96))
                        * Mat4::from_rotation_z(sign * 0.29);
                    m.cuboid(r * 0.105, h * 0.37, r * 0.09, xf, brass);
                }
            }
        }
        Family::SocketHead | Family::ButtonHead | Family::HexBolt => {
            let hex = family == Family::HexBolt;
            let socket = family == Family::SocketHead && s.key > 0.0;
            let length = if s.length > 0.0 { s.length } else { d * 4.0 };
            let r = if s.head > 0.0 { s.head } else { d * 1.8 } / 2.0;
            let h = if s.height > 0.0 { s.height } else { d };
            let shaft = length;
            let pitch = d / 6.0;
            let core = (d * 0.33).max(d / 2.0 - pitch * 0.55);
            m.ring(core, 0.0, shaft, -shaft / 2.0, steel, 96);
            // A helical triangular ridge.
            let turns = (shaft / pitch - 0.9).clamp(0.01, 100.0);
            let steps = (turns * 36.0).ceil() as usize;
            let mut v = vec![];
            let mut idx = vec![];
            for i in 0..=steps {
                let a = turns * TAU * i as f32 / steps as f32;
                for off in [-1.0f32, 0.0, 1.0] {
                    let radius = if off != 0.0 { core } else { d / 2.0 };
                    let yy = -(shaft.min((turns * i as f32 / steps as f32 + 0.45 - off * 0.45) * pitch));
                    v.push(vec3(radius * a.cos(), yy, radius * a.sin()));
                }
                let j = i * 3;
                if i > 0 {
                    idx.extend([[j - 3, j, j - 2], [j, j + 1, j - 2], [j - 2, j + 1, j - 1], [j + 1, j + 2, j - 1]]);
                }
            }
            m.indexed(&v, &idx, steel, Mat4::IDENTITY);
            if socket {
                // A solid base, then a head with a real hex recess, its floor dark.
                m.ring(r, 0.0, h * 0.47, h * 0.235, steel, 96);
                let kr = s.key / 3f32.sqrt();
                m.holed_prism(&|_| r, None, &|a| polygon_r(kr, 6, a, 0.0), Some(6), h * 0.485, h * 0.985, steel, None);
                m.cylinder(kr, kr, h * 0.01, 6, h * 0.47, PI / 6.0, dark);
            } else if family == Family::ButtonHead {
                // A squashed half sphere on a short disc.
                let dome: Vec<(f32, f32)> = (0..=24).map(|k| {
                    let th = k as f32 / 24.0 * PI / 2.0;
                    (r * th.cos(), h * 0.3 + h * 0.7 * th.sin())
                }).collect();
                m.lathe(&dome, 64, 0.0, steel);
                m.ring(r, 0.0, h * 0.3, h * 0.15, steel, 96);
            } else {
                m.ring(r, 0.0, h, h / 2.0, steel, if hex { 6 } else { 96 });
            }
            if !hex && !socket {
                let key = if s.key > 0.0 { s.key } else { d * 0.82 };
                m.cylinder(key / 3f32.sqrt(), key / 2.0, d * 0.01, 6, h, 0.0, dark);
            }
        }
    }
    m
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
    // Background: radial-gradient(circle at 50% 30%, a, b 80%).
    let (a, b) = (t.viewer_a, t.viewer_b);
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.3;
    let far = [(0.0, 0.0), (w as f32, 0.0), (0.0, h as f32), (w as f32, h as f32)].iter().map(|(x, y)| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt()).fold(0.0, f32::max);
    let mut out = vec![[0f32; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let d = (((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() / (far * 0.8)).min(1.0);
            let c = |i: usize| (a.to_array()[i] as f32 * (1.0 - d) + b.to_array()[i] as f32 * d) / 255.0;
            out[y * w + x] = [c(0), c(1), c(2)];
        }
    }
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
