//! What is in an exported file, to look at: read from the file itself and not taken from the design,
//! so what is seen is what is given away. Solids are turned about, a pattern is drawn from its lines
//! and a PDF by its pages. Small pictures of each are made one at a time as they are first seen.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::SystemTime;

use egui::{Color32, CursorIcon, Id, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use glam::Vec3;

use super::record::{Entry, ext};
use crate::assemble::{beds, plan, side};
use crate::data::ModelKind;
use crate::real::{Build, Part};
use crate::theme::{Theme, alpha, sans};
use crate::viewer::{Camera, RenderOpts, Renderer, Target, View, thumb_rect};
use crate::widgets::{self, galley, put};
use crate::icons;

/// What was read from a file.
pub enum Seen {
    Solid(Box<Build>),
    Flat(Flat),
    /// The first page of a PDF, small.
    Page(egui::ColorImage),
    /// The files in an archive, and how large they are.
    Files(Vec<(String, u64)>),
    Nothing,
}

/// A larger one is not read: it would take long, and be a lot to draw.
const LARGE: u64 = 192 << 20;

/// Read what is in a file. `small`: only for a picture of it.
fn see(path: &Path, small: bool) -> Seen {
    use ploceus_kernel::read::{Asked, Format, read, triangles};
    let name = path.to_string_lossy();
    if std::fs::metadata(path).is_ok_and(|m| m.len() > LARGE) {
        return Seen::Nothing;
    }
    let data = || std::fs::read(path).ok();
    let parts = match ext(&name).as_str() {
        "pdf" if small => return crate::chat::cover(path, 110.0).map_or(Seen::Nothing, Seen::Page),
        "zip" => return data().and_then(|d| super::record::inside(&d)).map_or(Seen::Nothing, Seen::Files),
        "dxf" => return data().and_then(|d| Flat::read(&String::from_utf8_lossy(&d))).map_or(Seen::Nothing, Seen::Flat),
        "step" | "stp" | "igs" | "iges" | "brep" => data().and_then(|d| read(Format::of(&name)?, &d, &Asked::default()).ok()).map(|got| {
            let across = got.body.bounds().map_or(100.0, |(a, b)| (b - a).length());
            let hex = |c: [f64; 3]| c.map(|v| format!("{:02x}", (v * 255.0).round() as u8)).concat();
            got.parts.iter().enumerate().map(|(i, p)| crate::real::shape(&format!("{} {i}", p.name), p.colour.map(hex).as_deref(), &p.body, across)).collect::<Vec<_>>()
        }),
        "stl" | "3mf" | "obj" | "ply" | "amf" => data().and_then(|d| triangles(Format::of(&name)?, &d).ok()).map(|got| {
            got.iter()
                .enumerate()
                .map(|(i, s)| {
                    let points: Vec<Vec3> = s.points.iter().map(|p| Vec3::new(p.x as f32, p.y as f32, p.z as f32)).collect();
                    let color = s.colour.map(|c| Color32::from_rgb((c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8));
                    crate::real::loose(&format!("{} {i}", s.name), color, &points, &s.tris)
                })
                .collect()
        }),
        _ => None,
    };
    let parts: Vec<Part> = parts.unwrap_or_default().into_iter().filter(|p| !p.tris.is_empty()).collect();
    if parts.is_empty() { Seen::Nothing } else { Seen::Solid(Box::new(Build { parts, ..Build::empty() })) }
}

/// Whether a file is seen by what is in it here (the others as papers are).
pub fn drawn(file: &str) -> bool {
    matches!(ext(file).as_str(), "dxf" | "step" | "stp" | "igs" | "iges" | "brep" | "stl" | "3mf" | "obj" | "ply" | "amf")
}

fn start(ctx: &egui::Context, path: PathBuf, small: bool) -> mpsc::Receiver<Seen> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("ploceus-look".into()).spawn(move || {
        let seen = std::panic::catch_unwind(|| see(&path, small)).unwrap_or(Seen::Nothing);
        let _ = tx.send(seen);
        ctx.request_repaint();
    });
    rx
}

// ---------------------------------------------------------------- patterns

/// What a line of a pattern is for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Line {
    Cut,
    Up,
    Down,
}

/// A pattern as its file has it, y up.
#[derive(Clone, PartialEq, Debug)]
pub struct Flat {
    lines: Vec<(Line, Vec<Vec2>)>,
    lo: Vec2,
    hi: Vec2,
}

