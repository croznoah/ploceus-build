//! A figure on a card: what it is, how much, and a button to copy it. The parts menu, the ruler and
//! the size of a design in Checks have them alike: one pointed at is drawn on the model, and one
//! clicked stays there.

use std::sync::Arc;

use egui::{Align2, CursorIcon, Galley, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::icons;
use crate::theme::{Theme, alpha, mix, sans};
use crate::widgets::{self, cr, galley, galley_elide, lerp_color, put};

/// How tall a card is, and between two of them.
pub(crate) const TALL: f32 = 60.0;
pub(crate) const GAP: f32 = 9.0;
/// How long a copied value says so.
const COPIED: f64 = 1.2;
/// How long the model keeps to a card the pointer has left, on its way to the next.
const CROSS: f64 = 0.12;

/// Which of several cards the model shows.
#[derive(Clone, Debug)]
pub(crate) struct Shows<S> {
    /// The card the pointer is on, or was, and when it left it.
    over: Option<(S, Option<f64>)>,
    /// The one clicked, to stay on the model.
    pub picked: Option<S>,
    /// What the model shows of them, what it did before that, since when, and how long it had
    /// shown that one.
    seen: (Option<S>, Option<S>, f64, f64),
}

impl<S> Default for Shows<S> {
    fn default() -> Self {
        Self { over: None, picked: None, seen: (None, None, 0.0, 0.0) }
    }
}

impl<S: Copy + PartialEq> Shows<S> {
    /// They are of something else now.
    pub fn clear(&mut self) {
        (self.over, self.picked) = (None, None);
    }

    /// The one the model shows, what it showed before, since when, and how long it had shown that.
    pub fn at(&mut self, now: f64) -> (Option<S>, Option<S>, f64, f64) {
        // (From one card to the next there is a gap to cross.)
        let to = self.over.filter(|o| o.1.is_none_or(|at| now - at < CROSS)).map(|o| o.0).or(self.picked);
        if to != self.seen.0 {
            self.seen = (to, self.seen.0, now, now - self.seen.2);
        }
        self.seen
    }

    /// What was done with the card of `what`.
    pub fn did(&mut self, ctx: &egui::Context, what: S, did: Did, now: f64) {
        if did.over {
            if self.over != Some((what, None)) {
                ctx.request_repaint();
            }
            self.over = Some((what, None));
        } else if self.over == Some((what, None)) {
            self.over = Some((what, Some(now)));
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(CROSS + 0.01));
        }
        if did.clicked {
            self.picked = if self.picked == Some(what) { None } else { Some(what) };
        }
    }
}

/// What the pointer does with a card.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Did {
    pub over: bool,
    pub clicked: bool,
}

pub(crate) struct Figure<'a> {
    pub name: &'a str,
    /// What it is at a glance, where the button to copy it comes once it is pointed at.
    pub icon: Option<&'static str>,
    pub text: &'a str,
    /// The same laid out, as large as it fits.
    pub value: Arc<Galley>,
    /// It can be copied: a word says nothing elsewhere.
    pub number: bool,
    /// There is something of it to show on the model.
    pub shows: bool,
    pub picked: bool,
    /// It takes the pointer.
    pub live: bool,
    /// From its sides to what is in it.
    pub pad: f32,
    /// How much of the value is there, as it changes.
    pub fresh: f32,
}

/// Draw the card in `r`.
pub(crate) fn figure(ui: &mut Ui, t: &Theme, r: Rect, id: Id, f: &Figure) -> Did {
    let takes = f.live && f.shows;
    let mut resp = ui.interact(r, id, if takes { Sense::click() } else { Sense::hover() });
    if takes {
        resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    let hv = if f.shows { widgets::hover_css(ui, &resp) } else { 0.0 };
    let on = widgets::anim(ui, id.with("on"), f.picked, 0.2);
    let line = lerp_color(lerp_color(t.line, mix(t.muted, 0.6, t.line2), hv), t.text, on);
    ui.painter().rect(r, cr(14.0), t.surface, Stroke::new(1.0 + 0.75 * on, line), StrokeKind::Inside);
    if f.shows {
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, f.picked, format!("{}: {}", f.name, f.text)));
    }
    let x = r.left() + f.pad;
    put(ui.painter(), pos2(x, r.top() + 19.0), Align2::LEFT_CENTER, galley_elide(ui, f.name, sans(13.0, 500), t.text2, r.width() - f.pad - if f.number { 30.0 } else { f.pad }));
    let mut p = ui.painter().clone();
    p.multiply_opacity(f.fresh);
    put(&p, pos2(x, r.top() + 40.0), Align2::LEFT_CENTER, f.value.clone());
    if f.number {
        let now = ui.input(|i| i.time);
        // (The icon is a tick for a moment after.)
        let key = id.with(("copied", f.text));
        let since = ui.data(|d| d.get_temp::<f64>(key)).map(|at| now - at).filter(|s| *s < COPIED);
        if let Some(s) = since {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(COPIED - s));
        }
        let c = pos2(r.right() - 18.0, r.top() + 19.0);
        let near = f.live && ui.rect_contains_pointer(r) && resp.contains_pointer();
        let k = f.icon.map_or(1.0, |_| widgets::anim(ui, id.with("near"), near, 0.16));
        if let Some(icon) = f.icon.filter(|_| k < 1.0) {
            icons::paint(ui.painter(), icon, c, 15.0 - 3.0 * k, alpha(t.muted, 1.0 - k));
        }
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(id.with("copy-ui")));
        bui.multiply_opacity(k);
        if button(&mut bui, t, c, id.with("copy"), if since.is_some() { icons::CHECK } else { icons::COPY }, 13.0, f.live, "Copy") {
            ui.ctx().copy_text(f.text.to_string());
            ui.data_mut(|d| d.insert_temp(key, now));
        }
    }
    Did { over: takes && ui.rect_contains_pointer(r) && resp.contains_pointer(), clicked: resp.clicked() }
}

