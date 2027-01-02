//! The shared widget kit: pills, icon buttons, segmented controls, fields,
//! menus and toggles, drawn by hand to match the old app's CSS.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Galley, Id, Painter, Pos2, Rect, Response, Sense, Shadow, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::theme::{Theme, alpha, mix, sans};

// ---------------------------------------------------------------- theme access

pub fn theme(ctx: &egui::Context) -> Theme {
    ctx.data(|d| d.get_temp::<Theme>(Id::NULL)).unwrap_or_else(Theme::light)
}

pub fn set_theme(ctx: &egui::Context, t: Theme) {
    ctx.data_mut(|d| d.insert_temp(Id::NULL, t));
}

// ---------------------------------------------------------------- animation

// The old app's motion is CSS transitions and keyframes plus a few Svelte
// transitions. Everything here runs on one clock (`elapsed`) so the screenshot
// harness can freeze it (`PLOCEUS_FREEZE=<seconds>`), and asks for repaints only
// while something moves.

/// CSS `cubic-bezier(x1, y1, x2, y2)` at `t`, solved like Chromium (Newton,
/// then bisection). y may overshoot 0..1 (`--spring`).
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) as f64;
    if t <= 0.0 || t >= 1.0 {
        return t as f32;
    }
    let (x1, y1, x2, y2) = (x1 as f64, y1 as f64, x2 as f64, y2 as f64);
    let (cx, cy) = (3.0 * x1, 3.0 * y1);
    let (bx, by) = (3.0 * (x2 - x1) - cx, 3.0 * (y2 - y1) - cy);
    let (ax, ay) = (1.0 - cx - bx, 1.0 - cy - by);
    let x = |s: f64| ((ax * s + bx) * s + cx) * s;
    let dx = |s: f64| (3.0 * ax * s + 2.0 * bx) * s + cx;
    let mut s = t;
    let mut solved = false;
    for _ in 0..8 {
        let err = x(s) - t;
        if err.abs() < 1e-7 {
            solved = true;
            break;
        }
        let d = dx(s);
        if d.abs() < 1e-6 {
            break;
        }
        s -= err / d;
    }
    if !solved || !(0.0..=1.0).contains(&s) {
        let (mut lo, mut hi) = (0.0, 1.0);
        s = t;
        for _ in 0..60 {
            let v = x(s);
            if (v - t).abs() < 1e-7 {
                break;
            }
            if v < t { lo = s } else { hi = s }
            s = (lo + hi) / 2.0;
        }
    }
    (((ay * s + by) * s + cy) * s) as f32
}

/// CSS `--ease`: cubic-bezier(0.22, 1, 0.36, 1).
pub fn ease(t: f32) -> f32 {
    bezier(0.22, 1.0, 0.36, 1.0, t)
}

/// CSS `--spring`: cubic-bezier(0.34, 1.4, 0.64, 1); overshoots past 1.
pub fn spring(t: f32) -> f32 {
    bezier(0.34, 1.4, 0.64, 1.0, t)
}

/// CSS `ease`, the default when a transition names no timing function.
pub fn css_ease(t: f32) -> f32 {
    bezier(0.25, 0.1, 0.25, 1.0, t)
}

pub fn linear(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

/// Svelte's `cubicOut` (its `fly`, `slide` and `scale` transitions, `flip`).
pub fn cubic_out(t: f32) -> f32 {
    let f = t.clamp(0.0, 1.0) - 1.0;
    f * f * f + 1.0
}

/// The viewer's layout morph curve (easeInOutCubic).
pub fn cubic_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// three.js `MathUtils.smoothstep` (camera tweens, highlight fades).
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `PLOCEUS_FREEZE=<seconds>`: every animation reports this much time since it
/// started, so a screenshot shows motion mid-way.
pub fn freeze() -> Option<f32> {
    static F: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *F.get_or_init(|| std::env::var("PLOCEUS_FREEZE").ok().and_then(|s| s.parse().ok()))
}

/// Seconds since `at` on the animation clock.
pub fn elapsed(ctx: &egui::Context, at: f64) -> f32 {
    freeze().unwrap_or_else(|| (ctx.input(|i| i.time) - at) as f32)
}

/// A one-shot keyframe animation started at `at`: its eased progress (the curve
/// may overshoot), repainting until it ends. CSS `animation: x dur curve delay both`.
pub fn play(ctx: &egui::Context, at: f64, delay: f32, dur: f32, curve: fn(f32) -> f32) -> f32 {
    let el = elapsed(ctx, at) - delay;
    if el < dur {
        ctx.request_repaint();
    }
    if el <= 0.0 {
        return curve(0.0);
    }
    if dur <= 0.0 || el >= dur {
        return 1.0;
    }
    curve(el / dur)
}

/// When `present` last turned true (for keyframes an element plays as it is
/// created); None while absent.
pub fn appeared(ctx: &egui::Context, id: Id, present: bool) -> Option<f64> {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        if !present {
            d.remove::<f64>(id.with("appeared"));
            return None;
        }
        Some(*d.get_temp_mut_or_insert_with(id.with("appeared"), || now))
    })
}

/// A Svelte `transition:` (intro and outro): `Some(t)` while the element shows or
/// plays out, with t going 0 → `curve` → 1 as `on` turns true and back to 0 as it
/// turns false (Svelte's outro runs `1 - curve(p)`); a reversal mid-way starts
/// from where it is, over the matching share of `dur`. `None` once it is gone.
/// An element already on at the first call plays its intro, as one mounted by a
/// state change does; see `transition_local` for one that mounts with its parent.
pub fn transition(ctx: &egui::Context, id: Id, on: bool, dur: f32, curve: fn(f32) -> f32) -> Option<f32> {
    transition_with(ctx, id, on, dur, curve, true)
}

/// `transition` for an element mounted along with its block: Svelte transitions
/// are local, so one present from the start shows at once.
pub fn transition_local(ctx: &egui::Context, id: Id, on: bool, dur: f32, curve: fn(f32) -> f32) -> Option<f32> {
    transition_with(ctx, id, on, dur, curve, false)
}

fn transition_with(ctx: &egui::Context, id: Id, on: bool, dur: f32, curve: fn(f32) -> f32, mount_intro: bool) -> Option<f32> {
    #[derive(Clone, Copy)]
    struct Tr {
        on: bool,
        start: f64,
        from: f32,
    }
    let id = id.with("svelte-transition");
    let now = ctx.input(|i| i.time);
    let at = |tr: &Tr| -> (f32, bool) {
        let span = dur * if tr.on { 1.0 - tr.from } else { tr.from };
        let el = elapsed(ctx, tr.start);
        if span <= 0.0 || el >= span {
            return (if tr.on { 1.0 } else { 0.0 }, false);
        }
        let k = curve((el / span).max(0.0));
        (if tr.on { tr.from + (1.0 - tr.from) * k } else { tr.from * (1.0 - k) }, true)
    };
    let tr = match ctx.data(|d| d.get_temp::<Tr>(id)) {
        Some(tr) if tr.on == on => tr,
        Some(tr) => {
            let (cur, _) = at(&tr);
            Tr { on, start: now, from: cur }
        }
        // First sighting: on and shown at once, on and playing in, or not there.
        None if on && !mount_intro => Tr { on, start: f64::NEG_INFINITY, from: 1.0 },
        None => Tr { on, start: if on { now } else { f64::NEG_INFINITY }, from: 0.0 },
    };
    ctx.data_mut(|d| d.insert_temp(id, tr));
    let (t, running) = at(&tr);
    if running {
        ctx.request_repaint();
    }
    (on || running).then_some(t)
}

/// Svelte's `slide` also fades: `opacity: min(t * 20, 1)`.
pub fn slide_opacity(t: f32) -> f32 {
    (t * 20.0).min(1.0)
}

/// A running CSS transition of one number.
#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
    dur: f32,
    delay: f32,
    curve: fn(f32) -> f32,
    /// CSS "reversing-adjusted start value" and "reversing shortening factor".
    rs_start: f32,
    rs_factor: f32,
}

impl Tween {
    /// (value, eased progress, running)
    fn at(&self, now: f64) -> (f32, f32, bool) {
        if self.start == f64::NEG_INFINITY {
            return (self.to, 1.0, false);
        }
        let el = freeze().unwrap_or((now - self.start) as f32) - self.delay;
        if el <= 0.0 {
            return (self.from, 0.0, true);
        }
        if self.dur <= 0.0 || el >= self.dur {
            return (self.to, 1.0, false);
        }
        let e = (self.curve)(el / self.dur);
        (self.from + (self.to - self.from) * e, e, true)
    }
}

