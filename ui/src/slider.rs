//! The slider, the same wherever one is: a white knob on a track with round ends, filled in the accent
//! up to it, or in the colours of what is best and what is past that.
//! The pointer says what pressing does: a hand on the track (it goes there), an open grip on the
//! knob, a closed one while it is held, wherever the pointer goes meanwhile.

use egui::{Color32, CornerRadius, CursorIcon, Id, Rect, Response, Sense, Stroke, Ui, pos2};

use crate::theme::alpha;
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
        let mark = Rect::from_center_size(pos2(x, cy), egui::vec2(5.0 + taken, 24.0 + 2.0 * near));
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
                p.rect_filled(Rect::from_center_size(pos2(place(first), cy), egui::vec2(2.0, 16.0)), 1.0, t.text);
            }
        }
    } else if let Some((best, to, past)) = look.best {
        let mid = place(best);
        for (x0, x1, c) in [(track.left(), mid, to), (mid, track.right(), past)] {
            bar(track, x0, x1, widgets::lerp_color(t.surface, c, 0.25));
            bar(filled, x0, x1, c);
        }
        p.rect_filled(Rect::from_center_size(pos2(mid, cy), egui::vec2(2.0, 16.0)), 1.0, t.text);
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
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, vec2};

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
