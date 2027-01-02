//! What the Model tab shows over the model: its parts, what moves, or its checks, each in the
//! same card at the top left. The card's top line picks which: as another is picked the card goes
//! from the height of the one to that of the other while what is in it changes over. Folded, only
//! that line is left, as a pill.

use egui::{Align2, Color32, Mesh, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::icons;
use crate::theme::Theme;
use crate::widgets::{self, SWITCH as PILL, SegOpt, cr};

/// What the Model tab is on.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Mode {
    #[default]
    Parts,
    Motion,
    Checks,
}

/// From the view's edges to what is over it.
pub(crate) const EDGE: f32 = 16.0;
/// The card's width, the height of its top line, and of the line under it that a page within a
/// mode has, with the way back.
pub(crate) const WIDTH: f32 = 342.0;
pub(crate) const HEAD: f32 = 48.0;
pub(crate) const BACK: f32 = 40.0;
/// The height of the tools at the foot of the view.
pub(crate) const TOOLS: f32 = 44.0;
/// Between two things over the view.
pub(crate) const GAP: f32 = 10.0;
/// How long the card takes to become another.
const TURN: f32 = 0.34;
/// How much of the view's height what is in the card may take, on every mode and page: the rest
/// scrolls.
const TALL: f32 = 0.68;

/// Too narrow for the card beside the model: it lies over it.
pub(crate) fn narrow(ws: Rect) -> bool {
    ws.width() < 720.0
}

/// The card, as the one it is of leaves it.
#[derive(Clone, Copy, Debug)]
struct Left {
    of: Mode,
    at: f64,
    card: Rect,
}

#[derive(Default)]
pub(crate) struct Deck {
    /// It stays on the page it is on (the tour, where each stop is about one).
    pub locked: bool,
    pub mode: Mode,
    /// The mode last drawn, for what changes with it.
    pub was: Option<Mode>,
    folded: bool,
    /// (In a narrow view it is folded until it is asked for.)
    narrow_open: bool,
    left: Option<Left>,
    /// The mode that is on was picked again: its first page is asked for.
    pub first: bool,
    /// The top line was clicked beside what is on it.
    tapped: bool,
    /// The card as last drawn.
    card: Option<Rect>,
    /// The same as it is drawn, on its way to the ruler's card or back.
    pub shown: Option<Rect>,
    pub swap: Option<Swap>,
    /// How far it has become the one it is of, this frame.
    k: f32,
}

/// Where the card goes this frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Slot {
    pub at: Pos2,
    pub width: f32,
    /// The most it may be high.
    pub room: f32,
    /// How far it is unfolded, and whether it is to be.
    pub open: f32,
    pub on: bool,
    /// How wide it is folded.
    pill: f32,
}

impl Slot {
    /// One that is open there, with no card of its own.
    pub fn open_at(at: Pos2, width: f32) -> Slot {
        Slot { at, width, room: f32::INFINITY, open: 1.0, on: true, pill: width }
    }

    /// The card with a body `body` high.
    pub fn card(&self, body: f32) -> Rect {
        Rect::from_min_size(self.at, vec2(self.pill + (self.width - self.pill) * self.open, self.head() + body * self.open))
    }

    /// The most the card's body may be high.
    pub fn most(&self) -> f32 {
        (self.room * TALL).min(self.room - HEAD).max(60.0)
    }

    pub fn head(&self) -> f32 {
        head_height(self.open)
    }

    /// Where an icon goes on the top line, beside the chevron.
    pub fn beside(&self, head: Rect) -> Pos2 {
        pos2(head.right() - 25.0 - 31.0, head.center().y)
    }
}

/// The card on its way to another's place, or back: the one ground goes from the shape of the one
/// to that of the other, while what is on them changes over.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Swap {
    /// How far its shape is there (a little further, before it settles), and what is on it.
    pub shape: f32,
    pub fade: f32,
    pub to: Rect,
    /// How far what is on the page goes to the side as it leaves. (Drawn with that much of a
    /// transform over it, which the ground is not to follow.)
    pub shift: f32,
    /// The other is what is to be there.
    pub on: bool,
}

impl Swap {
    fn shape(&self, card: Rect) -> Rect {
        Rect::from_min_max(card.min + (self.to.min - card.min) * self.shape, card.max + (self.to.max - card.max) * self.shape)
    }