/// A CSS transition: the value eases towards `target` over `secs` (after
/// `delay`) along `curve`, from wherever it is when the target changes. Going
/// back before it arrives is shortened the way CSS does. The first call jumps.
pub fn tween_full(ctx: &egui::Context, id: Id, target: f32, secs: f32, delay: f32, curve: fn(f32) -> f32) -> f32 {
    let id = id.with("tween");
    let now = ctx.input(|i| i.time);
    let (v, running) = ctx.data_mut(|d| {
        let tw = d.get_temp_mut_or_insert_with(id, || Tween {
            from: target,
            to: target,
            start: f64::NEG_INFINITY,
            dur: 0.0,
            delay: 0.0,
            curve,
            rs_start: target,
            rs_factor: 1.0,
        });
        if tw.to != target {
            let (cur, e, running) = tw.at(now);
            let reversing = running && target == tw.rs_start;
            let (factor, rs_start) = if reversing { ((e * tw.rs_factor + 1.0 - tw.rs_factor).clamp(0.0, 1.0), tw.to) } else { (1.0, cur) };
            *tw = Tween { from: cur, to: target, start: now, dur: secs * factor, delay, curve, rs_start, rs_factor: factor };
        }
        let (v, _, running) = tw.at(now);
        (v, running)
    });
    if running {
        ctx.request_repaint();
    }
    v
}

/// `tween_full` without a delay.
pub fn tween(ctx: &egui::Context, id: Id, target: f32, secs: f32, curve: fn(f32) -> f32) -> f32 {
    tween_full(ctx, id, target, secs, 0.0, curve)
}

/// A figure with its unit on its way to a new one: "45.3 MPa" counts to "30.2 MPa". What is no
/// figure, or is in another unit than the last, is just put there.
pub fn counted(ctx: &egui::Context, id: Id, text: &str) -> String {
    let end = text.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))).unwrap_or(text.len());
    let (number, unit) = text.split_at(end);
    let Ok(to) = number.replace(',', "").parse::<f32>() else { return text.into() };
    let now = tween(ctx, id.with(("counted", unit)), to, 0.4, ease);
    if now == to {
        return text.into();
    }
    let places = number.split_once('.').map_or(0, |x| x.1.len());
    let said = format!("{now:.places$}");
    let whole = said.find('.').unwrap_or(said.len());
    let from = said.starts_with('-') as usize;
    let mut out = String::new();
    for (i, c) in said.char_indices() {
        if i > from && i < whole && (whole - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out + unit
}

/// Jump a tween to `value` (CSS `transition: none` for this change).
pub fn tween_set(ctx: &egui::Context, id: Id, value: f32) {
    ctx.data_mut(|d| {
        d.insert_temp(
            id.with("tween"),
            Tween { from: value, to: value, start: f64::NEG_INFINITY, dur: 0.0, delay: 0.0, curve: linear, rs_start: value, rs_factor: 1.0 },
        )
    });
}

/// Hover for `transition: background 0.15s, color 0.15s` (CSS `ease`).
pub fn hover_css(ui: &Ui, resp: &Response) -> f32 {
    anim_with(ui, resp.id.with("hover-css"), resp.hovered(), 0.15, css_ease)
}

/// 0→1 as `on` turns true, over `secs` with `--ease` (and back the same way).
/// A text and how far in it is, as it changes: one that says another thing fades over from the one
/// before, one that only has other figures takes its place (for those to count).
pub fn swapped(ctx: &egui::Context, id: Id, text: &str) -> (String, f32) {
    const OUT: f64 = 0.12;
    const IN: f64 = 0.22;
    let kind = |s: &str| s.chars().filter(|c| !c.is_ascii_digit() && !matches!(c, '.' | ',')).collect::<String>();
    let now = ctx.input(|i| i.time);
    let (was, since) = ctx.data_mut(|d| {
        let (is, was, since) = d.get_temp_mut_or_insert_with(id.with("swapped"), || (text.to_string(), String::new(), f64::NEG_INFINITY));
        if is != text {
            if kind(is) != kind(text) {
                (*was, *since) = (is.clone(), now);
            }
            *is = text.into();
        }
        (was.clone(), *since)
    });
    let gone = now - since;
    if gone < OUT + IN {
        ctx.request_repaint();
    }
    if gone < OUT { (was, 1. - (gone / OUT) as f32) } else { (text.into(), ease(((gone - OUT) / IN).min(1.) as f32)) }
}

pub fn anim(ui: &Ui, id: Id, on: bool, secs: f32) -> f32 {
    tween(ui.ctx(), id, if on { 1.0 } else { 0.0 }, secs, ease)
}

/// `anim` with any curve.
pub fn anim_with(ui: &Ui, id: Id, on: bool, secs: f32, curve: fn(f32) -> f32) -> f32 {
    tween(ui.ctx(), id, if on { 1.0 } else { 0.0 }, secs, curve)
}

/// A CSS colour transition (`transition: background 0.15s`): eases from the
/// colour shown when `target` changes.
pub fn tween_color(ctx: &egui::Context, id: Id, target: Color32, secs: f32, curve: fn(f32) -> f32) -> Color32 {
    #[derive(Clone, Copy)]
    struct C {
        from: Color32,
        to: Color32,
        start: f64,
    }
    let cid = id.with("tween-color");
    let now = ctx.input(|i| i.time);
    let at = |c: &C| -> (Color32, bool) {
        if c.start == f64::NEG_INFINITY {
            return (c.to, false);
        }
        let el = elapsed(ctx, c.start);
        if secs <= 0.0 || el >= secs {
            return (c.to, false);
        }
        (lerp_color(c.from, c.to, curve((el / secs).max(0.0))), true)
    };
    let mut c = ctx.data(|d| d.get_temp::<C>(cid)).unwrap_or(C { from: target, to: target, start: f64::NEG_INFINITY });
    if c.to != target {
        let (cur, _) = at(&c);
        c = C { from: cur, to: target, start: now };
        ctx.data_mut(|d| d.insert_temp(cid, c));
    } else if c.start == f64::NEG_INFINITY {
        ctx.data_mut(|d| d.insert_temp(cid, c));
    }
    let (v, running) = at(&c);
    if running {
        ctx.request_repaint();
    }
    v
}

/// Hover fade used by `.btn` and `.icon-btn` (0.18s `--ease`).
pub fn hover(ui: &Ui, resp: &Response) -> f32 {
    anim(ui, resp.id.with("hover"), resp.hovered(), 0.18)
}

/// How long the ring round a button that is pressed is there at least: a quick click shows it too.
const RING: f64 = 0.18;

/// The ring round a button while it is pressed, a little off its edge: it fades in and out, and
/// stays where it is. (So it is drawn outside of what makes the button smaller.) `r` and `round`
/// are the button's own.
pub fn ring(p: &Painter, resp: &Response, r: Rect, round: f32, color: Color32) {
    let ctx = p.ctx();
    let id = resp.id.with("ring");
    let now = ctx.input(|i| i.time);
    let down = resp.is_pointer_button_down_on() || resp.clicked();
    // (When it was pressed, and whether it still was the last time.)
    let (since, was) = ctx.data(|d| d.get_temp::<(f64, bool)>(id)).unwrap_or((f64::NEG_INFINITY, false));
    let since = if down && !was { now } else { since };
    if down != was {
        ctx.data_mut(|d| d.insert_temp(id, (since, down)));
    }
    let left = since + RING - now;
    let on = down || left > 0.0;
    if on && !down {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    let k = tween(ctx, id, if on { 1.0 } else { 0.0 }, if on { 0.16 } else { 0.3 }, css_ease);
    if k <= 0.0 {
        return;
    }
    // (It may stand out of what the button just fits in, but not where that is scrolled half away.)
    let clip = p.clip_rect();
    let mut p = p.clone();
    if clip.expand(1.0).contains_rect(r) {
        p.set_clip_rect(clip.expand(5.0));
    }
    // (As a line: a rectangle's corners have a whole radius, and show where they meet.)
    p.add(egui::Shape::closed_line(outline(r.expand(3.5), round + 3.5), Stroke::new(2.0, alpha(color, k))));
}

/// The outline of `r` with its corners `round`, clockwise from the right end of its top.
fn outline(r: Rect, round: f32) -> Vec<Pos2> {
    const STEPS: usize = 12;
    let round = round.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let mid = r.shrink(round);
    let mut to = Vec::with_capacity(4 * (STEPS + 1));
    for (i, c) in [mid.right_top(), mid.right_bottom(), mid.left_bottom(), mid.left_top()].into_iter().enumerate() {
        for n in 0..=STEPS {
            let a = (i as f32 - 1.0 + n as f32 / STEPS as f32) * std::f32::consts::FRAC_PI_2;
            to.push(c + round * vec2(a.cos(), a.sin()));
        }
    }
    // (Where a side has no length, two of them are in one place.)
    to.dedup_by(|a, b| a.distance(*b) < 1e-3);
    if to.len() > 1 && to[0].distance(to[to.len() - 1]) < 1e-3 {
        to.pop();
    }
    to
}

/// Paint with `add` scaled by `s` about `center` (CSS `transform: scale()`),
/// text and icons included. Visual only: input is not transformed.
pub fn scaled<R>(ui: &mut Ui, center: Pos2, s: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    if (s - 1.0).abs() < 1e-4 {
        return add(ui);
    }
    let tf = egui::emath::TSTransform::new(center.to_vec2() * (1.0 - s), s);
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let from = ctx.graphics_mut(|g| g.entry(layer).next_idx());
    let out = ui.with_visual_transform(tf, add).inner;
    // (What is in it goes smoothly, not from pixel to pixel.)
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        for i in from.0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(i), |s| smooth(&mut s.shape));
        }
    });
    out
}

