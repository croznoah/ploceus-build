//! Fits across temperature against hand calculations: clearance swing, the temperature a fit
//! binds at, Lamé press-fit pressure and holding force, and long spans of mixed materials.

use ploceus_sim::expansion::*;
use ploceus_sim::softening::material;

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1e-12)
}

fn fit(shaft: &str, sd: f64, hole: &str, hd: f64, intent: FitIntent) -> RoundFit<'static> {
    RoundFit {
        name: "f".into(),
        shaft: material(shaft).unwrap(),
        shaft_d: sd,
        hole: material(hole).unwrap(),
        hole_d: hd,
        at_c: 20.0,
        intent,
        hub_d: None,
        length: None,
        friction: 0.3,
        hub_yield_mpa: None,
        hub_split_mpa: None,
        shaft_bore: 0.0,
        shaft_yield_mpa: None,
    }
}

#[test]
fn steel_in_aluminium_clearance_swing() {
    let f = fit("steel", 10.0, "aluminium", 10.02, FitIntent::Clearance { min: 0.005, max: Some(0.05) });
    let r = f.check(-40.0, 80.0);
    let slope = 10.02 * 23.6e-6 - 10.0 * 11.1e-6;
    assert!(near(r.per_degree, slope, 1e-9));
    assert!(near(r.clearance_low, 0.02 - 60.0 * slope, 1e-9));
    assert!(near(r.clearance_high, 0.02 + 60.0 * slope, 1e-9));
    assert_eq!(r.verdict, FitVerdict::Pass);
}

#[test]
fn pla_shaft_in_aluminium_binds_when_hot() {
    // PLA grows faster than aluminium: binds above 20 + (0.05 - 0.1) / slope.
    let f = fit("PLA", 20.0, "aluminium", 20.1, FitIntent::Clearance { min: 0.05, max: None });
    let slope: f64 = 20.1 * 23.6e-6 - 20.0 * 68e-6;
    let t_bind: f64 = 20.0 + (0.05 - 0.1) / slope;
    assert!((t_bind - 76.5).abs() < 0.1);
    let ok = f.check(-10.0, 70.0);
    assert_eq!(ok.verdict, FitVerdict::Pass);
    let r = f.check(-10.0, 90.0);
    assert_eq!(r.verdict, FitVerdict::Binds);
    assert!(near(r.binds_from_c.unwrap(), t_bind, 1e-9));
    let text = r.lines.join("\n");
    eprintln!("{text}");
    assert!(text.contains("too tight above 76 °C") && text.contains("grows into the Aluminium 6061-T6 hole"), "{text}");
    // The fix opens the hole just enough.
    let grow = 0.05 - r.clearance_high;
    assert!(text.contains(&format!("to {:.3} mm", 20.1 + grow)), "{text}");
    let fixed = RoundFit { hole_d: 20.1 + grow + 1e-6, ..f };
    assert_eq!(fixed.check(-10.0, 90.0).verdict, FitVerdict::Pass);
    // And PLA near 90 °C is past its glass transition: the note says so.
    assert!(text.contains("past its glass transition"));
}

