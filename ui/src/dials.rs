//! The instruments: what a figure is read off, and what is turned by hand. A needle is a reading; a
//! ring is taken hold of. Each is as small as it can be read at: it takes the place of what it is
//! drawn for, and no more.

use egui::{Align2, Color32, CursorIcon, Id, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, pos2, vec2};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::theme::{Theme, alpha, hex, sans};
use crate::widgets::{self, cr, galley, put};

/// A white knob that is taken hold of.
pub fn knob(p: &Painter, t: &Theme, c: Pos2, r: f32, ring: Color32) {
    let sh = |y: i8, blur: u8, a: u8| egui::Shadow { offset: [0, y], blur, spread: 0, color: Color32::from_black_alpha(a) };
    widgets::shadows(p, Rect::from_center_size(c, vec2(2.0 * r, 2.0 * r)), cr(r), &[sh(1, 2, 60), sh(3, 7, 45)]);
    p.circle_filled(c, r, ring);
    p.circle_filled(c, r * 0.56, if t.dark { hex(0xf7f7f9) } else { Color32::WHITE });
}

// ---------------------------------------------------------------- a figure against its limit

/// What a dial or a line of ticks shows, each as a share of its length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shares {
    pub has: f32,
    pub need: Option<f32>,
}

/// A safety factor's place: what it needs is half way, and each step on is worth as much less
/// stress as the one before. (Spaced evenly, 10 to 11 would look as much as 1 to 2.)
pub fn factor(has: f64, need: f64) -> f32 {
    if has <= 0.0 { 0.0 } else { (has / (has + need.max(1e-9))) as f32 }
}

fn idle(t: &Theme) -> Color32 {
    if t.dark { t.line2 } else { hex(0xced2d9) }
}

fn on_arc(c: Pos2, r: f32, a: f32) -> Pos2 {
    c + r * vec2(a.cos(), -a.sin())
}

/// How wide an [`arc`] is, and how tall.
pub const ARC: egui::Vec2 = vec2(92.0, 60.0);

/// Ticks round from the left to past the top, in `r`, lit up to `has`, with a needle there and the
/// limit named inside them. `others` are where the ones it can be picked from are.
pub fn arc(ui: &Ui, p: &Painter, t: &Theme, r: Rect, s: Shares, fill: Color32, limit: &str, others: &[(f32, Color32)]) {
    const R: f32 = 54.0;
    const TICKS: usize = 26;
    let c = pos2(r.left() + R + 5.0, r.bottom() - 1.0);
    let at = |k: f32| PI * (1.0 - 0.66 * k);
    let lim = s.need.map(|k| k.clamp(0.0, 1.0));
    let step = 1.0 / TICKS as f32;
    for i in 0..=TICKS {
        let k = i as f32 * step;
        if (k - s.has).abs() < 0.7 * step || lim.is_some_and(|l| (k - l).abs() < 0.7 * step) {
            continue;
        }
        let a = at(k);
        // (It goes on past what it is drawn to: what is left of it fades.)
        let there = if s.has >= 0.94 { 1.0 } else { ((1.0 - k) / 0.14 + 0.15).min(1.0) };
        p.line_segment([on_arc(c, R, a), on_arc(c, R - 7.0, a)], Stroke::new(1.5, if k < s.has { fill } else { alpha(idle(t), there) }));
    }
    for (k, ink) in others {
        p.circle_filled(on_arc(c, R + 7.0, at(k.clamp(0.0, 1.0))), 1.75, *ink);
    }
    if let Some(l) = lim {
        let a = at(l);
        p.line_segment([on_arc(c, R + 2.0, a), on_arc(c, R - 11.0, a)], Stroke::new(1.75, t.text2));
        put(p, on_arc(c, R - 22.0, a) + vec2(3.0, 2.0), Align2::CENTER_CENTER, galley(ui, limit, sans(11.0, 600), t.text2));
    }
    let a = at(s.has.clamp(0.0, 1.0));
    // The needle, its ends rounded.
    const HALF: f32 = 2.0;
    let (tip, tail) = (on_arc(c, R + 3.0 - HALF, a), on_arc(c, R - 12.0 + HALF, a));
    let mut out: Vec<Pos2> = vec![];
    for (end, turn) in [(tip, 0.0), (tail, PI)] {
        // (Half round, from one side of it to the other.)
        out.extend((0..=10).map(|i| {
            let b = a - FRAC_PI_2 + turn + PI * i as f32 / 10.0;
            on_arc(end, HALF, b)
        }));
    }
    p.add(Shape::convex_polygon(out, fill, Stroke::NONE));
}

// ---------------------------------------------------------------- how much of it is at each value