    /// How much of the page is there.
    fn page(&self) -> f32 {
        (1.0 - 2.0 * self.fade).max(0.0)
    }
}

/// The card for one mode: what may be drawn in, and how much it shows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Face {
    pub clip: Rect,
    pub opacity: f32,
    pub live: bool,
}

impl Deck {
    /// Go by the mode picked, and what is left of the change to it.
    pub fn step(&mut self, ctx: &egui::Context, now: f64) {
        if let Some(was) = self.was.filter(|w| *w != self.mode)
            && let Some(card) = self.card
        {
            self.left = Some(Left { of: was, at: now, card });
        }
        self.was = Some(self.mode);
        // (Motion has only one page.)
        self.first &= self.mode != Mode::Motion;
        self.k = self.left.map_or(1.0, |l| widgets::play(ctx, l.at, 0.0, TURN, widgets::ease));
        if self.k >= 1.0 {
            self.left = None;
        }
    }

    /// How far the `i`th thing on a card is there: one after another down it, as the one before clears.
    pub fn come(&self, i: usize) -> f32 {
        ((self.k - 0.25 - 0.05 * i.min(6) as f32) / 0.45).clamp(0.0, 1.0)
    }

    /// The mode whose card is going.
    pub fn leaving(&self) -> Option<Mode> {
        self.left.map(|l| l.of)
    }

    pub fn is_open(&self, ws: Rect) -> bool {
        if narrow(ws) { self.narrow_open } else { !self.folded }
    }

    pub fn set_open(&mut self, ws: Rect, open: bool) {
        if narrow(ws) { self.narrow_open = open } else { self.folded = !open }
    }

    pub fn flip(&mut self) {
        (self.folded, self.narrow_open) = (!self.folded, !self.narrow_open);
    }

    pub fn unfold(&mut self) {
        (self.folded, self.narrow_open) = (false, true);
    }

    /// Where the card goes in the view `ws`; without a card to show (`bare`), its top line is
    /// there by itself.
    pub fn slot(&self, ui: &Ui, ws: Rect, moves: f32, bare: bool) -> Slot {
        let slim = narrow(ws);
        let on = self.is_open(ws) && !bare;
        let open = widgets::tween(ui.ctx(), ui.scope_id().with(("deck-open", slim)), if on { 1.0 } else { 0.0 }, 0.26, widgets::ease);
        let at = ws.min + vec2(EDGE, EDGE);
        let bottom = ws.bottom() - EDGE - if slim { TOOLS + GAP } else { 0.0 };
        let width = if slim { ws.width() - 2.0 * EDGE } else { WIDTH };
        let pill = widgets::segmented_width(ui, &modes(moves), true) + if bare { 0.0 } else { FOLD };
        Slot { at, width, room: (bottom - at.y).max(PILL), open, on, pill }
    }

    /// What the card leaves of the view for the model, once it is as far open as `open`.
    pub fn free(&self, ws: Rect, slot: &Slot, open: f32) -> Rect {
        if narrow(ws) {
            return ws.with_min_y((slot.at.y + PILL).min(ws.bottom() - 80.0));
        }
        ws.with_min_x(ws.left() + (EDGE + slot.width) * open)
    }

    /// The card of `mode`, which by itself would be `own`: its ground, when it is the one picked
    /// (drawn before the one going, which goes over it).
    pub fn face(&mut self, ui: &Ui, t: &Theme, mode: Mode, slot: &Slot, own: Rect) -> Face {
        let by = vec2(self.swap.map_or(0.0, |s| s.shift), 0.0);
        let page = self.swap.map_or(1.0, |s| s.page());
        if mode != self.mode {
            return Face { clip: self.shown.map_or(own, |r| r.translate(-by)), opacity: (1.0 - self.k * 2.2).max(0.0) * page, live: false };
        }
        let k = self.k;
        let card = self.left.map_or(own, |l| Rect::from_min_max(own.min, l.card.max + (own.max - l.card.max) * k));
        // (Never too narrow for its top line, as when it had no chevron before.)
        let card = card.with_max_x(card.right().max(card.left() + slot.pill));
        self.card = Some(card);
        let shown = self.swap.map_or(card, |s| s.shape(card));
        self.shown = Some(shown);
        let clip = shown.translate(-by);
        let open = self.swap.map_or(slot.open, |s| slot.open + (1.0 - slot.open) * s.shape.clamp(0.0, 1.0));
        self.tapped = ground(ui, t, open, clip);
        // (From Checks to the ruler, the page between them is not seen.)
        let skip = self.left.is_some() && self.swap.is_some_and(|s| s.on);
        Face { clip, opacity: if skip { 0.0 } else { ((k - 0.25) / 0.75).clamp(0.0, 1.0) * page }, live: true }
    }

