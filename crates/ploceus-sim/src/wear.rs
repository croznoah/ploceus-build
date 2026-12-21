//! Sliding wear (Archard): the volume worn away is proportional to the normal force and how
//! far the surfaces slide, `V = k · F · s`, with `k` the material's specific wear rate. The
//! depth on a contact patch is `h = k · p · s` (p the contact pressure).
//!
//! Units: k in mm³/(N·m), forces N, pressures MPa (N/mm²), sliding in mm, volumes mm³,
//! depths mm.
//!
//! The rates are the wear-rate column of the printed-material table (`material::MATERIALS`),
//! kept here so the table's rows stay as they are: order-of-magnitude fits [LIT] from
//! pin-on-disc and journal tests of printed polymers against themselves or steel, dry, at low
//! speed (Bustillos 2018 for PLA; Mohamed 2017 and Hanon 2020 for ABS, PETG, PLA; nylon and
//! CF-nylon from Lin 2019 and Ferreira 2020; TPU abrasion from Arifvianto 2021). Real wear varies
//! about three times either way with speed, heat, lubrication, debris and print settings, so a
//! result is a guide to which joint goes first and roughly when, not a lifetime promise.

use crate::material::{MATERIALS, PrintedMaterial};

/// Specific wear rate (mm³/(N·m)) by table name.
pub const WEAR_RATES: &[(&str, f64)] = &[
    ("PLA", 2.0e-4),
    ("PETG", 1.5e-4),
    ("ABS", 2.5e-4),
    ("ASA", 2.5e-4),
    ("TPU", 1.0e-4),
    ("Nylon PA12", 2.0e-5),
    ("Nylon PA6", 1.5e-5),
    ("PLA-CF", 1.5e-4),
    ("PETG-CF", 1.0e-4),
    ("PA-CF", 8.0e-6),
];

impl PrintedMaterial {
    /// Specific wear rate k (mm³/(N·m)) of this material sliding on itself, dry.
    pub fn wear_rate(&self) -> f64 {
        WEAR_RATES.iter().find(|(n, _)| *n == self.name).map_or(2.0e-4, |(_, k)| *k)
    }
}

/// The wear rate of a material by any of its spellings (`PLA`, `petg`, `nylon`), or None.
pub fn wear_rate(name: &str) -> Option<f64> {
    crate::material::lookup(name).map(|m| m.wear_rate())
}

/// Volume worn (mm³): rate k (mm³/(N·m)), normal force (N), sliding (mm).
pub fn volume(k: f64, force_n: f64, sliding_mm: f64) -> f64 {
    k * force_n * sliding_mm * 1e-3
}

/// Depth worn (mm) on a patch at pressure `p` (MPa) slid over `sliding_mm`.
pub fn depth(k: f64, pressure_mpa: f64, sliding_mm: f64) -> f64 {
    k * pressure_mpa * sliding_mm * 1e-3
}

/// A pin turning in its hole: the radial force spread over the projected bearing area (d · L)
/// as the mean pressure, the sliding at the pin's surface (d/2 per radian of relative turn).
#[derive(Clone, Copy, Debug)]
pub struct Journal {
    /// Pin diameter and bearing length (mm).
    pub d: f64,
    pub length: f64,
}

impl Journal {
    /// Mean bearing pressure (MPa) under a radial force (N).
    pub fn pressure(&self, force_n: f64) -> f64 {
        force_n / (self.d * self.length).max(1e-9)
    }
    /// Sliding (mm) at the pin's surface for a relative turn (rad).
    pub fn sliding(&self, turn_rad: f64) -> f64 {
        0.5 * self.d * turn_rad.abs()
    }
    /// Depth worn (mm) in the softer part over one pass of `(force N, turn rad)` increments,
    /// repeated `cycles` times: Σ k · p_i · s_i · cycles.
    pub fn depth(&self, k: f64, steps: &[(f64, f64)], cycles: f64) -> f64 {
        steps.iter().map(|&(f, t)| depth(k, self.pressure(f), self.sliding(t))).sum::<f64>() * cycles
    }
    /// Volume worn (mm³) over the same: Σ k · F_i · s_i · cycles.
    pub fn volume(&self, k: f64, steps: &[(f64, f64)], cycles: f64) -> f64 {
        steps.iter().map(|&(f, t)| volume(k, f, self.sliding(t))).sum::<f64>() * cycles
    }
}

/// Every material in the table has a wear rate.
pub fn table_complete() -> bool {
    MATERIALS.iter().all(|m| WEAR_RATES.iter().any(|(n, _)| *n == m.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_material_has_a_wear_rate() {
        assert!(table_complete(), "materials without a wear rate: {:?}", MATERIALS.iter().filter(|m| !WEAR_RATES.iter().any(|(n, _)| *n == m.name)).map(|m| m.name).collect::<Vec<_>>());
        // Nylons wear far less than PLA (why printed bushings are nylon).
        assert!(wear_rate("nylon").unwrap() < 0.2 * wear_rate("PLA").unwrap());
    }

    #[test]
    fn archard_closed_forms() {
        // 10 N sliding 1 m on PLA: k F s = 2e-4 · 10 · 1 = 2e-3 mm³.
        assert!((volume(2.0e-4, 10.0, 1000.0) - 2.0e-3).abs() < 1e-15);
        // The depth on a 4 mm² patch is the volume over the patch: same as k p s.
        assert!((depth(2.0e-4, 10.0 / 4.0, 1000.0) - 2.0e-3 / 4.0).abs() < 1e-15);
        // A 3 mm pin 5 mm long carrying 15 N, swinging ±45° (a quarter turn each way, so π/2
        // rad of turn per cycle there and back... here one pass of π/2): pressure 1 MPa, sliding
        // 1.5 · π/2 mm, depth k p s per cycle.
        let j = Journal { d: 3.0, length: 5.0 };
        assert!((j.pressure(15.0) - 1.0).abs() < 1e-12);
        let per = depth(2.0e-4, 1.0, 1.5 * std::f64::consts::FRAC_PI_2);
        let steps: Vec<(f64, f64)> = (0..10).map(|_| (15.0, std::f64::consts::FRAC_PI_2 / 10.0)).collect();
        assert!((j.depth(2.0e-4, &steps, 1e5) - per * 1e5).abs() < 1e-12 * per * 1e5);
        assert!((j.volume(2.0e-4, &steps, 1.0) - volume(2.0e-4, 15.0, 1.5 * std::f64::consts::FRAC_PI_2)).abs() < 1e-15);
    }
}
