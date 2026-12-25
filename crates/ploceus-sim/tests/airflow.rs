//! The airflow network against closed forms: an orifice, laminar and turbulent ducts, a fan
//! against a vent, openings in series, the air's temperature rise, and the chimney effect.

use ploceus_sim::airflow::*;

const RHO: f64 = 1.2041; // 20 °C

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs()
}

#[test]
fn orifice_between_two_pressures() {
    let mut n = Network::default();
    let hi = n.room_at("plenum", 10.0, 20.0);
    let lo = n.room("room", 20.0);
    n.add("hole", hi, lo, BranchKind::Orifice { area_mm2: 100.0, cd: 0.61 }, 0.0);
    let r = solve(&n).unwrap();
    let q = 0.61 * 100e-6 * (2.0 * 10.0 / RHO).sqrt() * 3600.0;
    assert!(near(r.branch("hole").unwrap().m3h, q, 1e-3), "{} vs {q}", r.branch("hole").unwrap().m3h);
}

#[test]
fn laminar_duct_is_hagen_poiseuille() {
    let mut n = Network::default();
    let a = n.room_at("in", 5.0, 20.0);
    let b = n.room("out", 20.0);
    n.add("tube", a, b, BranchKind::Duct { length_mm: 500.0, diameter_mm: 4.0, roughness_mm: 0.0, k_fittings: 0.0 }, 0.0);
    let r = solve(&n).unwrap();
    let d: f64 = 0.004;
    let q = std::f64::consts::PI * d.powi(4) * 5.0 / (128.0 * MU_AIR * 0.5) * 3600.0;
    assert!(near(r.branch("tube").unwrap().m3h, q, 1e-3), "{} vs {q}", r.branch("tube").unwrap().m3h);
}

#[test]
fn turbulent_smooth_duct_matches_blasius() {
    let mut n = Network::default();
    let a = n.room_at("in", 200.0, 20.0);
    let b = n.room("out", 20.0);
    n.add("duct", a, b, BranchKind::Duct { length_mm: 2000.0, diameter_mm: 25.0, roughness_mm: 0.0, k_fittings: 0.0 }, 0.0);
    let r = solve(&n).unwrap();
    let q = r.branch("duct").unwrap().m3h / 3600.0;
    let d = 0.025;
    let v = q / (std::f64::consts::PI / 4.0 * d * d);
    let re = RHO * v * d / MU_AIR;
    assert!(re > 5000.0 && re < 1e5, "{re}");
    let f_blasius = 0.316 * re.powf(-0.25);
    let dp = f_blasius * (2.0 / d) * RHO / 2.0 * v * v;
    assert!(near(dp, 200.0, 0.05), "Blasius gives {dp} Pa at the solved flow");
}

#[test]
fn fan_against_a_vent_finds_its_operating_point() {
    // Linear fan curve p = p0 (1 - Q/Qf) into a box with one outlet orifice:
    // p0 (1 - Q/Qf) = ρ/2 (Q / (Cd A))², a quadratic in Q.
    let (p0, qf) = (30.0, 20.0); // Pa, m³/h
    let (cd, area) = (0.61, 400e-6);
    let mut n = Network::default();
    let room = n.room("room", 20.0);
    let bx = n.inside("box", 0.0);
    n.add("fan", room, bx, BranchKind::Fan { curve: vec![(0.0, p0), (qf, 0.0)] }, 10.0);
    n.add("vent", bx, room, BranchKind::Orifice { area_mm2: 400.0, cd }, 10.0);
    let r = solve(&n).unwrap();
    let k = RHO / 2.0 / (cd * area * 3600.0f64).powi(2); // Pa per (m³/h)²
    // k Q² + p0/qf Q - p0 = 0
    let b = p0 / qf;
    let q = (-b + (b * b + 4.0 * k * p0).sqrt()) / (2.0 * k);
    let fan = r.branch("fan").unwrap();
    assert!(near(fan.m3h, q, 2e-3), "{} vs {q}", fan.m3h);
    assert!(near(r.node("box").unwrap().pressure_pa, k * q * q, 5e-3));
    assert!(near(r.branch("vent").unwrap().m3h, q, 2e-3));
}