fn smooth(s: &mut egui::Shape) {
    match s {
        egui::Shape::Rect(r) => r.round_to_pixels = Some(false),
        egui::Shape::Vec(all) => all.iter_mut().for_each(smooth),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_goes_round_a_button_evenly() {
        // A round one is a circle, and one with small corners keeps its sides.
        let r = Rect::from_min_size(pos2(10.3, 7.6), vec2(34.0, 34.0));
        let to = outline(r, 17.0);
        assert!(to.iter().all(|p| (p.distance(r.center()) - 17.0).abs() < 1e-3));
        assert!(to.windows(2).all(|w| w[0].distance(w[1]) > 0.1) && to[0].distance(to[to.len() - 1]) > 0.1);
        let wide = Rect::from_min_size(pos2(0.0, 0.0), vec2(80.5, 30.0));
        let around = Rect::from_points(&outline(wide, 7.0));
        assert!(around.expand(1e-3).contains_rect(wide) && wide.expand(1e-3).contains_rect(around));
    }

    #[test]
    fn a_figure_counts_to_its_next_value() {
        let ctx = egui::Context::default();
        let at = |time: f64, text: &str| {
            let mut out = String::new();
            let input = egui::RawInput { time: Some(time), ..Default::default() };
            ctx.run_ui(input, |ui| out = counted(ui.ctx(), Id::unique("figure"), text)).textures_delta.clear();
            out
        };
        assert_eq!(at(0., "1,477 MPa"), "1,477 MPa");
        at(1., "998 MPa");
        let mid = at(1.1, "998 MPa");
        let n: f32 = mid.trim_end_matches(" MPa").replace(',', "").parse().unwrap();
        assert!(n > 998. && n < 1477. && mid.contains(',') == (n >= 1000.), "{mid}");
        assert_eq!(at(3., "998 MPa"), "998 MPa");
        // Another unit is another figure, and words are only words.
        assert_eq!((at(3.1, "2.6 mm"), at(3.2, "Not solved")), ("2.6 mm".into(), "Not solved".into()));
    }


    #[test]
    fn ease_matches_chromium() {
        // Chromium's cubic-bezier(0.22, 1, 0.36, 1).
        assert!((ease(0.5) - 0.9614).abs() < 5e-4, "{}", ease(0.5));
        assert!((ease(0.1) - 0.4011).abs() < 5e-4, "{}", ease(0.1));
        assert!((ease(0.3) - 0.8322).abs() < 5e-4, "{}", ease(0.3));
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        // CSS `ease` at 0.5 is 0.8024; `--spring` overshoots.
        assert!((css_ease(0.5) - 0.8024).abs() < 5e-4, "{}", css_ease(0.5));
        let peak = (0..=100).map(|i| spring(i as f32 / 100.0)).fold(0.0f32, f32::max);
        assert!(peak > 1.05 && peak < 1.15, "{peak}");
        assert!((bezier(0.0, 0.0, 0.58, 1.0, 0.5) - 0.6847).abs() < 5e-4, "{}", bezier(0.0, 0.0, 0.58, 1.0, 0.5));
    }
}

/// Linear colour interpolation.
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    mix(b, t, a)
}

// ---------------------------------------------------------------- painting

pub fn shadows(painter: &Painter, rect: Rect, radius: impl Into<CornerRadius> + Copy, list: &[Shadow]) {
    for s in list {
        painter.add(s.as_shape(rect, radius));
    }
}

/// A card: shadow, fill and 1px inside border.
pub fn card(painter: &Painter, rect: Rect, radius: f32, fill: Color32, border: Option<Color32>, sh: &[Shadow]) {
    shadows(painter, rect, cr(radius), sh);
    painter.rect(rect, cr(radius), fill, border.map(|c| Stroke::new(1.0, c)).unwrap_or(Stroke::NONE), StrokeKind::Inside);
}

/// CSS `backdrop-filter: blur(blur px)` under a surface floating over a 3D view:
/// the blurred view, clipped to `rect`'s rounded corners. Paint the surface's
/// translucent fill after it. (Full-page modals use `backdrop::modal_backdrop`.)
pub fn backdrop_blur(painter: &Painter, rect: Rect, radius: f32, blur: f32) {
    crate::backdrop::paint(painter, rect, cr(radius), blur);
}

/// `card` over a 3D view with `backdrop-filter: blur(blur px)`: shadow, blurred
/// backdrop, then the translucent fill and border.
#[allow(clippy::too_many_arguments)]
pub fn card_blur(painter: &Painter, rect: Rect, radius: f32, fill: Color32, border: Option<Color32>, sh: &[Shadow], blur: f32) {
    shadows(painter, rect, cr(radius), sh);
    backdrop_blur(painter, rect, radius, blur);
    painter.rect(rect, cr(radius), fill, border.map(|c| Stroke::new(1.0, c)).unwrap_or(Stroke::NONE), StrokeKind::Inside);
}

pub fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

// ---------------------------------------------------------------- text

pub fn galley(ui: &Ui, text: impl Into<String>, font: FontId, color: Color32) -> Arc<Galley> {
    ui.painter().layout_no_wrap(text.into(), font, color)
}

/// Text with CSS letter-spacing in em.
pub fn galley_ls(ui: &Ui, text: &str, font: FontId, color: Color32, letter_em: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    let size = font.size;
    job.append(text, 0.0, TextFormat { font_id: font, color, extra_letter_spacing: letter_em * size, ..Default::default() });
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The small capitals over what is under one day, or in one folder.
pub fn caps(ui: &Ui, text: &str, t: &Theme) -> Arc<Galley> {
    galley_ls(ui, &text.to_uppercase(), sans(11.5, 600), t.muted, 0.4 / 11.5)
}

/// Wrapped text with a row height (CSS line-height in px).
pub fn galley_lh(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, line_height: f32, max_rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, TextFormat { font_id: font, color, line_height: Some(line_height), ..Default::default() });
    job.wrap = TextWrapping { max_width: width, max_rows, break_anywhere: false, overflow_character: Some('…') };
    ui.fonts_mut(|f| f.layout_job(job))
}

/// One line, cut with an ellipsis to `width`.
pub fn galley_elide(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat { font_id: font, color, ..Default::default() });
    job.wrap = TextWrapping { max_width: width.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.fonts_mut(|f| f.layout_job(job))
}

/// What came of a [`search`] this frame.
pub struct Searched {
    pub edit: Response,
    /// Its cross was clicked: what was typed is gone, or there was nothing to clear.
    pub cleared: bool,
    pub close: bool,
}

/// A search over the width of `r`, as every search in the app is: the glass, the words, and once
/// there are some a cross that clears them. `closes`: with none it is a way out.
pub fn search(ui: &mut Ui, r: Rect, id: Id, text: &mut String, hint: &str, closes: bool) -> Searched {
    let t = theme(ui.ctx());
    let cy = r.center().y;
    icons::paint(ui.painter(), icons::SEARCH, pos2(r.left() + 23.0, cy), 16.0, t.muted);
    let field = Rect::from_min_max(pos2(r.left() + 42.0, r.top() + 2.0), pos2(r.right() - 44.0, r.bottom() - 2.0));
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(crate::theme::sans(14.0, 440))
        .text_color(t.text)
        .hint_text(egui::RichText::new(hint).color(t.muted).font(crate::theme::sans(14.0, 440)))
        .align(Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO);
    let edit = ui.put(field, edit);
    let some = !text.is_empty();
    let (mut cleared, mut close) = (false, false);
    let k = anim(ui, id.with("cross"), some || closes, 0.14);
    if k > 0.0 {
        ui.scope(|ui| {
            ui.multiply_opacity(k);
            let x = IconBtn::new(icons::icon(icons::X)).ghost().size(28.0).icon_size(15.0).show(ui, pos2(r.right() - 24.0, cy), id.with("x"));
            if x.on_hover_text(if some { "Clear" } else { "Close (Esc)" }).clicked() {
                (cleared, close) = (some, !some);
                text.clear();
            }
        });
    }
    if cleared {
        ui.ctx().memory_mut(|m| m.request_focus(id));
    }
    Searched { edit, cleared, close }
}

/// Paint a galley aligned at `pos`, returning its rect.
pub fn put(painter: &Painter, pos: Pos2, align: Align2, g: Arc<Galley>) -> Rect {
    let rect = align.anchor_size(pos, g.size());
    painter.galley(rect.min, g, Color32::PLACEHOLDER);
    rect
}

/// Text painted with alignment (shorthand).
pub fn text(ui: &Ui, painter: &Painter, pos: Pos2, align: Align2, s: &str, font: FontId, color: Color32) -> Rect {
    let g = galley(ui, s, font, color);
    put(painter, pos, align, g)
}

pub fn text_width(ui: &Ui, s: &str, font: FontId) -> f32 {
    galley(ui, s, font, Color32::WHITE).size().x
}

// ---------------------------------------------------------------- buttons

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// `.btn`: surface with a line border.
    Default,
    /// `.btn.primary`: ink fill.
    Primary,
    /// `.btn.ghost`
    Ghost,
    /// For what cannot be undone: red words on a light red ground.
    Danger,
}

