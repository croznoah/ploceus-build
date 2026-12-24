//! Creep under constant load (shelves, hooks, clamps) over a stated time.
//!
//! Units: MPa, hours, °C. Model (Findley's power law, Findley, Lai & Onaran "Creep and
//! Relaxation of Nonlinear Viscoelastic Materials", 1976, with the material's fitted constants):
//!
//!   ε(t) = σ/E · (1 + a · f(σ) · t_eff^n),   f(σ) = sinh(σ/σn) / (σ/σn)
//!
//! t_eff is the time shifted for temperature: t_eff = t · 10^((T − 23)/c) with
//! c = (HDT − 23)/4, i.e. at the heat deflection temperature four decades of creep happen in
//! the time one does at room temperature (a rough time-temperature superposition shift). At or
//! above the HDT the part simply sags, and the result says so instead of giving a number.
//!
//! Creep rupture (stress-rupture line): σr(t) = σu · (1 − k·log10(t_eff / 0.01 h)).
//!
//! A deflection under constant load grows in proportion to the strain (linear viscoelastic
//! correspondence), so `deflection_after` scales an elastic deflection by ε(t)/ε(0) at the peak
//! stress (conservative). A clamp held at fixed squeeze relaxes: σ(t) ≈ σ0 / (1 + a·f·t^n)
//! (quasi-elastic approximation, relaxation modulus ≈ creep modulus).

use ploceus_geom::math::Math;
use crate::material::{Grain, Material, PrintFrame};
use crate::reduced::g;
use ploceus_geom::Vec3;

const T_REF: f64 = 23.0;
pub(crate) const T0_HOURS: f64 = 0.01;

#[derive(Clone, Debug)]
pub struct CreepResult {
    pub stress: f64,
    pub hours: f64,
    pub temperature: f64,
    /// Time after the temperature shift (h at 23 °C).
    pub effective_hours: f64,
    pub elastic_strain: f64,
    pub creep_strain: f64,
    pub total_strain: f64,
    /// Apparent (creep) modulus σ/ε(t), MPa.
    pub creep_modulus: f64,
    /// total / elastic: how much a deflection grows.
    pub growth: f64,
    /// Hours (at the stated temperature) until creep rupture at this stress.
    pub rupture_hours: f64,
    /// True when it ruptures within the time asked, strains past half its elongation at break,
    /// or the temperature is at or above the HDT.
    pub fails: bool,
    pub warnings: Vec<String>,
    pub assumptions: Vec<String>,
    /// At or above the heat deflection temperature: the strain figures are not meaningful.
    pub above_hdt: bool,
    material: &'static str,
}

impl CreepResult {
    pub fn facts(&self) -> Vec<String> {
        if self.above_hdt {
            // No strain or rupture number here: past the HDT the model has none to give.
            let mut v = vec![format!(
                "creep ({} at {} MPa at {} °C): sags without limit, {} °C is at or above its heat deflection temperature",
                self.material,
                g(self.stress),
                g(self.temperature),
                g(self.temperature)
            )];
            v.extend(self.warnings.iter().map(|w| format!("warning: {w}")));
            return v;
        }
        let mut v = vec![format!(
            "creep ({} at {} MPa for {} at {} °C): strain grows from {}% to {}% ({}× the elastic strain, so deflections grow {}×), creep modulus {} MPa; rupture after about {}",
            self.material,
            g(self.stress),
            hours_fmt(self.hours),
            g(self.temperature),
            g(self.elastic_strain * 100.0),
            g(self.total_strain * 100.0),
            g(self.growth),
            g(self.growth),
            g(self.creep_modulus),
            hours_fmt(self.rupture_hours)
        )];
        v.extend(self.warnings.iter().map(|w| format!("warning: {w}")));
        v.push(format!("assumes {}", self.assumptions.join("; ")));
        v
    }
}

