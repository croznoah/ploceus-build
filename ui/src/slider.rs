//! The slider, the same wherever one is: a track with round ends, filled in the accent up to a hollow knob.
//! The pointer says what pressing does: a hand on the track (it goes there), an open grip on the
//! knob, a closed one while it is held, wherever the pointer goes meanwhile.

use egui::{Color32, CornerRadius, CursorIcon, Id, Rect, Response, Sense, Stroke, Ui, pos2};

use crate::theme::alpha;
use crate::widgets;

/// The knob's radius: the track's ends are this far in from the slider's.
pub const KNOB: f32 = 8.0;
const TRACK: f32 = 5.0;

/// What else a slider shows.
#[derive(Default)]
pub struct Look<'a> {
    /// The fill and the knob, where not the accent.
    pub color: Option<Color32>,
    /// Stretches of the track to mark, from and to (0..1), and in what.
    pub marks: &'a [(f32, f32)],
    pub mark: Color32,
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

    let p = ui.painter();
    let ink = look.color.unwrap_or(t.accent);
    let x = place(*at);
    // To the middle of the knob's line, which is at its edge.
    let round = KNOB - 1.0 + 0.5 * near + 0.5 * taken;
    if halo > 0.0 {
        p.circle_filled(pos2(x, cy), round + 6.0 * halo, alpha(ink, (0.09 + 0.07 * taken) * halo));
    }
    // The track is round at its own ends, and goes up to the knob.
    let bar = |x0: f32, x1: f32, c: Color32| {
        if x1 - x0 > 0.5 {
            let end = |at_end: bool| if at_end { (TRACK / 2.0).ceil() as u8 } else { 0 };
            let (l, r) = (end(x0 <= rect.left() + 0.5), end(x1 >= rect.right() - 0.5));
            p.rect_filled(Rect::from_min_max(pos2(x0, cy - TRACK / 2.0), pos2(x1, cy + TRACK / 2.0)), CornerRadius { nw: l, sw: l, ne: r, se: r }, c);
        }
    };
    bar(rect.left(), x - round, ink);
    bar(x + round, rect.right(), t.line2);
    for (a, b) in look.marks {
        let (a, b) = (place(*a), place(*b).max(place(*a) + 4.0));
        bar(a, b.min(x - round), look.mark);
        bar(a.max(x + round), b, look.mark);
    }
    p.circle(pos2(x, cy), round, t.surface, Stroke::new(2.0 + taken, ink));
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