pub struct Pill<'a> {
    pub label: &'a str,
    pub icon: Option<Icon>,
    pub icon_right: Option<Icon>,
    pub kind: Kind,
    pub height: f32,
    pub pad: f32,
    pub font: FontId,
    pub icon_size: f32,
    pub gap: f32,
    pub enabled: bool,
    pub active: bool,
    pub shadow: bool,
    /// It is a switch that is on: in the accent's own tint.
    pub on: Option<bool>,
    /// Rotation of the right icon (radians): the sort menu's chevron turns while open.
    pub icon_right_rot: f32,
    /// Where the icon is while it moves.
    pub icon_moved: icons::Moved,
    /// It is at what it does: its icon goes round, and a click does nothing.
    pub busy: bool,
}

impl<'a> Pill<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            icon_right: None,
            kind: Kind::Default,
            height: 34.0,
            pad: 15.0,
            font: sans(13.0, 560),
            icon_size: 15.0,
            gap: 7.0,
            enabled: true,
            active: false,
            shadow: false,
            on: None,
            icon_right_rot: 0.0,
            icon_moved: Default::default(),
            busy: false,
        }
    }
    pub fn primary(mut self) -> Self {
        self.kind = Kind::Primary;
        self
    }
    pub fn ghost(mut self) -> Self {
        self.kind = Kind::Ghost;
        self
    }
    pub fn danger(mut self) -> Self {
        self.kind = Kind::Danger;
        self
    }
    pub fn icon(mut self, i: impl Into<Icon>) -> Self {
        self.icon = Some(i.into());
        self
    }
    /// The icon, in motion.
    pub fn icon_moved(mut self, m: icons::Moved) -> Self {
        self.icon_moved = m;
        self
    }
    pub fn icon_right(mut self, i: impl Into<Icon>) -> Self {
        self.icon_right = Some(i.into());
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    pub fn pad(mut self, p: f32) -> Self {
        self.pad = p;
        self
    }
    pub fn font(mut self, f: FontId) -> Self {
        self.font = f;
        self
    }
    /// Between what is in it.
    pub fn gap(mut self, g: f32) -> Self {
        self.gap = g;
        self
    }
    pub fn icon_size(mut self, s: f32) -> Self {
        self.icon_size = s;
        self
    }
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    pub fn busy(mut self, b: bool) -> Self {
        self.busy = b;
        self
    }
    /// A switch, on or off. (What it says may change with that; it stays the same button.)
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    pub fn width(&self, ui: &Ui) -> f32 {
        let mut w = self.pad * 2.0;
        let mut parts = 0;
        if !self.label.is_empty() {
            w += text_width(ui, self.label, self.font.clone());
            parts += 1;
        }
        if self.icon.is_some() {
            w += self.icon_size;
            parts += 1;
        }
        if self.icon_right.is_some() {
            w += self.icon_size;
            parts += 1;
        }
        w + self.gap * (parts.max(1) - 1) as f32
    }

    pub fn show_at(self, ui: &mut Ui, pos: Pos2, align: Align2) -> Response {
        let size = vec2(self.width(ui), self.height);
        let rect = align.anchor_size(pos, size);
        self.show_in(ui, rect)
    }

    pub fn show_in(mut self, ui: &mut Ui, rect: Rect) -> Response {
        let t = theme(ui.ctx());
        let quiet = !self.enabled && !self.busy;
        if self.busy {
            self.enabled = false;
        }
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let id = ui.scope_id().with(("pill", if self.on.is_some() { "" } else { self.label }, rect.min.x as i32, rect.min.y as i32));
        let resp = ui.interact(rect, id, sense);
        // `.btn`: background, border, shadow, colour and transform ease over 0.18s;
        // `:active` scales the whole button to 0.97.
        let lit = self.enabled && (resp.hovered() || (self.active && self.kind == Kind::Default));
        let h = anim(ui, id.with("hover"), lit, 0.18);
        let press = anim(ui, id.with("press"), self.enabled && resp.is_pointer_button_down_on(), 0.18);
        let set = self.on.map_or(0.0, |on| anim(ui, id.with("on"), on, 0.18));
        let scale = 1.0 - 0.03 * press;
        let width = self.width(ui);
        scaled(ui, rect.center(), scale, |ui| {
            let r = rect;
            let p = ui.painter();
            let op = if quiet { 0.4 } else { 1.0 };
            let (fill, border, fg) = match self.kind {
                Kind::Default => (lerp_color(t.surface, t.bg2, h), t.line2, t.text),
                Kind::Primary => (lerp_color(t.accent, t.accent_hover, h), t.accent, t.on_accent),
                Kind::Ghost => (
                    lerp_color(Color32::TRANSPARENT, t.bg2, h),
                    Color32::TRANSPARENT,
                    lerp_color(t.text2, t.text, h),
                ),
                // (Light, the red is a little darker, to be read on its ground; dark, there is more of the ground.)
                Kind::Danger if t.dark => (alpha(t.bad, egui::lerp(0.14..=0.22, h)), Color32::TRANSPARENT, t.bad),
                Kind::Danger => (alpha(t.bad, egui::lerp(0.09..=0.16, h)), Color32::TRANSPARENT, lerp_color(t.bad, Color32::BLACK, 0.12)),
            };
            let (fill, border, fg) = (lerp_color(fill, lerp_color(t.accent_bg, alpha(t.accent, 0.22), h), set), lerp_color(border, alpha(t.accent, 0.4), set), lerp_color(fg, t.accent, set));
            if self.shadow {
                shadows(p, r, cr(r.height() / 2.0), &t.shadow_sm());
            }
            if self.kind == Kind::Primary && h > 0.0 {
                let s: Vec<Shadow> = t.shadow().into_iter().map(|mut s| {
                    s.color = alpha(s.color, h);
                    s
                }).collect();
                shadows(p, r, cr(r.height() / 2.0), &s);
            }
            p.rect(r, cr(r.height() / 2.0), alpha(fill, op), Stroke::new(1.0, alpha(border, op)), StrokeKind::Inside);
            let fg = alpha(fg, op);
            let content = width - self.pad * 2.0;
            let mut x = r.center().x - content / 2.0;
            let cy = r.center().y;
            if let Some(i) = self.icon {
                let at = pos2(x + self.icon_size / 2.0, cy);
                if self.busy {
                    spinner(ui, at, self.icon_size, fg);
                } else if self.icon_moved == icons::Moved::default() {
                    icons::paint(p, i, at, self.icon_size, fg);
                } else {
                    icons::paint_moved(p, i, at, self.icon_size, fg, self.icon_moved);
                }
                x += self.icon_size + self.gap;
            }
            if !self.label.is_empty() {
                let g = galley(ui, self.label, self.font.clone(), fg);
                let w = g.size().x;
                put(p, pos2(x, cy), Align2::LEFT_CENTER, g);
                x += w + self.gap;
            }
            if let Some(i) = self.icon_right {
                let c = if self.kind == Kind::Primary { fg } else { alpha(t.muted, op) };
                let at = pos2(x + self.icon_size / 2.0, cy);
                if self.icon_right_rot != 0.0 {
                    icons::paint_rotated(p, i, at, self.icon_size, c, self.icon_right_rot);
                } else {
                    icons::paint(p, i, at, self.icon_size, c);
                }
            }
        });
        ring(ui.painter(), &resp, rect, rect.height() / 2.0, if self.kind == Kind::Danger { t.bad } else { t.accent });
        if self.enabled {
            resp.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            resp
        }
    }
}

/// `.icon-btn`: a round 34px (or `size`) button with a centred icon.
pub struct IconBtn {
    pub icon: Icon,
    pub size: f32,
    pub icon_size: f32,
    pub active: bool,
    pub enabled: bool,
    pub color: Option<Color32>,
    pub hover_bg: Option<Color32>,
    pub bg: Option<Color32>,
    pub hover_color: Option<Color32>,
    /// Background/colour transition (`.icon-btn`: 0.18s `--ease`).
    pub secs: f32,
    pub curve: fn(f32) -> f32,
    /// `:active` scale (`.icon-btn`: 0.92); 1 for buttons without one.
    pub press: f32,
    /// A second icon over the first at some opacity (a part of the glyph fading).
    pub overlay: Option<(Icon, f32)>,
}