impl Flat {
    /// The lines, circles, arcs and polylines of a DXF. (In whatever it measures in: it is drawn as
    /// large as there is room for.)
    pub fn read(text: &str) -> Option<Flat> {
        let mut pairs = vec![];
        let mut all = text.lines();
        while let (Some(c), Some(v)) = (all.next(), all.next()) {
            pairs.push((c.trim().parse::<i32>().ok()?, v.trim()));
        }
        let from = pairs.iter().position(|p| *p == (2, "ENTITIES"))? + 1;
        // Each thing with what is said of it.
        let mut things: Vec<(&str, Vec<(i32, &str)>)> = vec![];
        for p in &pairs[from..] {
            match p {
                (0, "ENDSEC") => break,
                (0, what) => things.push((what, vec![])),
                p => things.last_mut()?.1.push(*p),
            }
        }
        let num = |of: &[(i32, &str)], c: i32| of.iter().find(|p| p.0 == c).and_then(|p| p.1.parse::<f32>().ok()).unwrap_or(0.0);
        let at = |of: &[(i32, &str)], c: i32| vec2(num(of, c), num(of, c + 10));
        let layer = |of: &[(i32, &str)]| match of.iter().find(|p| p.0 == 8).map(|p| p.1) {
            Some("BEND_UP") => Line::Up,
            Some("BEND_DOWN") => Line::Down,
            _ => Line::Cut,
        };
        let arc = |c: Vec2, r: f32, a: f32, by: f32| -> Vec<Vec2> {
            let n = ((by.abs() / 0.1).ceil() as usize).clamp(2, 72);
            (0..=n).map(|i| c + r * Vec2::angled(a + by * i as f32 / n as f32)).collect()
        };
        let round = |corners: &[(Vec2, f32)], closed: bool| -> Vec<Vec2> {
            let mut out: Vec<Vec2> = vec![];
            let n = corners.len();
            for i in 0..n {
                let (a, bulge) = corners[i];
                out.push(a);
                if i + 1 == n && !closed {
                    break;
                }
                let b = corners[(i + 1) % n].0;
                if bulge.abs() > 1e-6 && (a - b).length() > 1e-6 {
                    // (A bulge is the tangent of a quarter of the arc's angle.)
                    let by = 4.0 * bulge.atan();
                    let half = (b - a) / 2.0;
                    let c = a + half + vec2(-half.y, half.x) / (by / 2.0).tan();
                    let v = a - c;
                    let all = arc(c, v.length(), v.angle(), by);
                    out.extend(&all[1..all.len() - 1]);
                }
            }
            if closed {
                out.extend(out.first().copied());
            }
            out
        };
        let mut lines = vec![];
        let mut i = 0;
        while let Some((what, of)) = things.get(i) {
            i += 1;
            let pts = match *what {
                "LINE" => vec![at(of, 10), at(of, 11)],
                "CIRCLE" => arc(at(of, 10), num(of, 40), 0.0, std::f32::consts::TAU),
                "ARC" => {
                    let (a, b) = (num(of, 50).to_radians(), num(of, 51).to_radians());
                    arc(at(of, 10), num(of, 40), a, (b - a).rem_euclid(std::f32::consts::TAU))
                }
                "POLYLINE" => {
                    let mut corners = vec![];
                    while let Some((w, v)) = things.get(i).filter(|x| x.0 == "VERTEX") {
                        let _ = w;
                        corners.push((at(v, 10), num(v, 42)));
                        i += 1;
                    }
                    round(&corners, num(of, 70) as i32 & 1 == 1)
                }
                "LWPOLYLINE" => {
                    let mut corners: Vec<(Vec2, f32)> = vec![];
                    for (c, v) in of {
                        let v = v.parse::<f32>().unwrap_or(0.0);
                        match (c, corners.last_mut()) {
                            (10, _) => corners.push((vec2(v, 0.0), 0.0)),
                            (20, Some(l)) => l.0.y = v,
                            (42, Some(l)) => l.1 = v,
                            _ => {}
                        }
                    }
                    round(&corners, num(of, 70) as i32 & 1 == 1)
                }
                _ => vec![],
            };
            if pts.len() > 1 && pts.iter().all(|p| p.is_finite()) {
                lines.push((layer(of), pts));
            }
        }
        let (lo, hi) = lines.iter().flat_map(|l| &l.1).fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
        (!lines.is_empty()).then_some(Flat { lines, lo, hi })
    }

