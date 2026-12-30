//! Fatigue for parts that flex repeatedly: cycles to failure from the material's S-N curve,
//! with mean-stress correction, print orientation, and Miner's rule for mixed loading.
//!
//! Units: MPa, cycles. The S-N curve is Basquin's σa = σf'·(2N)^b for fully reversed loading
//! (Basquin 1910; see Dowling, "Mechanical Behavior of Materials", ch. 9). Mean-stress
//! corrections give the equivalent fully reversed amplitude σar:
//! - Goodman: σar = σa / (1 − σm/σu)
//! - Gerber: σar = σa / (1 − (σm/σu)²)
//! - Soderberg: σar = σa / (1 − σm/σy)
//! - Smith-Watson-Topper: σar = √(σmax·σa)
//! - Peak: σar = σmax, for printed plastics, whose curves are of that ([`SnCurve::peak`])
//!
//! Compressive mean stress is given no benefit (σar = σa) for Goodman, Gerber and Soderberg,
//! the usual conservative choice for polymers.

use ploceus_geom::math::Math;
use crate::material::{Grain, Material, PrintFrame};
use crate::reduced::g;
use ploceus_geom::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MeanStress {
    /// Goodman line (the default: conservative for most printed plastics).
    #[default]
    Goodman,
    Gerber,
    Soderberg,
    /// Smith-Watson-Topper.
    Swt,
    /// The highest stress alone.
    Peak,
    /// No correction (fully reversed data used as is).
    None,
}

/// Cycles beyond which the S-N data stops (reported as "over 10⁸").
pub const RUNOUT: f64 = 1e8;

/// Equivalent fully reversed amplitude. `Err` when the mean stress alone reaches the strength.
pub fn equivalent_amplitude(sa: f64, sm: f64, uts: f64, yield_: f64, method: MeanStress) -> Result<f64, String> {
    let sa = sa.abs();
    let corrected = |limit: f64, square: bool| -> Result<f64, String> {
        if sm <= 0.0 {
            return Ok(sa);
        }
        let r = sm / limit;
        let d = if square { 1.0 - r * r } else { 1.0 - r };
        if d <= 0.0 {
            Err(format!("mean stress {} MPa reaches the strength {} MPa: it fails without cycling", g(sm), g(limit)))
        } else {
            Ok(sa / d)
        }
    };
    match method {
        MeanStress::Goodman => corrected(uts, false),
        MeanStress::Gerber => corrected(uts, true),
        MeanStress::Soderberg => corrected(yield_, false),
        MeanStress::Swt => {
            let smax = sm + sa;
            Ok(if smax <= 0.0 { 0.0 } else { (smax * sa).sqrt() })
        }
        MeanStress::Peak => Ok(sa.max(sm + sa)),
        MeanStress::None => Ok(sa),
    }
}

/// Cycles to failure for an equivalent fully reversed amplitude, from Basquin's law:
/// N = ½·(σar/σf')^(1/b). Infinite for zero amplitude.
pub fn basquin_cycles(sf: f64, b: f64, sar: f64) -> f64 {
    if sar <= 0.0 {
        return f64::INFINITY;
    }
    0.5 * (sar / sf).dpowf(1.0 / b)
}

#[derive(Clone, Debug)]
pub struct FatigueResult {
    pub amplitude: f64,
    pub mean: f64,
    /// Equivalent fully reversed amplitude after the mean-stress correction.
    pub equivalent_amplitude: f64,
    /// Predicted cycles to failure (may be infinite or above [`RUNOUT`]).
    pub cycles: f64,
    /// Strength used (MPa), after print orientation.
    pub strength: f64,
    /// True when the peak stress alone breaks the part.
    pub static_failure: bool,
    pub method: MeanStress,
    pub notes: Vec<String>,
}

impl FatigueResult {
    /// Safety factor on stress amplitude for a target life: the amplitude the part could take
    /// for `target` cycles over the amplitude it gets.
    pub fn factor_for(&self, target_cycles: f64, sf: f64, b: f64) -> f64 {
        let allowed = sf * (2.0 * target_cycles).dpowf(b);
        if self.equivalent_amplitude <= 0.0 { f64::INFINITY } else { allowed / self.equivalent_amplitude }
    }