impl IconBtn {
    pub fn new(icon: impl Into<Icon>) -> Self {
        Self {
            icon: icon.into(),
            size: 34.0,
            icon_size: 16.0,
            active: false,
            enabled: true,
            color: None,
            hover_bg: None,
            bg: None,
            hover_color: None,
            secs: 0.18,
            curve: ease,
            press: 0.92,
            overlay: None,
        }
    }
    /// Drive's header `.ghost` buttons: `transition: background 0.16s, color 0.16s`, no press.
    pub fn ghost(mut self) -> Self {
        self.secs = 0.16;
        self.curve = css_ease;
        self.press = 1.0;
        self
    }
    pub fn size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }
    pub fn icon_size(mut self, s: f32) -> Self {
        self.icon_size = s;
        self
    }
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    pub fn color(mut self, c: Color32) -> Self {
        self.color = Some(c);
        self
    }
    pub fn hover_bg(mut self, c: Color32) -> Self {
        self.hover_bg = Some(c);
        self
    }
    pub fn bg(mut self, c: Color32) -> Self {
        self.bg = Some(c);
        self
    }

    pub fn show(self, ui: &mut Ui, center: Pos2, salt: impl std::hash::Hash + std::fmt::Debug) -> Response {
        let t = theme(ui.ctx());
        let rect = Rect::from_center_size(center, Vec2::splat(self.size));
        let id = ui.scope_id().with(("iconbtn", salt));
        let resp = ui.interact(rect, id, if self.enabled { Sense::click() } else { Sense::hover() });
        let hovered = self.enabled && resp.hovered();
        let base = self.bg.unwrap_or(if self.active { t.bg3 } else { Color32::TRANSPARENT });
        let lit_bg = self.hover_bg.unwrap_or(if self.active { t.bg3 } else { t.bg2 });
        let base_fg = self.color.unwrap_or(if self.active { t.text } else { t.text2 });
        let lit_fg = self.hover_color.unwrap_or(if self.color.is_some() { base_fg } else { t.text });
        // Hover and `.active` both go through the background/colour transition.
        let fill = tween_color(ui.ctx(), id.with("bg"), if hovered { lit_bg } else { base }, self.secs, self.curve);
        let fg = tween_color(ui.ctx(), id.with("fg"), if hovered { lit_fg } else { base_fg }, self.secs, self.curve);
        let press = if self.press < 1.0 { anim(ui, id.with("press"), self.enabled && resp.is_pointer_button_down_on(), 0.18) } else { 0.0 };
        let s = 1.0 - (1.0 - self.press) * press;
        let fg = if self.enabled { fg } else { alpha(fg, 0.35) };
        scaled(ui, center, s, |ui| {
            let p = ui.painter();
            p.rect_filled(rect, cr(self.size / 2.0), fill);
            icons::paint(p, self.icon, center, self.icon_size, fg);
            if let Some((ic, a)) = self.overlay.filter(|o| o.1 > 0.0) {
                icons::paint(p, ic, center, self.icon_size, alpha(fg, a));
            }
        });
        ring(ui.painter(), &resp, rect, self.size / 2.0, t.accent);
        if self.enabled {
            resp.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            resp
        }
    }
}

// ---------------------------------------------------------------- tabs

/// The pill under the option that is on, in tabs and switches alike.
fn picked(p: &Painter, t: &Theme, r: Rect) {
    let round = cr(r.height() / 2.0);
    shadows(p, r, round, &t.shadow_sm());
    p.rect(r, round, t.thumb(), Stroke::new(1.0, t.line2), StrokeKind::Inside);
}

/// The words of the options that are not.
fn idle(t: &Theme) -> Color32 {
    mix(t.text2, 0.5, t.muted)
}

const TAB_ICON: f32 = 15.0;

fn tab_font() -> FontId {
    sans(13.5, 560)
}

fn tab_widths(ui: &Ui, opts: &[SegOpt], sel: usize, compact: bool) -> Vec<f32> {
    let width = |(i, o): (usize, &SegOpt)| {
        let icon = if o.icon.is_some() { TAB_ICON } else { 0.0 };
        let full = if compact && o.icon.is_some() && i != sel {
            11.0 * 2.0 + icon
        } else if o.label.is_empty() {
            32.0 + icon
        } else {
            32.0 + icon + text_width(ui, o.label, tab_font()) + if o.icon.is_some() { 7.0 } else { 0.0 }
        };
        full * o.scale.clamp(0.0, 1.0)
    };
    opts.iter().enumerate().map(width).collect()
}

/// How wide `tabs` will be, to lay out what is beside them.
pub fn tabs_width(ui: &Ui, opts: &[SegOpt], sel: usize, compact: bool) -> f32 {
    tab_widths(ui, opts, sel, compact).iter().sum()
}

/// `Tabs.svelte`: text tabs with a pill that slides to the selected one, no track.
/// `compact` shows only the icon of unselected tabs. `left_center` is the left
/// edge's vertical middle. Returns the tabs' rect.
pub fn tabs(ui: &mut Ui, left_center: Pos2, id_salt: &str, opts: &[SegOpt], selected: &mut usize, compact: bool) -> Rect {
    let t = theme(ui.ctx());
    let font = tab_font();
    let (h, isz) = (32.0, TAB_ICON);
    let sel = (*selected).min(opts.len().saturating_sub(1));
    let iconic = |i: usize, o: &SegOpt| compact && o.icon.is_some() && i != sel;
    let widths = tab_widths(ui, opts, sel, compact);
    let total: f32 = widths.iter().sum();
    let rect = Rect::from_min_size(pos2(left_center.x, left_center.y - h / 2.0), vec2(total, h));
    let p = ui.painter().clone();
    let id = ui.scope_id().with(("tabs", id_salt));
    let mut xs = vec![];
    let mut x = rect.left();
    for w in &widths {
        xs.push(x);
        x += w;
    }
    // `.thumb.ready { transition: transform 0.32s var(--ease), width 0.32s var(--ease) }`
    let tx = tween(ui.ctx(), id.with("tx"), xs[sel] - rect.left(), 0.32, ease) + rect.left();
    let tw = tween(ui.ctx(), id.with("tw"), widths[sel], 0.32, ease);
    picked(&p, &t, Rect::from_min_size(pos2(tx, rect.top()), vec2(tw, h)));
    for (i, o) in opts.iter().enumerate() {
        if o.scale <= 0.0 {
            continue;
        }
        let r = Rect::from_min_size(pos2(xs[i], rect.top()), vec2(widths[i], h));
        // A tab growing in or shrinking away: its content fades, clipped to its width.
        let p = p.with_clip_rect(r.intersect(p.clip_rect()));
        let resp = ui.interact(r, id.with(i), if o.scale < 1.0 { Sense::hover() } else { Sense::click() }).on_hover_cursor(CursorIcon::PointingHand);
        let resp = if iconic(i, o) { resp.on_hover_text(o.label) } else { resp };
        // The hover background has no transition; the colour eases over 0.2s.
        if i != sel && resp.hovered() {
            p.rect_filled(r, cr(h / 2.0), t.accent_bg);
        }
        let fg = tween_color(ui.ctx(), id.with(("fg", i)), if i == sel || resp.hovered() { t.text } else { idle(&t) }, 0.2, ease);
        let fg = alpha(fg, o.scale * o.scale);
        let full = widths[i] / o.scale.max(0.001);
        let content = full - if iconic(i, o) { 22.0 } else { 32.0 };
        let r = Rect::from_min_size(r.min, vec2(full, h));
        let mut cx = r.center().x - content / 2.0;
        if let Some(ic) = o.icon {
            icons::paint(&p, ic, pos2(cx + isz / 2.0, r.center().y), isz, fg);
            cx += isz + 7.0;
        }
        if !o.label.is_empty() && !iconic(i, o) {
            let end = text(ui, &p, pos2(cx, r.center().y), Align2::LEFT_CENTER, o.label, font.clone(), fg).right();
            if !o.note.is_empty() {
                text(ui, &p, pos2(end + 7.0, r.center().y), Align2::LEFT_CENTER, o.note, font.clone(), t.muted);
            }
        }
        badge(ui, &p, id.with(("badge", i)), o.badge, pos2(r.right() - 8.0, r.top() + 8.0), t.text);
        if resp.clicked() {
            *selected = i;
        }
    }
    rect
}

// ---------------------------------------------------------------- segmented

#[derive(Clone, Copy)]
pub struct SegOpt<'a> {
    pub icon: Option<Icon>,
    pub label: &'a str,
    /// What is said after it, quieter: how many it has.
    pub note: &'a str,
    pub badge: bool,
    /// How much of the option shows, 0..1: options grow in and shrink away.
    pub scale: f32,
    /// A click on it does nothing.
    pub off: bool,
}

impl<'a> SegOpt<'a> {
    pub fn scale(mut self, k: f32) -> Self {
        self.scale = k;
        self
    }
    pub const fn label(label: &'a str) -> Self {
        Self { icon: None, label, note: "", badge: false, scale: 1.0, off: false }
    }
    pub fn both(icon: impl Into<Icon>, label: &'a str) -> Self {
        Self { icon: Some(icon.into()), ..Self::label(label) }
    }
}

/// An option's height, side padding, font and icon size.
fn seg_size(sm: bool) -> (f32, f32, FontId, f32) {
    if sm { (26.0, 11.0, sans(12.5, 560), 14.0) } else { (30.0, 14.0, sans(13.0, 560), 15.0) }
}

fn seg_widths(ui: &Ui, opts: &[SegOpt], sm: bool) -> Vec<f32> {
    let (_, pad, font, isz) = seg_size(sm);
    opts.iter()
        .map(|o| {
            let icon = if o.icon.is_some() { isz } else { 0.0 };
            let note = if o.note.is_empty() { 0.0 } else { text_width(ui, o.note, font.clone()) + 7.0 };
            let label = if o.label.is_empty() { 0.0 } else { text_width(ui, o.label, font.clone()) + note };
            (pad * 2.0 + icon + label + if icon > 0.0 && label > 0.0 { 7.0 } else { 0.0 }) * o.scale
        })
        .collect()
}

/// How wide `segmented` will be, to lay out what is beside it.
pub fn segmented_width(ui: &Ui, opts: &[SegOpt], sm: bool) -> f32 {
    seg_widths(ui, opts, sm).iter().sum::<f32>() + 6.0 + 2.0
}

