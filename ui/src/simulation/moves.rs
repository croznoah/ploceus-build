//! How a simulation's icon moves while it is solved: as what it is about does.
use super::answers::Group;
use crate::icons::Moved;
use egui::{Vec2, vec2};
use std::f32::consts::TAU;

/// `x` of the way there and back within a round: up over the first part, held, and down.
fn lift(x: f32) -> f32 {
    let ease = |k: f32| { let k = k.clamp(0., 1.); k * k * (3. - 2. * k) };
    ease(x / 0.35) - ease((x - 0.5) / 0.35)
}

impl Group {
    /// Where the icon is, `now` seconds on.
    pub fn moves(self, now: f64) -> Moved {
        let round = |secs: f64| ((now / secs).fract()) as f32;
        let wave = |secs: f64| (round(secs) * TAU).sin();
        let still = Moved::default();
        match self {
            // The barbell is pressed up and let down.
            Group::Strength | Group::Together | Group::Spare => Moved { by: vec2(0., 0.07 - 0.2 * lift(round(1.5))), ..still },
            // It shakes, and the shaking dies down.
            Group::Vibration => {
                let x = round(1.2);
                Moved { by: vec2(0.13 * (x * 7. * TAU).sin() * (1. - x).powi(2), 0.), ..still }
            }
            // Its foot is held as it bends over and springs back.
            Group::Flexing | Group::Welds => Moved { turn: 0.24 * lift(round(1.4)), about: vec2(0., 0.4), ..still },
            Group::Fatigue => Moved { turn: round(1.8) * TAU, ..still },
            Group::Stability => Moved { turn: 0.22 * wave(1.8), ..still },
            Group::Heat | Group::HeatStress => Moved { size: vec2(1. - 0.05 * wave(0.9), 1. + 0.1 * wave(0.9)), about: vec2(0., 0.4), ..still },
            Group::Water => Moved { by: vec2(0., 0.16 * lift(round(1.3)) - 0.06), ..still },
            _ => Moved { size: Vec2::splat(1. + 0.09 * wave(1.6)), ..still },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_simulations_icon_moves_and_stays_in_its_place() {
        for g in super::super::tested::SIMULATIONS {
            let at: Vec<Moved> = (0..400).map(|i| g.moves(i as f64 * 0.01)).collect();
            assert!(at.iter().any(|m| *m != at[0]), "{g:?} stands still");
            assert!(at.iter().all(|m| m.by.length() < 0.2 && (m.size - Vec2::splat(1.)).length() < 0.2), "{g:?} leaves its place");
            // (No jumps, from one round to the next either: a turn all the way round is where it was.)
            let step = |w: &[Moved]| (w[1].by - w[0].by).length() + (w[1].turn - w[0].turn).sin().abs();
            assert!(at.windows(2).all(|w| step(w) < 0.08), "{g:?} jumps");
        }
    }
}