    /// The top line, over the card whatever is in it: Parts, Motion or Checks, and the chevron
    /// that folds it. `covered` is how much of the modes is under what the page has there.
    /// Without a card it has the pill by itself.
    pub fn top(&mut self, ui: &mut Ui, t: &Theme, ws: Rect, slot: &Slot, moves: f32, bare: bool, covered: f32) {
        if bare {
            let r = slot.card(0.0);
            ground(ui, t, 0.0, r);
            (self.card, self.shown) = (Some(r), Some(r));
        }
        let Some(card) = self.shown else { return };
        if let Some(s) = self.swap {
            ui.multiply_opacity(s.page());
        }
        let card = card.translate(vec2(-self.swap.map_or(0.0, |s| s.shift), 0.0));
        let head = card.with_max_y(card.top() + slot.head());
        let mut sui = widgets::child(ui, head, "deck-modes");
        sui.multiply_opacity(1.0 - covered);
        if covered > 0.0 {
            sui.disable();
        }
        let opts = modes(moves).map(|o| SegOpt { off: self.locked, ..o });
        let mut sel = MODES.iter().position(|m| *m == self.mode).unwrap_or(0);
        let was = sel;
        let seg = widgets::segmented_with(&mut sui, top_at(head, slot.open), Align2::LEFT_TOP, "deck-mode", &opts, &mut sel, true, true);
        // (Folded, picking the one that is on opens it; open, it goes back to its first page.)
        let again = !self.locked && widgets::segment_clicked(&sui, "deck-mode", was);
        self.mode = MODES[sel];
        if (sel != was || again) && !bare {
            self.first |= again && slot.on;
            self.set_open(ws, true);
            ui.ctx().request_repaint();
        }
        if bare {
            return;
        }
        if fold(ui, t, head, seg.right(), slot.open, slot.on) || std::mem::take(&mut self.tapped) {
            self.set_open(ws, !slot.on);
            ui.ctx().request_repaint();
        }
    }
}

/// A card that folds to its top line: folded a pill as the tools of the view are, a card as it
/// opens. Whether its top line was clicked, beside what is on it.
pub(crate) fn ground(ui: &Ui, t: &Theme, open: f32, card: Rect) -> bool {
    let p = ui.painter();
    let round = PILL / 2.0 + open;
    for (list, k) in [(t.shadow_sm(), 1.0 - open), (t.shadow(), open)] {
        let list: Vec<_> = list.into_iter().map(|s| egui::Shadow { color: crate::theme::alpha(s.color, k), ..s }).collect();
        widgets::shadows(p, card, cr(round), &list);
    }
    widgets::backdrop_blur(p, card, round, 12.0);
    p.rect(card, cr(round), t.raised, Stroke::new(1.0, crate::theme::alpha(t.line, open)), StrokeKind::Inside);
    // Over the 3D view: takes drags too, so the view shows no grab through it.
    ui.interact(card, ui.scope_id().with("deck-cover"), Sense::click_and_drag());
    let head = card.with_max_y((card.top() + head_height(open)).min(card.bottom()));
    ui.interact(head, ui.scope_id().with("deck-tap"), Sense::click()).clicked()
}

pub(crate) fn head_height(open: f32) -> f32 {
    PILL + (HEAD - PILL) * open
}

/// Where the switch on a card's top line starts: unfolded, as far in from the side as from the top.
pub(crate) fn top_at(head: Rect, open: f32) -> Pos2 {
    head.min + egui::Vec2::splat(7.0) * open
}

/// How much wider than its switch a folded card is, for the chevron.
pub(crate) const FOLD: f32 = 37.0;