/// `Segmented.svelte`: a pill track with a sliding thumb. Returns the control's rect.
pub fn segmented(ui: &mut Ui, pos: Pos2, align: Align2, id_salt: &str, opts: &[SegOpt], selected: &mut usize, sm: bool) -> Rect {
    segmented_with(ui, pos, align, id_salt, opts, selected, sm, false)
}

/// The pill what is over a view stands on: its tools, and its switches.
/// `.tools { background: var(--raised); backdrop-filter: blur(12px); box-shadow: var(--shadow-sm) }`.
pub fn tools_ground(p: &Painter, t: &Theme, r: Rect) {
    let round = r.height() / 2.0;
    shadows(p, r, cr(round), &t.shadow_sm());
    backdrop_blur(p, r, round, 12.0);
    p.rect_filled(r, cr(round), t.raised);
}

/// A switch over a view, on a pill of its own.
pub fn switch(ui: &mut Ui, pos: Pos2, align: Align2, id_salt: &str, opts: &[SegOpt], selected: &mut usize) -> Rect {
    let r = align.anchor_size(pos, vec2(segmented_width(ui, opts, true), SWITCH));
    ui.interact(r, ui.scope_id().with(("switch", id_salt)), Sense::click_and_drag());
    tools_ground(ui.painter(), &theme(ui.ctx()), r);
    segmented_with(ui, r.min, Align2::LEFT_TOP, id_salt, opts, selected, true, true)
}

/// The height of a switch over a view.
pub const SWITCH: f32 = 34.0;

/// Whether option `i` of the switch drawn as `id_salt` was clicked, the one it is on too.
pub fn segment_clicked(ui: &Ui, id_salt: &str, i: usize) -> bool {
    ui.ctx().read_response(ui.scope_id().with(("seg", id_salt)).with(i)).is_some_and(|r| r.clicked())
}

/// `segmented`, optionally `bare`: with no track of its own, in a pill it shares with other tools.
#[allow(clippy::too_many_arguments)]
pub fn segmented_with(ui: &mut Ui, pos: Pos2, align: Align2, id_salt: &str, opts: &[SegOpt], selected: &mut usize, sm: bool, bare: bool) -> Rect {
    let t = theme(ui.ctx());
    let (h, pad, font, isz) = seg_size(sm);
    let widths = seg_widths(ui, opts, sm);
    let total = widths.iter().sum::<f32>() + 6.0 + 2.0;
    let rect = align.anchor_size(pos, vec2(total, h + 8.0));
    let p = ui.painter().clone();
    if !bare {
        p.rect(rect, cr(rect.height() / 2.0), t.track(), Stroke::new(1.0, t.line), StrokeKind::Inside);
    }
    let id = ui.scope_id().with(("seg", id_salt));
    // Thumb slides between options.
    let mut x = rect.left() + 4.0;
    let mut xs = vec![];
    for w in &widths {
        xs.push(x);
        x += w;
    }
    let sel = (*selected).min(opts.len().saturating_sub(1));
    let tx = tween(ui.ctx(), id.with("tx"), xs[sel] - rect.left(), 0.32, ease) + rect.left();
    let tw = tween(ui.ctx(), id.with("tw"), widths[sel], 0.32, ease);
    let thumb = Rect::from_min_size(pos2(tx, rect.top() + 4.0), vec2(tw, h));
    picked(&p, &t, thumb);
    for (i, o) in opts.iter().enumerate() {
        let r = Rect::from_min_size(pos2(xs[i], rect.top() + 4.0), vec2(widths[i], h));
        if o.scale <= 0.0 {
            continue;
        }
        let resp = ui.interact(r, id.with(i), Sense::click());
        let resp = if o.off { resp } else { resp.on_hover_cursor(CursorIcon::PointingHand) };
        let lit = resp.hovered() && !o.off;
        // (One growing in or going stays inside its own room.)
        let mut p = p.clone();
        if o.scale < 1.0 {
            p = p.with_clip_rect(r.intersect(p.clip_rect()));
            p.multiply_opacity(o.scale);
        }
        // The hover background has no transition; the colour eases over 0.2s.
        if i != sel && lit {
            p.rect_filled(r, cr(h / 2.0), t.accent_bg);
        }
        let fg = tween_color(ui.ctx(), id.with(("fg", i)), if i == sel || lit { t.text } else { idle(&t) }, 0.2, ease);
        let mut cx = r.left() + pad;
        if let Some(ic) = o.icon {
            icons::paint(&p, ic, pos2(cx + isz / 2.0, r.center().y), isz, fg);
            cx += isz + 7.0;
        }
        if !o.label.is_empty() {
            let end = text(ui, &p, pos2(cx, r.center().y), Align2::LEFT_CENTER, o.label, font.clone(), fg).right();
            if !o.note.is_empty() {
                text(ui, &p, pos2(end + 7.0, r.center().y), Align2::LEFT_CENTER, o.note, font.clone(), t.muted);
            }
        }
        badge(ui, &p, id.with(("badge", i)), o.badge, pos2(r.right() - 9.0, r.top() + 8.0), t.text);
        if resp.clicked() && !o.off {
            *selected = i;
        }
    }
    rect
}

/// A tab's 6px activity dot; it pops in (`animation: pop 0.3s var(--spring)`:
/// from opacity 0, `scale(0.96) translateY(4px)`).
fn badge(ui: &Ui, p: &Painter, id: Id, on: bool, c: Pos2, color: Color32) {
    let Some(at) = appeared(ui.ctx(), id, on) else { return };
    let k = play(ui.ctx(), at, 0.0, 0.3, spring);
    let r = 3.0 * (0.96 + 0.04 * k);
    p.circle_filled(c + vec2(0.0, 4.0 * (1.0 - k)), r, alpha(color, k.clamp(0.0, 1.0)));
}

// ---------------------------------------------------------------- choices

pub(crate) fn popup_frame(t: &Theme) -> egui::Frame {
    egui::Frame::NONE.fill(t.surface).stroke(Stroke::new(1., t.line2)).inner_margin(6).corner_radius(13.).shadow(t.shadow()[0])
}

/// A button that opens a menu of choices, showing the one in use.
pub fn combo(ui: &mut Ui, t: &Theme, salt: &str, shown: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, shown));
    let popup = egui::Popup::menu(&resp).width(width).gap(4.).frame(popup_frame(t));
    let p = ui.painter();
    p.rect(r, 9., t.surface, Stroke::new(1., if popup.is_open() { t.text } else if resp.hovered() { t.muted } else { t.line2 }), egui::StrokeKind::Inside);
    put(p, r.left_center() + vec2(11., 0.), Align2::LEFT_CENTER, galley_elide(ui, shown, sans(13., 560), t.text, r.width() - 38.));
    icons::paint(p, icons::CHEVRON_DOWN, r.right_center() - vec2(15., 0.), 14., t.text2);
    ring(p, &resp, r, 9.0, t.accent);
    popup.show(|ui| {
        ui.set_width((width - 12.).max(150.));
        egui::ScrollArea::vertical().max_height(300.).show(ui, add);
    });
}

pub fn menu_item(ui: &mut Ui, t: &Theme, name: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 8., t.bg2);
    }
    put(p, r.left_center() + vec2(9., 0.), Align2::LEFT_CENTER, galley_elide(ui, name, sans(13., if on { 650 } else { 500 }), t.text, r.width() - 34.));
    if on {
        icons::paint(p, icons::CHECK, r.right_center() - vec2(13., 0.), 13., t.text);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on
}

// ---------------------------------------------------------------- toggle

pub const TOGGLE: Vec2 = vec2(38.0, 22.0);

/// An on/off switch. True when it was flipped.
pub fn toggle(ui: &mut Ui, right_center: Pos2, label: &str, on: &mut bool) -> bool {
    let t = theme(ui.ctx());
    let r = Align2::RIGHT_CENTER.anchor_size(right_center, TOGGLE);
    let id = ui.scope_id().with(("toggle", label));
    let resp = ui.interact(r.expand(4.0), id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let flipped = resp.clicked();
    if flipped {
        *on = !*on;
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, label));
    let k = anim(ui, id.with("on"), *on, 0.2);
    let h = hover(ui, &resp);
    let off = lerp_color(t.line2, t.muted, 0.35 + 0.25 * h);
    let p = ui.painter();
    p.rect_filled(r, cr(r.height() / 2.0), lerp_color(off, lerp_color(t.accent, t.accent_hover, h), k));
    let knob = pos2(r.left() + 11.0 + (r.width() - 22.0) * k, r.center().y);
    p.circle_filled(knob + vec2(0.0, 0.5), 8.5, alpha(Color32::BLACK, 0.12));
    p.circle_filled(knob, 8.0, lerp_color(Color32::WHITE, t.on_accent, k));
    flipped
}

// ---------------------------------------------------------------- fields

// ---------------------------------------------------------------- menus

#[derive(Clone)]
pub enum MenuItem {
    /// `image`: a picture (texture and its size) drawn in place of the icon, e.g. a part's render.
    /// `sub`: a submenu, opened beside the item when it is hovered.
    Item { icon: Option<Icon>, image: Option<(egui::TextureId, Vec2)>, label: String, note: Option<String>, shortcut: Option<String>, checked: bool, danger: bool, disabled: bool, sub: Vec<MenuItem>, glyph: bool },
    Sep,
}