#[test]
fn openings_in_series_and_parallel() {
    // In series: 1/A² adds. In parallel: areas add.
    let mut n = Network::default();
    let a = n.room_at("a", 20.0, 20.0);
    let b = n.room("b", 20.0);
    let mid = n.inside("mid", 0.0);
    n.add("one", a, mid, BranchKind::Orifice { area_mm2: 100.0, cd: 0.6 }, 0.0);
    n.add("two", mid, b, BranchKind::Orifice { area_mm2: 200.0, cd: 0.6 }, 0.0);
    n.add("three", mid, b, BranchKind::Orifice { area_mm2: 100.0, cd: 0.6 }, 0.0);
    let r = solve(&n).unwrap();
    let a2: f64 = 300e-6;
    let a1: f64 = 100e-6;
    let eff = 1.0 / (1.0 / (a1 * a1) + 1.0 / (a2 * a2)).sqrt();
    let q = 0.6 * eff * (2.0 * 20.0 / RHO).sqrt() * 3600.0;
    assert!(near(r.branch("one").unwrap().m3h, q, 2e-3));
    assert!(near(r.branch("two").unwrap().m3h, 2.0 * r.branch("three").unwrap().m3h, 2e-3));
}

#[test]
fn heat_in_a_fan_cooled_box_raises_the_air() {
    let mut n = Network::default();
    let room = n.room("room", 25.0);
    let bx = n.inside("case", 15.0);
    n.add("fan", room, bx, BranchKind::Fan { curve: vec![(0.0, 40.0), (10.0, 30.0), (25.0, 0.0)] }, 20.0);
    n.add("grille", bx, room, BranchKind::Orifice { area_mm2: 600.0, cd: 0.61 }, 20.0);
    let r = solve(&n).unwrap();
    let q = r.branch("fan").unwrap().m3h / 3600.0;
    let dt = 15.0 / (air_density(25.0) * CP_AIR * q);
    assert!(near(r.node("case").unwrap().temp_c - 25.0, dt, 1e-3), "{} vs {dt}", r.node("case").unwrap().temp_c - 25.0);
    // Feeds the conduction solve: air carried away per kelvin.
    assert!(near(r.vent_w_per_k[bx], air_density(25.0) * q * CP_AIR, 1e-6));
    let facts = r.facts(&n).join("\n");
    assert!(facts.contains("fan `fan`") && facts.contains("air in `case`"), "{facts}");
}

#[test]
fn chimney_effect_through_low_and_high_vents() {
    // Two equal vents H apart, heat P inside: each carries half the stack pressure
    // ρ g H ΔT / T, so Q = Cd A √(g H ΔT / T) and ΔT = P / (ρ cp Q):
    // Q³ = (Cd A)² g H P / (ρ cp T).
    let (cd, area, h, p, t_room) = (0.61, 2000e-6, 0.3, 20.0, 20.0);
    let mut n = Network::default();
    let room = n.room("room", t_room);
    let bx = n.inside("cabinet", p);
    n.add("low", room, bx, BranchKind::Orifice { area_mm2: 2000.0, cd }, 0.0);
    n.add("high", bx, room, BranchKind::Orifice { area_mm2: 2000.0, cd }, h * 1000.0);
    let r = solve(&n).unwrap();
    assert!(r.converged, "{:?}", r.notes);
    let tk = t_room + 273.15;
    let rho = air_density(t_room);
    let q = ((cd * area) * (cd * area) * G * h * p / (rho * CP_AIR * tk)).powf(1.0 / 3.0) * 3600.0;
    let got = r.branch("low").unwrap().m3h;
    assert!(near(got, q, 0.05), "{got} vs {q}");
    assert!(got > 0.0 && r.branch("high").unwrap().m3h > 0.0, "air in low, out high");
}

