//! By how much a number changes at a time: what is dragged stops at whole steps, and so far go the
//! up and down of a number that is typed. (With Shift, a tenth of it.)

use super::super::{UNITS, length_text};
use super::write;

/// Millimetres, and what it is called.
type Step = (f64, &'static str);

const METRIC: [Step; 5] = [(0.1, "0.1 mm"), (0.5, "0.5 mm"), (1.0, "1 mm"), (2.0, "2 mm"), (5.0, "5 mm")];
/// (Who measures in inches has no use for whole millimetres.)
const INCHES: [Step; 5] = [(0.254, "0.01 in"), (1.27, "0.05 in"), (2.54, "0.1 in"), (6.35, "0.25 in"), (12.7, "0.5 in")];

/// The one there is to begin with.
pub const USUAL: usize = 2;

/// The steps there are to pick, with lengths in `unit`.
pub fn all(unit: usize) -> &'static [Step; 5] {
    if matches!(UNITS[unit].0, "in" | "ft") { &INCHES } else { &METRIC }
}

/// Which of them is picked.
pub fn picked() -> usize {
    crate::prefs::get().step.min(METRIC.len() - 1)
}

pub fn now(unit: usize) -> Step {
    all(unit)[picked()]
}

pub fn pick(i: usize) {
    crate::prefs::set(|p| p.step = i.min(METRIC.len() - 1));
}

/// What is typed, `by` millimetres more: none where there would be nothing left, or it is no number.
pub fn on(text: &str, by: f64, unit: usize) -> Option<String> {
    let v = if text.trim().is_empty() { 0.0 } else { write::read(text, UNITS[unit].2 as f64)? };
    (v + by > 5e-4).then(|| length_text((v + by) as f32, unit))
}

/// `raw` at the nearest whole step, or still at `from` where it is not half a step away from that.
pub fn snap(from: f64, raw: f64, step: f64) -> f64 {
    if (raw - from).abs() < step / 2.0 { from } else { ((raw / step).round() * step * 1000.0).round() / 1000.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_goes_up_and_down_by_a_step() {
        assert_eq!(on("40", 1.0, 0).as_deref(), Some("41"));
        assert_eq!(on("40", -0.1, 0).as_deref(), Some("39.9"));
        assert_eq!(on("12.35", 0.5, 0).as_deref(), Some("12.85"));
        assert_eq!(on("", 2.0, 0).as_deref(), Some("2"));
        // In the unit it is shown in, whatever it was typed in.
        assert_eq!(on("4", 5.0, 1).as_deref(), Some("4.5"));
        assert_eq!(on("1", 2.54, 3).as_deref(), Some("1.1"));
        // Never to nothing, nor from what is no number.
        assert_eq!(on("1", -1.0, 0), None);
        assert_eq!(on("wide", 1.0, 0), None);
    }

    #[test]
    fn what_is_dragged_stays_until_it_is_half_a_step_away() {
        assert_eq!(snap(42.0, 42.3, 5.0), 42.0);
        assert_eq!(snap(42.0, 44.6, 5.0), 45.0);
        assert_eq!(snap(42.0, 38.9, 5.0), 40.0);
        assert_eq!(snap(2.5, 2.5, 1.0), 2.5);
        assert_eq!(snap(10.0, 10.26, 0.1), 10.3);
    }
}