    /// Draw it in the middle of `r`.
    fn paint(&self, p: &egui::Painter, r: Rect, width: f32, ink: Color32, t: &Theme) {
        let size = (self.hi - self.lo).max(Vec2::splat(1e-3));
        let k = (r.width() / size.x).min(r.height() / size.y);
        let mid = (self.hi + self.lo) / 2.0;
        for (what, pts) in &self.lines {
            let pts: Vec<_> = pts.iter().map(|q| r.center() + vec2(q.x - mid.x, mid.y - q.y) * k).collect();
            match what {
                Line::Cut => drop(p.add(Shape::line(pts, Stroke::new(width, ink)))),
                Line::Up => p.extend(Shape::dashed_line(&pts, Stroke::new(width, t.accent.lerp_to_gamma(crate::theme::hex(0x2f6fe0), 0.9)), 6.0, 4.0)),
                Line::Down => p.extend(Shape::dashed_line(&pts, Stroke::new(width, t.bad), 6.0, 4.0)),
            }
        }
    }

    /// Whether it has lines to bend along, each way.
    fn folds(&self) -> [bool; 2] {
        [Line::Up, Line::Down].map(|w| self.lines.iter().any(|l| l.0 == w))
    }
}

// ---------------------------------------------------------------- small pictures

enum Thumb {
    Solid(Target, Vec2),
    Flat(Flat),
    Page(egui::TextureHandle),
    Nothing,
}

type Key = (PathBuf, SystemTime);

#[derive(Default)]
pub struct Thumbs {
    made: HashMap<Key, Thumb>,
    job: Option<(Key, Option<[f64; 2]>, mpsc::Receiver<Seen>)>,
    dark: bool,
}

/// How large they are.
const SMALL: f32 = 48.0;

impl Thumbs {
    pub fn clear(&mut self, rs: Option<&egui_wgpu::RenderState>) {
        for (_, t) in self.made.drain() {
            Self::free(rs, t);
        }
        self.job = None;
    }

    fn free(rs: Option<&egui_wgpu::RenderState>, t: Thumb) {
        if let (Some(rs), Thumb::Solid(t, _)) = (rs, t) {
            crate::assemble::free(rs, &t);
        }
    }

    /// Take in what was read, and let go of pictures of files that are gone.
    pub fn poll(&mut self, ctx: &egui::Context, rs: &egui_wgpu::RenderState, renderer: &mut Renderer, there: &[Entry], dark: bool) {
        if std::mem::replace(&mut self.dark, dark) != dark {
            self.clear(Some(rs));
        }
        let gone: Vec<Key> = self.made.keys().filter(|k| !there.iter().any(|e| e.path == k.0 && e.modified == k.1)).cloned().collect();
        for k in gone {
            if let Some(t) = self.made.remove(&k) {
                Self::free(Some(rs), t);
            }
        }
        let Some((key, bed, rx)) = &self.job else { return };
        let seen = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            got => got.unwrap_or(Seen::Nothing),
        };
        let made = match seen {
            Seen::Solid(b) => Self::picture(ctx, rs, renderer, *b, *bed, dark),
            Seen::Flat(f) => Thumb::Flat(f),
            Seen::Page(img) => Thumb::Page(ctx.load_texture("export-page", img, egui::TextureOptions::LINEAR)),
            Seen::Files(_) | Seen::Nothing => Thumb::Nothing,
        };
        self.made.insert(key.clone(), made);
        self.job = None;
        ctx.request_repaint();
    }

    fn picture(ctx: &egui::Context, rs: &egui_wgpu::RenderState, renderer: &mut Renderer, b: Build, bed: Option<[f64; 2]>, dark: bool) -> Thumb {
        let b = laid(b, bed);
        let (cam, points) = place(&b, bed);
        let kind = crate::real::register(b);
        let ppp = ctx.pixels_per_point().max(1.0);
        // (On a bed, what is small would be all lines.)
        let o = RenderOpts { plate: bed.map(|b| b.map(|v| v as f32)), dark, edges: bed.is_none(), ..Default::default() };
        let (target, size) = renderer.thumbnail_from(rs, kind, PLAIN, &points, cam, SMALL, ppp, 0.0, o);
        renderer.forget(kind);
        crate::real::Doc::forget(kind);
        Thumb::Solid(target, size)
    }

    /// The picture of a file in the middle of `r`, or its icon until there is one.
    pub fn show(&mut self, ui: &Ui, t: &Theme, e: &Entry, r: Rect) {
        let key = (e.path.clone(), e.modified);
        let ends = ext(&e.rec.file);
        if self.job.is_none() && !self.made.contains_key(&key) {
            if drawn(&e.rec.file) || ends == "pdf" {
                self.job = Some((key.clone(), bed_of(e), start(ui.ctx(), e.path.clone(), true)));
            } else {
                self.made.insert(key.clone(), Thumb::Nothing);
            }
        }
        let p = ui.painter();
        match self.made.get(&key) {
            Some(Thumb::Solid(target, size)) => {
                if let Some(tex) = target.tex {
                    p.image(tex, thumb_rect(*size, r), WHOLE, Color32::WHITE);
                }
            }
            Some(Thumb::Flat(f)) => f.paint(p, r.shrink(r.height() * 0.04), 1.0, t.text, t),
            Some(Thumb::Page(tex)) => {
                let size = tex.resolution_vec2();
                let q = Rect::from_center_size(r.center(), size * (r.width() / size.x).min(r.height() / size.y));
                p.rect_filled(q, 2.0, Color32::WHITE);
                p.image(tex.id(), q, WHOLE, Color32::WHITE);
                p.rect_stroke(q, 2.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
            }
            made => {
                let icon = match ends.as_str() {
                    "csv" => icons::LIST,
                    _ => e.rec.kind.icon(),
                };
                let quiet = if made.is_some() { 1.0 } else { 0.45 };
                icons::paint(p, icon, r.center(), 17.0, alpha(t.text2, quiet));
            }
        }
    }
}