    pub fn cycles_text(&self) -> String {
        if self.static_failure {
            "breaks on the first cycle".into()
        } else if self.cycles >= RUNOUT {
            "over 10⁸ cycles (beyond the S-N data)".into()
        } else {
            format!("about {} cycles", cycles_fmt(self.cycles))
        }
    }

    pub fn facts(&self) -> Vec<String> {
        let mut v = vec![format!(
            "fatigue: {} MPa amplitude about a {} MPa mean ({} MPa equivalent fully reversed): {}",
            g(self.amplitude),
            g(self.mean),
            g(self.equivalent_amplitude),
            self.cycles_text()
        )];
        v.extend(self.notes.iter().cloned());
        v
    }
}

/// "12 000", "3.4 million".
pub fn cycles_fmt(n: f64) -> String {
    if n >= 1e6 {
        format!("{} million", g(n / 1e6))
    } else if n >= 1e4 {
        format!("{} thousand", g(n / 1e3))
    } else {
        format!("{}", n.round())
    }
}

/// Fatigue life of a printed part cycling between `smin` and `smax` (MPa) in direction `dir`
/// (the direction of the cycling stress, e.g. along the arm that bends).
pub fn fatigue_life(frame: &PrintFrame, dir: Vec3, smin: f64, smax: f64, method: MeanStress) -> FatigueResult {
    let m = frame.material;
    let ratio = frame.strength_along(dir) / m.tensile_xy;
    let mut r = life_core(m, ratio, smin, smax, method);
    if ratio < 0.95 && m.grain == Grain::Layers {
        r.notes.push(format!(
            "the stress runs across the layers, where strength and fatigue life are lower ({}% of along-layer strength): print so it runs along the layers",
            (ratio * 100.0).round()
        ));
    }
    r
}

/// Fatigue life along the layers (the best case).
pub fn fatigue_life_xy(m: &Material, smin: f64, smax: f64, method: MeanStress) -> FatigueResult {
    life_core(m, 1.0, smin, smax, method)
}

fn life_core(m: &Material, ratio: f64, smin: f64, smax: f64, method: MeanStress) -> FatigueResult {
    let (lo, hi) = if smin <= smax { (smin, smax) } else { (smax, smin) };
    let sa = 0.5 * (hi - lo);
    let sm = 0.5 * (hi + lo);
    let uts = m.tensile_xy * ratio;
    let yld = m.yield_xy * ratio;
    let Some(sn) = m.fatigue else {
        return FatigueResult { amplitude: sa, mean: sm, equivalent_amplitude: f64::NAN, cycles: f64::NAN, strength: uts, static_failure: false, method, notes: vec![format!("no fatigue data for {}", m.name)] };
    };
    let sf = sn.sf * ratio;
    let method = if sn.peak && method == MeanStress::Goodman { MeanStress::Peak } else { method };
    let mut notes = Vec::new();
    let peak = hi.abs().max(lo.abs());
    if peak >= uts {
        return FatigueResult {
            amplitude: sa,
            mean: sm,
            equivalent_amplitude: f64::INFINITY,
            cycles: 0.0,
            strength: uts,
            static_failure: true,
            method,
            notes: vec![format!("peak stress {} MPa is over the strength {} MPa", g(peak), g(uts))],
        };
    }
    if peak > yld {
        notes.push(format!("peak stress {} MPa is past yield {} MPa: it takes a set, and life is shorter than shown", g(peak), g(yld)));
    }
    let (sar, cycles) = match equivalent_amplitude(sa, sm, uts, yld, method) {
        // (Under what a steel takes for ever, for ever.)
        Ok(sar) if sn.knee.is_some_and(|k| sar <= sn.at(k) * ratio) => (sar, f64::INFINITY),
        Ok(sar) => (sar, basquin_cycles(sf, sn.b, sar)),
        Err(e) => {
            notes.push(e);
            (f64::INFINITY, 0.0)
        }
    };
    let static_failure = cycles == 0.0;
    notes.push(format!(
        "assumes Basquin S-N for {}{} (σf' {} MPa, b {}), {:?} mean-stress correction, smooth surface away from notches",
        if m.grain == Grain::Layers { "printed " } else { "" },
        m.name,
        g(sf),
        trim_b(sn.b),
        method
    ));
    FatigueResult { amplitude: sa, mean: sm, equivalent_amplitude: sar, cycles, strength: uts, static_failure, method, notes }
}