/// The chevron that folds a card, at the right of its top line, parted from the switch (which
/// ends at `after`) while it is folded. True when clicked.
pub(crate) fn fold(ui: &mut Ui, t: &Theme, head: Rect, after: f32, open: f32, on: bool) -> bool {
    let (x, cy) = (after + 1.0, head.center().y);
    ui.painter().line_segment([pos2(x, cy - 8.0), pos2(x, cy + 8.0)], Stroke::new(1.0, crate::theme::alpha(t.line2, 1.0 - open)));
    let c = pos2(head.right() - 17.0 - 8.0 * open, cy);
    let r = Rect::from_center_size(c, vec2(28.0, 28.0));
    let resp = ui.interact(r, ui.scope_id().with("deck-fold"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let tip = if on { "Fold away" } else { "Open" };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    let lit = widgets::hover_css(ui, &resp);
    ui.painter().rect_filled(r, cr(14.0), crate::theme::alpha(t.bg2, lit));
    icons::paint_rotated(ui.painter(), icons::CHEVRON_UP, c, 15.0, widgets::lerp_color(t.text2, t.text, lit), (1.0 - open) * std::f32::consts::PI);
    widgets::ring(ui.painter(), &resp, r, 14.0, t.accent);
    resp.on_hover_text(tip).clicked()
}

const MODES: [Mode; 3] = [Mode::Parts, Mode::Motion, Mode::Checks];

/// (Motion is there as far as there is a part that could, 0..1.)
fn modes(moves: f32) -> [SegOpt<'static>; 3] {
    [SegOpt::label("Parts"), SegOpt::label("Motion").scale(moves), SegOpt::label("Checks")]
}

/// The way back from a page within a mode, at the left of the line under the top one. It says
/// where one is; where it goes is its `tip`. `quiet`: the page under it has a headline of its own,
/// which this gives way to. True when clicked.
/// `of`: what that is a page of, after it.
pub(crate) fn back(ui: &mut Ui, t: &Theme, line: Rect, name: &str, of: Option<&str>, tip: &str, quiet: bool, live: bool) -> bool {
    let (font, ink) = if quiet { (crate::theme::sans(13.0, 500), t.text2) } else { (crate::theme::sans(14.0, 500), t.text) };
    // (A long name gives way to it.)
    const RULE: f32 = 17.0;
    let of = of.map(|o| widgets::galley(ui, o, font.clone(), t.muted));
    let more = of.as_ref().map_or(0.0, |o| o.size().x + RULE);
    let g = widgets::galley_elide(ui, name, font, ink, line.width() - 62.0 - more);
    let r = Rect::from_min_size(pos2(line.left() + 8.0, line.center().y - 13.0), vec2(g.size().x + more + 38.0, 28.0));
    let resp = ui.interact(r, ui.scope_id().with("deck-back"), if live { Sense::click() } else { Sense::hover() });
    let lit = widgets::hover_css(ui, &resp);
    ui.painter().rect_filled(r, cr(14.0), crate::theme::alpha(t.bg2, lit));
    icons::paint(ui.painter(), icons::CHEVRON_LEFT, pos2(r.left() + 14.0, r.center().y), 15.0, ink);
    let end = widgets::put(ui.painter(), pos2(r.left() + 25.0, r.center().y), Align2::LEFT_CENTER, g).right();
    if let Some(o) = of {
        ui.painter().vline((end + RULE / 2.0).round() + 0.5, (r.center().y - 6.0)..=(r.center().y + 6.0), Stroke::new(1.0, t.line2));
        widgets::put(ui.painter(), pos2(end + RULE, r.center().y), Align2::LEFT_CENTER, o);
    }
    widgets::ring(ui.painter(), &resp, r, 14.0, t.accent);
    let resp = resp.on_hover_text(tip);
    live && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The part of `free` the model is framed in and kept in the middle of: what is left of it over
/// `low` at its foot, and in from its edges.
pub(crate) fn room(free: Rect, low: f32) -> Rect {
    let r = Rect::from_min_max(free.min + vec2(EDGE, EDGE), pos2(free.right() - EDGE, free.bottom() - low));
    let r = r.shrink((r.width().min(r.height()) * 0.04).max(0.0));
    if r.width() > 60.0 && r.height() > 60.0 { r } else { free }
}

/// The bottom of what scrolls, going out into the card.
pub(crate) fn fade(ui: &Ui, body: Rect, k: f32, t: &Theme) {
    let r = body.with_min_y((body.bottom() - 22.0).max(body.top())).shrink2(vec2(1.0, 0.0));
    // (The card is a little see-through: its colour, not what is left of that once it is.)
    let [red, green, blue, _] = t.raised.to_srgba_unmultiplied();
    let solid = Color32::from_rgb(red, green, blue);
    let mut m = Mesh::default();
    for (y, a) in [(r.top(), 0.0), (r.bottom(), 0.85 * k)] {
        m.colored_vertex(pos2(r.left(), y), crate::theme::alpha(solid, a));
        m.colored_vertex(pos2(r.right(), y), crate::theme::alpha(solid, a));
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 2, 3);
    ui.painter().add(egui::Shape::mesh(m));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &egui::Context, time: f64, mut add: impl FnMut(&mut Ui)) {
        let input = egui::RawInput { time: Some(time), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| add(ui));
        out.textures_delta.clear();
    }

    #[test]
    fn the_card_goes_from_one_height_to_the_other() {
        let ctx = egui::Context::default();
        let mut deck = Deck::default();
        let t = Theme::light();
        let slot = Slot { at: pos2(16.0, 16.0), width: WIDTH, room: 700.0, open: 1.0, on: true, pill: 230.0 };
        let own = |h: f32| Rect::from_min_size(pos2(16.0, 16.0), vec2(WIDTH, h));
        frame(&ctx, 1.0, |ui| {
            deck.step(ui.ctx(), 1.0);
            assert_eq!(deck.face(ui, &t, Mode::Parts, &slot, own(600.0)).clip.height(), 600.0);
        });
        deck.mode = Mode::Checks;
        let mut seen = vec![];
        for i in 0..12 {
            let now = 1.1 + i as f64 * 0.04;
            frame(&ctx, now, |ui| {
                deck.step(ui.ctx(), now);
                let f = deck.face(ui, &t, Mode::Checks, &slot, own(300.0));
                assert!(f.live);
                seen.push(f.clip.height());
                if deck.leaving().is_some() {
                    // What goes stays inside the card as it is now.
                    assert_eq!(deck.face(ui, &t, Mode::Parts, &slot, own(600.0)).clip, f.clip);
                }
            });
        }
        assert_eq!(seen[0], 600.0);
        assert_eq!(*seen.last().unwrap(), 300.0);
        assert!(seen.windows(2).all(|w| w[1] <= w[0]), "{seen:?}");
        assert!(deck.leaving().is_none());
    }

    /// Folded it is the pill alone, and the room beside it is the view's; open it takes its width.
    #[test]
    fn the_card_folds_to_its_top_line() {
        let ctx = egui::Context::default();
        let ws = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 800.0));
        frame(&ctx, 1.0, |ui| {
            let mut deck = Deck::default();
            deck.set_open(ws, false);
            let folded = deck.slot(ui, ws, 1.0, false);
            let r = folded.card(500.0);
            assert_eq!(r.height(), PILL);
            assert!(r.width() < 260.0, "{r:?}");
            // (Without Motion it is narrower, and by itself it has no chevron.)
            assert!(deck.slot(ui, ws, 0.0, false).card(0.0).width() < r.width() - 40.0);
            assert!(deck.slot(ui, ws, 1.0, true).card(0.0).width() < r.width() - 30.0);
            assert_eq!(deck.free(ws, &folded, 0.0), ws);
            let beside = room(deck.free(ws, &folded, 1.0), 60.0);
            assert!(beside.left() > EDGE + WIDTH && beside.bottom() < 740.0 && beside.top() > EDGE);
        });
    }

    #[test]
    fn a_fold_is_kept_from_mode_to_mode() {
        let wide = Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 800.0));
        let slim = wide.with_max_x(500.0);
        let mut deck = Deck::default();
        assert!(deck.is_open(wide) && !deck.is_open(slim));
        deck.set_open(wide, false);
        deck.mode = Mode::Motion;
        assert!(!deck.is_open(wide));
        deck.unfold();
        assert!(deck.is_open(wide) && deck.is_open(slim));
    }
}
