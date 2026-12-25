//! A part's drawing on the screen: the sheets it is exported as, in the app's own colours, small
//! in the part's window or opened up to look at closely.

use std::sync::{Arc, mpsc};

use egui::{Align2, Color32, Context, CursorIcon, Id, Order, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use ploceus_drawing::{Anchor, Doc, Item, Pen, arrow_pts, pen_style};

use super::files;
use crate::icons;
use crate::real::Build;
use crate::theme::{Theme, mix, sans};
use crate::widgets::{self, IconBtn, ease, galley, galley_elide, put};

/// A sheet is shown without its blank edge: its frame is this far in, mm, less half its line.
const TRIM: f32 = 9.7;
/// How near a click goes, of the whole sheet.
const NEAR: f32 = 3.0;
/// As near as one can go.
const NEAREST: f32 = 14.0;

/// A drawing, once it is made.
pub struct Sheets {
    rx: Option<mpsc::Receiver<Vec<Doc>>>,
    pub docs: Vec<Doc>,
    pub since: f64,
    pub page: usize,
}

impl Sheets {
    pub fn start(ctx: &Context, b: &Arc<Build>, name: &str, parts: &[&'static str]) -> Sheets {
        let (tx, rx) = mpsc::channel();
        let (c, b, name, parts) = (ctx.clone(), b.clone(), name.to_string(), parts.to_vec());
        let _ = std::thread::Builder::new().name("ploceus-drawing".into()).spawn(move || {
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| files::drawing(&b, &name, &parts))).unwrap_or_default();
            let _ = tx.send(made);
            c.request_repaint();
        });
        Sheets { rx: Some(rx), docs: vec![], since: ctx.input(|i| i.time), page: 0 }
    }

    pub fn poll(&mut self, now: f64) {
        match self.rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(docs)) => (self.rx, self.docs, self.since) = (None, docs, now),
            Some(Err(mpsc::TryRecvError::Disconnected)) => self.rx = None,
            _ => {}
        }
    }

    pub fn working(&self) -> bool {
        self.rx.is_some()
    }

    /// There is no drawing of it.
    pub fn none(&self) -> bool {
        self.rx.is_none() && self.docs.is_empty()
    }

    pub fn doc(&self) -> Option<&Doc> {
        self.docs.get(self.page.min(self.docs.len().max(1) - 1))
    }
}

/// How round the frame's corners are here, mm; on paper they are square.
const ROUND: f64 = 6.0;

/// A line of the frame's, with the corners it turns at the frame's own corners rounded.
fn rounded(doc: &Doc, pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let own = |q: &(f64, f64)| [(q.0, doc.w), (q.1, doc.h)].iter().all(|(v, most)| (v - 10.0).abs() < 0.01 || (v - (most - 10.0)).abs() < 0.01);
    let n = pts.len();
    let closed = n > 3 && pts[0] == pts[n - 1];
    let mut out: Vec<(f64, f64)> = vec![];
    for (i, &q) in pts.iter().enumerate() {
        let end = i == 0 || i + 1 == n;
        if !own(&q) || end && !closed {
            out.push(q);
            continue;
        }
        let toward = |to: (f64, f64)| {
            let (x, y) = (to.0 - q.0, to.1 - q.1);
            let l = x.hypot(y).max(1e-9);
            let k = ROUND.min(l / 2.0) / l;
            (q.0 + x * k, q.1 + y * k)
        };
        let a = toward(if i == 0 { pts[n - 2] } else { pts[i - 1] });
        let b = toward(if end { pts[1] } else { pts[i + 1] });
        let o = (a.0 + b.0 - q.0, a.1 + b.1 - q.1);
        // (A closed line starts and ends where its first corner's round does.)
        if i == 0 {
            out.push(b);
            continue;
        }
        for k in 0..=12 {
            let (s, c) = (k as f64 / 12.0 * std::f64::consts::FRAC_PI_2).sin_cos();
            out.push((o.0 + (a.0 - o.0) * c + (b.0 - o.0) * s, o.1 + (a.1 - o.1) * c + (b.1 - o.1) * s));
        }
    }
    out
}

/// How wide a sheet is for its height, as shown.
pub fn aspect() -> f32 {
    (297.0 - 2.0 * TRIM) / (210.0 - 2.0 * TRIM)
}

/// Where the paper's corner is, and the points to a millimetre of it.
#[derive(Clone, Copy)]
struct At {
    min: Pos2,
    k: f32,
}

