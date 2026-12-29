//! The color of a part, picked on a card under the swatch at the top of its own: one of those that
//! what it is made of comes in, or any other. The model has it at once, and it is one step to undo.

use egui::{Align2, Color32, ColorImage, CornerRadius, CursorIcon, Id, Key, Order, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2};
use ploceus_eval::material::{Class, Made};
use ploceus_lang::filament;

use super::dropper::Dropper;
use super::{Hand, Stage, numbers, pretty};
use crate::american::american;
use crate::icons;
use crate::models::DEFAULT_COLOR;
use crate::real::{Doc, Part};
use crate::theme::{alpha, hex, mono, sans};
use crate::widgets::{self, cr, galley, galley_elide, put};

/// In the order of the rainbow, and then what has no color to speak of. (Woods go from light to dark.)
type Set = &'static [(&'static str, u32)];

const FILAMENT: Set = &[
    ("signal red", 0xc62028), ("terracotta", 0xbf6440), ("orange", 0xf06a1d), ("gold", 0xc8a23c), ("sunflower yellow", 0xf5c117), ("lime green", 0x7bc143), ("forest green", 0x2f6a3a), ("mint green", 0x93d6b8),
    ("teal", 0x1d8a8a), ("sky blue", 0x79b6e4), ("royal blue", 0x2446a4), ("navy blue", 0x1e2a52), ("lavender", 0xb5a3d8), ("purple", 0x6a3d9f), ("magenta", 0xc3207b), ("pink", 0xef8db2),
    ("signal white", 0xf1f1ec), ("ivory white", 0xece3cc), ("natural", 0xe4dfcf), ("silver", 0xaeb2b6), ("space grey", 0x5a5e64), ("charcoal grey", 0x3b3d40), ("jet black", 0x161617), ("chocolate brown", 0x563827),
];
const PLASTIC: Set = &[
    ("Red", 0xc3272b), ("Orange", 0xe8762c), ("Yellow", 0xf0c419), ("Green", 0x2f8f4e), ("Dark green", 0x23573a), ("Teal", 0x1f8d8d), ("Light blue", 0x6fb1e0), ("Blue", 0x245fb0),
    ("Purple", 0x69429b), ("Brown", 0x64432e), ("Natural", 0xe6e2d5), ("Clear", 0xdbe6ea), ("White", 0xf4f4f1), ("Gray", 0x8a8f98), ("Dark gray", 0x45484d), ("Black", 0x18181a),
];
const ANODIZED: Set = &[
    ("Red", 0xb0222d), ("Orange", 0xd9682b), ("Bronze", 0x6d5138), ("Champagne", 0xd3bf9c), ("Gold", 0xc79f45), ("Green", 0x3d7c4b), ("Teal", 0x2a8583), ("Light blue", 0x5d9fc9),
    ("Blue", 0x2b5dae), ("Purple", 0x5d3f97), ("Pink", 0xc9557f), ("Clear", 0xc9ccd1), ("Bead blasted", 0xb4b7bb), ("Titanium gray", 0x7d8087), ("Dark gray", 0x4c4f55), ("Black", 0x1d1e21),
];
const METAL: Set = &[
    ("Red paint", 0xb5252b), ("Copper", 0xb8714a), ("Orange paint", 0xe06a25), ("Bronze", 0x8a6a3b), ("Brass", 0xc7a354), ("Yellow paint", 0xecbb1f), ("Green paint", 0x2d6b45), ("Blue paint", 0x24549a),
    ("White paint", 0xf0f0ec), ("Polished", 0xd3d6da), ("Zinc plated", 0xbcc3cb), ("Brushed", 0xb3b7bc), ("Bare", 0x8f949b), ("Gray paint", 0x6f747b), ("Black oxide", 0x2a2b2e), ("Black paint", 0x1b1c1e),
];
const WOOD: Set = &[
    ("Birch", 0xe6cfa6), ("Maple", 0xdfc08e), ("Pine", 0xd9b377), ("Bamboo", 0xd2b06c), ("Beech", 0xcf9f6e), ("Oak", 0xb98d55), ("MDF", 0xb08d68), ("Cherry", 0xa3623b),
    ("Teak", 0x996c3c), ("Mahogany", 0x7b3d28), ("Walnut", 0x5e412d), ("Ebony", 0x2c2421), ("Green paint", 0x3d5b48), ("White paint", 0xf2f0ea), ("Gray paint", 0x7c8084), ("Black paint", 0x1f1f20),
];
const RUBBER: Set = &[("Red", 0xb02a2c), ("Natural", 0xd8c39a), ("Blue", 0x2e5f9e), ("White", 0xeeeeea), ("Clear", 0xdde3e2), ("Gray", 0x85898f), ("Dark gray", 0x3e4044), ("Black", 0x1c1c1e)];
const COMPOSITE: Set = &[("Red", 0x9c2529), ("Tan laminate", 0xb18a55), ("Aramid", 0xd6b645), ("Glass fiber", 0xc6cfae), ("Green laminate", 0x7f9a4d), ("White", 0xefefeb), ("Dark weave", 0x34373b), ("Carbon", 0x222427)];
const CERAMIC: Set = &[("Terracotta", 0xb9623f), ("Ivory", 0xece3cc), ("Celadon", 0x9db99f), ("Green glass", 0x9cc3ac), ("Clear glass", 0xd5e5e6), ("White", 0xf5f4f0), ("Gray", 0x9a9c9e), ("Black", 0x222224)];