/// A scale of ticks in its own colours, each as tall as there is much of the part there. Where
/// there is none of it the scale is still to be read: they are only short, and faint.
pub fn spread(p: &Painter, r: Rect, much: &[f32], ink: impl Fn(f32) -> Color32) {
    const LEAST: f32 = 3.5;
    let most = much.iter().copied().fold(0.0, f32::max).max(1e-12);
    let w = r.width() / much.len() as f32;
    for (i, m) in much.iter().enumerate() {
        // (By its root: what little is stressed most is what matters.)
        let tall = LEAST + (m / most).sqrt() * (r.height() - LEAST);
        let x = r.left() + (i as f32 + 0.5) * w;
        let c = ink((i as f32 + 0.5) / much.len() as f32);
        p.rect_filled(Rect::from_min_max(pos2(x - 0.31 * w, r.bottom() - tall), pos2(x + 0.31 * w, r.bottom())), 1.0, if *m > 0.0 { c } else { alpha(c, 0.4) });
    }
}

/// The speeds something rings at, as peaks on a scale of tens, and what they are held to: the
/// slowest, which is what is held to it, in `first`.
pub fn rings(ui: &Ui, p: &Painter, t: &Theme, r: Rect, hz: &[f64], need: Option<(f64, bool)>, first: Color32, bad: Color32) {
    let all = || hz.iter().copied().chain(need.map(|n| n.0));
    let (lo, hi) = (all().fold(f64::MAX, f64::min) * 0.6, all().fold(0.0, f64::max) * 1.35);
    let at = |f: f64| ((f / lo).ln() / (hi / lo).ln()) as f32;
    let base = r.bottom() - 16.0;
    let tall = base - r.top() - 5.0;
    let n = (r.width() / 3.5) as usize;
    let x = |k: f32| r.left() + r.width() * k;
    // Where it may not ring, and the limit that is the end of it.
    if let Some((l, less)) = need {
        let edge = x(at(l));
        let (a, b) = if less { (edge, r.right()) } else { (r.left(), edge) };
        let top = r.top();
        p.rect_filled(Rect::from_min_max(pos2(a, top), pos2(b, base + 2.0)), 5.0, alpha(t.bg3, 0.75));
        p.add(Shape::dashed_line(&[pos2(edge, top), pos2(edge, base + 2.0)], Stroke::new(1.5, t.text2), 3.0, 2.5));
    }
    // (Each peak on a tick, so that its two sides are alike.)
    let peak = |f: f64| (at(f) * n as f32).round() / n as f32;
    let out = |f: f64| need.is_some_and(|(l, less)| if less { f > l } else { f < l });
    for i in 0..=n {
        let k = i as f32 / n as f32;
        let f = lo * (hi / lo).powf(k as f64);
        // (Each way it rings, the slower the further it swings.)
        let h: f32 = hz.iter().enumerate().map(|(j, own)| (0.86f32).powi(j as i32) / (1.0 + ((k - peak(*own)) * n as f32 / 0.85).powi(2))).fold(0.0, f32::max);
        let near = hz.iter().any(|own| (k - peak(*own)).abs() < 1.5 / n as f32);
        let c = if near && out(hz.iter().copied().min_by(|a, b| (at(*a) - k).abs().total_cmp(&(at(*b) - k).abs())).unwrap_or(f)) { bad } else if near && hz.first().is_some_and(|own| (k - peak(*own)).abs() < 1.5 / n as f32) { first } else if near { t.text } else { idle(t) };
        p.line_segment([pos2(x(k), base), pos2(x(k), base - 4.0 - (tall - 4.0) * h)], Stroke::new(1.5, c));
    }
    let mut end = f32::MIN;
    for (i, own) in hz.iter().enumerate() {
        let g = galley(ui, crate::simulation::hz(*own), sans(10.5, if i == 0 { 650 } else { 500 }), if i == 0 { t.text } else { t.text2 });
        let left = (x(at(*own)) - g.size().x / 2.0).clamp(r.left(), r.right() - g.size().x);
        if left > end + 6.0 {
            end = put(p, pos2(left, r.bottom()), Align2::LEFT_BOTTOM, g).right();
        }
    }
}

// ---------------------------------------------------------------- turned by hand

/// What a joint is turned with: a protractor as wide as it really turns.
pub struct Turn<'a> {
    pub range: (f32, f32),
    /// It turns round and round.
    pub endless: bool,
    pub step: f32,
    /// Where it runs into something.
    pub marks: &'a [(f32, f32)],
    pub mark: Color32,
}

impl Turn<'_> {
    /// From where to where it turns, how wide that is drawn, and the angle it starts at.
    fn laid(&self) -> (f32, f32, f32, f32) {
        let (lo, hi) = if self.endless { (0.0, 360.0) } else { self.range };
        // As it really turns, where that fits; the middle of it up.
        let wide = if self.endless { TAU } else { (hi - lo).max(1e-3).to_radians().min(1.6 * PI) };
        (lo, hi, wide, if self.endless { FRAC_PI_2 } else { FRAC_PI_2 + wide / 2.0 })
    }

    /// Across its ring at `v` degrees, from without to within.
    pub fn across(&self, c: Pos2, r: f32, v: f32) -> (Pos2, Pos2) {
        let (lo, hi, wide, from) = self.laid();
        let v = if self.endless { v.rem_euclid(360.0) } else { v.clamp(lo, hi) };
        let a = from - wide * (v - lo) / (hi - lo).max(1e-3);
        let (out, within) = if r < 40.0 { (1.5, 6.5) } else { (3.0, 12.0) };
        (on_arc(c, r + out, a), on_arc(c, r - within, a))
    }
}