impl At {
    /// The sheet's frame.
    fn frame(self, doc: &Doc) -> Rect {
        Rect::from_min_max(self.min + vec2(10.0, 10.0) * self.k, self.min + vec2(doc.w as f32 - 10.0, doc.h as f32 - 10.0) * self.k)
    }
}

fn fit(doc: &Doc, r: Rect) -> At {
    let (w, h) = (doc.w as f32, doc.h as f32);
    let k = (r.width() / (w - 2.0 * TRIM)).min(r.height() / (h - 2.0 * TRIM));
    At { min: r.center() - vec2(w, h) * k / 2.0, k }
}

fn paint(p: &Painter, doc: &Doc, at: At, ink: Color32, paper: Color32) {
    let to = |q: &(f64, f64)| at.min + vec2(q.0 as f32, q.1 as f32) * at.k;
    let sight = p.clip_rect().expand(4.0);
    for it in &doc.items {
        let Item::Line { pts, pen } = it else { continue };
        let pts: Vec<Pos2> = if *pen == Pen::Frame { rounded(doc, pts).iter().map(to).collect() } else { pts.iter().map(to).collect() };
        if !sight.intersects(Rect::from_points(&pts)) {
            continue;
        }
        let (w, dash) = pen_style(*pen);
        let w = w as f32 * at.k;
        // (Never thinner than it can be seen: fainter instead.)
        let stroke = Stroke::new(w.max(0.75), ink.gamma_multiply((w / 0.75).clamp(0.55, 1.0)));
        if dash.is_empty() {
            p.add(Shape::line(pts, stroke));
        } else {
            let runs: Vec<f32> = dash.split_whitespace().filter_map(|x| x.parse::<f32>().ok()).map(|x| x * at.k).collect();
            let every = |from: usize| runs.iter().skip(from).step_by(2).copied().collect::<Vec<f32>>();
            p.extend(Shape::dashed_line_with_offset(&pts, stroke, &every(0), &every(1), 0.0));
        }
    }
    for it in &doc.items {
        let pts = match it {
            Item::Arrow { tip, dir } => arrow_pts(*tip, *dir),
            Item::Fill { pts } => *pts,
            _ => continue,
        };
        p.add(Shape::convex_polygon(pts.iter().map(to).collect(), ink, Stroke::NONE));
    }
    for it in &doc.items {
        let Item::Text { x, y, s, size, anchor, vertical, bold, .. } = it else { continue };
        // (Laid out in half points, so that going closer does not fill the fonts' picture with sizes,
        // and drawn from there at the size it is: a line of small text would else run on.)
        let em = *size as f32 * at.k;
        let half = ((em * 2.0).round() / 2.0).max(2.0);
        let k = em / half;
        let o = to(&(*x, *y));
        let reach = em * (s.len() as f32 + 2.0);
        if !sight.intersects(Rect::from_center_size(o, Vec2::splat(2.0 * reach))) {
            continue;
        }
        let g = p.layout_no_wrap(s.clone(), sans(half, if *bold { 700 } else { 400 }), ink);
        let Some((row, first)) = g.rows.first().and_then(|r| Some((r, r.glyphs.first()?))) else { continue };
        let base = (row.pos.y + first.pos.y) * k;
        let long = g.size().x * k;
        let left = match anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => long / 2.0,
            Anchor::End => long,
        };
        // (Upright text reads upwards: its right is up the sheet.)
        let turn = |v: Vec2| if *vertical { vec2(v.y, -v.x) } else { v };
        let halo = 0.35 * at.k;
        let back = Rect::from_two_pos(o + turn(vec2(-left - halo, -0.74 * em - halo)), o + turn(vec2(long - left + halo, 0.06 * em + halo)));
        p.rect_filled(back, 0.0, paper);
        let from = o + turn(vec2(-left, -base));
        let mut text = egui::epaint::TextShape::new(Pos2::ZERO, g, ink);
        text.angle = if *vertical { -std::f32::consts::FRAC_PI_2 } else { 0.0 };
        text.transform(egui::emath::TSTransform::new(from.to_vec2(), k));
        p.add(text);
    }
}

/// The colours a sheet is shown in: the app's, on what pictures are on.
fn colors(t: &Theme) -> (Color32, Color32) {
    (t.text, t.tile)
}

/// How tall the buttons over a sheet are, and how far in from its frame.
const OVER: f32 = 32.0;
const IN: f32 = 10.0;