/// What a part of this comes in, and what that is called.
fn comes_in(p: &Part) -> (&'static str, Set) {
    let Some(of) = &p.of else { return ("Filament colors", FILAMENT) };
    match (p.made.unwrap_or(of.made), of.row.class) {
        (Made::Printed, _) => ("Filament colors", FILAMENT),
        (_, Class::Plastic) => ("Plastic colors", PLASTIC),
        (_, Class::Aluminium) => ("Anodized colors", ANODIZED),
        (_, Class::Steel | Class::Stainless | Class::Metal) => ("Finishes and paint", METAL),
        (_, Class::Wood) => ("Woods and paint", WOOD),
        (_, Class::Composite) => ("Composites", COMPOSITE),
        (_, Class::Rubber) => ("Rubber colors", RUBBER),
        (_, Class::Ceramic) => ("Glass and glazes", CERAMIC),
    }
}

/// How the design says a color: by the name filament is sold under, where it is one of those.
fn said(c: Color32) -> String {
    let h = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    filament::name_of(&h).map_or(h, str::to_string)
}

/// `e8823a`, `#E8823A`, or `e83` for `ee8833`.
fn read(text: &str) -> Option<Color32> {
    let t: String = text.trim().trim_start_matches('#').to_string();
    let t = if t.len() == 3 { t.chars().flat_map(|c| [c, c]).collect() } else { t };
    (t.len() == 6 && t.is_ascii()).then(|| u32::from_str_radix(&t, 16).ok().map(hex)).flatten()
}

type Hsv = [f32; 3];

fn hsv(c: Color32) -> Hsv {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| v as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d == 0.0 {
        0.0
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, if hi == 0.0 { 0.0 } else { d / hi }, hi]
}

fn rgb([h, s, v]: Hsv) -> Color32 {
    let of = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    Color32::from_rgb(of(5.0), of(3.0), of(1.0))
}

pub(super) struct Paint {
    part: &'static str,
    /// The swatch it is for.
    at: Rect,
    since: f64,
    /// The design as it was, and the one that was built then.
    text: String,
    before: Option<std::sync::Arc<crate::real::Build>>,
    title: &'static str,
    set: Set,
    now: Hsv,
    /// It has one of its own.
    own: bool,
    typed: String,
    /// The square of its hue, and the hue that is.
    square: Option<(TextureHandle, f32)>,
    strip: Option<TextureHandle>,
    /// It is being picked from the screen.
    dropper: Option<Dropper>,
}

const WIDE: f32 = 264.0;
const PAD: f32 = 14.0;
const DOT: f32 = 22.0;
const COLS: usize = 8;
const SQUARE: f32 = 118.0;

impl Paint {
    fn color(&self) -> Color32 {
        if self.own { rgb(self.now) } else { DEFAULT_COLOR }
    }
}