fn trim_b(b: f64) -> f64 {
    (b * 1e4).round() / 1e4
}

/// The largest stress amplitude (MPa) for `cycles` at mean stress `sm`, along the layers.
pub fn allowed_amplitude(m: &Material, cycles: f64, sm: f64) -> f64 {
    let sar = m.fatigue_strength(cycles);
    if sm <= 0.0 {
        sar
    } else if m.fatigue.is_some_and(|f| f.peak) {
        (sar - sm).max(0.0)
    } else { (sar * (1.0 - sm / m.tensile_xy)).max(0.0)
    }
}

/// How many times loads that take it to an amplitude `sa` round a mean `sm` it bears for as long as it bears
/// `allowed` to and fro (MPa): 1 / n = sa / allowed + sm / strength, Goodman's line.
pub fn load_factor(sa: f64, sm: f64, allowed: f64, strength: f64) -> f64 {
    1.0 / (sa / allowed + sm.max(0.0) / strength)
}

/// Fatigue from strain cycling (snaps and flexures moved a set distance): strains are turned
/// into stresses with the modulus along `dir`.
pub fn fatigue_from_strain(frame: &PrintFrame, dir: Vec3, emin: f64, emax: f64, method: MeanStress) -> FatigueResult {
    let e = frame.modulus_along(dir);
    fatigue_life(frame, dir, e * emin, e * emax, method)
}