/// A button over a sheet: a little stronger than what it is on while the pointer is there.
fn over_button(icon: &'static str, t: &Theme) -> IconBtn {
    IconBtn::new(icon).size(OVER).color(t.text).hover_bg(mix(t.bg3, 0.9, t.text))
}

/// Which sheet of several, over the sheet.
fn sheet_pager(ui: &mut Ui, corner: Pos2, s: &mut Sheets, t: &Theme) {
    if let Some(k) = pager(ui, corner, s.page, s.docs.len(), OVER, t.bg3, ("Previous sheet", "Next sheet"), t) {
        s.page = k;
    }
}

/// Which one of `n` it is, and the buttons to the others, in a pill `h` high with its top right
/// corner at `corner`. The one to go to, when one is pressed.
#[allow(clippy::too_many_arguments)]
pub fn pager(ui: &mut Ui, corner: Pos2, k: usize, n: usize, h: f32, fill: egui::Color32, tips: (&str, &str), t: &Theme) -> Option<usize> {
    if n < 2 {
        return None;
    }
    // (As wide on every one, so that a button stays under the pointer.)
    let room = widgets::text_width(ui, &format!("{n} / {n}"), sans(12.5, 560)).ceil();
    let r = Rect::from_min_size(corner - vec2(room + 2.0 * h, 0.0), vec2(room + 2.0 * h, h));
    // (A click beside a button, or on one that is off, is not one on what is under it.)
    ui.interact(r, ui.scope_id().with("pager"), Sense::click_and_drag());
    ui.painter().rect_filled(r, h / 2.0, fill);
    let y = r.center().y;
    let button = |icon| IconBtn::new(icon).size(h).color(t.text).hover_bg(mix(fill, 0.9, t.text)).icon_size(16.0);
    let mut to = None;
    if button(icons::CHEVRON_LEFT).enabled(k > 0).show(ui, pos2(r.left() + h / 2.0, y), "pager-back").on_hover_text(tips.0).clicked() {
        to = Some(k - 1);
    }
    if button(icons::CHEVRON_RIGHT).enabled(k + 1 < n).show(ui, pos2(r.right() - h / 2.0, y), "pager-next").on_hover_text(tips.1).clicked() {
        to = Some(k + 1);
    }
    put(ui.painter(), r.center(), Align2::CENTER_CENTER, galley(ui, format!("{} / {n}", k + 1), sans(12.5, 560), t.text));
    to
}