const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
/// What has no colour in its file.
const PLAIN: Color32 = Color32::from_rgb(0xb9, 0xc0, 0xcb);

/// The bed a file is laid out on, as it says.
fn bed_of(e: &Entry) -> Option<[f64; 2]> {
    let said = &e.rec.facts.iter().find(|f| f.0 == "Bed")?.1;
    let mut n = said.split(|c: char| !c.is_ascii_digit() && c != '.').filter_map(|s| s.parse::<f64>().ok());
    Some([n.next()?, n.next()?]).filter(|b| b.iter().all(|v| (10.0..5000.0).contains(v)))
}

/// Parts on a bed, about its middle: in the file its near left corner is the origin.
fn laid(mut b: Build, bed: Option<[f64; 2]>) -> Build {
    if let Some([x, y]) = bed {
        let by = Vec3::new(x as f32, y as f32, 0.0) / -2.0;
        for p in &mut b.parts {
            p.tris.iter_mut().flatten().for_each(|v| *v += by);
            p.edges.iter_mut().flatten().for_each(|v| *v += by);
            (p.lo, p.hi) = (p.lo + by, p.hi + by);
        }
    }
    b
}

/// Where it is seen from, and what of it is to be in sight.
fn place(b: &Build, bed: Option<[f64; 2]>) -> (Camera, Vec<Vec3>) {
    if let Some(size) = bed {
        let tall = b.parts.iter().fold(0f32, |a, p| a.max(p.hi.z));
        return (beds::camera(false), beds::corners(size, tall, 1.0));
    }
    let cam = match &b.parts[..] {
        [one] => Camera::from_dir(side(one)),
        _ => Camera::iso(),
    };
    (cam, b.parts.iter().flat_map(|p| plan::extremes(p, cam.dir())).collect())
}

// ---------------------------------------------------------------- one file, large

enum Large {
    Coming(mpsc::Receiver<Seen>),
    Solid(Solid),
    Flat(Flat),
    Files(Vec<(String, u64)>),
    Nothing,
}

struct Solid {
    kind: ModelKind,
    view: View,
    cam: Camera,
    points: Vec<Vec3>,
    bed: Option<[f64; 2]>,
    /// The size it is framed for.
    size: Vec2,
    turned: bool,
}

/// The file that is open.
pub struct Look {
    of: Key,
    bed: Option<[f64; 2]>,
    large: Large,
}

impl Look {
    pub fn new(ctx: &egui::Context, e: &Entry) -> Look {
        Look { of: (e.path.clone(), e.modified), bed: bed_of(e), large: Large::Coming(start(ctx, e.path.clone(), false)) }
    }

    pub fn of(&self, e: &Entry) -> bool {
        self.of.0 == e.path && self.of.1 == e.modified && self.bed == bed_of(e)
    }

