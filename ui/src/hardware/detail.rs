//! A bought part looked at closely: it grows out of its card (or its row in the parts menu) into a
//! window over the page. On one side the part itself, to turn and to measure: a click on a face or
//! an edge says how big it is, and on a second one how far apart they are. On the other its sizes,
//! where it goes in the design, what the build found and where the numbers are from.

use std::sync::{Arc, mpsc};

use egui::emath::TSTransform;
use egui::{Align2, Color32, CursorIcon, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::Vec3;

use super::{Picture, Row, paint_picture, shelf};
use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::model_view::measure::{Measurement, Pick, draw_measure, measure_bought};
use crate::model_view::{ORANGE, PEACH, PickPart, UNITS, length_text, pick, pretty, trimmed};
use crate::real::{Build, Curve};
use crate::theme::{Theme, alpha, sans};
use crate::viewer::{Camera, RenderOpts, View};
use crate::widgets::{self, IconBtn, MenuItem, Pill, cr, galley, galley_elide, put};

const OPEN: f32 = 0.36;
const CLOSE: f32 = 0.24;
/// Room round the 3D view in the window, and its corners.
const INSET: f32 = 10.0;
const ROUND: f32 = 16.0;
/// How near an edge the pointer is on it, points.
const NEAR: f32 = 7.0;
/// The units menu, the Model tab's own by another name: that one may not be up to take the pick.
const UNIT_MENU: &str = "part-unit";

pub struct Detail {
    row: Row,
    project: u32,
    /// The design's build it was last looked up in.
    seen: Option<ModelKind>,
    /// Where it came from: the card and the picture on it.
    from: (Rect, Rect),
    opened: f64,
    /// Since when it is going, and how far open it was.
    closing: Option<(f64, f32)>,
    job: Option<mpsc::Receiver<Option<(Build, Vec<Curve>)>>>,
    solid: Option<Solid>,
    picks: Vec<Pick>,
    hovered: Option<Pick>,
    /// What is lit, and how much.
    lit: Vec<(Pick, f32)>,
    /// What is measured, and the last of it, to fade out.
    measured: (Vec<Pick>, Measurement),
    /// The sizes' whole height as last laid out.
    content: f32,
    /// Picks asked for by name before the part was there.
    wanted: Option<String>,
}

/// The part in 3D.
struct Solid {
    kind: ModelKind,
    build: Arc<Build>,
    curves: Vec<Curve>,
    tris: PickPart,
    view: View,
    since: f64,
}

pub fn open(app: &mut App, ctx: &egui::Context, row: Row, card: Rect, picture: Rect) {
    let Some(project) = app.active else { return };
    close_now(app);
    let job = row.design.clone().map(|design| {
        let (tx, rx) = mpsc::channel();
        let (look, c) = (row.look.clone(), ctx.clone());
        shelf::later(move || {
            let made = std::panic::catch_unwind(|| crate::real::bought(&design, &look)).ok().flatten();
            let _ = tx.send(made);
            c.request_repaint();
        });
        rx
    });
    app.details = Some(Detail {
        row,
        project,
        seen: None,
        from: (card, picture),
        opened: ctx.input(|i| i.time),
        closing: None,
        job,
        solid: None,
        picks: vec![],
        hovered: None,
        lit: vec![],
        measured: Default::default(),
        content: 400.0,
        wanted: None,
    });
}

/// `f3+e0`: a face and an edge, for screenshots.
pub fn pick_by_name(app: &mut App, arg: &str) {
    if let Some(d) = &mut app.details {
        d.wanted = Some(arg.to_string());
    }
}

/// Let go of it, and of what it had on the GPU.
fn close_now(app: &mut App) {
    if let Some(s) = app.details.take().and_then(|d| d.solid) {
        app.forget_model(s.kind);
        if let (Some(rs), Some(tex)) = (&app.rs, s.view.target.as_ref().and_then(|t| t.tex)) {
            rs.renderer.write().free_texture(&tex);
        }
    }
}

impl Detail {
    pub fn is(&self, row: &Row) -> bool {
        self.row.key == row.key
    }

    /// Where its card is now, to go back to.
    pub fn home(&mut self, card: Rect, picture: Rect) {
        self.from = (card, picture);
    }

    fn close(&mut self, now: f64, k: f32) {
        self.closing.get_or_insert((now, k));
    }

    /// A click in the view, on `hit` or on nothing; `more` measures to it from the first.
    fn click(&mut self, hit: Option<Pick>, more: bool) {
        match hit {
            None => self.picks.clear(),
            Some(p) if more && !self.picks.is_empty() => {
                if !self.picks.contains(&p) {
                    self.picks.truncate(1);
                    self.picks.push(p);
                }
            }
            Some(p) => self.picks = vec![p],
        }
    }

    /// `Esc`: what is measured goes first. False when nothing is.
    fn back(&mut self) -> bool {
        !std::mem::take(&mut self.picks).is_empty()
    }
}

fn lerp_rect(a: Rect, b: Rect, k: f32) -> Rect {
    Rect::from_min_max(a.min.lerp(b.min, k), a.max.lerp(b.max, k))
}

enum Do {
    Close,
    Locate,
    Units(Pos2),
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let t = widgets::theme(ctx);
    let now = ctx.input(|i| i.time);
    if app.details.as_ref().is_some_and(|d| Some(d.project) != app.active) {
        close_now(app);
    }
    // (Taken out while it is drawn, for the app to be free.)
    let Some(mut d) = app.details.take() else { return };
    if let Some(i) = app.take_pick(UNIT_MENU) {
        app.editor.model.unit = i;
    }
    // The design was built again behind it: the same line there, as long as there is one.
    let kind = app.current().map(|p| p.model);
    if d.seen != kind {
        d.seen = kind;
        if let Some(r) = kind.and_then(crate::real::get).and_then(|b| super::rows(&b).into_iter().find(|r| d.is(r))) {
            d.row = r;
        }
    }
    if let Some(made) = d.job.as_ref().and_then(|rx| rx.try_recv().ok()) {
        d.job = None;
        d.solid = made.map(|(build, curves)| solid(build, curves, now));
    }
    if let (Some(s), Some(w)) = (&d.solid, d.wanted.take_if(|_| d.solid.is_some())) {
        let number = |x: &str| x[1..].parse().ok();
        let picks = w.split('+').filter_map(|x| if x.starts_with('e') { number(x).map(Pick::Edge) } else { number(x).map(Pick::Face) });
        let known = |p: &Pick| match *p {
            Pick::Face(f) => (f as usize) < s.build.parts[0].faces.len(),
            Pick::Edge(e) => (e as usize) < s.curves.len(),
        };
        d.picks = picks.filter(known).take(2).collect();
    }

    // Growing out of the card, and back into it from wherever it got to.
    let k = match d.closing {
        Some((at, from)) => from * (1.0 - widgets::play(ctx, at, 0.0, CLOSE, widgets::ease)),
        None => widgets::play(ctx, d.opened, 0.0, OPEN, widgets::ease),
    };
    if d.closing.is_some() && k <= 0.0 {
        app.details = Some(d);
        close_now(app);
        return;
    }
    let live = d.closing.is_none();
    let screen = ctx.content_rect();
    let three_d = d.row.design.is_some() && (d.job.is_some() || d.solid.is_some());
    let size = if three_d { vec2(1080f32.min(screen.width() - 40.0), 700f32.min(screen.height() - 40.0)) } else { vec2(440f32.min(screen.width() - 40.0), d.content.min(screen.height() - 40.0)) };
    let full = Rect::from_center_size(screen.center(), size);
    let panel = lerp_rect(d.from.0, full, k);
    // Side by side, or in a narrow window the part over its sizes.
    let wide = full.width() >= 760.0;
    let (view, side) = if !three_d {
        (Rect::NOTHING, full)
    } else if wide {
        let x = full.right() - 392.0;
        (full.with_max_x(x).shrink(INSET), full.with_min_x(x - INSET + 4.0))
    } else {
        let y = full.top() + full.height() * 0.48;
        (full.with_max_y(y).shrink(INSET), full.with_min_y(y - INSET))
    };
    let mut todo = None;
    egui::Area::new(Id::NULL.with("part-details")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let behind = ui.allocate_exact_size(screen.size(), Sense::click()).1;
        let mut back = ui.painter().clone();
        back.multiply_opacity(k);
        crate::backdrop::modal_backdrop(&back, screen, t.scrim);
        let cover = ui.interact(panel, ui.scope_id().with("panel"), Sense::click());
        if live && behind.clicked() && !cover.contains_pointer() {
            todo = Some(Do::Close);
        }
        widgets::card(ui.painter(), panel, 16.0 + 8.0 * k, t.bg1, Some(t.line2), &t.shadow_lg());
        let mut inner = widgets::child(ui, panel, "inside");
        if three_d {
            let pane = lerp_rect(d.from.1, view, k);
            view_ui(app, &mut inner, &mut d, view, pane, live && k >= 1.0, &t);
        } else if k < 1.0 {
            let mut c = widgets::child(&mut inner, panel, "picture");
            c.multiply_opacity((1.0 - 2.0 * k).max(0.0));
            paint_picture(&c, Picture::Nothing, lerp_rect(d.from.1, full.with_max_y(full.top() + d.from.1.height()), k), &t);
        }
        // What there is to read comes in after the window has most of its size.
        let k2 = ((k - 0.45) / 0.55).clamp(0.0, 1.0);
        let mut c = widgets::child(&mut inner, side.translate(vec2(18.0 * (1.0 - k2), 0.0)), "side");
        c.multiply_opacity(k2);
        if !live {
            c.disable();
        }
        let at = side.translate(vec2(18.0 * (1.0 - k2), 0.0));
        if let Some(x) = side_ui(&mut c, &mut d, at, app.editor.model.unit, &t) {
            todo = Some(x);
        }
    });

    if live && app.menu.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !d.back() {
        todo = Some(Do::Close);
    }
    let line = d.row.line;
    if live {
        match &todo {
            Some(Do::Close | Do::Locate) => {
                ctx.request_repaint();
                d.close(now, k);
            }
            Some(Do::Units(pos)) => {
                let unit = app.editor.model.unit;
                let items = UNITS.iter().enumerate().map(|(i, u)| MenuItem::plain(format!("{} ({})", u.1, u.0)).checked(i == unit)).collect();
                app.open_custom_menu(ctx, UNIT_MENU, items, *pos, true);
            }
            None => {}
        }
        if let Some(Do::Locate) = todo {
            super::locate(app, line);
        }
    }
    app.details = Some(d);
}