/// The drawing in `r` of the part's window. True when it is to be opened up.
pub fn small(ui: &mut Ui, r: Rect, s: &mut Sheets, t: &Theme) -> bool {
    let (ink, _) = colors(t);
    // (On the window itself.)
    let paper = t.bg1;
    if s.working() {
        // (Most are there before it would be seen.)
        if ui.input(|i| i.time) - s.since > 0.25 {
            widgets::spinner(ui, r.center(), 20.0, t.muted);
        }
        ui.ctx().request_repaint();
        return false;
    }
    let k = widgets::play(ui.ctx(), s.since, 0.0, 0.2, ease);
    let Some(doc) = s.doc() else { return false };
    let resp = ui.interact(r, ui.scope_id().with("sheet"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Open the drawing"));
    let mut p = ui.painter().clone();
    p.multiply_opacity(k);
    let at = fit(doc, r);
    paint(&p, doc, at, ink, paper);
    // Over the sheet's corner: opening it up, and its other sheets.
    let corner = at.frame(doc).right_top() + vec2(-IN, IN);
    let mut over = widgets::child(ui, r, "sheet-over");
    over.multiply_opacity(k);
    let c = corner + vec2(-OVER, OVER) / 2.0;
    over.painter().circle_filled(c, OVER / 2.0, t.bg3);
    let large = over_button(icons::MAXIMIZE_2, t).icon_size(15.0).show(&mut over, c, "sheet-large").on_hover_text("Open the drawing");
    sheet_pager(&mut over, corner - vec2(OVER + 6.0, 0.0), s, t);
    let open = resp.clicked() || large.clicked();
    open
}

/// The drawing opened up over everything.
pub struct Large {
    opened: f64,
    closing: Option<(f64, f32)>,
    /// How near, of the whole sheet; what a click is taking it to, and about what place, from the
    /// middle of the window; and what is in the middle, mm.
    near: f32,
    to: f32,
    about: Vec2,
    mid: Vec2,
}

impl Large {
    pub fn new() -> Large {
        Large { opened: f64::NAN, closing: None, near: 1.0, to: 1.0, about: Vec2::ZERO, mid: Vec2::ZERO }
    }

    /// Closer than all of it, or on the way there: a click goes back.
    fn is_near(&self) -> bool {
        self.to > 1.05
    }

    /// Straight to a place on it (screenshot scenes).
    pub fn go(&mut self, near: f32, mid: Vec2) {
        (self.near, self.to, self.mid) = (near, near, mid);
    }

    /// Draw it, growing out of `from`. False once it is gone.
    pub fn show(&mut self, ctx: &Context, s: &mut Sheets, name: &str, from: Rect, t: &Theme) -> bool {
        let now = ctx.input(|i| i.time);
        if self.opened.is_nan() {
            self.opened = now;
        }
        let k = match self.closing {
            Some((at, k)) => k * (1.0 - widgets::play(ctx, at, 0.0, 0.2, ease)),
            None => widgets::play(ctx, self.opened, 0.0, 0.3, ease),
        };
        if s.docs.is_empty() || self.closing.is_some() && k <= 0.0 {
            return false;
        }
        let screen = ctx.content_rect();
        let full = screen.shrink2(vec2(24.0, 24.0).min(screen.size() * 0.03));
        let rect = Rect::from_min_max(from.min.lerp(full.min, k), from.max.lerp(full.max, k));
        let (ink, paper) = colors(t);
        let mut close = false;
        egui::Area::new(Id::NULL.with("assembly-sheet")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (_, behind) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(screen, 0.0, t.scrim.gamma_multiply(k));
            let cover = ui.interact(rect, ui.scope_id().with("cover"), Sense::click());
            close |= behind.clicked() && !cover.contains_pointer();
            widgets::card(ui.painter(), rect, 16.0 + 8.0 * k, paper, Some(t.line2), &t.shadow_lg());
            const TOP: f32 = 56.0;
            let area = rect.with_min_y(rect.top() + TOP * k).shrink2(vec2(24.0, 0.0) * k).with_max_y(rect.bottom() - 24.0 * k);
            let resp = ui.interact(area, ui.scope_id().with("sheet"), Sense::click_and_drag());
            let mut corner = None;
            if let Some(doc) = s.doc() {
                self.look(ui, doc, area, &resp);
                let whole = fit(doc, area);
                let scale = whole.k * self.near;
                let at = At { min: area.center() - (vec2(doc.w as f32, doc.h as f32) / 2.0 + self.mid) * scale, k: scale };
                paint(&ui.painter().with_clip_rect(rect.shrink(1.0).with_min_y(area.top() - 1.0)), doc, at, ink, paper);
                // (In the corner of what is seen of it, once it is larger than there is room for.)
                corner = Some(at.frame(doc).intersect(area).right_top() + vec2(-IN, IN));
            }
            // ---- the top row
            let mut top = widgets::child(ui, rect, "top");
            top.multiply_opacity(((k - 0.5) * 2.0).clamp(0.0, 1.0));
            let ui = &mut top;
            let y = rect.top() + TOP / 2.0 + 1.0;
            let x = rect.right() - 32.0;
            if IconBtn::new(icons::X).icon_size(17.0).show(ui, pos2(x, y), "sheet-close").on_hover_text("Close").clicked() {
                close = true;
            }
            put(ui.painter(), pos2(rect.left() + 24.0, y), Align2::LEFT_CENTER, galley_elide(ui, name, sans(16.0, 650), t.text, x - 32.0 - rect.left() - 24.0));
            if let Some(c) = corner {
                sheet_pager(ui, c, s, t);
            }
        });
        close |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if close && self.closing.is_none() {
            self.closing = Some((now, k));
            ctx.request_repaint();
        }
        true
    }

    /// Go closer and move about: a click closer to where it is, and the next back to all of it; the
    /// wheel or a pinch, towards the pointer; a drag.
    fn look(&mut self, ui: &Ui, doc: &Doc, area: Rect, resp: &egui::Response) {
        let base = fit(doc, area).k;
        let toward = |me: &mut Large, near: f32, at: Vec2| {
            let near = near.clamp(1.0, NEAREST);
            me.mid += at / base * (1.0 / me.near - 1.0 / near);
            me.near = near;
        };
        let at = resp.hover_pos().map_or(Vec2::ZERO, |p| p - area.center());
        if resp.hovered() {
            let touch = ui.input(crate::viewer::two_fingers);
            let by = touch.map_or_else(|| ui.input(|i| (crate::viewer::wheel_y(i) * 0.003).exp() * i.zoom_delta()), |x| x.1);
            if by != 1.0 && by.is_finite() && by > 0.0 {
                let near = self.near * by;
                toward(self, near, at);
                self.to = self.near;
            }
            if let Some((d, _)) = touch {
                self.mid -= d / (base * self.near);
            }
        }
        if resp.dragged() {
            self.mid -= resp.drag_delta() / (base * self.near);
        }
        if resp.clicked() {
            self.about = resp.interact_pointer_pos().map_or(at, |p| p - area.center());
            self.to = if self.is_near() { 1.0 } else { NEAR };
        }
        if (self.to / self.near - 1.0).abs() > 0.002 {
            let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
            let near = self.near * (self.to / self.near).powf(1.0 - 0.8f32.powf(dt * 60.0));
            toward(self, near, self.about);
            ui.ctx().request_repaint();
        } else {
            self.near = self.to;
        }
        // The sheet stays over the middle of the window, and in the middle of it when all of it shows.
        let (half, room) = (vec2(doc.w as f32, doc.h as f32) / 2.0, area.size() / (2.0 * base * self.near));
        let most = (half - vec2(TRIM, TRIM) - room).max(Vec2::ZERO);
        self.mid = self.mid.clamp(-most, most);
        if resp.dragged() && self.is_near() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(if self.is_near() { CursorIcon::ZoomOut } else { CursorIcon::ZoomIn });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_is_round_at_its_corners_and_nothing_else_is() {
        let doc = Doc { w: 297.0, h: 210.0, items: vec![], scale: String::new() };
        let frame = [(10.0, 10.0), (287.0, 10.0), (287.0, 200.0), (10.0, 200.0), (10.0, 10.0)];
        let r = rounded(&doc, &frame);
        assert_eq!(r.first().map(|p| (p.0 as f32, p.1 as f32)), r.last().map(|p| (p.0 as f32, p.1 as f32)), "it closes");
        let nearest = |c: (f64, f64)| r.iter().map(|p| (p.0 - c.0).hypot(p.1 - c.1)).fold(f64::MAX, f64::min);
        for c in &frame[..4] {
            assert!((nearest(*c) - ROUND * (2f64.sqrt() - 1.0)).abs() < 0.01, "{c:?}: {}", nearest(*c));
        }
        assert!(r.iter().all(|p| (10.0..=287.0).contains(&p.0) && (10.0..=200.0).contains(&p.1)));
        let title = [(117.0, 172.0), (287.0, 172.0)];
        assert_eq!(rounded(&doc, &title), title);
    }
    #[test]
    fn a_click_goes_closer_to_where_it_is_and_the_next_goes_back() {
        let doc = Doc { w: 297.0, h: 210.0, items: vec![], scale: String::new() };
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1386.0, 953.0));
        let (ctx, mut large, mut time) = (Context::default(), Large::new(), 0.0);
        let at = pos2(500.0, 400.0);
        let mut frame = |large: &mut Large, down: Option<bool>| {
            time += 1.0 / 60.0;
            let mut events = vec![egui::Event::PointerMoved(at)];
            events.extend(down.map(|pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }));
            let mut out = ctx.run_ui(egui::RawInput { time: Some(time), screen_rect: Some(area), events, ..Default::default() }, |ui| {
                let resp = ui.interact(area, Id::NULL.with("sheet"), Sense::click_and_drag());
                large.look(ui, &doc, area, &resp);
            });
            out.textures_delta.clear();
            out.platform_output.cursor_icon
        };
        // What is under the pointer, mm from the middle of the sheet.
        let under = |l: &Large| l.mid + (at - area.center()) / (fit(&doc, area).k * l.near);
        let mut click = |l: &mut Large| {
            frame(l, None);
            let before = frame(l, None);
            frame(l, Some(true));
            frame(l, Some(false));
            for _ in 0..90 {
                frame(l, None);
            }
            (before, frame(l, None))
        };
        let was = under(&large);
        assert_eq!(click(&mut large), (CursorIcon::ZoomIn, CursorIcon::ZoomOut));
        assert_eq!(large.near, NEAR);
        assert!((under(&large) - was).length() < 0.5, "{:?} was {was:?}", under(&large));
        assert_eq!(click(&mut large), (CursorIcon::ZoomOut, CursorIcon::ZoomIn));
        assert_eq!((large.near, large.mid), (1.0, Vec2::ZERO));
    }
}