/// The dial, round `c`: the ring is dragged, a click on the ticks goes there, the arrows go a step
/// (and with shift ten). `at` is in degrees.
pub fn turn(ui: &mut Ui, t: &Theme, c: Pos2, r: f32, id: Id, at: &mut f32, of: &Turn<'_>) -> Response {
    let (lo, hi, wide, from) = of.laid();
    let span = (hi - lo).max(1e-3);
    let angle = |v: f32| from - wide * (v - lo) / span;
    let small = r < 40.0;
    // (No more than what is drawn of it, and room for a finger round that.)
    let face = if wide > PI {
        Rect::from_center_size(c, egui::Vec2::splat(2.0 * r + 8.0))
    } else {
        let half = wide / 2.0;
        Rect::from_min_max(pos2(c.x - r * half.sin() - 10.0, c.y - r - 8.0), pos2(c.x + r * half.sin() + 10.0, c.y - r * half.cos() + 12.0))
    };
    let mut resp = ui.interact(face, id, Sense::click_and_drag());
    let shown = if of.endless { at.rem_euclid(360.0) } else { *at };
    if (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
        && let Some(q) = resp.interact_pointer_pos()
        && (q - c).length() > 0.25 * r
    {
        let a = (c.y - q.y).atan2(q.x - c.x);
        let mut back = from - a;
        // (Past an end it stays there, whichever way round that is come to.)
        let free = TAU - wide;
        while back < -free / 2.0 {
            back += TAU;
        }
        while back > wide + free / 2.0 {
            back -= TAU;
        }
        let v = lo + span * (back / wide).clamp(0.0, 1.0);
        let v = (v / of.step).round() * of.step;
        *at = if of.endless { *at + (v - shown + 180.0).rem_euclid(360.0) - 180.0 } else { v.clamp(lo, hi) };
        resp.mark_changed();
    }
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    let keyed = ui.memory(|m| m.has_focus(id));
    if keyed {
        // (Or an arrow goes to the next control.)
        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        let (by, ten) = ui.input(|i| {
            let by = i.num_presses(egui::Key::ArrowRight) as f32 + i.num_presses(egui::Key::ArrowUp) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32 - i.num_presses(egui::Key::ArrowDown) as f32;
            (by, i.modifiers.shift)
        });
        if by != 0.0 {
            let v = *at + by * of.step * if ten { 10.0 } else { 1.0 };
            *at = if of.endless { v } else { v.clamp(lo, hi) };
            resp.mark_changed();
        }
    }
    let held = resp.is_pointer_button_down_on() || resp.dragged();
    let near = widgets::anim(ui, id.with("near"), resp.hovered() || held, 0.15);
    let taken = widgets::anim(ui, id.with("taken"), held, 0.12);
    let shown = if of.endless { at.rem_euclid(360.0) } else { *at };
    let p = ui.painter();
    // A tick each so many degrees, a longer one each five of those.
    let every = [1.0, 2.0, 5.0, 10.0, 15.0].into_iter().find(|e| r * wide * e / span >= 5.0).unwrap_or(30.0);
    let hit = |v: f32| of.marks.iter().any(|(a, b)| (*a - 1e-3..=*b + 1e-3).contains(&v));
    let n = (span / every).round() as i32;
    for i in 0..=n {
        let v = lo + i as f32 * span / n as f32;
        let long = i % 5 == 0 || i == n && !of.endless;
        let on = !of.endless && v <= shown;
        let ink = if hit(v) { of.mark } else if on { t.text } else { idle(t) };
        let a = angle(v);
        // (The ones by the ring lean away from it as it goes by.)
        let by = (1.0 - ((v - shown).abs() / (every * 3.0)).min(1.0)) * if small { 0.0 } else { 2.0 } * near;
        p.line_segment([on_arc(c, r - by, a), on_arc(c, r - by - if small { if long { 5.0 } else { 3.5 } } else if long { 9.0 } else { 6.0 }, a)], Stroke::new(1.5, ink));
    }
    let a = angle(shown.clamp(lo, hi));
    let ink = if hit(shown) { of.mark } else { t.text };
    let at_ring = on_arc(c, r - if small { 2.5 } else { 4.0 }, a);
    let size = if small { 5.5 } else { 7.0 };
    if near > 0.0 {
        p.circle_filled(at_ring, size + 4.0 * near, alpha(ink, 0.12 * near));
    }
    knob(p, t, at_ring, size + 0.5 * near + 0.7 * taken, ink);
    if keyed && !held {
        p.circle_stroke(at_ring, size + 3.5, Stroke::new(1.5, alpha(ink, 0.6)));
    }
    if held {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_factor_is_half_way_at_what_it_needs_and_never_off_the_dial() {
        assert_eq!(factor(1.5, 1.5), 0.5);
        assert_eq!(factor(0.0, 2.0), 0.0);
        assert!(factor(1e9, 2.0) <= 1.0);
        // Each step on counts for less.
        assert!(factor(2.0, 2.0) - factor(1.0, 2.0) > 3.0 * (factor(11.0, 2.0) - factor(10.0, 2.0)));
    }
}