fn solid(build: Build, curves: Vec<Curve>, now: f64) -> Solid {
    let kind = crate::real::register(build);
    let build = crate::real::get(kind).expect("just registered");
    let p = &build.parts[0];
    let tris = PickPart { name: p.name, reference: false, tris: p.tris.clone(), face: p.tri_face.clone() };
    // Seen from the side its picture is, the whole of it in view with room for dimensions.
    let d = p.hi - p.lo;
    let dir = (shelf::side(d).transpose() * Vec3::Z).normalize();
    let cam = Camera {
        yaw: dir.y.atan2(dir.x),
        pitch: dir.z.clamp(-1.0, 1.0).asin(),
        target: (p.lo + p.hi) / 2.0,
        dist: ((d.length() / 2.0).max(0.8) / 16f32.to_radians().sin() * 1.4).max(5.0),
        ..Camera::iso()
    };
    let mut view = View::default();
    (view.cam, view.fitted, view.backdrop) = (cam, true, false);
    Solid { kind, build, curves, tris, view, since: now }
}

// ---------------------------------------------------------------- the part

/// The part in `pane`, which is on its way to being `view`.
fn view_ui(app: &mut App, ui: &mut Ui, d: &mut Detail, view: Rect, pane: Rect, live: bool, t: &Theme) {
    let ctx = ui.ctx().clone();
    ui.painter().rect_filled(pane, cr(ROUND), t.tile);
    // As large in the pane as on the card, growing with it.
    let whole = (view.height() / 2.0 / 1.4).min(view.width() / 2.0 / 1.4).max(1.0);
    let card = (d.from.1.width() / 3.6).min(d.from.1.height() / 2.025);
    let open = ((pane.height() - d.from.1.height()) / (view.height() - d.from.1.height()).max(1.0)).clamp(0.0, 1.0);
    let s = card / whole + (1.0 - card / whole) * open;
    let shown = d.solid.as_ref().map_or(0.0, |x| widgets::play(&ctx, x.since, 0.0, 0.2, widgets::ease));
    if shown < 1.0 {
        // Its picture until the solid is there.
        let size = d.from.1.size();
        let pic = app.editor.hardware.picture(&ctx, &d.row, size, 1.0, Color32::TRANSPARENT);
        let mut c = widgets::child(ui, pane, "picture");
        c.multiply_opacity(1.0 - shown);
        paint_picture(&c, pic, Rect::from_center_size(pane.center(), size * (s * whole / card)), t);
    }
    let unit = app.editor.model.unit;
    let (Some(rs), Some(renderer)) = (app.rs.clone(), app.renderer.as_mut()) else { return };
    let Some(x) = &mut d.solid else { return };
    let part = &x.build.parts[0];

    // Lit: what is measured, and less so what is under the pointer.
    let step = 1.0 - 0.78f32.powf(ui.input(|i| i.stable_dt).clamp(0.0, 0.1) * 60.0);
    let aim = |p: &Pick| if d.picks.contains(p) { 1.0 } else if d.hovered == Some(*p) { 0.6 } else { 0.0 };
    for p in d.picks.iter().chain(&d.hovered) {
        if !d.lit.iter().any(|l| l.0 == *p) {
            d.lit.push((*p, 0.0));
        }
    }
    for (p, v) in &mut d.lit {
        let to: f32 = aim(p);
        if *v != to {
            *v += (to - *v) * step;
            if (*v - to).abs() < 0.01 {
                *v = to;
            }
            ctx.request_repaint();
        }
    }
    d.lit.retain(|(p, v)| *v > 0.0 || aim(p) > 0.0);
    let (mut glows, mut outlines) = (vec![], vec![]);
    for (p, v) in &d.lit {
        if let Pick::Face(f) = p {
            glows.push((part.name, vec![*f], PEACH, 0.85 * v));
            outlines.push((part.name, vec![*f], ORANGE, *v));
        }
    }
    let o = RenderOpts { background: Some(t.tile), dark: t.dark, glows, outlines, pixels: ctx.pixels_per_point(), ..Default::default() };
    let resp = ui.interact(view, ui.scope_id().with("part-view"), if live { Sense::click_and_drag() } else { Sense::empty() });
    let tf = TSTransform::from_translation(pane.center().to_vec2()) * TSTransform::from_scaling(s) * TSTransform::from_translation(-view.center().to_vec2());
    let mut c = widgets::child(ui, pane, "solid");
    c.multiply_opacity(shown);
    c.with_visual_transform(tf, |ui| {
        ui.set_clip_rect(tf.inverse() * pane);
        x.view.show(ui, renderer, &rs, view, &resp, x.kind, crate::models::DEFAULT_COLOR, o);
    });
    corners(ui, pane, t);
    if !live {
        return;
    }

    let cam = x.view.cam;
    let hit = resp.hover_pos().filter(|_| !resp.dragged()).and_then(|p| under(&cam, view, p, x));
    if d.hovered != hit {
        d.hovered = hit;
        ctx.request_repaint();
    }
    if resp.dragged() || resp.is_pointer_button_down_on() {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() {
        ctx.set_cursor_icon(if hit.is_some() { CursorIcon::PointingHand } else { CursorIcon::Grab });
    }

    // Edges are lit over the picture: heavier than the solid's own.
    let over = ui.painter().with_clip_rect(view.intersect(ui.clip_rect()));
    let to = |v: Vec3| cam.project(v, view.size()).map(|q| q + view.min.to_vec2());
    for (p, v) in &d.lit {
        let Pick::Edge(e) = p else { continue };
        for [a, b] in x.curves.get(*e as usize).map(|c| c.points.as_slice()).unwrap_or_default() {
            if let (Some(a), Some(b)) = (to(*a), to(*b)) {
                over.line_segment([a, b], Stroke::new(3.0, alpha(ORANGE, *v)));
            }
        }
    }
    if d.measured.0 != d.picks && !d.picks.is_empty() {
        d.measured = (d.picks.clone(), measure_bought(part, &x.curves, &x.tris, &d.picks));
    }
    let on = !d.picks.is_empty();
    if let Some(k) = widgets::transition(&ctx, ui.scope_id().with("dims"), on, 0.18, widgets::cubic_out) {
        draw_measure(ui, t, view, &cam, &d.measured.1, &|_| Vec3::ZERO, unit, k);
    }
    if resp.clicked() {
        d.click(hit, ui.input(|i| i.modifiers.shift));
        ctx.request_repaint();
    }
    hint(ui, d.picks.len(), view, t);
}

/// What is under the pointer: an edge it is near and that is in sight, else the face.
fn under(cam: &Camera, view: Rect, at: Pos2, x: &Solid) -> Option<Pick> {
    let at = at - view.min.to_vec2();
    // What a ray through there meets, and where the ray starts: at the near plane, not the eye.
    let cast = |q: Pos2| {
        let (o, dir) = cam.ray(q, view.size());
        (pick(std::slice::from_ref(&x.tris), &[], &[], |_| true, |_| false, None, o, dir), o)
    };
    let vp = cam.view_proj(view.width() / view.height());
    let flat = |v: Vec3| {
        let c = vp * v.extend(1.0);
        (c.w > 0.0).then(|| pos2((c.x / c.w * 0.5 + 0.5) * view.width(), (0.5 - c.y / c.w * 0.5) * view.height()))
    };
    // Each edge at its nearest to the pointer.
    let mut near: Vec<(f32, u32, Vec3)> = vec![];
    for (i, c) in x.curves.iter().enumerate() {
        let best = c.points.iter().filter_map(|[a, b]| {
            let (p, q) = (flat(*a)?, flat(*b)?);
            let u = q - p;
            let k = if u.length_sq() > 0.0 { ((at - p).dot(u) / u.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
            Some(((p + u * k).distance(at), a.lerp(*b, k)))
        });
        if let Some((d, v)) = best.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|b| b.0 <= NEAR) {
            near.push((d, i as u32, v));
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let part = &x.build.parts[0];
    let slack = (part.hi - part.lo).length() * 0.012;
    let seen = |v: Vec3| {
        flat(v).is_some_and(|q| {
            let (hit, o) = cast(q);
            hit.is_none_or(|h| h.2 >= o.distance(v) - slack)
        })
    };
    near.iter().find(|n| seen(n.2)).map(|n| Pick::Edge(n.1)).or_else(|| cast(at).0.map(|h| Pick::Face(h.1)))
}

/// Round off the picture in `r`: its corners in the window's colour, and a line round it.
pub(crate) fn corners(ui: &Ui, r: Rect, t: &Theme) {
    let p = ui.painter();
    for (corner, sx, sy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.right_bottom(), -1.0, -1.0), (r.left_bottom(), 1.0, -1.0)] {
        let c = corner + vec2(sx, sy) * ROUND;
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(corner - vec2(sx, sy), t.bg1);
        for i in 0..=12 {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / 12.0;
            mesh.colored_vertex(c - vec2(sx * a.cos(), sy * a.sin()) * (ROUND + 0.4), t.bg1);
            if i > 0 {
                mesh.add_triangle(0, i, i + 1);
            }
        }
        p.add(mesh);
    }
    p.rect_stroke(r, cr(ROUND), Stroke::new(1.0, t.line), StrokeKind::Inside);
}

/// At the foot of the view: what a click does next.
fn hint(ui: &mut Ui, picked: usize, view: Rect, t: &Theme) {
    let ctx = ui.ctx().clone();
    for (n, icon, text) in [(0, icons::RULER, "Click a face or an edge to measure"), (1, icons::PLUS, "Shift-click another for the distance between")] {
        let id = ui.scope_id().with(("hint", n));
        let Some(k) = widgets::transition(&ctx, id, picked == n, 0.2, widgets::cubic_out) else { continue };
        let mut c = widgets::child(ui, view, ("hint", n));
        c.multiply_opacity(k);
        let g = galley(&c, text, sans(12.5, 520), t.text2);
        let r = Rect::from_center_size(pos2(view.center().x, view.bottom() - 32.0), vec2(g.size().x + 48.0, 34.0));
        let p = c.painter();
        widgets::shadows(p, r, cr(17.0), &t.shadow_sm());
        p.rect(r, cr(17.0), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
        icons::paint(p, icon, pos2(r.left() + 21.0, r.center().y), 14.0, ORANGE);
        put(p, pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, g);
    }
}

// ---------------------------------------------------------------- what there is to read

/// A size's name in full: `head d` → "Head diameter".
fn label(name: &str) -> String {
    let name = name.strip_suffix(" n").or(name.strip_suffix(" kg")).unwrap_or(name);
    let words: Vec<&str> = name
        .split(' ')
        .map(|w| match w {
            "d" => "diameter",
            "l" => "length",
            "h" | "z" => "height",
            "w" => "width",
            "t" => "thickness",
            "r" => "radius",
            "c" => "chamfer",
            "x" | "dx" => "X",
            "y" | "dy" => "Y",
            "min" => "minimum",
            "max" => "maximum",
            "cbore" => "counterbore",
            "csk" => "countersink",
            "cs" => "cross-section",
            "od" => "outside",
            "id" => "inside",
            "tpi" => "threads per inch",
            "nx" => "slots across",
            "ny" => "slots up",
            "pcb" => "PCB",
            "usb" => "USB",
            "gpio" => "GPIO",
            w => w,
        })
        .collect();
    pretty(&words.join(" "))
}

fn icon_for(label: &str, unit: &str) -> &'static str {
    let l = label.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| l.contains(w));
    match unit {
        "N" | "kg" | "N/mm" | "N mm" => return icons::WEIGHT,
        "deg" => return icons::DRAFTING_COMPASS,
        "" => return if has(&["teeth"]) { icons::COG } else { icons::HASH },
        _ => {}
    }
    if has(&["diameter", "outside", "inside", "bore", "circle", "radius"]) {
        icons::DIAMETER
    } else if has(&["height", "thickness", "depth"]) {
        icons::MOVE_VERTICAL
    } else if l == "pitch" || has(&["thread", "lead"]) {
        icons::SCREW
    } else if has(&["length", "width", "pitch", "span", "spacing", "travel", "stroke"]) {
        icons::MOVE_HORIZONTAL
    } else if has(&["drive", "torx"]) {
        icons::WRENCH
    } else {
        icons::RULER
    }
}

/// A value in the unit picked: lengths in it, the rest in their own.
fn value(name: &str, v: f64, unit: usize) -> (String, &'static str) {
    match ploceus_eval::catalog::unit(name) {
        // (A size from a sheet can have a third decimal; what is measured is cut to two.)
        "mm" if unit == 0 => (trimmed(format!("{v:.3}")), "mm"),
        "mm" => (length_text(v as f32, unit), UNITS[unit].0),
        "deg" => (trimmed(format!("{v:.2}")), "°"),
        u => (trimmed(format!("{v:.2}")), u),
    }
}

/// Web address and what it is of, from a source as the catalogue has it.
fn source(s: &str) -> (Option<&str>, String) {
    let url = s.split_whitespace().find(|w| w.starts_with("https://") || w.starts_with("http://")).map(|u| u.trim_end_matches([',', ';', ')', '.']));
    let text = url.map_or(s, |u| s.split(u).next().unwrap_or(s)).trim().trim_end_matches([',', ';', '(', ':']).trim();
    (url, if text.is_empty() { "Open the source page".into() } else { text.to_string() })
}

/// The build's words without the marks round code.
fn plain(s: &str) -> String {
    let s = s.replace('`', "");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn side_ui(ui: &mut Ui, d: &mut Detail, r: Rect, unit: usize, t: &Theme) -> Option<Do> {
    let mut todo = None;
    let row = &d.row;
    let (left, w) = (r.left() + 22.0, r.width() - 44.0);
    let foot = if row.placed { 62.0 } else { 0.0 };
    // The name, beside the cross.
    let name = widgets::galley_lh(ui, &row.name, sans(20.0, 700), t.text, w - 38.0, 26.0, 3);
    let head = 22.0 + name.size().y + 14.0;
    ui.painter().galley(pos2(left, r.top() + 22.0), name, t.text);
    if IconBtn::new(icons::X).icon_size(17.0).show(ui, pos2(r.right() - 14.0 - 17.0, r.top() + 14.0 + 20.0), "details-close").on_hover_text("Close (Esc)").clicked() {
        todo = Some(Do::Close);
    }
    let body = Rect::from_min_max(pos2(r.left(), r.top() + head), pos2(r.right(), r.bottom() - foot));
    let mut c = widgets::child(ui, body, "details-body");
    c.style_mut().spacing.scroll.bar_outer_margin = 4.0;
    let mut h = 0.0;
    egui::ScrollArea::vertical().id_salt("details-scroll").auto_shrink([false, false]).show_viewport(&mut c, |ui, _| {
        let top = ui.max_rect().top();
        let mut y = top + 2.0;
        for (error, msg, fix) in &row.problems {
            y = problem(ui, left, y, w, *error, msg, fix.as_deref(), t) + 8.0;
        }
        if !row.problems.is_empty() {
            y += 8.0;
        }

        if !row.dims.is_empty() {
            section(ui, left, y, "Dimensions", t);
            let g = galley(ui, UNITS[unit].0, sans(12.5, 560), t.text2);
            let b = Rect::from_min_max(pos2(left + w - g.size().x - 30.0, y - 4.0), pos2(left + w, y + 22.0));
            let resp = widgets::click_area(ui, b, "unit").on_hover_text("Units");
            let hv = widgets::hover_css(ui, &resp);
            ui.painter().rect_filled(b, cr(8.0), alpha(t.accent_bg, hv));
            put(ui.painter(), pos2(b.left() + 8.0, b.center().y), Align2::LEFT_CENTER, g);
            icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(b.right() - 13.0, b.center().y), 12.0, t.muted);
            if resp.clicked() {
                todo = Some(Do::Units(pos2(b.right(), b.bottom() + 6.0)));
            }
            y += 30.0;
            let col = (w - 8.0) / 2.0;
            for (i, (name, v)) in row.dims.iter().enumerate() {
                let (text, (number, sign)) = (label(name), value(name, *v, unit));
                let tile = Rect::from_min_size(pos2(left + (i % 2) as f32 * (col + 8.0), y + (i / 2) as f32 * 64.0), vec2(col, 56.0));
                let ic = icon_for(&text, ploceus_eval::catalog::unit(name));
                frame(ui, tile, ic, t.text2, t);
                let (x, tw) = (tile.left() + 48.0, col - 48.0 - 8.0);
                put(ui.painter(), pos2(x, tile.top() + 19.0), Align2::LEFT_CENTER, galley_elide(ui, &text, sans(11.5, 480), t.muted, tw));
                let n = put(ui.painter(), pos2(x, tile.top() + 37.0), Align2::LEFT_CENTER, galley(ui, number, sans(15.0, 640), t.text));
                put(ui.painter(), pos2(n.right() + if sign == "°" { 0.0 } else { 4.0 }, tile.top() + 37.5), Align2::LEFT_CENTER, galley(ui, sign, sans(12.0, 500), t.muted));
                if text.len() > 16 {
                    ui.interact(tile, ui.scope_id().with(("tile", i)), Sense::hover()).on_hover_text(text);
                }
            }
            y += row.dims.len().div_ceil(2) as f32 * 64.0 + 14.0;
        }

        section(ui, left, y, "In this design", t);
        y += 28.0;
        let mut facts = vec![(icons::PACKAGE, "Quantity", format!("{} {}", row.qty, if row.qty == 1 { "piece" } else { "pieces" }))];
        let mut places: Vec<String> = vec![];
        for p in row.at.iter().map(|(part, f)| if f.is_empty() { pretty(part) } else { format!("{} › {}", pretty(part), pretty(f)) }).chain(row.part.map(pretty)) {
            if !places.contains(&p) {
                places.push(p);
            }
        }
        facts.push((icons::LOCATE_FIXED, "Goes in", if places.is_empty() { "Not placed on a part".into() } else { places.join(", ") }));
        // (Of one not placed it says only that.)
        if let Some(f) = row.found.as_ref().filter(|f| !f.starts_with('(')) {
            facts.push((icons::CIRCLE_CHECK, "The build found", plain(f)));
        }
        if row.assumed {
            facts.push((icons::CIRCLE_HELP, "Kind", format!("Taken as the usual one for “{}”", row.words)));
        }
        if let Some(n) = &row.note {
            facts.push((icons::MESSAGE_SQUARE_TEXT, "Note", plain(n)));
        }
        for (ic, name, text) in facts {
            y = fact(ui, left, y, w, ic, name, &text, t).bottom() + 8.0;
        }
        if let Some(s) = &row.source {
            y += 14.0;
            section(ui, left, y, "Sizes from", t);
            y += 28.0;
            let (url, text) = source(s);
            let site = url.map(|u| u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u).trim_start_matches("www.")).unwrap_or("Datasheet");
            let card = fact(ui, left, y, w, if url.is_some() { icons::GLOBE } else { icons::FILE_TEXT }, site, &text, t);
            if let Some(u) = url {
                icons::paint(ui.painter(), icons::ARROW_UP_RIGHT, pos2(card.right() - 17.0, card.top() + 18.0), 13.0, t.muted);
                if widgets::click_area(ui, card, "source").on_hover_text(u).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(u));
                }
            }
            y = card.bottom() + 8.0;
        }
        y += 12.0;
        h = y - top;
        let avail = ui.available_width();
        ui.allocate_exact_size(vec2(avail, h), Sense::hover());
    });
    if d.content != head + h + foot {
        d.content = head + h + foot;
        ui.ctx().request_repaint();
    }
    if foot > 0.0 {
        let y = r.bottom() - foot;
        widgets::hline(ui.painter(), r.left() + 8.0, r.right() - 1.0, y, t.line);
        let show = Pill::new("Show on model").icon(icons::BOX).primary().show_at(ui, pos2(left + w, y + foot / 2.0), Align2::RIGHT_CENTER);
        if show.clicked() {
            todo = Some(Do::Locate);
        }
        if Pill::new("Done").ghost().show_at(ui, pos2(show.rect.left() - 8.0, y + foot / 2.0), Align2::RIGHT_CENTER).clicked() {
            todo = Some(Do::Close);
        }
    }
    todo
}

