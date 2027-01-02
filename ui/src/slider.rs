//! The slider, the same wherever one is: a white knob on a track with round ends, filled in the accent
//! up to it, or in the colours of what is best and what is past that.
//! The pointer says what pressing does: a hand on the track (it goes there), an open grip on the
//! knob, a closed one while it is held, wherever the pointer goes meanwhile.

use std::cell::Cell;

use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Pos2, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

use crate::icons;
use crate::theme::{alpha, sans};
use crate::widgets;

/// The knob's radius: the track's ends are this far in from the slider's.
pub const KNOB: f32 = 8.0;
const TRACK: f32 = 6.0;
/// Of a stretch it had better not be in.
pub const AMBER: Color32 = crate::theme::hex(0xe9b53c);

/// What else a slider shows.
#[derive(Default)]
pub struct Look<'a> {
    /// The fill, where not the accent.
    pub color: Option<Color32>,
    /// Stretches of the track to mark, from and to (0..1), and in what.
    pub marks: &'a [(f32, f32)],
    pub mark: Color32,
    /// Where it is best left at (0..1): a line there, and the track's colour up to it and past it.
    pub best: Option<(f32, Color32, Color32)>,
    /// Where it starts from (0..1), and the colour of what is not marked: the marks and what is free
    /// between them are then each in their colour, full from there to the knob, with a line where a
    /// mark is first come to.
    pub free: Option<(f32, Color32)>,
    /// Drawn as a ruler, for what is gone through: ticks, and a marker over them.
    pub ruler: bool,
}

/// Where the agent had what a control sets, and the way back to it: a mark there, and a button beside
/// the value. Neither takes room that is not theirs anyway, so nothing moves as they come and go.
pub struct Home {
    /// Where that is, in what the control sets (none: it is not on this one).
    pub at: Option<f32>,
    /// It is not there now.
    pub away: bool,
    /// What the button says, and its icon.
    pub word: String,
    pub icon: &'static str,
    /// The way back was taken.
    pub back: Cell<bool>,
}

impl Home {
    pub fn new(at: Option<f32>, away: bool, word: String) -> Home {
        Home { at, away, word, icon: icons::ROTATE_CCW, back: Cell::new(false) }
    }

    /// What it sets is not to be seen at all: the button shows it.
    pub fn hidden(self) -> Home {
        Home { away: true, word: "Show".into(), icon: icons::EYE, ..self }
    }

    /// The button, up to `right`. Where it starts, whether it is shown or not.
    pub fn button(&self, ui: &mut Ui, right: Pos2, id: Id) -> f32 {
        let t = widgets::theme(ui.ctx());
        let k = widgets::anim(ui, id.with("home"), self.away, 0.15);
        // (As it goes it says what it said.)
        let said = id.with("home-said");
        let (word, icon) = if self.away { (self.word.clone(), self.icon) } else { ui.data(|d| d.get_temp(said)).unwrap_or((self.word.clone(), self.icon)) };
        let font = sans(12.5, 560);
        let wide = widgets::text_width(ui, &word, font.clone()) + 34.0;
        let r = Rect::from_min_max(pos2(right.x - wide, right.y - 13.0), pos2(right.x, right.y + 13.0));
        if self.away {
            ui.data_mut(|d| d.insert_temp(said, (word.clone(), icon)));
        }
        if k > 0.0 {
            let mut b = widgets::child(ui, r.expand(3.0), id.with("home-button"));
            b.multiply_opacity(k);
            let resp = b.interact(r, id.with("home-press"), if self.away { Sense::click() } else { Sense::hover() });
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, self.away, format!("Back to {word}")));
            let h = widgets::hover_css(&b, &resp);
            let p = b.painter();
            p.rect_filled(r, 13.0, widgets::lerp_color(t.bg2, t.bg3, h));
            icons::paint(p, icon, pos2(r.left() + 15.0, r.center().y), 12.5, t.text);
            widgets::put(p, pos2(r.left() + 24.5, r.center().y), Align2::LEFT_CENTER, widgets::galley(&b, word, font, t.text));
            widgets::ring(p, &resp, r, 13.0, t.accent);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.back.set(true);
            }
        }
        r.left()
    }

    /// The mark, from `a` to `b` across a track; `knob`: how far that is off.
    pub fn mark(&self, ui: &mut Ui, (a, b): (Pos2, Pos2), knob: f32, id: Id) {
        let t = widgets::theme(ui.ctx());
        // (It is under the knob as long as that is there.)
        let k = if self.away { ((knob - KNOB - 2.0) / 6.0).clamp(0.0, 1.0) } else { 0.0 };
        // (Pressed, the control goes to the pointer, and so over it: it is still what is clicked.)
        let id = id.with("home-mark");
        if k <= 0.0 && !ui.ctx().read_response(id).is_some_and(|r| r.is_pointer_button_down_on() || r.clicked()) {
            return;
        }
        let p = ui.painter();
        p.line_segment([a, b], Stroke::new(6.0, alpha(t.surface, k)));
        p.line_segment([a, b], Stroke::new(2.0, alpha(t.text, k)));
        let r = Rect::from_two_pos(a, b).expand(5.0);
        let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            self.back.set(true);
        }
    }

    /// The same on a slider in `rect`: `home` so far along (0..1), with the knob `at` so far.
    pub fn on_slider(&self, ui: &mut Ui, rect: Rect, (home, at): (f32, f32), id: Id) {
        let place = |at: f32| rect.left() + KNOB + (rect.width() - 2.0 * KNOB) * at.clamp(0.0, 1.0);
        let (x, cy) = (place(home), rect.center().y);
        self.mark(ui, (pos2(x, cy - 8.0), pos2(x, cy + 8.0)), (x - place(at)).abs(), id);
    }
}