impl MenuItem {
    pub fn new(icon: impl Into<Icon>, label: impl Into<String>) -> Self {
        MenuItem::Item { icon: Some(icon.into()), image: None, label: label.into(), note: None, shortcut: None, checked: false, danger: false, disabled: false, sub: vec![], glyph: false }
    }
    pub fn plain(label: impl Into<String>) -> Self {
        MenuItem::Item { icon: None, image: None, label: label.into(), note: None, shortcut: None, checked: false, danger: false, disabled: false, sub: vec![], glyph: false }
    }
    pub fn note(mut self, n: impl Into<String>) -> Self {
        if let MenuItem::Item { note, .. } = &mut self {
            *note = Some(n.into());
        }
        self
    }
    pub fn shortcut(mut self, n: impl Into<String>) -> Self {
        if let MenuItem::Item { shortcut, .. } = &mut self {
            *shortcut = Some(n.into());
        }
        self
    }
    /// Show a picture in place of the icon (none: keep the icon).
    /// A recent design's picture: its render, or the placeholder glyph.
    pub fn thumb(self, th: crate::home::Thumb) -> Self {
        match th {
            crate::home::Thumb::Image(tex, size) => self.image(Some((tex, size))),
            crate::home::Thumb::Placeholder | crate::home::Thumb::Loading => self.glyph(),
        }
    }
    /// The design placeholder glyph, in place of the icon.
    pub fn glyph(mut self) -> Self {
        if let MenuItem::Item { glyph, .. } = &mut self {
            *glyph = true;
        }
        self
    }
    pub fn image(mut self, img: Option<(egui::TextureId, Vec2)>) -> Self {
        if let MenuItem::Item { image, .. } = &mut self
            && img.is_some()
        {
            *image = img;
        }
        self
    }
    pub fn checked(mut self, c: bool) -> Self {
        if let MenuItem::Item { checked, .. } = &mut self {
            *checked = c;
        }
        self
    }
    pub fn danger(mut self) -> Self {
        if let MenuItem::Item { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        if let MenuItem::Item { disabled, .. } = &mut self {
            *disabled = d;
        }
        self
    }
    /// A submenu: its picks come back as `SUB_PICK * (i + 1) + j` (see `sub_pick`).
    pub fn sub(mut self, items: Vec<MenuItem>) -> Self {
        if let MenuItem::Item { sub, .. } = &mut self {
            *sub = items;
        }
        self
    }
    fn has_sub(&self) -> bool {
        matches!(self, MenuItem::Item { sub, .. } if !sub.is_empty())
    }
}

/// Picks in a submenu: item `j` of the submenu under item `i` is `SUB_PICK * (i + 1) + j`.
pub const SUB_PICK: usize = 1000;

/// A pick as (item, Some(submenu item)) or (item, None).
pub fn sub_pick(i: usize) -> (usize, Option<usize>) {
    if i >= SUB_PICK { (i / SUB_PICK - 1, Some(i % SUB_PICK)) } else { (i, None) }
}

/// An open popup menu (`Menu.svelte`): anchored at `pos`, right-aligned to it if `right`.
#[derive(Clone)]
pub struct MenuState {
    pub key: String,
    pub pos: Pos2,
    pub right: bool,
    /// It stands on `pos`, and does not hang from it.
    pub up: bool,
    pub items: Vec<MenuItem>,
    pub opened_at: f64,
}

pub enum MenuOutcome {
    Open,
    Closed,
    Picked(usize),
}

/// What one menu card did this frame.
struct Panel {
    rect: Rect,
    rows: Vec<Rect>,
    hovered: Option<usize>,
    clicked: Option<usize>,
}

/// How wide a menu gets; a longer label ends in an ellipsis, and shows whole when hovered.
const MENU_MAX: f32 = 320.0;

fn row_height(it: &MenuItem) -> f32 {
    match it {
        MenuItem::Sep => 11.0,
        MenuItem::Item { note: Some(_), .. } => 50.0,
        MenuItem::Item { .. } => 38.0,
    }
}

/// How tall a menu of these is.
pub fn menu_height(items: &[MenuItem]) -> f32 {
    items.iter().map(row_height).sum::<f32>() + 12.0
}

/// Draw one menu card of `items` at `pos` (`pivot` corner), popping in by `k`
/// (`animation: pop 0.18s var(--ease)`: from opacity 0, `scale(0.96) translateY(4px)`,
/// from the anchored corner). `held`: an item drawn hovered (its submenu is open).
fn menu_panel(ctx: &egui::Context, id: Id, pos: Pos2, pivot: Align2, items: &[MenuItem], k: f32, held: Option<usize>) -> Panel {
    let t = theme(ctx);
    let area = egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(pos).pivot(pivot).constrain(true);
    let mut out = Panel { rect: Rect::NOTHING, rows: vec![], hovered: None, clicked: None };
    let resp = area.show(ctx, |ui| {
        ui.set_opacity(k.clamp(0.0, 1.0));
        let font = sans(14.0, 500);
        let small = sans(11.5, 480);
        // Measure.
        let mut w: f32 = 200.0 - 12.0;
        let heights: Vec<f32> = items.iter().map(row_height).collect();
        for it in items {
            match it {
                MenuItem::Sep => {}
                MenuItem::Item { icon, image, label, note, shortcut, checked, sub, glyph, .. } => {
                    let mut iw = 24.0 + text_width(ui, label, font.clone());
                    if let Some(n) = note {
                        iw = iw.max(24.0 + text_width(ui, n, small.clone()));
                    }
                    if image.is_some() || *glyph {
                        iw += 42.0;
                    } else if icon.is_some() {
                        iw += 25.0;
                    }
                    if let Some(s) = shortcut {
                        iw += 16.0 + text_width(ui, s, sans(12.5, 500)) + 10.0;
                    }
                    if *checked || !sub.is_empty() {
                        iw += 25.0;
                    }
                    w = w.max(iw);
                }
            }
        }
        w = w.min(MENU_MAX - 12.0);
        let total_h = menu_height(items);
        let (rect, _) = ui.allocate_exact_size(vec2(w + 12.0, total_h), Sense::hover());
        let s = 0.96 + 0.04 * k;
        let origin = pivot.pos_in_rect(&rect).to_vec2();
        let tf = egui::emath::TSTransform::new(origin * (1.0 - s) + vec2(0.0, 4.0 * (1.0 - k) * s), s);
        ui.with_visual_transform(tf, |ui| {
            let p = ui.painter();
            card(p, rect, 16.0, t.surface, Some(t.line2), &t.shadow_lg());
            let mut y = rect.top() + 6.0;
            for (i, (it, h)) in items.iter().zip(&heights).enumerate() {
                let r = Rect::from_min_size(pos2(rect.left() + 6.0, y), vec2(w, *h));
                out.rows.push(r);
                match it {
                    MenuItem::Sep => {
                        p.hline(rect.left() + 12.0..=rect.right() - 12.0, y + 5.5, Stroke::new(1.0, t.line));
                    }
                    MenuItem::Item { icon, image, label, note, shortcut, checked, danger, disabled, sub, glyph } => {
                        let resp = ui.interact(r, ui.scope_id().with(("mi", i)), if *disabled { Sense::hover() } else { Sense::click() });
                        if resp.hovered() {
                            out.hovered = Some(i);
                        }
                        // `transition: background 0.12s` (CSS `ease`).
                        let on = (resp.hovered() || held == Some(i)) && !disabled;
                        let hv = anim_with(ui, resp.id, on, 0.12, css_ease);
                        if hv > 0.0 {
                            p.rect_filled(r, cr(10.0), alpha(t.bg2, hv));
                        }
                        let op = if *disabled { 0.4 } else { 1.0 };
                        let fg = alpha(if *danger { t.bad } else { t.text }, op);
                        let ic = alpha(if *danger { t.bad } else { t.muted }, op);
                        let mut x = r.left() + 12.0;
                        if let Some((tex, size)) = image {
                            // The render keeps room for its shadow: fit it a little larger than its 32×30 box.
                            let k = (32.0 / size.x).min(30.0 / size.y) * 1.28;
                            let ir = Rect::from_center_size(pos2(x + 16.0, r.center().y), *size * k);
                            p.image(*tex, ir, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(op));
                            x += 42.0;
                        } else if *glyph {
                            crate::home::placeholder(p, Rect::from_center_size(pos2(x + 16.0, r.center().y), vec2(32.0, 30.0)), 24.0);
                            x += 42.0;
                        } else if let Some(icn) = icon {
                            icons::paint(p, *icn, pos2(x + 7.5, r.center().y), 15.0, ic);
                            x += 25.0;
                        }
                        let lf = if *checked && icon.is_none() { sans(14.0, 600) } else { font.clone() };
                        let mut rx = r.right() - 12.0;
                        if !sub.is_empty() {
                            icons::paint(p, icons::CHEVRON_RIGHT, pos2(rx - 7.5, r.center().y), 15.0, ic);
                            rx -= 25.0;
                        } else if *checked {
                            icons::paint(p, icons::CHECK, pos2(rx - 7.5, r.center().y), 15.0, alpha(t.text, op));
                            rx -= 25.0;
                        }
                        if let Some(s) = shortcut {
                            rx = text(ui, p, pos2(rx, r.center().y), Align2::RIGHT_CENTER, s, sans(12.5, 500), alpha(t.muted, op)).left() - 16.0;
                        }
                        // The words, in what the rest leaves.
                        let room = rx - x;
                        let g = galley_elide(ui, label, lf, fg, room);
                        let mut cut = g.elided;
                        if let Some(n) = note {
                            put(p, pos2(x, r.center().y + 1.0), Align2::LEFT_BOTTOM, g);
                            let g = galley_elide(ui, n, small.clone(), alpha(t.muted, op), room);
                            cut |= g.elided;
                            put(p, pos2(x, r.center().y + 1.0), Align2::LEFT_TOP, g);
                        } else {
                            put(p, pos2(x, r.center().y), Align2::LEFT_CENTER, g);
                        }
                        let resp = if cut {
                            resp.on_hover_text(match note {
                                Some(n) => format!("{label}\n{n}"),
                                None => label.clone(),
                            })
                        } else {
                            resp
                        };
                        if resp.clicked() {
                            out.clicked = Some(i);
                        }
                        if resp.hovered() && !disabled {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                    }
                }
                y += h;
            }
        });
    });
    out.rect = resp.response.rect;
    out
}

/// Draw the menu in the foreground, with the submenu of the hovered item beside
/// it. Closes on outside click or Esc.
pub fn show_menu(ctx: &egui::Context, m: &MenuState) -> MenuOutcome {
    let mut out = MenuOutcome::Open;
    let now = ctx.input(|i| i.time);
    let age = (now - m.opened_at) as f32;
    let k = play(ctx, m.opened_at, 0.0, 0.18, ease);
    // The open submenu: (the menu it belongs to, by when it opened; its item; when).
    let sub_id = Id::NULL.with(("menu-sub", &m.key));
    let mut open_sub: Option<(usize, f64)> = ctx.data(|d| d.get_temp::<(f64, usize, f64)>(sub_id)).filter(|s| s.0 == m.opened_at).map(|s| (s.1, s.2));
    let pivot = Align2([if m.right { egui::Align::Max } else { egui::Align::Min }, if m.up { egui::Align::Max } else { egui::Align::Min }]);
    let main = menu_panel(ctx, Id::NULL.with(("menu", &m.key)), m.pos, pivot, &m.items, k, open_sub.map(|s| s.0));
    let has_sub = |i: usize| m.items.get(i).is_some_and(MenuItem::has_sub);
    // Hovering an item with a submenu opens it; hovering any other item closes it
    // (the pointer on its way into the submenu crosses no other item).
    match main.hovered {
        Some(i) if has_sub(i) => {
            if open_sub.map(|s| s.0) != Some(i) {
                open_sub = Some((i, now));
            }
        }
        Some(_) => open_sub = None,
        None => {}
    }
    if let Some(i) = main.clicked {
        if has_sub(i) {
            if open_sub.map(|s| s.0) != Some(i) {
                open_sub = Some((i, now));
            }
        } else {
            out = MenuOutcome::Picked(i);
        }
    }
    let mut rects = vec![main.rect];
    if let Some((i, at)) = open_sub
        && let Some(MenuItem::Item { sub, .. }) = m.items.get(i)
    {
        let row = main.rows[i];
        let ks = play(ctx, at, 0.0, 0.16, ease);
        // Beside the item, on the side away from the edge the menu is anchored to.
        let (side_at, side_pivot) = if m.right { (pos2(row.left() - 12.0, row.top() - 6.0), Align2::RIGHT_TOP) } else { (pos2(row.right() + 12.0, row.top() - 6.0), Align2::LEFT_TOP) };
        let side = menu_panel(ctx, Id::NULL.with(("menu", &m.key, "sub", i)), side_at, side_pivot, sub, ks, None);
        if let Some(j) = side.clicked {
            out = MenuOutcome::Picked(SUB_PICK * (i + 1) + j);
        }
        rects.push(side.rect);
    }
    ctx.data_mut(|d| match open_sub {
        Some((i, at)) => {
            d.insert_temp(sub_id, (m.opened_at, i, at));
        }
        None => d.remove::<(f64, usize, f64)>(sub_id),
    });
    if matches!(out, MenuOutcome::Open) {
        let clicked_outside = ctx.input(|i| i.pointer.any_pressed())
            && age > 0.05
            && !ctx.pointer_interact_pos().is_some_and(|p| rects.iter().any(|r| r.contains(p)));
        if clicked_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            out = MenuOutcome::Closed;
        }
    }
    out
}

// ---------------------------------------------------------------- misc

/// A rotating LoaderCircle.
pub fn spinner(ui: &Ui, center: Pos2, size: f32, color: Color32) {
    let t = ui.input(|i| i.time) as f32;
    icons::paint_rotated(ui.painter(), icons::LOADER_CIRCLE, center, size, color, t * std::f32::consts::TAU / 0.9);
    ui.ctx().request_repaint();
}

/// A hit area with pointer cursor.
pub fn click_area(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug) -> Response {
    ui.interact(rect, ui.scope_id().with(salt), Sense::click()).on_hover_cursor(CursorIcon::PointingHand)
}

/// A child Ui clipped to `rect`.
pub fn child(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug) -> Ui {
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(salt));
    c.set_clip_rect(rect.intersect(ui.clip_rect()));
    c
}

