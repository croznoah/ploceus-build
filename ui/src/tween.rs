//! Timing functions and tweens as the old CSS and Svelte had them.

use egui::{Id, Ui};

// ---------------------------------------------------------------- motion
//
// Tweens that follow the old app's timing exactly: CSS transitions (a timing
// function from the current value to the new one) and Svelte transitions
// (`p = from + (to - from) * easing(elapsed / duration)`, both directions).
// A tween not drawn on the previous pass snaps, as a freshly mounted element
// does not transition. Repaints are requested only while one is running.
//
// Testing aids: `PLOCEUS_ANIM_SLOW=10` stretches every duration; with
// `PLOCEUS_ANIM_FREEZE=0.5` every tween started after pass `PLOCEUS_ANIM_FREEZE_AFTER`
// (default 0) holds at that fraction of its run, for mid-animation screenshots.

/// Timing functions used by the old CSS and Svelte.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Ease {
    /// CSS `ease`: cubic-bezier(0.25, 0.1, 0.25, 1), the default of a `transition`.
    Css,
    /// `--ease`: cubic-bezier(0.22, 1, 0.36, 1).
    Var,
    /// svelte/easing `cubicOut`: (t - 1)³ + 1.
    CubicOut,
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at progress `x` (Newton, then bisection).
pub(crate) fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (x1, y1, x2, y2) = (x1 as f64, y1 as f64, x2 as f64, y2 as f64);
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let sx = |t: f64| ((ax * t + bx) * t + cx) * t;
    let dx = |t: f64| (3.0 * ax * t + 2.0 * bx) * t + cx;
    let xf = x as f64;
    let mut t = xf;
    let mut solved = false;
    for _ in 0..8 {
        let e = sx(t) - xf;
        if e.abs() < 1e-7 {
            solved = true;
            break;
        }
        let d = dx(t);
        if d.abs() < 1e-6 {
            break;
        }
        t -= e / d;
    }
    if !solved || !(0.0..=1.0).contains(&t) {
        let (mut lo, mut hi) = (0.0, 1.0);
        t = xf;
        for _ in 0..40 {
            let v = sx(t);
            if (v - xf).abs() < 1e-7 {
                break;
            }
            if v < xf {
                lo = t;
            } else {
                hi = t;
            }
            t = (lo + hi) / 2.0;
        }
    }
    (((ay * t + by) * t + cy) * t) as f32
}

pub(crate) fn ease_at(e: Ease, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match e {
        Ease::Css => bezier(0.25, 0.1, 0.25, 1.0, t),
        Ease::Var => bezier(0.22, 1.0, 0.36, 1.0, t),
        Ease::CubicOut => {
            let f = t - 1.0;
            f * f * f + 1.0
        }
    }
}

fn env_f32(key: &str) -> Option<f32> {
    std::env::var(key).ok().and_then(|v| v.parse().ok())
}

pub(crate) fn slow() -> f32 {
    static S: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *S.get_or_init(|| env_f32("PLOCEUS_ANIM_SLOW").unwrap_or(1.0).max(0.01))
}

fn freeze() -> Option<(f32, u64)> {
    static F: std::sync::OnceLock<Option<(f32, u64)>> = std::sync::OnceLock::new();
    *F.get_or_init(|| env_f32("PLOCEUS_ANIM_FREEZE").map(|f| (f.clamp(0.0, 1.0), env_f32("PLOCEUS_ANIM_FREEZE_AFTER").unwrap_or(0.0) as u64)))
}

#[derive(Clone, Copy, Debug)]
struct Tw {
    from: f32,
    to: f32,
    start: f64,
    dur: f32,
    ease: Ease,
    started_pass: u64,
    seen_pass: u64,
}

impl Tw {
    fn progress(&self, now: f64) -> f32 {
        if self.from == self.to {
            return 1.0;
        }
        if let Some((f, after)) = freeze() {
            if self.started_pass >= after {
                return f;
            }
        }
        if self.dur <= 0.0 { 1.0 } else { ((now - self.start) as f32 / self.dur).clamp(0.0, 1.0) }
    }
    fn value(&self, now: f64) -> f32 {
        self.from + (self.to - self.from) * ease_at(self.ease, self.progress(now))
    }
}

/// Tween towards `target`. `mount`: the value a newly drawn element starts from
/// (None: start at the target, no transition, as CSS does on mount).
pub(crate) fn tween_mount(ctx: &egui::Context, id: Id, target: f32, secs: f32, ease: Ease, mount: Option<f32>) -> f32 {
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let fresh = |from: f32| Tw { from, to: target, start: now, dur: secs * slow(), ease, started_pass: pass, seen_pass: pass };
    let mut tw = match ctx.data(|d| d.get_temp::<Tw>(id)) {
        Some(tw) if tw.seen_pass + 1 >= pass => tw,
        _ => fresh(mount.unwrap_or(target)),
    };
    if tw.to != target {
        tw = fresh(tw.value(now));
    }
    tw.seen_pass = pass;
    ctx.data_mut(|d| d.insert_temp(id, tw));
    if tw.progress(now) < 1.0 {
        ctx.request_repaint();
    }
    tw.value(now)
}

pub(crate) fn tween(ctx: &egui::Context, id: Id, target: f32, secs: f32, ease: Ease) -> f32 {
    tween_mount(ctx, id, target, secs, ease, None)
}

/// 0→1 as `on` turns true, 1→0 as it turns false.
pub(crate) fn tween_on(ui: &Ui, id: Id, on: bool, secs: f32, ease: Ease) -> f32 {
    tween(ui.ctx(), id, if on { 1.0 } else { 0.0 }, secs, ease)
}