/// "3 days", "2.5 years".
pub fn hours_fmt(h: f64) -> String {
    if !h.is_finite() {
        "never (within the model)".into()
    } else if h >= 24.0 * 365.0 * 1000.0 {
        "over 1000 years".into()
    } else if h >= 24.0 * 365.0 {
        let y = g(h / (24.0 * 365.0));
        format!("{y} year{}", if y == "1" { "" } else { "s" })
    } else if h >= 48.0 {
        format!("{} days", g(h / 24.0))
    } else if h >= 1.0 {
        format!("{} hours", g(h))
    } else {
        format!("{} minutes", g(h * 60.0))
    }
}

/// Temperature shift factor a_T (time multiplier) for `mat` at `temp` °C.
pub fn shift_factor(mat: &Material, temp: f64) -> f64 {
    if temp <= T_REF || !mat.hdt.is_finite() {
        return 1.0;
    }
    let c = ((mat.hdt - T_REF) / 4.0).max(1.0);
    10f64.dpowf((temp - T_REF) / c)
}

fn nonlinearity(mat: &Material, stress: f64) -> f64 {
    let Some(law) = mat.creep else { return 1.0 };
    let x = stress.abs() / law.sigma_n;
    if x < 1e-6 { 1.0 } else { x.dsinh() / x }
}

/// Creep strain multiplier 1 + a·f(σ)·t^n at effective time `t_eff` hours.
fn growth(mat: &Material, stress: f64, t_eff: f64) -> f64 {
    // (One with no creep law does not creep that is worth counting: a metal in a warm room.)
    mat.creep.map_or(1.0, |c| 1.0 + c.a * nonlinearity(mat, stress) * t_eff.max(0.0).dpowf(c.n))
}

/// Hours until creep rupture at `stress` (MPa) against strength `uts`, at `temp`.
pub fn rupture_hours(mat: &Material, stress: f64, uts: f64, temp: f64) -> f64 {
    let s = stress.abs();
    if s <= 0.0 {
        return f64::INFINITY;
    }
    if s >= uts {
        return 0.0;
    }
    let Some(law) = mat.creep else { return f64::INFINITY };
    law.lasts(s / uts) / shift_factor(mat, temp)
}

/// Creep of a part under constant `stress` (MPa) for `hours` at `temp` °C, along the layers.
pub fn creep(mat: &Material, stress: f64, hours: f64, temp: f64) -> CreepResult {
    core(mat, mat.e_xy, mat.tensile_xy, mat.elongation_xy, stress, hours, temp, None)
}