#[test]
fn press_fit_pressure_holding_force_and_split_hub() {
    let mut f = fit("steel", 5.0, "PLA", 4.9, FitIntent::Press { min: 0.02, max: None });
    f.hub_d = Some(12.0);
    f.length = Some(8.0);
    f.hub_yield_mpa = Some(45.0);
    let r = f.check(20.0, 20.0);
    // Lamé by hand.
    let k = (144.0 + 25.0) / (144.0 - 25.0);
    let p = 0.1 / (5.0 * ((k + 0.35) / 3000.0 + (1.0 - 0.3) / 210_000.0));
    assert!(near(r.pressure_mpa.unwrap().1, p, 1e-9), "{:?} vs {p}", r.pressure_mpa);
    assert!(near(r.hoop_mpa.unwrap(), p * k, 1e-9));
    assert!(near(r.hold_n.unwrap().1, 0.3 * p * std::f64::consts::PI * 5.0 * 8.0, 1e-9));
    // 34 MPa on the bore puts 48 MPa of hoop stress into PLA, 71 MPa with the pressure: it splits.
    let mises = p * (k * k + k + 1.0).sqrt();
    assert_eq!(r.verdict, FitVerdict::Binds);
    let text = r.lines.join("\n");
    eprintln!("{text}");
    assert!(text.contains("the hub splits") && text.contains(&format!("at most {:.3} mm interference", 0.1 * 45.0 / mises)), "{text}");
    // A gentler fit holds and lets go only when hot: interference falls 2.82e-4 mm/°C.
    let mut g = fit("steel", 5.0, "PLA", 4.96, FitIntent::Press { min: 0.02, max: None });
    g.hub_d = Some(12.0);
    let r = g.check(-20.0, 140.0);
    let t_loose = 20.0 + (0.04 - 0.02) / (5.0 * 11.1e-6 - 4.96 * 68e-6) * -1.0;
    assert_eq!(r.verdict, FitVerdict::Loosens);
    assert!(near(r.loosens_from_c.unwrap(), t_loose, 1e-6), "{:?} vs {t_loose}", r.loosens_from_c);
}

/// A hollow shaft gives way under the hub, so it grips less and is itself stressed more; what is
/// asked of each is told against what it takes.
#[test]
fn a_hollow_shaft_grips_less_and_is_crushed_first() {
    let mut f = fit("aluminium", 10.0, "steel", 9.95, FitIntent::Press { min: 0.0, max: None });
    f.hub_d = Some(20.0);
    f.hub_yield_mpa = Some(1000.0);
    f.shaft_yield_mpa = Some(276.0);
    let solid = f.check(20.0, 20.0);
    f.shaft_bore = 7.0;
    let r = f.check(20.0, 20.0);
    let (al, st) = (f.shaft, f.hole);
    let (k, ks) = (500.0 / 300.0, 149.0 / 51.0);
    let p = 0.05 / (10.0 * ((k + st.poisson) / st.e_mpa + (ks - al.poisson) / al.e_mpa));
    assert!(near(r.pressure_mpa.unwrap().1, p, 1e-9) && p < 0.6 * solid.pressure_mpa.unwrap().1, "{:?} {p}", r.pressure_mpa);
    assert_eq!((solid.verdict, r.verdict), (FitVerdict::Pass, FitVerdict::Binds));
    let text = r.lines.join("\n");
    let most = 0.05 * 276.0 / (2.0 * p * 100.0 / 51.0);
    assert!(text.contains("it is crushed") && text.contains(&format!("at most {most:.3} mm")), "{text}");
}

#[test]
fn a_swing_wider_than_the_window_has_no_hole_size() {
    let f = fit("TPU", 10.0, "steel", 10.1, FitIntent::Clearance { min: 0.05, max: Some(0.15) });
    let r = f.check(-20.0, 80.0);
    assert_eq!(r.verdict, FitVerdict::BindsAndLoosens);
    assert!(r.lines.join("\n").contains("no hole size works"));
}

#[test]
fn bracket_on_a_rail() {
    // 300 mm PLA bracket on an aluminium rail, fixed at both ends with 0.2 mm of play,
    // 20 to 70 °C: ΔL = 300 (68 - 23.6) e-6 · 50 = 0.666 mm.
    let pla = material("PLA").unwrap();
    let al = material("aluminium").unwrap();
    let r = span("rail", 300.0, pla, al, 20.0, 20.0, 70.0, 0.2);
    assert!(near(r.mismatch, 0.666, 1e-9));
    assert!(!r.ok);
    assert!(near(r.stress_mpa, 0.466 / 300.0 * 3000.0, 1e-9));
    assert!(r.line.contains("slot the holes"), "{}", r.line);
    assert!(span("rail", 300.0, pla, al, 20.0, 20.0, 70.0, 0.7).ok);
}