/// A slider in `rect`, over the whole of its height, at `at` (0..1): set, and so `changed`, for as
/// long as it is held.
pub fn show(ui: &mut Ui, rect: Rect, id: Id, at: &mut f32, look: &Look<'_>) -> Response {
    let t = widgets::theme(ui.ctx());
    let mut resp = ui.interact(rect, id, Sense::click_and_drag());
    let (l, r, cy) = (rect.left() + KNOB, rect.right() - KNOB, rect.center().y);
    let place = |at: f32| l + (r - l) * at.clamp(0.0, 1.0);
    let held = resp.is_pointer_button_down_on() || resp.dragged();
    let grip = id.with("grip");
    let on_knob = |x: f32| (x - place(*at)).abs() <= KNOB + 3.0;
    let over = resp.hover_pos().is_some_and(|p| on_knob(p.x));
    if (held || resp.clicked()) && let Some(p) = resp.interact_pointer_pos() {
        // Taken by its knob it does not jump to the pointer: it keeps to where it was taken.
        let off = ui.data(|d| d.get_temp::<f32>(grip)).unwrap_or_else(|| {
            let off = if on_knob(p.x) { p.x - place(*at) } else { 0.0 };
            ui.data_mut(|d| d.insert_temp(grip, off));
            off
        });
        *at = ((p.x - off - l) / (r - l).max(1.0)).clamp(0.0, 1.0);
        resp.mark_changed();
    } else {
        ui.data_mut(|d| d.remove::<f32>(grip));
    }
    if held {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(if over { CursorIcon::Grab } else { CursorIcon::PointingHand });
    }
    let near = widgets::anim_with(ui, id.with("near"), resp.hovered() || held, 0.15, widgets::css_ease);
    let taken = widgets::anim_with(ui, id.with("taken"), held, 0.15, widgets::css_ease);
    let halo = widgets::anim_with(ui, id.with("halo"), over || held, 0.15, widgets::css_ease);

    if look.ruler {
        let p = ui.painter();
        let x = place(*at);
        let n = ((r - l) / 5.0).round().max(1.0) as usize;
        for i in 0..=n {
            let k = i as f32 / n as f32;
            let tx = l + (r - l) * k;
            // (They rise under the marker as it goes by.)
            let up = (1.0 - (tx - x).abs() / 16.0).max(0.0) * (2.0 + 2.0 * near);
            let h = if i % 5 == 0 { 6.5 } else { 4.0 } + up;
            p.line_segment([pos2(tx, cy - h), pos2(tx, cy + h)], Stroke::new(1.5, if k <= *at { t.text } else { t.line2 }));
        }
        let mark = Rect::from_center_size(pos2(x, cy), vec2(5.0 + taken, 24.0 + 2.0 * near));
        let ink = t.text;
        p.rect_filled(mark.expand(2.0), 4.5, t.surface);
        if halo > 0.0 {
            p.rect_filled(mark.expand(4.0 * halo), 7.0, alpha(ink, 0.14 * halo));
        }
        p.rect_filled(mark, 3.0, ink);
        return resp;
    }

    let p = ui.painter();
    let marked = look.marks.iter().any(|(a, b)| (*a - 1e-3..=*b + 1e-3).contains(at));
    let ink = look.color.unwrap_or(match look.free {
        Some((_, free)) => widgets::tween_color(ui.ctx(), id.with("ink"), if marked { look.mark } else { free }, 0.15, widgets::css_ease),
        None => t.accent,
    });
    let x = place(*at);
    let track = Rect::from_min_max(pos2(rect.left(), cy - TRACK / 2.0), pos2(rect.right(), cy + TRACK / 2.0));
    let filled = track.with_max_x(x.max(rect.left() + TRACK));
    // (A stretch of it in its own colour, under the one track's round ends.)
    let bar = |of: Rect, x0: f32, x1: f32, c: Color32| {
        let clip = p.clip_rect().intersect(Rect::from_x_y_ranges(x0..=x1, egui::Rangef::EVERYTHING));
        p.with_clip_rect(clip).rect_filled(of, TRACK / 2.0, c);
    };
    if let Some((home, free)) = look.free {
        let mut edges = vec![(track.left(), track.right(), free)];
        for (a, b) in look.marks {
            let from = if *a <= 0.0 { track.left() } else { place(*a) };
            let to = if *b >= 1.0 { track.right() } else { place(*b).max(from + 4.0) };
            edges.push((from, to, look.mark));
        }
        let (a, b) = (place(home).min(x), place(home).max(x));
        // (From an end it is full from the track's own end.)
        let (a, b) = (if home <= 0.0 { track.left() } else { a }, if home >= 1.0 { track.right() } else { b });
        // (What is marked covers what is not: all of it faint, and then what was gone through.)
        for (x0, x1, c) in &edges {
            bar(track, *x0, *x1, widgets::lerp_color(t.surface, *c, 0.35));
        }
        for (x0, x1, c) in &edges {
            if x0.max(a) < x1.min(b) {
                bar(track, x0.max(a), x1.min(b), *c);
            }
        }
        for (m, n) in look.marks {
            let first = if *n < home { *n } else { *m };
            if first > 0.0 && first < 1.0 && !(*m..=*n).contains(&home) {
                p.rect_filled(Rect::from_center_size(pos2(place(first), cy), vec2(2.0, 16.0)), 1.0, t.text);
            }
        }
    } else if let Some((best, to, past)) = look.best {
        let mid = place(best);
        for (x0, x1, c) in [(track.left(), mid, to), (mid, track.right(), past)] {
            bar(track, x0, x1, widgets::lerp_color(t.surface, c, 0.25));
            bar(filled, x0, x1, c);
        }
        p.rect_filled(Rect::from_center_size(pos2(mid, cy), vec2(2.0, 16.0)), 1.0, t.text);
    } else {
        p.rect_filled(track, TRACK / 2.0, t.line2);
        p.rect_filled(filled, TRACK / 2.0, ink);
    }
    for (a, b) in look.marks.iter().filter(|_| look.free.is_none()) {
        // (From an end of the range it is from the track's own end.)
        let from = if *a <= 0.0 { track.left() } else { place(*a) };
        let to = if *b >= 1.0 { track.right() } else { place(*b).max(from + 4.0) };
        bar(track, from, to, look.mark);
    }
    let round = KNOB + 0.5 * near + 0.5 * taken;
    if halo > 0.0 {
        p.circle_filled(pos2(x, cy), round + 5.0 * halo, alpha(ink, (0.07 + 0.05 * taken) * halo));
    }
    let knob = Rect::from_center_size(pos2(x, cy), egui::Vec2::splat(2.0 * round));
    let soft = [egui::Shadow { offset: [0, 1], blur: 5, spread: 0, color: Color32::from_black_alpha(70) }];
    widgets::shadows(p, knob, CornerRadius::same(round as u8), &soft);
    // (White on white it needs an edge.)
    p.circle(knob.center(), round, Color32::WHITE, Stroke::new(1.0, if t.dark { t.surface } else { Color32::from_black_alpha(36) }));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    /// A frame with `events`: where the slider is after it, and the pointer it asks for.
    fn frame(ctx: &egui::Context, at: &mut f32, events: Vec<Event>) -> CursorIcon {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0));
        let mut out = ctx.run_ui(RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
            show(ui, Rect::from_min_size(pos2(50.0, 40.0), vec2(216.0, 20.0)), Id::NULL.with("s"), at, &Look::default());
        });
        out.textures_delta.clear();
        out.platform_output.cursor_icon
    }

    #[test]
    fn a_click_on_the_mark_goes_back_and_a_drag_from_it_does_not() {
        let ctx = egui::Context::default();
        let button = |x: f32, pressed| Event::PointerButton { pos: pos2(x, 50.0), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        // (The mark is at 108: a quarter along a track from 58 to 258.)
        let mut at = 0.75;
        let mut went = |events: Vec<Event>| {
            let home = Home::new(Some(0.25), (at - 0.25f32).abs() > 1e-4, "12 mm".into());
            let rect = Rect::from_min_size(pos2(50.0, 40.0), vec2(216.0, 20.0));
            let mut out = ctx.run_ui(RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0))), events, ..Default::default() }, |ui| {
                show(ui, rect, Id::NULL.with("s"), &mut at, &Look::default());
                home.on_slider(ui, rect, (0.25, at), Id::NULL.with("s"));
            });
            out.textures_delta.clear();
            home.back.get()
        };
        for (to, back) in [(110.0, true), (180.0, false)] {
            for x in [208.0, 110.0] {
                went(vec![Event::PointerMoved(pos2(x, 50.0))]);
                went(vec![]);
                if x == 208.0 {
                    went(vec![button(x, true)]);
                    went(vec![button(x, false)]);
                    went(vec![]);
                }
            }
            assert!(!went(vec![button(110.0, true)]));
            assert!(!went(vec![Event::PointerMoved(pos2(to, 50.0))]));
            assert_eq!(went(vec![button(to, false)]), back, "let go at {to}");
        }
    }

    #[test]
    fn it_is_taken_where_it_is_and_says_so() {
        let ctx = egui::Context::default();
        let button = |x: f32, pressed| Event::PointerButton { pos: pos2(x, 50.0), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let to = |x: f32, y: f32| Event::PointerMoved(pos2(x, y));
        // (The knob is at 158, on a track from 58 to 258.)
        let mut at = 0.5;
        frame(&ctx, &mut at, vec![to(90.0, 50.0)]);
        assert_eq!(frame(&ctx, &mut at, vec![]), CursorIcon::PointingHand);
        frame(&ctx, &mut at, vec![to(162.0, 50.0)]);
        assert_eq!(frame(&ctx, &mut at, vec![]), CursorIcon::Grab);
        // By its knob: no jump, and then as far as the pointer goes, also off the slider.
        frame(&ctx, &mut at, vec![button(162.0, true)]);
        assert!((at - 0.5).abs() < 1e-4, "{at}");
        assert_eq!(frame(&ctx, &mut at, vec![to(182.0, 90.0)]), CursorIcon::Grabbing);
        assert!((at - 0.6).abs() < 1e-4, "{at}");
        frame(&ctx, &mut at, vec![button(182.0, false)]);
        // On the track: there at once.
        frame(&ctx, &mut at, vec![to(78.0, 50.0)]);
        frame(&ctx, &mut at, vec![button(78.0, true)]);
        assert!((at - 0.1).abs() < 1e-4, "{at}");
    }
}