    /// Let go of what it has on the GPU.
    pub fn drop(self, rs: Option<&egui_wgpu::RenderState>, renderer: Option<&mut Renderer>) {
        if let Large::Solid(s) = self.large {
            if let Some(r) = renderer {
                r.forget(s.kind);
            }
            crate::real::Doc::forget(s.kind);
            if let (Some(rs), Some(t)) = (rs, &s.view.target) {
                crate::assemble::free(rs, t);
            }
        }
    }

    /// Draw it in `r`.
    pub fn show(&mut self, ui: &mut Ui, t: &Theme, r: Rect, rs: &egui_wgpu::RenderState, renderer: &mut Renderer) {
        if let Large::Coming(rx) = &self.large {
            let got = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => None,
                got => Some(got.unwrap_or(Seen::Nothing)),
            };
            if let Some(got) = got {
                self.large = match got {
                    Seen::Solid(b) => {
                        let b = laid(*b, self.bed);
                        let (cam, points) = place(&b, self.bed);
                        Large::Solid(Solid { kind: crate::real::register(b), view: View::aimed(false), cam, points, bed: self.bed, size: Vec2::ZERO, turned: false })
                    }
                    Seen::Flat(f) => Large::Flat(f),
                    Seen::Files(all) => Large::Files(all),
                    _ => Large::Nothing,
                };
            }
        }
        match &mut self.large {
            Large::Coming(_) => widgets::spinner(ui, r.center(), 20.0, t.muted),
            Large::Solid(s) => s.show(ui, t, r.shrink(6.0), rs, renderer),
            Large::Flat(f) => {
                let p = ui.painter();
                let folds = f.folds();
                let foot = if folds.contains(&true) { 34.0 } else { 0.0 };
                f.paint(p, Rect::from_min_max(r.min + vec2(28.0, 24.0), r.max - vec2(28.0, 24.0 + foot)), 1.5, t.text, t);
                // What the other lines are.
                let mut x = r.left() + 20.0;
                let blue = t.accent.lerp_to_gamma(crate::theme::hex(0x2f6fe0), 0.9);
                for (on, color, word) in [(true, t.text, "Cut"), (folds[0], blue, "Bend up"), (folds[1], t.bad, "Bend down")] {
                    if on && foot > 0.0 {
                        let y = r.bottom() - 24.0;
                        p.line_segment([pos2(x, y), pos2(x + 18.0, y)], Stroke::new(2.0, color));
                        x = put(p, pos2(x + 26.0, y), egui::Align2::LEFT_CENTER, galley(ui, word, sans(12.0, 500), t.text2)).right() + 20.0;
                    }
                }
            }
            Large::Files(all) => {
                let mut c = widgets::child(ui, r.shrink2(vec2(1.0, 8.0)), "archive");
                c.style_mut().spacing.item_spacing = Vec2::ZERO;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(&mut c, 34.0, all.len(), |ui, rows| {
                    for (name, bytes) in &all[rows] {
                        let (l, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                        let (y, p) = (l.center().y, ui.painter());
                        let (folder, file) = name.rsplit_once('/').unwrap_or(("", name));
                        crate::icons::paint(p, crate::files::entry_icon(file, false), pos2(l.left() + 25.0, y), 15.0, t.text2);
                        let size = put(p, pos2(l.right() - 18.0, y), egui::Align2::RIGHT_CENTER, galley(ui, crate::files::size_label(*bytes), sans(12.5, 460), t.text2)).left();
                        let end = put(p, pos2(l.left() + 43.0, y), egui::Align2::LEFT_CENTER, widgets::galley_elide(ui, file, sans(13.0, 540), t.text, size - l.left() - 60.0)).right();
                        if size - end > 60.0 {
                            put(p, pos2(end + 12.0, y), egui::Align2::LEFT_CENTER, widgets::galley_elide(ui, folder, sans(12.5, 460), t.muted, size - end - 30.0));
                        }
                    }
                });
            }
            Large::Nothing => {
                put(ui.painter(), r.center(), egui::Align2::CENTER_CENTER, galley(ui, "It can't be shown here", sans(13.0, 450), t.text2));
            }
        }
    }
}

