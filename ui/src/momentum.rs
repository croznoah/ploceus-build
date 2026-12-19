//! Kinetic scrolling for trackpads where the OS doesn't provide it (Linux).
//!
//! macOS keeps sending scroll events after the fingers lift; Wayland only says
//! when they lift (a scroll event with phase `End`). Here, on that `End`, the
//! scroll keeps going at the speed the fingers had and slows down, as synthetic
//! scroll events fed in each frame, until it stops, another scroll starts, or
//! the user clicks or types. Every scroll area (and anything else that reads
//! scroll input) glides the same way.

use std::collections::VecDeque;

use egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, RawInput, TouchPhase, Vec2};

/// The speed the fingers had over this last stretch is what carries on.
const WINDOW: f64 = 0.08;
/// Fingers held still this long before lifting: no glide.
const REST: f64 = 0.06;
/// Slower than this (points per second) at lift: no glide; the glide ends here too.
const MIN_SPEED: f32 = 60.0;
const MAX_SPEED: f32 = 8000.0;
/// Speed halves every this many seconds (about the feel of macOS/GTK).
const HALF_LIFE: f32 = 0.22;

#[derive(Default)]
pub struct Momentum {
    /// The finger scroll in progress: its recent moves (time, delta in points).
    samples: VecDeque<(f64, Vec2)>,
    touch_start: f64,
    glide: Option<Glide>,
}

struct Glide {
    vel: Vec2,
    last: f64,
    modifiers: Modifiers,
}

impl Momentum {
    /// Rewrites this frame's input: an `End` after a fast finger scroll becomes a
    /// glide, and a glide adds its scroll for the frame.
    pub fn process(&mut self, ctx: &egui::Context, raw: &mut RawInput) {
        let Some(now) = raw.time else { return };
        let mut out = Vec::with_capacity(raw.events.len() + 1);
        for ev in std::mem::take(&mut raw.events) {
            match ev {
                Event::MouseWheel { unit: MouseWheelUnit::Point, delta, phase, modifiers, source } if source != MouseWheelSource::Momentum => {
                    match phase {
                        TouchPhase::Start => {
                            self.glide = None;
                            self.samples.clear();
                            self.touch_start = now;
                        }
                        TouchPhase::Move => {
                            if self.glide.take().is_some() {
                                // Fingers back down mid-glide (Wayland may skip `Start`).
                                self.samples.clear();
                                self.touch_start = now;
                            }
                            self.samples.push_back((now, delta));
                            while self.samples.front().is_some_and(|s| now - s.0 > WINDOW * 2.0) {
                                self.samples.pop_front();
                            }
                        }
                        TouchPhase::End | TouchPhase::Cancel => {
                            if phase == TouchPhase::End
                                && let Some(vel) = self.release_speed(now)
                            {
                                // Held open: egui stays in the touch until the glide sends `End`.
                                self.glide = Some(Glide { vel, last: now, modifiers });
                                self.samples.clear();
                                continue;
                            }
                            self.samples.clear();
                        }
                    }
                    out.push(Event::MouseWheel { unit: MouseWheelUnit::Point, delta, phase, modifiers, source });
                }
                // Any other scroll, a click or a key stops a glide.
                Event::MouseWheel { .. } | Event::PointerButton { pressed: true, .. } | Event::Key { pressed: true, .. } | Event::Touch { .. } => {
                    if let Some(g) = self.glide.take() {
                        out.push(end(g.modifiers));
                    }
                    out.push(ev);
                }
                Event::PointerGone | Event::WindowFocused(false) => {
                    if let Some(g) = self.glide.take() {
                        out.push(end(g.modifiers));
                    }
                    out.push(ev);
                }
                ev => out.push(ev),
            }
        }
        if let Some(g) = &mut self.glide {
            let dt = ((now - g.last) as f32).clamp(0.0, 0.1);
            g.last = now;
            // The distance covered this frame under exponential decay.
            let k = std::f32::consts::LN_2 / HALF_LIFE;
            let decay = (-k * dt).exp();
            let step = g.vel * (1.0 - decay) / k;
            g.vel *= decay;
            if step != Vec2::ZERO {
                out.push(Event::MouseWheel { unit: MouseWheelUnit::Point, delta: step, phase: TouchPhase::Move, source: MouseWheelSource::Momentum, modifiers: g.modifiers });
            }
            if g.vel.length() < MIN_SPEED {
                out.push(end(g.modifiers));
                self.glide = None;
            } else {
                ctx.request_repaint();
            }
        }
        raw.events = out;
    }

    /// How fast the fingers were moving as they lifted, if fast enough to glide.
    fn release_speed(&self, now: f64) -> Option<Vec2> {
        let last = self.samples.back()?.0;
        if now - last > REST {
            return None;
        }
        let from = (now - WINDOW).max(self.touch_start);
        let sum: Vec2 = self.samples.iter().filter(|s| s.0 > now - WINDOW).fold(Vec2::ZERO, |a, s| a + s.1);
        let span = ((now - from) as f32).max(1.0 / 120.0);
        let vel = sum / span;
        let speed = vel.length();
        (speed >= MIN_SPEED * 3.0).then(|| vel * (speed.min(MAX_SPEED) / speed))
    }
}

fn end(modifiers: Modifiers) -> Event {
    Event::MouseWheel { unit: MouseWheelUnit::Point, delta: Vec2::ZERO, phase: TouchPhase::End, source: MouseWheelSource::Momentum, modifiers }
}