impl Hand {
    /// Pick a color for a part, from its swatch at `at`; or, where that is up, be done with it.
    pub fn paints(&mut self, doc: &mut Doc, p: &Part, at: Rect, now: f64) {
        if self.paint.is_some() {
            self.painted(doc, now);
            return;
        }
        self.put_away(doc, now);
        if self.land.is_some() {
            return;
        }
        let (title, set) = comes_in(p);
        let c = p.color.unwrap_or(DEFAULT_COLOR);
        self.note = None;
        self.paint = Some(Paint { part: p.name, at, since: now, text: doc.text.clone(), before: crate::real::get(doc.kind()), title, set, now: hsv(c), own: p.color.is_some(), typed: code(c), square: None, strip: None, dropper: None });
    }

    /// The color that is being picked, for the swatch it is for.
    pub fn painting(&self, part: &str) -> Option<Color32> {
        self.paint.as_ref().filter(|p| p.part == part).map(Paint::color)
    }

    /// It is the one that was wanted.
    pub(super) fn painted(&mut self, doc: &mut Doc, now: f64) {
        let Some(p) = self.paint.take() else { return };
        if doc.text == p.text {
            doc.drop_held(now);
            return;
        }
        self.before = p.before;
        let said = format!("{}: color changed", pretty(p.part));
        self.landed(&said, Some(p.part), None, None, doc, now);
    }

    pub(super) fn paint_card(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc) {
        let ctx = ui.ctx().clone();
        let Some(mut p) = self.paint.take() else { return };
        // (Its part was left.)
        if s.at.part != Some(p.part) {
            self.paint = Some(p);
            self.painted(doc, s.now);
            return;
        }
        let rows = p.set.len().div_ceil(COLS) as f32;
        let gap = (WIDE - 2.0 * PAD - COLS as f32 * DOT) / (COLS - 1) as f32;
        let tall = PAD + 24.0 + rows * (DOT + gap) + 6.0 + SQUARE + 12.0 + 12.0 + 14.0 + 30.0 + PAD;
        // Under its swatch, or beside it where there is not the room.
        let under = p.at.bottom() + 10.0 + tall <= s.ws.bottom() - 8.0;
        let min = if under { pos2(p.at.left(), p.at.bottom() + 10.0) } else { pos2(p.at.right() + 14.0, (s.ws.bottom() - 8.0 - tall).min(p.at.top()).max(s.ws.top() + 8.0)) };
        let r = Rect::from_min_size(min, vec2(WIDE, tall));
        let k = widgets::play(&ctx, p.since, 0.0, 0.18, widgets::ease);
        let was = (p.own, p.color());
        let dropping = p.dropper.is_some();
        if let Some(got) = p.dropper.as_mut().and_then(|d| d.show(ui)) {
            p.dropper = None;
            if let Some(c) = got {
                p.pick(c);
            }
        }
        let area = egui::Area::new(Id::NULL.with("hand-paint")).order(Order::Foreground).fixed_pos(r.min).constrain(false);
        area.show(&ctx, |ui| {
            ui.multiply_opacity(k);
            widgets::scaled(ui, if under { r.left_top() } else { r.left_center() }, 0.96 + 0.04 * k, |ui| p.card(ui, s, r, gap));
        });
        if (p.own, p.color()) != was {
            let to = p.own.then(|| format!("\"{}\"", said(p.color())));
            if let Some(text) = numbers::say(&p.text, p.part, "color", to.as_deref()) {
                doc.hold(text, s.now);
            }
            ctx.request_repaint();
        }
        if dropping {
            self.paint = Some(p);
            return;
        }
        let (esc, enter) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, Key::Escape), i.consume_key(egui::Modifiers::NONE, Key::Enter)));
        let beside = p.since < s.now && ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !r.contains(q) && !p.at.expand(3.0).contains(q)));
        self.paint = Some(p);
        if esc {
            self.paint = None;
            doc.drop_held(s.now);
        } else if enter || beside {
            self.painted(doc, s.now);
        }
    }
}

