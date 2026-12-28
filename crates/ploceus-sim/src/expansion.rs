//! Thermal expansion between parts of different materials: round fits that bind or loosen
//! over a temperature range, press fits that lose their grip or split their hub, and long
//! parts of different materials fixed together (a PLA bracket on an aluminium rail) that
//! fight each other as the temperature swings.
//!
//! Everything is linear expansion, `d(T) = d₀ (1 + α (T − T₀))`, so clearance is linear in
//! temperature and its extremes sit at the ends of the range; press-fit pressure is Lamé's
//! thick-cylinder result for a solid shaft in a hub. Units: mm, °C, MPa, N.

use crate::softening::{self, Load, ThermalMaterial};

#[derive(Clone, Debug)]
pub struct RoundFit<'a> {
    pub name: String,
    pub shaft: &'a ThermalMaterial,
    pub shaft_d: f64,
    pub hole: &'a ThermalMaterial,
    pub hole_d: f64,
    /// Temperature the sizes are given at (as printed and assembled).
    pub at_c: f64,
    pub intent: FitIntent,
    /// For press fits: the hub's outside diameter (for its pressure and hoop stress), the
    /// engaged length and friction (for holding force), and the hub's yield stress.
    pub hub_d: Option<f64>,
    pub length: Option<f64>,
    pub friction: f64,
    pub hub_yield_mpa: Option<f64>,
    /// What the hub takes of a pull round the bore where its layers part under it.
    pub hub_split_mpa: Option<f64>,
    /// The hole through the shaft (0: solid) and the shaft's yield stress.
    pub shaft_bore: f64,
    pub shaft_yield_mpa: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FitIntent {
    /// A shaft that must turn or slide: clearance (diametral) at least `min`, at most `max`.
    Clearance { min: f64, max: Option<f64> },
    /// A press fit: interference (diametral) at least `min` to hold, at most `max` if given.
    Press { min: f64, max: Option<f64> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FitVerdict {
    Pass,
    /// Too tight somewhere in the range (binds, or a press fit splits its hub).
    Binds,
    /// Too loose somewhere in the range (rattles, or a press fit lets go).
    Loosens,
    /// Both, at the two ends of the range.
    BindsAndLoosens,
}

#[derive(Clone, Debug)]
pub struct FitReport {
    pub verdict: FitVerdict,
    /// Diametral clearance (negative: interference) at the reference temperature and at the
    /// range's low and high ends.
    pub clearance_at: f64,
    pub clearance_low: f64,
    pub clearance_high: f64,
    /// Change of clearance per °C.
    pub per_degree: f64,
    /// Temperature where it starts to bind / loosen, when inside the range.
    pub binds_from_c: Option<f64>,
    pub loosens_from_c: Option<f64>,
    /// For press fits: contact pressure and holding force (min, max over the range), and the
    /// hub's highest hoop stress.
    pub pressure_mpa: Option<(f64, f64)>,
    pub hold_n: Option<(f64, f64)>,
    pub hoop_mpa: Option<f64>,
    pub lines: Vec<String>,
}

/// Lamé: contact pressure of a shaft with a hole of `bore` through it (0: solid) in a hub with
/// diametral interference `delta`.
pub fn press_pressure(delta: f64, d: f64, bore: f64, hub_d: f64, shaft: &ThermalMaterial, hub: &ThermalMaterial) -> f64 {
    if delta <= 0.0 {
        return 0.0;
    }
    let k = (hub_d * hub_d + d * d) / (hub_d * hub_d - d * d);
    let ks = (d * d + bore * bore) / (d * d - bore * bore);
    delta / (d * ((k + hub.poisson) / hub.e_mpa + (ks - shaft.poisson) / shaft.e_mpa))
}

/// Hoop stress at the bore of the hub, MPa.
pub fn hoop_stress(p: f64, d: f64, hub_d: f64) -> f64 {
    p * (hub_d * hub_d + d * d) / (hub_d * hub_d - d * d)
}

/// Von Mises stress at the bore of the hub, MPa: the pull round it with the pressure on it.
pub fn bore_stress(p: f64, d: f64, hub_d: f64) -> f64 {
    let h = hoop_stress(p, d, hub_d);
    (h * h + h * p + p * p).sqrt()
}

/// The highest stress in the shaft, MPa: all through a solid one, at the hole of a hollow one.
pub fn shaft_stress(p: f64, d: f64, bore: f64) -> f64 {
    if bore <= 0.0 { p } else { 2.0 * p * d * d / (d * d - bore * bore) }
}

impl RoundFit<'_> {
    /// How much of what it takes each asks at pressure `p` (over 1: too much): the hub giving at
    /// its bore, its layers parting, the shaft.
    fn asked(&self, p: f64, hub_d: f64) -> [f64; 3] {
        let of = |s: f64, most: Option<f64>| most.map_or(0.0, |m| s / m);
        [
            of(bore_stress(p, self.shaft_d, hub_d), self.hub_yield_mpa),
            of(hoop_stress(p, self.shaft_d, hub_d), self.hub_split_mpa),
            of(shaft_stress(p, self.shaft_d, self.shaft_bore), self.shaft_yield_mpa),
        ]
    }

    pub fn clearance(&self, t: f64) -> f64 {
        let dt = t - self.at_c;
        self.hole_d * (1.0 + self.hole.cte * dt) - self.shaft_d * (1.0 + self.shaft.cte * dt)
    }

    /// Check the fit from `t_low` to `t_high`.
    pub fn check(&self, t_low: f64, t_high: f64) -> FitReport {
        let (t_low, t_high) = (t_low.min(t_high), t_low.max(t_high));
        let c0 = self.clearance(self.at_c);
        let (cl, ch) = (self.clearance(t_low), self.clearance(t_high));
        let slope = self.hole_d * self.hole.cte - self.shaft_d * self.shaft.cte;
        let cross = |c: f64| -> Option<f64> {
            if slope.abs() < 1e-15 {
                return None;
            }
            let t = self.at_c + (c - c0) / slope;
            (t >= t_low - 1e-9 && t <= t_high + 1e-9).then_some(t)
        };
        let (cmin, cmax) = (cl.min(ch), cl.max(ch));
        // Tight and loose limits as clearances: a press fit's interference i is clearance -i.
        let (tight, loose) = match self.intent {
            FitIntent::Clearance { min, max } => (min, max),
            FitIntent::Press { min, max } => (max.map_or(f64::NEG_INFINITY, |m| -m), Some(-min)),
        };
        let mut too_tight = cmin < tight - 1e-12;
        let too_loose = loose.is_some_and(|l| cmax > l + 1e-12);
        let binds_from_c = if too_tight { cross(tight) } else { None };
        let loosens_from_c = match loose { Some(l) if too_loose => cross(l), _ => None };

        // Press-fit mechanics.
        let (mut pressure_mpa, mut hold_n, mut hoop_mpa) = (None, None, None);
        let mut lines = Vec::new();
        let sizes = format!("{} {:.3} in {} {:.3} at {:.0} °C", self.shaft.name, self.shaft_d, self.hole.name, self.hole_d, self.at_c);
        if let (FitIntent::Press { .. }, Some(hub_d)) = (self.intent, self.hub_d) {
            let p_at = |c: f64| press_pressure(-c, self.shaft_d, self.shaft_bore, hub_d, self.shaft, self.hole);
            let (p_lo, p_hi) = (p_at(cmax), p_at(cmin));
            pressure_mpa = Some((p_lo, p_hi));
            let hoop = hoop_stress(p_hi, self.shaft_d, hub_d);
            hoop_mpa = Some(hoop);
            if let Some(l) = self.length {
                let f = |p: f64| self.friction * p * std::f64::consts::PI * self.shaft_d * l;
                hold_n = Some((f(p_lo), f(p_hi)));
            }
            // Stress is linear in interference: the most the two take.
            let asked = self.asked(p_hi, hub_d);
            let worst = asked.iter().fold(0.0, |a: f64, b| a.max(*b));
            if worst > 1.0 {
                too_tight = true;
                let most = -cmin / worst;
                let what = if asked[2] >= worst {
                    format!("the shaft is stressed to {:.0} MPa, over its {:.0} MPa yield: it is crushed", shaft_stress(p_hi, self.shaft_d, self.shaft_bore), self.shaft_yield_mpa.unwrap_or(0.0))
                } else if asked[1] >= worst {
                    format!("hub hoop stress {hoop:.0} MPa at the bore pulls its layers apart, which take {:.0} MPa: the hub splits", self.hub_split_mpa.unwrap_or(0.0))
                } else {
                    let y = self.hub_yield_mpa.unwrap_or(0.0);
                    let then = if hoop > y { "the hub splits" } else { "the bore gives and the fit slackens" };
                    format!("hub stress {:.0} MPa at the bore is over its {y:.0} MPa yield: {then}", bore_stress(p_hi, self.shaft_d, hub_d))
                };
                let hub = match hub_for_stress(self, -cmin) {
                    Some(h) => format!(", or a hub of {h:.1} mm outside or more"),
                    None => " (a bigger hub is no cure: it grips harder)".into(),
                };
                lines.push(format!("  {what}; at most {most:.3} mm interference{hub}"));
            }
        }
        let verdict = match (too_tight, too_loose) {
            (false, false) => FitVerdict::Pass,
            (true, false) => FitVerdict::Binds,
            (false, true) => FitVerdict::Loosens,
            (true, true) => FitVerdict::BindsAndLoosens,
        };
        let fmt_c = |c: f64| if c >= 0.0 { format!("{c:.3} mm clearance") } else { format!("{:.3} mm interference", -c) };
        let word = match verdict {
            FitVerdict::Pass => "PASS",
            FitVerdict::Binds => if matches!(self.intent, FitIntent::Press { .. }) { "TOO TIGHT" } else { "BINDS" },
            FitVerdict::Loosens => if matches!(self.intent, FitIntent::Press { .. }) { "LETS GO" } else { "LOOSENS" },
            FitVerdict::BindsAndLoosens => "FAILS BOTH WAYS",
        };
        lines.insert(
            0,
            format!(
                "fit `{}` ({sizes}), {:.0} to {:.0} °C: {word}; {} at {:.0} °C, {} at {:.0} °C, {} at {:.0} °C ({:+.4} mm per °C)",
                self.name, t_low, t_high, fmt_c(c0), self.at_c, fmt_c(cl), t_low, fmt_c(ch), t_high, slope
            ),
        );
        if let Some(t) = binds_from_c {
            let side = if slope > 0.0 { "below" } else { "above" };
            let why = if slope > 0.0 {
                format!("the {} hole shrinks onto the {} shaft as it cools", self.hole.name, self.shaft.name)
            } else {
                format!("the {} shaft grows into the {} hole as it warms", self.shaft.name, self.hole.name)
            };
            lines.push(format!("  too tight {side} {t:.0} °C: {why}"));
        }
        if let Some(t) = loosens_from_c {
            let side = if slope > 0.0 { "above" } else { "below" };
            lines.push(format!("  too loose {side} {t:.0} °C"));
        }
        if let (Some((p_lo, p_hi)), Some(hoop)) = (pressure_mpa, hoop_mpa) {
            let mut l = format!("  press: {p_lo:.1}..{p_hi:.1} MPa on the bore, hub hoop stress up to {hoop:.0} MPa");
            if let Some((f_lo, f_hi)) = hold_n {
                l.push_str(&format!(", holds {f_lo:.0}..{f_hi:.0} N axially at friction {}", self.friction));
            }
            lines.push(l);
        }
        // What to change.
        let swing = (ch - cl).abs();
        if verdict != FitVerdict::Pass {
            let window = loose.map(|l| l - tight);
            if window.is_some_and(|w| swing > w) {
                lines.push(format!(
                    "  no hole size works over this range: the fit swings {swing:.3} mm, more than the {:.3} mm allowed; use materials closer in expansion ({} {:.0}, {} {:.0} µm/m/°C), narrow the range, or a sprung or slotted fit",
                    window.unwrap(),
                    self.shaft.name,
                    self.shaft.cte * 1e6,
                    self.hole.name,
                    self.hole.cte * 1e6
                ));
            } else if too_tight && !too_loose && cmin < tight {
                let grow = tight - cmin;
                lines.push(format!("  open the hole by {grow:.3} mm (to {:.3} mm) to keep {} over the whole range", self.hole_d + grow, fmt_c(tight)));
            } else if too_loose && !too_tight {
                let shrink = cmax - loose.unwrap();
                lines.push(format!("  close the hole by {shrink:.3} mm (to {:.3} mm) so it still {} at {:.0} °C", self.hole_d - shrink, if matches!(self.intent, FitIntent::Press { .. }) { "grips" } else { "stays snug" }, if slope > 0.0 { t_high } else { t_low }));
            }
        }
        // Plastics soften near their glass transition: a fit relaxes whatever the sizes say.
        for m in [self.shaft, self.hole] {
            if let Some((limit, what)) = softening::softening_limit(m, if matches!(self.intent, FitIntent::Press { .. }) { Load::Light } else { Load::None }) {
                if m.hdt_045_c.is_some() && t_high > limit - 10.0 {
                    let rel = if t_high > limit { "past" } else { "near" };
                    lines.push(format!("  note: {} reaches {t_high:.0} °C, {rel} its {what} ({limit:.0} °C): it creeps and the fit relaxes over time", m.name));
                }
            }
        }
        if matches!(self.intent, FitIntent::Press { .. }) && [self.shaft, self.hole].iter().any(|m| m.tg_c.is_some()) {
            lines.push("  note: printed press fits also relax by creep over weeks; a rib-crush or a screw holds better long-term".into());
        }
        FitReport { verdict, clearance_at: c0, clearance_low: cl, clearance_high: ch, per_degree: slope, binds_from_c, loosens_from_c, pressure_mpa, hold_n, hoop_mpa, lines }
    }
}

/// The least hub that stands the interference `delta`, where a bigger one does. The pull round its
/// bore falls with its size, but the pressure on it and on the shaft grows.
fn hub_for_stress(f: &RoundFit, delta: f64) -> Option<f64> {
    let d = f.shaft_d;
    let (mut lo, mut hi) = (d * 1.01, d * 50.0);
    let asked = |hd: f64| f.asked(press_pressure(delta, d, f.shaft_bore, hd, f.shaft, f.hole), hd);
    let hub = |hd: f64| asked(hd)[0].max(asked(hd)[1]);
    if hub(hi) > 1.0 {
        return None;
    }
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if hub(mid) > 1.0 { lo = mid } else { hi = mid }
    }
    (asked(hi)[2] <= 1.0).then_some(hi)
}