/// Miner's rule: damage per repeat of a block of loads `(min, max, count)` in MPa, and how many
/// repeats until failure (damage 1).
pub fn miner(m: &Material, blocks: &[(f64, f64, f64)], method: MeanStress) -> (f64, f64) {
    let mut d = 0.0;
    for &(lo, hi, n) in blocks {
        let r = life_core(m, 1.0, lo, hi, method);
        d += if r.cycles == 0.0 { f64::INFINITY } else { n / r.cycles };
    }
    (d, if d > 0.0 { 1.0 / d } else { f64::INFINITY })
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;
    use crate::material::lookup;

    fn close(a: f64, b: f64, rel: f64) {
        assert!((a - b).abs() <= rel * b.abs(), "{a} vs {b}");
    }

    #[test]
    fn mean_stress_corrections_by_hand() {
        // σa 20, σm 10, σu 50, σy 40.
        close(equivalent_amplitude(20.0, 10.0, 50.0, 40.0, MeanStress::Goodman).unwrap(), 25.0, 1e-12);
        close(equivalent_amplitude(20.0, 10.0, 50.0, 40.0, MeanStress::Gerber).unwrap(), 20.0 / 0.96, 1e-12);
        close(equivalent_amplitude(20.0, 10.0, 50.0, 40.0, MeanStress::Soderberg).unwrap(), 20.0 / 0.75, 1e-12);
        close(equivalent_amplitude(20.0, 10.0, 50.0, 40.0, MeanStress::Swt).unwrap(), (30.0f64 * 20.0).sqrt(), 1e-12);
        close(equivalent_amplitude(20.0, -10.0, 50.0, 40.0, MeanStress::Goodman).unwrap(), 20.0, 1e-12);
        assert!(equivalent_amplitude(5.0, 50.0, 50.0, 40.0, MeanStress::Goodman).is_err());
    }

    #[test]
    fn basquin_inverts() {
        // σa = σf'(2N)^b  ⇔  N = ½(σa/σf')^(1/b).
        let (sf, b) = (60.0, -0.085);
        for n in [1e3f64, 1e5, 1e7] {
            let s = sf * (2.0 * n).dpowf(b);
            close(basquin_cycles(sf, b, s), n, 1e-9);
        }
        assert_eq!(basquin_cycles(sf, b, 0.0), f64::INFINITY);
    }

    #[test]
    fn printed_life_and_orientation() {
        let pla = lookup("PLA").unwrap();
        // Fully reversed at the 10⁵-cycle strength gives 10⁵ cycles.
        let s = pla.fatigue_strength(1e5);
        let r = fatigue_life_xy(pla, -s, s, MeanStress::Goodman);
        close(r.cycles, 1e5, 1e-9);
        assert!(r.facts()[0].contains("100 thousand"));
        // Off and on again with the same peak lasts as long: what is printed breaks by its peak.
        let r0 = fatigue_life_xy(pla, 0.0, s, MeanStress::Goodman);
        close(r0.cycles, r.cycles, 1e-9);
        // A metal lasts longer so.
        let steel = lookup("steel").unwrap();
        let s4 = steel.fatigue_strength(1e5);
        assert!(fatigue_life_xy(steel, 0.0, s4, MeanStress::Goodman).cycles > 1.1e5);
        // As measured: PLA 6.7 MPa for two million (Ezeh and Susmel 2020), 16.2 for 38 to 49 thousand and
        // PETG 10.2 for 79 to 193 thousand (Martins et al. 2024), PA12 7.9 / 0.95 for 951 thousand
        // (Rodrigues et al. 2026).
        for (name, peak, n) in [("PLA", 6.7, 2e6), ("PLA", 16.2, 43e3), ("PETG", 10.2, 125e3), ("PETG", 20.4, 13e3), ("ASA", 9.1, 252e3), ("PA12", 8.3, 951e3)] {
            let r = fatigue_life_xy(lookup(name).unwrap(), 0.1 * peak, peak, MeanStress::Goodman);
            assert!((0.4..1.6).contains(&(r.cycles / n)), "{name} at {peak} MPa lasts {} and not {n}", r.cycles);
        }
        // Same load across the layers is worse and says so.
        let f = pla.printed(Vec3::Z);
        let across = fatigue_life(&f, Vec3::Z, 0.0, s, MeanStress::Goodman);
        assert!(across.cycles < r0.cycles);
        assert!(across.notes.iter().any(|n| n.contains("across the layers")));
        // Over the strength: breaks at once.
        let bad = fatigue_life_xy(pla, 0.0, 60.0, MeanStress::Goodman);
        assert!(bad.static_failure && bad.cycles_text().contains("first cycle"));
        // Tiny amplitude: beyond the data.
        let tiny = fatigue_life_xy(pla, 0.0, 0.5, MeanStress::Goodman);
        assert!(tiny.cycles > RUNOUT && tiny.cycles_text().contains("10⁸"));
        // Allowed amplitude round-trips through the Goodman correction.
        let a = allowed_amplitude(pla, 1e5, 5.0);
        let rr = fatigue_life_xy(pla, 5.0 - a, 5.0 + a, MeanStress::Goodman);
        close(rr.cycles, 1e5, 1e-9);
    }

    #[test]
    fn strain_cycling_and_miner() {
        let petg = lookup("PETG").unwrap();
        let f = petg.printed(Vec3::Z);
        let a = fatigue_from_strain(&f, Vec3::X, 0.0, 0.01, MeanStress::Goodman);
        let b = fatigue_life_xy(petg, 0.0, petg.e_xy * 0.01, MeanStress::Goodman);
        close(a.cycles, b.cycles, 1e-12);
        // Two blocks each using half the life: damage 1 per repeat.
        let s1 = petg.fatigue_strength(1e4);
        let s2 = petg.fatigue_strength(1e6);
        let (d, repeats) = miner(petg, &[(-s1, s1, 5e3), (-s2, s2, 5e5)], MeanStress::Goodman);
        close(d, 1.0, 1e-9);
        close(repeats, 1.0, 1e-9);
    }

    #[test]
    fn a_factor_is_how_many_times_the_load() {
        let steel = crate::material::lookup("s355").unwrap();
        let a = allowed_amplitude(steel, 1e6, 0.0);
        for peak in [100.0, 300.0, 812.0] {
            // From nothing to so many times the load: just what Goodman lets it bear.
            let half = 0.5 * peak * load_factor(0.5 * peak, 0.5 * peak, a, steel.tensile_xy);
            assert!((allowed_amplitude(steel, 1e6, half) - half).abs() < 1e-9 * a, "{peak}");
        }
        assert!((load_factor(50.0, 0.0, a, steel.tensile_xy) - a / 50.0).abs() < 1e-12);
    }
}