fn section(ui: &Ui, left: f32, y: f32, text: &str, t: &Theme) {
    put(ui.painter(), pos2(left, y + 9.0), Align2::LEFT_CENTER, galley(ui, text, sans(13.0, 620), t.text));
}

/// A small card with an icon at its left.
fn frame(ui: &Ui, r: Rect, icon: &'static str, color: Color32, t: &Theme) {
    let p = ui.painter();
    p.rect(r, cr(13.0), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let b = Rect::from_min_size(r.min + vec2(10.0, if r.height() > 60.0 { 12.0 } else { (r.height() - 28.0) / 2.0 }), vec2(28.0, 28.0));
    p.rect_filled(b, cr(9.0), t.bg2);
    icons::paint(p, icon, b.center(), 14.5, color);
}

#[allow(clippy::too_many_arguments)]
fn fact(ui: &Ui, left: f32, y: f32, w: f32, icon: &'static str, name: &str, text: &str, t: &Theme) -> Rect {
    let g = widgets::galley_lh(ui, text, sans(13.5, 520), t.text, w - 48.0 - 14.0, 19.0, usize::MAX);
    let r = Rect::from_min_size(pos2(left, y), vec2(w, 27.0 + g.size().y + 10.0));
    frame(ui, r, icon, t.text2, t);
    put(ui.painter(), pos2(left + 48.0, y + 18.0), Align2::LEFT_CENTER, galley(ui, name, sans(11.5, 480), t.muted));
    ui.painter().galley(pos2(left + 48.0, y + 27.0), g, t.text);
    r
}

#[allow(clippy::too_many_arguments)]
fn problem(ui: &Ui, left: f32, y: f32, w: f32, error: bool, msg: &str, fix: Option<&str>, t: &Theme) -> f32 {
    let (fg, bg, icon) = if error { (t.bad, t.bad_bg, icons::CIRCLE_X) } else { (t.warn, t.warn_bg, icons::TRIANGLE_ALERT) };
    let text = |s: &str, c: Color32, weight: u16| widgets::galley_lh(ui, &plain(s), sans(13.0, weight), c, w - 42.0 - 14.0, 18.5, usize::MAX);
    let (m, f) = (text(msg, t.text, 560), fix.map(|f| text(f, t.text2, 440)));
    let h = 12.0 + m.size().y + f.as_ref().map_or(0.0, |g| 5.0 + g.size().y) + 12.0;
    let r = Rect::from_min_size(pos2(left, y), vec2(w, h));
    let p = ui.painter();
    p.rect_filled(r, cr(13.0), bg);
    icons::paint(p, icon, pos2(left + 22.0, y + 21.0), 15.0, fg);
    let mut at = y + 12.0;
    for g in [Some(m), f].into_iter().flatten() {
        let gh = g.size().y;
        p.galley(pos2(left + 42.0, at), g, t.text);
        at += gh + 5.0;
    }
    r.bottom()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_eval::catalog::{self, Item};

    fn made(name: &str, size: &str) -> Solid {
        let e = catalog::named(name).unwrap();
        let it = Item::sized(e, size).unwrap();
        let (b, c) = crate::real::bought(&it.design(), &e.look()).expect("it builds");
        solid(b, c, 0.0)
    }

    fn measure(s: &Solid, picks: &[Pick]) -> Measurement {
        measure_bought(&s.build.parts[0], &s.curves, &s.tris, picks)
    }

    #[test]
    fn a_bearing_measures_as_its_sheet_says() {
        let s = made("ball_bearing", "608");
        let circles: Vec<(u32, &Curve)> = s.curves.iter().enumerate().filter(|(_, c)| c.circle.is_some()).map(|(i, c)| (i as u32, c)).collect();
        assert!(circles.iter().all(|c| c.1.closed), "its circles are whole");
        // The outer ring's two sides are 7 mm apart, whatever is picked of them.
        let flats: Vec<u32> = s.build.parts[0].faces.iter().enumerate().filter(|(_, f)| f.plane.is_some_and(|(c, _)| (c.z - s.build.parts[0].lo.z).abs() < 1e-3 || (c.z - s.build.parts[0].hi.z).abs() < 1e-3)).map(|(i, _)| i as u32).collect();
        let z = |f: u32| s.build.parts[0].faces[f as usize].plane.unwrap().0.z;
        let far = *flats.iter().find(|f| (z(**f) - z(flats[0])).abs() > 1.0).unwrap();
        let m = measure(&s, &[Pick::Face(flats[0]), Pick::Face(far)]);
        assert_eq!(m.headline(0).unwrap(), ("Normal distance", "7".into(), "mm".into()));
        let bore = circles.iter().filter_map(|(i, c)| Some((*i, c.circle?.2))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        let (what, d, _) = measure(&s, &[Pick::Edge(bore.0)]).headline(0).unwrap();
        assert_eq!(what, "Diameter");
        assert!(!s.build.parts[0].reference, "drawn solid");
        assert!(d.parse::<f32>().unwrap() >= 8.0, "{d}");
        let i = s.build.parts[0].faces.iter().position(|f| f.radius.is_some_and(|r| (r - 4.0).abs() < 1e-6)).unwrap();
        assert_eq!(measure(&s, &[Pick::Face(i as u32)]).headline(0).unwrap().1, "8");
    }

    #[test]
    fn rounds_on_one_axis_measure_the_wall_between() {
        let s = made("ball_bearing", "608");
        let f = &s.build.parts[0].faces;
        let by = |a: f64| f.iter().position(|f| f.radius.is_some_and(|r| (r - a).abs() < 1e-6)).unwrap() as u32;
        let (what, d, _) = measure(&s, &[Pick::Face(by(4.0)), Pick::Face(by(11.0))]).headline(0).unwrap();
        assert_eq!((what, d.as_str()), ("Normal distance", "7"), "not 0, the distance of their axes");
    }

    #[test]
    fn a_nut_measures_across_its_flats_by_edges() {
        let s = made("hex_nut", "M5");
        // The six upright edges: neighbours are a side apart, opposite ones the corners.
        let up: Vec<(u32, Vec3)> = s.curves.iter().enumerate().filter(|(_, c)| c.line.is_some_and(|d| d.z.abs() > 0.99)).map(|(i, c)| (i as u32, c.points[0][0])).collect();
        assert_eq!(up.len(), 6);
        let reach = up.iter().map(|b| (measure(&s, &[Pick::Edge(up[0].0), Pick::Edge(b.0)]).pair.and_then(|p| p.gap)).unwrap_or(0.0)).fold(0.0, f32::max);
        assert!((reach - 8.0 / 30f32.to_radians().cos()).abs() < 0.01, "{reach} across the corners of 8 mm flats");
        // And an upright edge is square to the face it stands on.
        let base = s.build.parts[0].faces.iter().position(|f| f.plane.is_some_and(|(_, n)| n.z.abs() > 0.99)).unwrap();
        let a = measure(&s, &[Pick::Edge(up[0].0), Pick::Face(base as u32)]).pair.unwrap().angle.unwrap();
        assert!((a - 90.0).abs() < 0.01, "{a}");
    }

    #[test]
    fn the_pointer_finds_what_is_in_sight() {
        let s = made("ball_bearing", "608");
        let view = Rect::from_min_size(pos2(50.0, 20.0), vec2(600.0, 500.0));
        let cam = s.view.cam;
        for (i, c) in s.curves.iter().enumerate() {
            for [a, _] in c.points.iter().step_by(7) {
                let at = cam.project(*a, view.size()).unwrap() + view.min.to_vec2();
                let hidden = {
                    let (o, d) = cam.ray(at - view.min.to_vec2(), view.size());
                    pick(std::slice::from_ref(&s.tris), &[], &[], |_| true, |_| false, None, o, d).is_some_and(|h| h.2 < o.distance(*a) - 1.0)
                };
                let got = under(&cam, view, at, &s);
                if hidden {
                    assert_ne!(got, Some(Pick::Edge(i as u32)), "an edge behind the part");
                } else {
                    assert!(matches!(got, Some(Pick::Edge(_))), "{got:?} on edge {i}");
                }
            }
        }
        assert_eq!(under(&cam, view, view.min + vec2(3.0, 3.0), &s), None, "past the part there is nothing");
    }

    #[test]
    fn sizes_are_named_in_full() {
        assert_eq!(label("head d"), "Head diameter");
        assert_eq!(label("static load n"), "Static load");
        assert_eq!(value("outside", 22.0, 0), ("22".into(), "mm"));
        assert_eq!(value("outside", 25.4, 3), ("1".into(), "in"));
        assert_eq!(value("load n", 3650.0, 3), ("3650".into(), "N"));
        assert_eq!(source("ISO 4762:2004 Table 1, https://www.iso.org/a.pdf"), (Some("https://www.iso.org/a.pdf"), "ISO 4762:2004 Table 1".into()));
    }
}