#[derive(Clone, Debug)]
pub struct SpanReport {
    /// Length difference between the two parts over the range, mm (largest magnitude).
    pub mismatch: f64,
    pub at_c: f64,
    /// Strain forced into the more flexible part if fully held, and its stress, MPa.
    pub stress_mpa: f64,
    pub ok: bool,
    pub line: String,
}

/// Two parts fixed together at points `length` mm apart (a bracket screwed to a rail at both
/// ends), with `slack` mm of play in the fixings (slotted holes give more). Over the range, the
/// difference in their expansion beyond the slack is forced into the more flexible part.
pub fn span(name: &str, length: f64, a: &ThermalMaterial, b: &ThermalMaterial, at_c: f64, t_low: f64, t_high: f64, slack: f64) -> SpanReport {
    let d = |t: f64| length * (a.cte - b.cte) * (t - at_c);
    let (dl, dh) = (d(t_low), d(t_high));
    let (mismatch, at) = if dl.abs() > dh.abs() { (dl, t_low) } else { (dh, t_high) };
    let forced = (mismatch.abs() - slack).max(0.0);
    let soft = if a.e_mpa < b.e_mpa { a } else { b };
    let stress = forced / length * soft.e_mpa;
    let ok = forced <= 0.0;
    let line = if ok {
        format!("span `{name}` ({:.0} mm, {} on {}): moves {:.2} mm against each other at {at:.0} °C, inside its {slack:.2} mm of play: PASS", length, a.name, b.name, mismatch.abs())
    } else {
        format!(
            "span `{name}` ({:.0} mm, {} on {}): moves {:.2} mm against each other at {at:.0} °C, {forced:.2} mm more than its {slack:.2} mm of play: {} is forced to {:.1} MPa and bows, cracks or shears its fixings; slot the holes ±{:.1} mm along the length, or fix it at one point and let the rest slide",
            length,
            a.name,
            b.name,
            mismatch.abs(),
            soft.name,
            stress,
            (mismatch.abs() / 2.0 + 0.05).max(0.1)
        )
    };
    SpanReport { mismatch, at_c: at, stress_mpa: stress, ok, line }
}