/// Creep with the stress running along `dir` in a printed part.
pub fn creep_along(frame: &PrintFrame, dir: Vec3, stress: f64, hours: f64, temp: f64) -> CreepResult {
    let m = frame.material;
    let across = dir.try_normalized().map(|d| d.dot(frame.up).abs()).unwrap_or(0.0) > 0.7;
    core(
        m,
        frame.modulus_along(dir),
        frame.strength_along(dir),
        frame.elongation_along(dir),
        stress,
        hours,
        temp,
        match m.grain {
            Grain::Layers if across => Some("the load runs across the layers, where the bond creeps and breaks first: print it so the load runs along the layers"),
            Grain::Along if !across => Some("the load runs across the grain, where wood is weakest: turn it so the load runs along the grain"),
            _ => None,
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn core(
    m: &Material,
    e: f64,
    uts: f64,
    elong: f64,
    stress: f64,
    hours: f64,
    temp: f64,
    orient_note: Option<&str>,
) -> CreepResult {
    let a_t = shift_factor(m, temp);
    let t_eff = hours.max(0.0) * a_t;
    let gr = growth(m, stress, t_eff);
    let el = stress.abs() / e;
    let total = el * gr;
    let rupture = rupture_hours(m, stress, uts, temp);
    let mut warnings = Vec::new();
    let mut fails = false;
    let above_hdt = temp >= m.hdt;
    let cracks = m.creep.is_some_and(|c| c.cracks.is_some());
    if above_hdt {
        fails = true;
        warnings.push(format!(
            "{} °C is at or above {}'s heat deflection temperature ({} °C): a loaded part sags without limit; use a material with a higher HDT",
            g(temp),
            m.name,
            g(m.hdt)
        ));
    } else if temp >= m.glass_transition - 10.0 && m.glass_transition > T_REF {
        warnings.push(format!("{} °C is within 10 °C of the glass transition ({} °C): creep figures are rough", g(temp), g(m.glass_transition)));
    }
    if rupture < hours && !above_hdt {
        fails = true;
        warnings.push(format!(
            "{} after about {} under {} MPa, before the {} asked: lower the stress below {} MPa",
            if cracks { "it may break" } else { "creep rupture" },
            hours_fmt(rupture),
            g(stress.abs()),
            hours_fmt(hours),
            g(stress_for_rupture(m, uts, hours, temp))
        ));
    }
    // (What cracks slowly is judged by how long it lasts, above.)
    if total > 0.5 * elong && !above_hdt && !cracks {
        fails = true;
        // Strain rises steadily with stress, so bisect for the stress that keeps it at half the
        // elongation over the same time.
        let (mut lo, mut hi) = (0.0, stress.abs());
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if mid / e * growth(m, mid, t_eff) <= 0.5 * elong { lo = mid } else { hi = mid }
        }
        warnings.push(format!(
            "strain reaches {}%, over half the elongation at break ({}%): expect cracking; lower the stress below {} MPa",
            g(total * 100.0),
            g(elong * 100.0),
            g(lo * 0.99)
        ));
    }
    if let Some(n) = orient_note {
        warnings.push(n.to_string());
    }
    CreepResult {
        stress,
        hours,
        temperature: temp,
        effective_hours: t_eff,
        elastic_strain: el,
        creep_strain: total - el,
        total_strain: total,
        creep_modulus: e / gr,
        growth: gr,
        rupture_hours: rupture,
        fails,
        warnings,
        above_hdt,
        assumptions: vec![
            m.creep.map_or(format!("{} does not creep that is worth counting under {} °C", m.name, g(m.warm.1)), |c| if let Some((n, _)) = c.cracks { format!("{} does not creep, but small cracks grow while it is loaded: its strength goes as time^(-1/{n})", m.name) } else { format!("Findley power-law creep for {}{} (a {}, n {})", if m.grain == Grain::Layers { "printed " } else { "" }, m.name, c.a, c.n) }),
            "constant load, temperature shifted by time-temperature superposition".into(),
        ],
        material: m.name,
    }
}

/// The highest constant stress (MPa) that lasts `hours` at `temp` without creep rupture.
pub fn stress_for_rupture(m: &Material, uts: f64, hours: f64, temp: f64) -> f64 {
    uts * m.creep.map_or(1.0, |c| c.left(hours * shift_factor(m, temp)))
}

/// Deflection after `hours` for a part whose elastic deflection is `initial` (mm) and whose
/// peak stress is `peak_stress`: returns (deflection, result).
pub fn deflection_after(
    mat: &Material,
    initial: f64,
    peak_stress: f64,
    hours: f64,
    temp: f64,
) -> (f64, CreepResult) {
    let r = creep(mat, peak_stress, hours, temp);
    (initial * r.growth, r)
}

/// Stress left in a clamp or press fit held at fixed squeeze after `hours`.
pub fn relaxation(mat: &Material, initial_stress: f64, hours: f64, temp: f64) -> f64 {
    let t_eff = hours.max(0.0) * shift_factor(mat, temp);
    initial_stress / growth(mat, initial_stress, t_eff)
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;
    use crate::material::lookup;

    fn close(a: f64, b: f64, rel: f64) {
        assert!((a - b).abs() <= rel * b.abs(), "{a} vs {b}");
    }

    /// Glass left loaded: the design strength Bedon and Amadio 2017 give for fifty years (Table 1:
    /// 6.75 MPa), three months (9.43) and their rule 0.585 t^(-1/16), t in hours.
    #[test]
    fn glass_left_loaded_holds_what_the_glass_code_says() {
        let m = lookup("glass").unwrap();
        let holds = |h: f64| stress_for_rupture(m, m.tensile_xy, h, 23.0);
        close(holds(1.0 / 60.0), 19.0, 1e-9);
        close(holds(438_000.0), 6.75, 0.05);
        close(holds(2190.0), 9.43, 0.05);
        close(holds(1000.0) / holds(1.0), 1000f64.dpowf(-1.0 / 16.0), 1e-9);
        // It does not sag, and what it holds and how long it lasts are the same rule.
        let r = creep(m, 10.0, 87_600.0, 23.0);
        assert!(r.fails && r.growth == 1.0, "{r:?}");
        close(rupture_hours(m, holds(5000.0), m.tensile_xy, 23.0), 5000.0, 1e-6);
        assert!(!creep(m, 7.0, 87_600.0, 23.0).fails);
    }

    #[test]
    fn findley_by_hand() {
        let pla = lookup("PLA").unwrap();
        // Low stress (f ≈ 1): 1000 h → 1 + 0.08·1000^0.25 = 1.44987.
        let r = creep(pla, 0.5, 1000.0, 23.0);
        let x: f64 = 0.5 / 20.0;
        let f = x.dsinh() / x;
        close(r.growth, 1.0 + 0.08 * f * 1000f64.dpowf(0.25), 1e-12);
        close(r.elastic_strain, 0.5 / 3000.0, 1e-12);
        close(r.total_strain, r.elastic_strain * r.growth, 1e-12);
        close(r.creep_modulus, 3000.0 / r.growth, 1e-12);
        assert!(!r.fails);
        // Nonlinearity: sinh(1)/1 at σ = σn.
        let r = creep(pla, 20.0, 1.0, 23.0);
        close(r.growth, 1.0 + 0.08 * 1f64.dsinh(), 1e-12);
        // Time 0 is elastic.
        close(creep(pla, 10.0, 0.0, 23.0).growth, 1.0, 1e-12);
    }

    #[test]
    fn grows_with_time_and_temperature() {
        let petg = lookup("PETG").unwrap();
        let a = creep(petg, 8.0, 24.0, 23.0);
        let b = creep(petg, 8.0, 24.0 * 365.0, 23.0);
        let c = creep(petg, 8.0, 24.0 * 365.0, 50.0);
        assert!(a.total_strain < b.total_strain && b.total_strain < c.total_strain);
        // Shift: four decades at the HDT.
        close(shift_factor(petg, petg.hdt), 1e4, 1e-9);
        let hot = creep(petg, 2.0, 1.0, 75.0);
        assert!(hot.fails && hot.warnings[0].contains("heat deflection"));
        // PLA in a hot car (60 °C) sags.
        let pla = lookup("PLA").unwrap();
        assert!(creep(pla, 1.0, 10.0, 60.0).fails);
    }

    #[test]
    fn rupture_line_round_trips() {
        let abs = lookup("ABS").unwrap();
        // σr at 1000 h: 1 − 0.08·log10(1e5) = 0.6 of σu.
        close(stress_for_rupture(abs, 40.0, 1000.0, 23.0), 40.0 * 0.6, 1e-12);
        close(rupture_hours(abs, 24.0, 40.0, 23.0), 1000.0, 1e-9);
        let r = creep(abs, 30.0, 1000.0, 23.0);
        assert!(r.fails && r.warnings.iter().any(|w| w.contains("rupture")), "{:?}", r.warnings);
        assert!(r.facts()[0].contains("rupture after about"));
    }

    #[test]
    fn deflection_relaxation_and_orientation() {
        let pa = lookup("nylon").unwrap();
        let (d, r) = deflection_after(pa, 1.5, 6.0, 5000.0, 23.0);
        close(d, 1.5 * r.growth, 1e-12);
        assert!(d > 1.5);
        let s = relaxation(pa, 6.0, 5000.0, 23.0);
        close(s, 6.0 / r.growth, 1e-12);
        let f = pa.printed(Vec3::Z);
        let along = creep_along(&f, Vec3::X, 6.0, 1000.0, 23.0);
        let across = creep_along(&f, Vec3::Z, 6.0, 1000.0, 23.0);
        assert!(across.total_strain > along.total_strain);
        assert!(across.rupture_hours < along.rupture_hours);
        assert!(across.warnings.iter().any(|w| w.contains("across the layers")));
    }

    #[test]
    fn hours_text() {
        assert_eq!(hours_fmt(0.5), "30 minutes");
        assert_eq!(hours_fmt(24.0 * 365.0 * 2.0), "2 years");
        assert_eq!(hours_fmt(72.0), "3 days");
    }
}