/// "E8823A".
fn code(c: Color32) -> String {
    format!("{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

impl Paint {
    fn pick(&mut self, c: Color32) {
        // (Of a gray the hue is not to be lost.)
        let [h, sat, v] = hsv(c);
        self.now = [if sat < 0.005 { self.now[0] } else { h }, sat, v];
        (self.own, self.typed) = (true, code(c));
    }

    fn card(&mut self, ui: &mut Ui, s: &Stage, r: Rect, gap: f32) {
        let (t, ctx) = (s.t, ui.ctx().clone());
        let id = Id::NULL.with("hand-paint-in");
        let _ = ui.interact(r, id, Sense::click_and_drag());
        widgets::card_blur(ui.painter(), r, 18.0, t.raised, Some(t.line), &t.shadow(), 14.0);
        let (x, w) = (r.left() + PAD, WIDE - 2.0 * PAD);
        let mut y = r.top() + PAD;
        // What it comes in; the name of the one it is, or that is pointed at.
        let mut name = self.set.iter().find(|c| self.own && hex(c.1) == self.color()).map(|c| c.0);
        let head = y + 7.0;
        y += 24.0;
        for (i, (n, c)) in self.set.iter().enumerate() {
            let c = hex(*c);
            let at = pos2(x + DOT / 2.0 + (i % COLS) as f32 * (DOT + gap), y + DOT / 2.0 + (i / COLS) as f32 * (DOT + gap));
            let resp = ui.interact(Rect::from_center_size(at, vec2(DOT + gap, DOT + gap)), id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, american(n)));
            let on = widgets::anim(ui, id.with(("on", i)), self.own && self.color() == c, 0.16);
            let h = widgets::hover_css(ui, &resp);
            let p = ui.painter();
            if on > 0.0 {
                p.circle_stroke(at, DOT / 2.0 + 2.5 * on, Stroke::new(1.8 * on, t.text));
            }
            p.circle(at, DOT / 2.0 * (1.0 + 0.09 * h * (1.0 - on)) - 0.5 * on, c, Stroke::new(1.0, rim(t.dark)));
            if resp.hovered() {
                name = Some(n);
            }
            if resp.clicked() {
                self.pick(c);
            }
        }
        let title = put(ui.painter(), pos2(x, head), Align2::LEFT_CENTER, galley(ui, self.title, sans(12.5, 600), t.text));
        if let Some(n) = name {
            put(ui.painter(), pos2(x + w, head), Align2::RIGHT_CENTER, galley_elide(ui, &pretty(&american(n)), sans(12.0, 500), t.text2, x + w - title.right() - 10.0));
        }
        y += self.set.len().div_ceil(COLS) as f32 * (DOT + gap) + 6.0;

        // Any at all: how strong and how light it is, over its hue.
        let sq = Rect::from_min_size(pos2(x, y), vec2(w, SQUARE));
        if self.square.as_ref().is_none_or(|q| q.1 != self.now[0]) {
            const N: [usize; 2] = [48, 32];
            let px = (0..N[1]).flat_map(|j| (0..N[0]).map(move |i| (i, j))).map(|(i, j)| rgb([self.now[0], i as f32 / (N[0] - 1) as f32, 1.0 - j as f32 / (N[1] - 1) as f32])).collect();
            let img = ColorImage::new(N, px);
            match &mut self.square {
                Some(q) => {
                    q.0.set(img, TextureOptions::LINEAR);
                    q.1 = self.now[0];
                }
                None => self.square = Some((ctx.load_texture("paint-square", img, TextureOptions::LINEAR), self.now[0])),
            }
        }
        let strip = self.strip.get_or_insert_with(|| ctx.load_texture("paint-strip", ColorImage::new([128, 1], (0..128).map(|i| rgb([i as f32 / 127.0, 1.0, 1.0])).collect()), TextureOptions::LINEAR)).id();
        if let Some((q, _)) = &self.square {
            picture(ui, sq, cr(10.0), q.id(), t.dark);
        }
        let on_sq = drag(ui, sq, id.with("square"), "How strong and light");
        if let Some(at) = on_sq {
            self.now = [self.now[0], ((at.x - sq.left()) / sq.width()).clamp(0.0, 1.0), 1.0 - ((at.y - sq.top()) / sq.height()).clamp(0.0, 1.0)];
            (self.own, self.typed) = (true, code(rgb(self.now)));
        }
        y = sq.bottom() + 12.0;
        let st = Rect::from_min_size(pos2(x, y), vec2(w, 12.0));
        picture(ui, st, cr(6.0), strip, t.dark);
        if let Some(at) = drag(ui, st.expand2(vec2(0.0, 5.0)), id.with("strip"), "Hue") {
            self.now[0] = ((at.x - st.left()) / st.width()).clamp(0.0, 0.9999);
            // (A gray has none to see: it gets some.)
            if self.now[1] < 0.02 {
                self.now[1] = 0.7;
                self.now[2] = self.now[2].max(0.6);
            }
            (self.own, self.typed) = (true, code(rgb(self.now)));
        }
        let c = rgb(self.now);
        let knob = |at: Pos2, r: f32, c: Color32| {
            let p = ui.painter();
            p.circle_filled(at + vec2(0.0, 1.0), r + 1.5, Color32::from_black_alpha(60));
            p.circle(at, r, c, Stroke::new(2.5, Color32::WHITE));
        };
        knob(pos2(sq.left() + sq.width() * self.now[1], sq.top() + sq.height() * (1.0 - self.now[2])), 7.0, c);
        knob(pos2((st.left() + st.width() * self.now[0]).clamp(st.left() + 6.0, st.right() - 6.0), st.center().y), 8.0, rgb([self.now[0], 1.0, 1.0]));
        y = st.bottom() + 14.0;

        // As its code; and as it was without one.
        let f = Rect::from_min_size(pos2(x, y), vec2(118.0, 30.0));
        let fid = id.with("code");
        let has = ctx.memory(|m| m.has_focus(fid));
        let bad = has && read(&self.typed).is_none();
        ui.painter().rect(f, cr(9.0), t.surface, Stroke::new(if has { 1.5 } else { 1.0 }, if bad { t.bad } else if has { super::ORANGE } else { t.line }), StrokeKind::Inside);
        ui.painter().circle(pos2(f.left() + 15.0, f.center().y), 6.5, self.color(), Stroke::new(1.0, rim(t.dark)));
        let hash = put(ui.painter(), pos2(f.left() + 28.0, f.center().y), Align2::LEFT_CENTER, galley(ui, "#", mono(12.0, 500), t.muted));
        let edit = egui::TextEdit::singleline(&mut self.typed).id(fid).frame(egui::Frame::NONE).font(mono(12.0, 560)).text_color(t.text).char_limit(9).align(Align2::LEFT_CENTER).margin(egui::Margin::ZERO);
        let edit = ui.put(Rect::from_min_max(pos2(hash.right() + 2.0, f.top() + 1.0), pos2(f.right() - 6.0, f.bottom() - 1.0)), edit);
        // (All of it goes with the first that is typed.)
        if edit.gained_focus() && let Some(mut st) = egui::text_edit::TextEditState::load(&ctx, fid) {
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(self.typed.chars().count()))));
            st.store(&ctx, fid);
        }
        // (Three letters are a color once one is done: on the way to six they are not yet.)
        let done = ctx.input(|i| i.key_pressed(Key::Enter)) || edit.lost_focus();
        if edit.changed() || done && self.typed != code(self.color()) {
            self.typed = self.typed.trim_start_matches('#').to_string();
            if let Some(c) = read(&self.typed).filter(|_| done || self.typed.len() == 6) {
                let typed = self.typed.clone();
                self.pick(c);
                self.typed = typed;
            }
        } else if !has && self.typed != code(self.color()) {
            self.typed = code(self.color());
        }
        let c = pos2(f.right() + 22.0, f.center().y);
        if crate::model_view::figure::button_of(ui, t, c, id.with("dropper"), icons::PIPETTE, 16.0, true, "Pick from the screen", 30.0, 9.0) {
            self.dropper = Some(Dropper::new(&ctx));
        }
        if self.own {
            let resp = widgets::Pill::new("Default").ghost().height(30.0).show_at(ui, pos2(x + w + 4.0, f.center().y), Align2::RIGHT_CENTER);
            if resp.on_hover_text("Without a color of its own").clicked() {
                (self.own, self.now) = (false, hsv(DEFAULT_COLOR));
            }
        }
    }
}