/// Divider line.
pub fn hline(p: &Painter, x0: f32, x1: f32, y: f32, color: Color32) {
    p.hline(x0..=x1, y, Stroke::new(1.0, color));
}

pub fn now(ui: &Ui) -> f64 {
    ui.input(|i| i.time)
}

/// Paints `g` at `pos` with `p` as text the user can select by dragging and copy
/// (egui's own label selection, which also selects across neighbouring texts).
pub fn selectable_galley(ui: &Ui, p: &Painter, pos: Pos2, g: Arc<egui::Galley>, color: Color32, salt: impl std::hash::Hash + std::fmt::Debug) {
    let rect = Rect::from_min_size(pos, g.size());
    let id = ui.scope_id().with(("selectable-text", salt));
    let resp = ui.interact(rect.intersect(p.clip_rect()), id, Sense::click_and_drag() - Sense::FOCUSABLE).on_hover_cursor(egui::CursorIcon::Text);
    let mut sub = Ui::new(ui.ctx().clone(), id.with("paint"), egui::UiBuilder::new().layer_id(p.layer_id()).max_rect(rect));
    sub.set_clip_rect(p.clip_rect());
    sub.set_opacity(p.opacity());
    egui::text_selection::LabelSelectionState::label_text_selection(&sub, &resp, pos, g, color, Stroke::NONE);
}

// ---------------------------------------------------------------- window frame

/// The undecorated window on Linux draws its own rounded corners and shadow: the
/// page is the window inset by this margin (none when maximized, full screen or
/// in screenshot runs), and the margin holds the shadow and the resize grips.
/// Left, top, right, bottom: room for a soft shadow that falls down, like the
/// desktop's own window shadows.
pub const WINDOW_MARGIN: [f32; 4] = [30.0, 22.0, 30.0, 40.0];

/// The page inside the window, inset by `WINDOW_MARGIN`.
pub fn window_page(window: Rect) -> Rect {
    let [l, t, r, b] = WINDOW_MARGIN;
    Rect::from_min_max(window.min + vec2(l, t), window.max - vec2(r, b))
}
/// The window's corner radius.
pub const WINDOW_RADIUS: f32 = 12.0;

fn frame_id() -> egui::Id {
    egui::Id::NULL.with("window-frame")
}

/// This frame's (whole window, page) rects; equal when there is no margin.
pub fn set_window_frame(ctx: &egui::Context, window: Rect, page: Rect) {
    ctx.data_mut(|d| d.insert_temp(frame_id(), (window, page)));
}

pub fn window_frame(ctx: &egui::Context) -> (Rect, Rect) {
    ctx.data(|d| d.get_temp::<(Rect, Rect)>(frame_id())).unwrap_or((ctx.content_rect(), ctx.content_rect()))
}

/// The corner radius for anything filling the whole page (0 when the window has no margin).
pub fn page_radius(ctx: &egui::Context) -> f32 {
    let (w, p) = window_frame(ctx);
    if w == p { 0.0 } else { WINDOW_RADIUS }
}

/// The marker on a ruler: a tag with a point, its tip at `tip`, pointing along `to` (right, or
/// down). Its size is `MARKER` along and across.
pub fn ruler_marker(p: &egui::Painter, tip: Pos2, to: Vec2, c: Color32) {
    let (long, h, r) = (MARKER.x, MARKER.y / 2.0, 3.5);
    let side = vec2(-to.y, to.x);
    let at = |back: f32, across: f32| tip - to * back + side * across;
    let mut l = vec![at(6.0, -h), at(0.0, 0.0), at(6.0, h)];
    for (s, turn) in [(1.0, 0.0f32), (-1.0, 1.0)] {
        for k in 0..=6 {
            let a = (turn + if turn > 0.0 { -1.0 } else { 1.0 } * k as f32 / 6.0) * std::f32::consts::FRAC_PI_2;
            l.push(at(long - r + r * a.sin(), s * (h - r + r * a.cos())));
        }
    }
    p.add(egui::Shape::convex_polygon(l, c, Stroke::NONE));
}

pub const MARKER: Vec2 = vec2(19.0, 14.0);