impl Solid {
    fn show(&mut self, ui: &mut Ui, t: &Theme, r: Rect, rs: &egui_wgpu::RenderState, renderer: &mut Renderer) {
        let ctx = ui.ctx().clone();
        let id: Id = ui.scope_id().with("export-solid");
        let resp = ui.interact(r, id, Sense::click_and_drag());
        let mut aim = self.cam;
        // (With room around it, and clear of what is said at its foot.)
        let air = (r.size().min_elem() * 0.15).max(18.0);
        let clear = Rect::from_min_max(pos2(air, air), pos2(r.width() - air, r.height() - air.max(42.0)));
        aim.frame_near(&self.points, r.size(), clear, 20.0);
        if resp.double_clicked() {
            self.turned = false;
            self.size = Vec2::ZERO;
        }
        // (In a window of another size it is framed again, unless it was turned.)
        if self.size != r.size() && !self.turned {
            self.view.stop_tween();
            self.view.cam = aim;
        }
        self.size = r.size();
        self.turned |= resp.dragged() || resp.hovered() && ctx.input(|i| i.smooth_scroll_delta().y != 0.0 || i.zoom_delta() != 1.0);
        let o = RenderOpts { background: Some(t.bg), dark: t.dark, pixels: ctx.pixels_per_point(), plate: self.bed.map(|b| b.map(|v| v as f32)), ..Default::default() };
        self.view.show(ui, renderer, rs, r, &resp, self.kind, PLAIN, o);
        if resp.dragged() || resp.is_pointer_button_down_on() {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::Grab);
        }
        if let Some(k) = widgets::transition(&ctx, id.with("hint"), !self.turned, 0.2, widgets::cubic_out) {
            let mut c = widgets::child(ui, r, "turn-hint");
            c.multiply_opacity(k);
            let g = galley(&c, "Drag to rotate", sans(12.0, 540), t.text2);
            let b = Rect::from_center_size(pos2(r.center().x, r.bottom() - 18.0), vec2(g.size().x + 43.0, 28.0));
            let p = c.painter();
            p.rect(b, 14.0, t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
            icons::paint(p, icons::ROTATE3D, pos2(b.left() + 18.0, b.center().y), 14.0, t.text2);
            put(p, pos2(b.left() + 30.0, b.center().y), egui::Align2::LEFT_CENTER, g);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_is_read_from_its_lines() {
        // A slot: two straight sides and two half circles, with a hole and a line to bend along.
        let v = |x: f32, y: f32, b: f32| format!("  0\nVERTEX\n  8\nCUT\n 10\n{x}\n 20\n{y}\n 42\n{b}\n");
        let text = format!(
            "999\nploceus:record\n999\n{{}}\n  0\nSECTION\n  2\nENTITIES\n  0\nPOLYLINE\n  8\nCUT\n 70\n1\n{}{}{}{}  0\nSEQEND\n  0\nCIRCLE\n  8\nCUT\n 10\n5\n 20\n5\n 40\n2\n  0\nLINE\n  8\nBEND_UP\n 10\n5\n 20\n0\n 11\n5\n 21\n10\n  0\nENDSEC\n  0\nEOF\n",
            v(0.0, 0.0, 0.0), v(20.0, 0.0, 1.0), v(20.0, 10.0, 0.0), v(0.0, 10.0, 1.0)
        );
        let f = Flat::read(&text).unwrap();
        assert_eq!(f.lines.iter().map(|l| l.0).collect::<Vec<_>>(), [Line::Cut, Line::Cut, Line::Up]);
        assert!((f.lo - vec2(-5.0, 0.0)).length() < 0.05 && (f.hi - vec2(25.0, 10.0)).length() < 0.05, "{:?} {:?}", f.lo, f.hi);
        assert_eq!(f.folds(), [true, false]);
        assert!(Flat::read("not a drawing").is_none());
    }

    #[test]
    fn a_mesh_is_read_as_a_part_with_edges() {
        let b = crate::real::build("part cube material PLA {\n  b = box(10, 20, h: 5)\n}\n", Path::new("/x/cube.weave"));
        let cube = ploceus_kernel::tessellate_clean(b.model.as_ref().unwrap().parts[0].body.as_ref().unwrap(), &Default::default());
        let mut data = vec![];
        ploceus_kernel::stl::write_stl(&cube, "cube", &mut data).unwrap();
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("cube.stl");
        std::fs::write(&path, data).unwrap();
        let Seen::Solid(b) = see(&path, false) else { panic!("not read") };
        let p = &b.parts[0];
        assert_eq!((b.parts.len(), p.tris.len(), p.edges.len(), p.face_ranges.len()), (1, 12, 12, 6));
        assert!(((p.hi - p.lo) - Vec3::new(10.0, 20.0, 5.0)).length() < 1e-3);
    }
}