/// The line round a color, for it not to be lost on what it is on.
fn rim(dark: bool) -> Color32 {
    if dark { Color32::from_white_alpha(38) } else { Color32::from_black_alpha(34) }
}

fn picture(ui: &Ui, r: Rect, round: CornerRadius, t: egui::TextureId, dark: bool) {
    let half = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().add(egui::epaint::RectShape::filled(r, round, Color32::WHITE).with_texture(t, half));
    ui.painter().rect_stroke(r, round, Stroke::new(1.0, rim(dark)), StrokeKind::Inside);
}

/// Where in it the pointer is, while that is down on it.
fn drag(ui: &mut Ui, r: Rect, id: Id, what: &str) -> Option<Pos2> {
    let resp = ui.interact(r, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::Crosshair);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, what));
    resp.is_pointer_button_down_on().then(|| resp.interact_pointer_pos()).flatten()
}

/// A part's color at the top of its card, `h` of the way pointed at (none: it cannot be changed).
pub(crate) fn swatch(ui: &Ui, r: Rect, c: Color32, h: Option<f32>, fade: f32) {
    let p = ui.painter();
    let dark = ui.visuals().dark_mode;
    let k = h.unwrap_or(0.0);
    let r = r.expand(1.0 * k);
    widgets::shadows(p, r, cr(12.0), &[egui::Shadow { offset: [0, 2], blur: 6, spread: 0, color: alpha(Color32::BLACK, (0.1 + 0.08 * k) * fade) }]);
    p.rect(r, cr(12.0), alpha(c, fade), Stroke::new(1.0, alpha(rim(dark), fade)), StrokeKind::Inside);
    if h.is_some() {
        // (Dark on what is light.)
        let light = c.r() as f32 * 0.3 + c.g() as f32 * 0.59 + c.b() as f32 * 0.11 > 150.0;
        let ink = if light { Color32::from_rgb(0x16, 0x17, 0x18) } else { Color32::WHITE };
        icons::paint(p, icons::PIPETTE, r.max - vec2(11.0, 11.0), 13.0 + 1.5 * k, alpha(ink, fade));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::real::sketch;

    #[test]
    fn a_color_goes_there_and_back() {
        for c in [0x000000, 0xffffff, 0xe8823a, 0x4a6fa1, 0x123456, 0xf5c117, 0x6a3d9f, 0x7bc143, 0x808080, 0xc3207b] {
            assert_eq!(rgb(hsv(hex(c))), hex(c), "{c:06x}");
            assert_eq!(read(&code(hex(c))), Some(hex(c)));
        }
        assert_eq!((read("#e83"), read("12"), read("ggg000")), (Some(hex(0xee8833)), None, None));
    }

    #[test]
    fn every_color_there_is_to_pick_is_what_the_part_gets() {
        for (n, c) in FILAMENT {
            assert_eq!(filament::lookup(n).map(|h| h.to_string()), Some(format!("#{c:06x}")), "{n}");
        }
        let src = "part a material PLA {\n  body = box(4, 3, h: 2)\n}\n";
        for c in [FILAMENT, PLASTIC, ANODIZED, METAL, WOOD, RUBBER, COMPOSITE, CERAMIC].concat() {
            let to = numbers::say(src, "a", "color", Some(&format!("\"{}\"", said(hex(c.1))))).unwrap();
            let b = sketch(&to, None);
            assert_eq!((b.errors, b.part("a").unwrap().color), (0, Some(hex(c.1))), "{to}");
        }
    }

    #[test]
    fn they_go_round_once_as_a_rainbow_does() {
        // (So many of each have a color to speak of. Browns, whites and grays are after those.)
        for (set, n) in [(FILAMENT, 16), (PLASTIC, 9), (ANODIZED, 11)] {
            // (From red on: what is a little before it is red too.)
            let hues: Vec<f32> = set[..n].iter().map(|c| (hsv(hex(c.1))[0] + 0.03).fract()).collect();
            assert!(hues.is_sorted(), "{hues:?}");
        }
    }

    #[test]
    fn what_there_is_to_pick_goes_by_the_material() {
        for (m, title) in [("PLA", "Filament colors"), ("al6061", "Anodized colors"), ("oak", "Woods and paint"), ("steel", "Finishes and paint")] {
            let b = sketch(&format!("part a material {m} {{\n  body = box(4, 3, h: 2)\n}}\n"), None);
            assert_eq!(comes_in(b.part("a").unwrap()).0, title, "{m}");
        }
    }
}