#[test]
fn stalled_fan_and_stagnant_box_are_reported() {
    let mut n = Network::default();
    let room = n.room("room", 20.0);
    let bx = n.inside("box", 0.0);
    n.add("fan", room, bx, BranchKind::Fan { curve: vec![(0.0, 10.0), (30.0, 0.0)] }, 0.0);
    n.add("pinhole", bx, room, BranchKind::Orifice { area_mm2: 1.0, cd: 0.61 }, 0.0);
    let r = solve(&n).unwrap();
    let facts = r.facts(&n).join("\n");
    assert!(facts.contains("near stall"), "{facts}");
    let mut m = Network::default();
    let room = m.room("room", 20.0);
    let bx = m.inside("sealed", 5.0);
    m.add("hole", room, bx, BranchKind::Orifice { area_mm2: 50.0, cd: 0.61 }, 0.0);
    let e = solve(&m).unwrap_err();
    assert_eq!(e, AirflowError::Stagnant { node: "sealed".into() });
    assert!(e.to_string().contains("one low, one high"));
}

/// A heated space with one opening alone has no flow through it, however big the opening: the
/// solver's leftover in that one branch is not a draught (it used to give millions of kelvin
/// for a 60 mm opening, the "flow" being whatever was left of the residual).
#[test]
fn one_opening_alone_is_stagnant_whatever_its_size() {
    for (area, heat) in [(113.0, 3.0), (706.0, 2.0), (1254.0, 0.71), (2812.0, 1.42), (2812.0, 3.0), (20000.0, 5.0)] {
        let mut net = Network::default();
        let room = net.room("room", 25.0);
        let inn = net.inside("inside", heat);
        net.add("v", room, inn, BranchKind::Orifice { area_mm2: area, cd: 0.61 }, 34.2);
        assert!(matches!(solve(&net), Err(AirflowError::Stagnant { .. })), "{area} mm², {heat} W: {:?}", solve(&net).map(|r| r.node("inside").map(|n| n.temp_c)));
    }
}

/// A bay whose openings into the next are all but level: hardly any air passes them. It used to
/// stall the whole network, and the vented space beside it was called stagnant too. With their
/// walls to lose heat through, both get an answer that moves smoothly as the openings part.
#[test]
fn a_bay_with_level_openings_does_not_stall_the_vented_one_beside_it() {
    let mut last: Option<[f64; 2]> = None;
    for k in 0..60 {
        let up = f64::from(k) * 0.01;
        let mut n = Network::default();
        let room = n.room("room", 25.0);
        let low = n.inside("space0", 2.0);
        let hot = n.inside("space1", 12.0);
        n.walls = vec![(low, 0.038), (hot, 0.074)];
        for (i, (a, z)) in [(136.2, 74.6), (139.0, 64.8), (139.0, 70.8), (139.0, 77.7), (139.0, 83.8), (790.9, 115.7), (139.0, 100.1), (139.0, 106.2), (139.0, 113.1), (139.0, 119.1)].into_iter().enumerate() {
            n.add(&format!("vent{i}"), room, hot, BranchKind::Orifice { area_mm2: a, cd: 0.61 }, z);
        }
        for (i, (a, z)) in [(33.4, 57.7), (48.6, 57.7 + up), (34.7, 57.7 + up)].into_iter().enumerate() {
            n.add(&format!("link{i}"), low, hot, BranchKind::Orifice { area_mm2: a, cd: 0.61 }, z);
        }
        let r = solve(&n).unwrap_or_else(|e| panic!("openings {up} mm apart: {e}"));
        assert!(r.converged, "openings {up} mm apart: {:?}", r.notes);
        let t = ["space0", "space1"].map(|x| r.node(x).unwrap().temp_c);
        // No warmer than its walls alone would leave it.
        assert!(t[0] <= 25.0 + 2.0 / 0.038 + 0.1 && t[1] < 90.0, "openings {up} mm apart: {t:?}");
        // The heat in is the heat out: by the walls and with the air.
        let walls = 0.038 * (t[0] - 25.0) + 0.074 * (t[1] - 25.0);
        let air: f64 = r.branches.iter().filter(|b| b.name.starts_with("vent")).map(|b| if b.m3h < 0.0 { -b.m3h / 3600.0 * air_density(t[1]) * CP_AIR * (t[1] - 25.0) } else { 0.0 }).sum();
        assert!(near(walls + air, 14.0, 0.005), "openings {up} mm apart: {walls} W and {air} W");
        assert!(last.is_none_or(|l| (0..2).all(|i| (t[i] - l[i]).abs() < 4.0)), "openings {up} mm apart: {t:?} after {last:?}");
        last = Some(t);
    }
}