/// A 26px button with an icon. True when clicked.
#[allow(clippy::too_many_arguments)]
pub(crate) fn button(ui: &mut Ui, t: &Theme, c: Pos2, id: Id, icon: &'static str, size: f32, live: bool, tip: &str) -> bool {
    button_of(ui, t, c, id, icon, size, live, tip, 26.0, 8.0)
}

/// The same `wide` across, its corners `round`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn button_of(ui: &mut Ui, t: &Theme, c: Pos2, id: Id, icon: &'static str, size: f32, live: bool, tip: &str, wide: f32, round: f32) -> bool {
    let r = Rect::from_center_size(c, vec2(wide, wide));
    let mut resp = ui.interact(r, id, if live { Sense::click() } else { Sense::hover() });
    if live {
        resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    if !tip.is_empty() {
        resp = resp.on_hover_text(tip);
    }
    let hv = widgets::hover_css(ui, &resp);
    let down = widgets::anim(ui, id.with("press"), resp.is_pointer_button_down_on(), 0.16);
    widgets::scaled(ui, c, 1.0 - 0.1 * down, |ui| {
        ui.painter().rect_filled(r, cr(round), alpha(t.accent_bg, hv));
        icons::paint(ui.painter(), icon, c, size, lerp_color(t.muted, t.text, hv));
        widgets::ring(ui.painter(), &resp, r, round, t.accent);
    });
    resp.clicked()
}

/// A value and how it is lined up: as large as fits half the row, or else in a row of its own.
pub(crate) fn fitted(ui: &Ui, t: &Theme, value: &str, wide: f32) -> (Arc<Galley>, bool) {
    let half = (wide - GAP) / 2.0 - 24.0;
    let at = |size: f32| galley(ui, value, sans(size, 600), t.text);
    let g = at(15.0);
    if g.size().x <= half {
        return (g, false);
    }
    let small = at((15.0 * half / g.size().x * 2.0).floor() / 2.0);
    if small.size().x <= half && small.size().x >= 0.8 * g.size().x { (small, false) } else { (galley_elide(ui, value, sans(15.0, 600), t.text, wide - 24.0), true) }
}

/// Where each card goes, from the top left of them all: two to a row, and one too long for that
/// (`whole`) in a row of its own.
pub(crate) fn laid(whole: impl Iterator<Item = bool>, wide: f32) -> Vec<Rect> {
    let half = (wide - GAP) / 2.0;
    let (mut y, mut second) = (0.0, false);
    whole
        .map(|whole| {
            if whole && second {
                (y, second) = (y + TALL + GAP, false);
            }
            let r = Rect::from_min_size(pos2(if second { half + GAP } else { 0.0 }, y), vec2(if whole { wide } else { half }, TALL));
            if whole || second {
                y += TALL + GAP;
            }
            second = !whole && !second;
            r
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_shows_the_card_pointed_at_then_the_one_picked() {
        let mut m = Shows { picked: Some('a'), ..Shows::default() };
        assert_eq!(m.at(1.0).0, Some('a'));
        m.over = Some(('b', None));
        assert_eq!(m.at(2.0), (Some('b'), Some('a'), 2.0, 1.0));
        // For as long as the pointer rests there, and on its way to the next.
        assert_eq!(m.at(9.0).0, Some('b'));
        m.over = Some(('b', Some(9.0)));
        assert_eq!(m.at(9.05).0, Some('b'));
        assert_eq!(m.at(9.2).0, Some('a'));
        m.clear();
        assert_eq!(m.at(10.0).0, None);
    }

    #[test]
    fn a_long_value_has_a_row_of_its_own() {
        let r = laid([false, true, false, false].into_iter(), 309.0);
        assert_eq!(r.iter().map(|r| (r.left(), r.top(), r.width())).collect::<Vec<_>>(), [(0.0, 0.0, 150.0), (0.0, 69.0, 309.0), (0.0, 138.0, 150.0), (159.0, 138.0, 150.0)]);
    }
}
