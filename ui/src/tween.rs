//! Timing functions and tweens as the old CSS and Svelte had them.

use egui::Id;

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
    /// svelte/easing `cubicOut`: (t - 1)³ + 1.
    CubicOut,
}

pub(crate) fn ease_at(e: Ease, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match e {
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
