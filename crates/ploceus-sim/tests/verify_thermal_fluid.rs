//! Verifier's unseen cases for thermal, softening, airflow, water and expansion: inputs the
//! implementation's own tests did not use, each against a closed form or a hand calculation.

use ploceus_geom::{Vec3, v3};
use ploceus_sim::airflow::{self, BranchKind, Network};
use ploceus_sim::expansion::*;
use ploceus_sim::softening::{self, Load, Verdict};
use ploceus_sim::solidmesh::SolidMesh;
use ploceus_sim::thermal::*;
use ploceus_sim::water::{self, SpillTo, WaterOptions};
use std::time::Duration;
use ploceus_sim_testmods::timing;

/// The default options, the time budget scaled by this thread's share of a core (1 on a quiet
/// machine): the crate's other tests run beside these.
/// (`slow`: from [`timing::starved`]; a timed test passes the factor it scales its limit by.)
fn opts(slow: f64) -> ThermalOptions {
    let d = ThermalOptions::default();
    ThermalOptions { budget: d.budget.mul_f64(slow), ..d }
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1e-12)
}

fn flipped(m: SolidMesh) -> SolidMesh {
    SolidMesh::new(m.positions, m.triangles.into_iter().map(|t| [t[0], t[2], t[1]]).collect())
}

// ---------------------------------------------------------------- thermal

#[test]
fn two_material_wall_in_series_has_the_right_interface_temperature() {
    // 20 mm of PLA (k 0.13) then 5 mm of aluminium (k 167), 10 x 10 section; x = 0 held at
    // 80 °C, x = 25 held at 20 °C, sides insulated. Interface: series resistances.
    let pla = SolidMesh::cuboid(v3(0.0, 0.0, 0.0), v3(20.0, 10.0, 10.0));
    let al = SolidMesh::cuboid(v3(20.0, 0.0, 0.0), v3(25.0, 10.0, 10.0));
    let mut s = ThermalSetup::new(
        vec![ThermalPart { name: "pla".into(), mesh: pla, k: 0.13, emissivity: 0.0, core: None, holds: 2.2e6 }, ThermalPart { name: "al".into(), mesh: al, k: 167.0, emissivity: 0.0, core: None, holds: 2.2e6 }],
        20.0,
    );
    s.h_outside = 0.0;
    s.boundaries.push(Boundary::Fixed { region: Region::Box { lo: v3(-1.0, -1.0, -1.0), hi: v3(0.01, 11.0, 11.0) }, temp_c: 80.0 });
    s.boundaries.push(Boundary::Fixed { region: Region::Box { lo: v3(24.99, -1.0, -1.0), hi: v3(26.0, 11.0, 11.0) }, temp_c: 20.0 });
    let r = solve(&s, &ThermalOptions { cell: Some(1.0), max_cells: 1_000_000, budget: Duration::from_secs(10), tol: 1e-10 }).unwrap();
    let a = 1e-4;
    let (r1, r2) = (0.02 / (0.13 * a), 0.005 / (167.0 * a));
    let q = 60.0 / (r1 + r2);
    // No source: the net into held faces is zero (what the hot face feeds, the cold one takes).
    assert!(r.watts_to_fixed.abs() < 1e-4 * q, "{}", r.watts_to_fixed);
    // The flow through the wall shows in the PLA's linear profile (mid cell at x = 10.5).
    let t_mid = r.temp_at(v3(10.5, 5.5, 5.5)).unwrap();
    let t_if = 20.0 + q * r2;
    let exact = 80.0 - (80.0 - t_if) * 10.5 / 20.0;
    assert!(near(t_mid, exact, 2e-3), "{t_mid} vs {exact}");
    assert_eq!(r.parts[0].name, "pla");
    assert!(r.parts[0].max_c > r.parts[1].max_c);
}

#[test]
fn thin_walled_triangle_mesh_enclosure_keeps_its_air_and_balances() {
    // A real triangle-mesh box (outer shell plus an inward-facing inner shell), 1.6 mm walls,
    // 160 x 120 x 60 mm, a 3 W block on the floor. Auto resolution must not leak the walls
    // (the air inside stays a sealed pocket) and heat in must equal heat out.
    let outer = SolidMesh::cuboid(v3(0.0, 0.0, 0.0), v3(160.0, 120.0, 60.0));
    let inner = flipped(SolidMesh::cuboid(v3(1.6, 1.6, 1.6), v3(158.4, 118.4, 58.4)));
    let case = outer.merged(&inner);
    let block = SolidMesh::cuboid(v3(70.0, 50.0, 1.6), v3(90.0, 70.0, 11.6));
    let mut s = ThermalSetup::new(vec![ThermalPart::new("case", case, 0.2), ThermalPart::new("driver", block, 50.0)], 25.0);
    s.sources.push(HeatSource { name: "driver".into(), part: 1, watts: 3.0, region: Region::Whole });
    let slow = timing::starved();
    let t = std::time::Instant::now();
    let r = solve(&s, &opts(slow)).unwrap();
    let ms = t.elapsed().as_millis();
    eprintln!("{}\n{ms} ms", r.facts().join("\n"));
    assert!(r.converged);
    assert_eq!(r.cavities.len(), 1, "walls leaked at {:.2} mm cells", r.cell);
    assert!(near(r.watts_out, 3.0, 0.02), "{}", r.watts_out);
    assert_eq!(r.parts[r.hottest].name, "driver");
    assert!(r.cavities[0].temp_c > 25.0 && r.cavities[0].temp_c < r.max_c);
    assert!((ms as f64) < timing::scale(3000.0, slow), "{ms} ms");
}

#[test]
fn heat_balance_with_two_sources_and_a_film_face() {
    // A plate with two sources, one fan-cooled face: everything that goes in comes out.
    let plate = SolidMesh::cuboid(Vec3::ZERO, v3(80.0, 50.0, 3.0));
    let mut s = ThermalSetup::new(vec![ThermalPart::new("plate", plate, 0.2)], 30.0);
    s.sources.push(HeatSource { name: "a".into(), part: 0, watts: 0.7, region: Region::Sphere { center: v3(10.0, 10.0, 1.5), radius: 3.0 } });
    s.sources.push(HeatSource { name: "b".into(), part: 0, watts: 1.3, region: Region::Sphere { center: v3(70.0, 40.0, 1.5), radius: 3.0 } });
    s.boundaries.push(Boundary::Film { region: Region::Box { lo: v3(-1.0, -1.0, 2.99), hi: v3(81.0, 51.0, 4.0) }, h: 60.0, air_c: 30.0 });
    let r = solve(&s, &opts(timing::starved())).unwrap();
    assert!(r.converged);
    assert!(near(r.watts_out, 2.0, 0.01), "{}", r.watts_out);
    // The hotter spot is at the bigger source.
    assert!(r.at.x > 60.0 && r.at.y > 30.0, "{:?}", r.at);
}

// ---------------------------------------------------------------- softening

#[test]
fn petg_cup_holder_with_a_hot_drink_fails_and_suggests_rigid_plastics() {
    let petg = softening::material("PETG").unwrap();
    let c = softening::check_in("cup_holder", petg, softening::environment("hot drink").unwrap(), 0.0, Load::Light, 10.0);
    assert_eq!(c.verdict, Verdict::Fail);
    assert_eq!(c.margin_c, 70.0 - 85.0);
    // A rigid part must not be told to switch to a rubber.
    let names: Vec<_> = c.alternatives.iter().map(|a| a.0).collect();
    assert!(!names.contains(&"TPU"), "{names:?}: {}", c.message);
    assert!(names.contains(&"Polycarbonate") && names.contains(&"PA-CF"), "{names:?}");
    // Every named alternative really passes the same check.
    for (n, _) in &c.alternatives {
        let m = softening::material(n).unwrap();
        assert_eq!(softening::check_in("x", m, softening::environment("hot_drink").unwrap(), 0.0, Load::Light, 10.0).verdict, Verdict::Pass, "{n}");
    }
}

// ---------------------------------------------------------------- airflow

#[test]
fn chimney_with_large_vents_matches_the_closed_form() {
    // 100 x 100 mm vents (big openings: tiny pressure differences), 0.5 m apart, 10 W.
    let (cd, area, h, p, t_room) = (0.61, 10_000e-6, 0.5, 10.0, 22.0);
    let mut n = Network::default();
    let room = n.room("room", t_room);
    let bx = n.inside("cabinet", p);
    n.add("low", room, bx, BranchKind::Orifice { area_mm2: 10_000.0, cd }, 0.0);
    n.add("high", bx, room, BranchKind::Orifice { area_mm2: 10_000.0, cd }, h * 1000.0);
    let r = airflow::solve(&n).unwrap();
    assert!(r.converged, "{:?}", r.notes);
    let tk = t_room + 273.15;
    let rho = airflow::air_density(t_room);
    let q = ((cd * area) * (cd * area) * airflow::G * h * p / (rho * airflow::CP_AIR * tk)).powf(1.0 / 3.0) * 3600.0;
    let got = r.branch("low").unwrap().m3h;
    assert!(near(got, q, 0.03), "{got} vs {q}");
}

#[test]
fn fitting_loss_only_duct_is_k_dynamic_pressures() {
    // Zero-length duct with K = 2: Δp = K ρ v² / 2.
    let mut n = Network::default();
    let a = n.room_at("in", 12.0, 20.0);
    let b = n.room("out", 20.0);
    n.add("elbows", a, b, BranchKind::Duct { length_mm: 0.0, diameter_mm: 30.0, roughness_mm: 0.0, k_fittings: 2.0 }, 0.0);
    let r = airflow::solve(&n).unwrap();
    let area = std::f64::consts::PI / 4.0 * 0.03f64.powi(2);
    let v = (2.0 * 12.0 / (2.0 * airflow::air_density(20.0))).sqrt();
    assert!(near(r.branch("elbows").unwrap().m3h, v * area * 3600.0, 2e-3), "{} vs {}", r.branch("elbows").unwrap().m3h, v * area * 3600.0);
}

#[test]
fn fan_pushing_against_a_pressurised_room_runs_backwards_and_says_so() {
    // A weak fan blowing into a space held 50 Pa above it: air goes back through the fan.
    let mut n = Network::default();
    let room = n.room("room", 20.0);
    let hi = n.room_at("pressurised", 50.0, 20.0);
    n.add("fan", room, hi, BranchKind::Fan { curve: vec![(0.0, 20.0), (15.0, 0.0)] }, 0.0);
    let r = airflow::solve(&n).unwrap();
    let f = r.branch("fan").unwrap();
    assert!(f.m3h < 0.0 && f.fan_stalled, "{f:?}");
    let facts = r.facts(&n).join("\n");
    assert!(facts.contains("STALLED"), "{facts}");
}

// ---------------------------------------------------------------- water

fn voxels(dims: [usize; 3], cell: f64, f: impl Fn(f64, f64, f64) -> bool) -> SolidMesh {
    SolidMesh::from_voxels(Vec3::ZERO, cell, dims, |i, j, k| f((i as f64 + 0.5) * cell, (j as f64 + 0.5) * cell, (k as f64 + 0.5) * cell))
}

#[test]
fn sloped_floor_basin_finds_its_notch_as_the_sill() {
    // A pocket whose floor slopes up toward +x (shallow shore on that side), with a notch in
    // the -x wall at height 8: the sill must be at the notch, not on the shallow shore.
    let m = voxels([60, 40, 12], 1.0, |x, y, z| {
        let floor = 2.0 + 8.0 * ((x - 5.0) / 50.0).clamp(0.0, 1.0);
        let pocket = x > 5.0 && x < 55.0 && y > 5.0 && y < 35.0 && z > floor;
        let notch = x < 6.0 && y > 15.0 && y < 25.0 && z > 8.0;
        !(pocket || notch)
    });
    let r = water::analyse(&m, &WaterOptions { cell: Some(0.5), surface_tension: false, ..Default::default() });
    assert_eq!(r.basins.len(), 1, "{:#?}", r.basins);
    let b = &r.basins[0];
    assert!((b.level - 8.0).abs() < 1e-6, "level {}", b.level);
    assert!(b.sill.x < 7.0 && b.sill.y > 14.0 && b.sill.y < 26.0, "sill at {:?}", b.sill);
    match b.spills_to {
        SpillTo::OffPart(p) => assert!(p.x < 6.0, "{p:?}"),
        ref s => panic!("{s:?}"),
    }
    // Volume: the stepped floor (1 mm voxels) under a level of 8 mm.
    let mut v = 0.0;
    for i in 5..55 {
        let x = i as f64 + 0.5;
        let floor = 2.0 + 8.0 * ((x - 5.0) / 50.0f64).clamp(0.0, 1.0);
        // Voxels: solid where the cell centre is at or under the floor.
        let fl = (0..12).map(|k| k as f64 + 0.5).filter(|&z| z <= floor).count() as f64;
        v += (8.0 - fl).max(0.0) * 30.0;
    }
    assert!(near(b.volume, v, 0.01), "{} vs {v}", b.volume);
}

#[test]
fn two_drain_holes_halve_the_drain_time() {
    let cup = |two: bool| {
        voxels([40, 40, 30], 1.0, move |x, y, z| {
            let cavity = x > 5.0 && x < 35.0 && y > 5.0 && y < 35.0 && z > 5.0;
            let h1 = x > 10.0 && x < 14.0 && y > 10.0 && y < 14.0;
            let h2 = two && x > 26.0 && x < 30.0 && y > 26.0 && y < 30.0;
            !(cavity || h1 || h2)
        })
    };
    let o = WaterOptions { cell: Some(0.5), surface_tension: false, ..Default::default() };
    let one = water::analyse(&cup(false), &o);
    let two = water::analyse(&cup(true), &o);
    assert_eq!(two.basins[0].drains.len(), 2);
    let (t1, t2) = (one.basins[0].drain_time_s.unwrap(), two.basins[0].drain_time_s.unwrap());
    assert!(near(t2, t1 / 2.0, 0.01), "{t2} vs {}", t1 / 2.0);
    let exact = 900.0 / (0.61 * 16.0) * (2.0 * 25.0 / 9806.65f64).sqrt();
    assert!(near(t1, exact, 0.01), "{t1} vs {exact}");
}

// ---------------------------------------------------------------- expansion

#[test]
fn aluminium_shaft_in_a_pla_bore_rattles_when_hot_and_the_fix_holds() {
    // The PLA bore grows faster than the shaft: clearance rises with temperature.
    let f = RoundFit {
        name: "axle".into(),
        shaft: softening::material("aluminium").unwrap(),
        shaft_d: 8.0,
        hole: softening::material("PLA").unwrap(),
        hole_d: 8.1,
        at_c: 20.0,
        intent: FitIntent::Clearance { min: 0.02, max: Some(0.12) },
        hub_d: None,
        length: None,
        friction: 0.3,
        hub_yield_mpa: None,
    };
    let r = f.check(0.0, 80.0);
    let slope = 8.1 * 68e-6 - 8.0 * 23.6e-6;
    let t_loose = 20.0 + (0.12 - 0.1) / slope;
    assert_eq!(r.verdict, FitVerdict::Loosens);
    assert!(near(r.loosens_from_c.unwrap(), t_loose, 1e-9));
    let text = r.lines.join("\n");
    assert!(text.contains(&format!("too loose above {t_loose:.0} °C")), "{text}");
    let shrink = r.clearance_high - 0.12;
    let fixed = RoundFit { hole_d: 8.1 - shrink - 1e-6, ..f.clone() };
    assert_eq!(fixed.check(0.0, 80.0).verdict, FitVerdict::Pass, "{}", fixed.check(0.0, 80.0).lines.join("\n"));
}

#[test]
fn the_suggested_hub_size_really_keeps_the_hoop_stress_at_yield() {
    let mut f = RoundFit {
        name: "bearing".into(),
        shaft: softening::material("steel").unwrap(),
        shaft_d: 8.0,
        hole: softening::material("PETG").unwrap(),
        hole_d: 7.8,
        at_c: 20.0,
        intent: FitIntent::Press { min: 0.03, max: None },
        hub_d: Some(11.0),
        length: Some(7.0),
        friction: 0.25,
        hub_yield_mpa: Some(40.0),
    };
    let r = f.check(20.0, 20.0);
    let text = r.lines.join("\n");
    assert!(text.contains("the hub splits"), "{text}");
    let hub: f64 = text.split("a hub of ").nth(1).unwrap().split(" mm").next().unwrap().parse().unwrap();
    f.hub_d = Some(hub + 0.05);
    let r2 = f.check(20.0, 20.0);
    assert!(r2.hoop_mpa.unwrap() <= 40.0 && r2.hoop_mpa.unwrap() > 38.0, "{:?}", r2.hoop_mpa);
}

#[test]
fn big_enclosure_stays_inside_its_budget() {
    // 250 x 200 x 120 mm, 2 mm walls, a board with a 5 W regulator: the default options
    // must finish (converged) inside their 1.5 s budget.
    let outer = SolidMesh::cuboid(v3(0.0, 0.0, 0.0), v3(250.0, 200.0, 120.0));
    let inner = flipped(SolidMesh::cuboid(v3(2.0, 2.0, 2.0), v3(248.0, 198.0, 118.0)));
    let board = SolidMesh::cuboid(v3(40.0, 40.0, 20.0), v3(200.0, 160.0, 21.6));
    let mut posts = SolidMesh::default();
    for (x, y) in [(50.0, 50.0), (190.0, 50.0), (50.0, 150.0), (190.0, 150.0)] {
        posts = posts.merged(&SolidMesh::cylinder(v3(x, y, 2.0), 4.0, 18.0, 24));
    }
    let mut s = ThermalSetup::new(
        vec![ThermalPart::new("case", outer.merged(&inner), 0.2), ThermalPart::new("posts", posts, 0.2), ThermalPart::new("board", board, 20.0)],
        25.0,
    );
    s.sources.push(HeatSource { name: "reg".into(), part: 2, watts: 5.0, region: Region::Box { lo: v3(150.0, 100.0, 20.0), hi: v3(160.0, 110.0, 21.6) } });
    let t = std::time::Instant::now();
    let r = solve(&s, &opts(timing::starved())).unwrap();
    let ms = t.elapsed().as_millis();
    eprintln!("{}\n{ms} ms", r.facts().join("\n"));
    assert!(r.converged, "{:?}", r.notes);
    assert_eq!(r.cavities.len(), 1);
    assert!(near(r.watts_out, 5.0, 0.02));
    assert!((r.at.x - 155.0).abs() < 8.0 && (r.at.y - 105.0).abs() < 8.0, "{:?}", r.at);
}

#[test]
fn a_turned_thin_walled_box_still_seals_its_air() {
    // The same kind of box turned 30° about z and 20° about x: thin walls that line up with
    // no grid axis must still hold their air in at coarse cells.
    let outer = SolidMesh::cuboid(v3(0.0, 0.0, 0.0), v3(200.0, 150.0, 90.0));
    let inner = flipped(SolidMesh::cuboid(v3(1.8, 1.8, 1.8), v3(198.2, 148.2, 88.2)));
    let block = SolidMesh::cuboid(v3(90.0, 65.0, 1.8), v3(110.0, 85.0, 11.8));
    let (a, b) = (30f64.to_radians(), 20f64.to_radians());
    let turn = |m: SolidMesh| {
        let pos = m.positions.iter().map(|p| {
            let q = v3(p.x * a.cos() - p.y * a.sin(), p.x * a.sin() + p.y * a.cos(), p.z);
            v3(q.x, q.y * b.cos() - q.z * b.sin(), q.y * b.sin() + q.z * b.cos())
        }).collect();
        SolidMesh::new(pos, m.triangles)
    };
    let mut s = ThermalSetup::new(vec![ThermalPart::new("case", turn(outer.merged(&inner)), 0.2), ThermalPart::new("block", turn(block), 50.0)], 25.0);
    s.sources.push(HeatSource { name: "block".into(), part: 1, watts: 2.0, region: Region::Whole });
    let r = solve(&s, &opts(timing::starved())).unwrap();
    eprintln!("{}", r.facts().join("\n"));
    assert!(r.converged);
    assert_eq!(r.cavities.len(), 1, "air leaked out of the turned box at {:.2} mm cells", r.cell);
    assert!(near(r.watts_out, 2.0, 0.02));
}

#[test]
fn a_rigid_part_in_a_car_is_never_told_to_use_tpu() {
    // Unloaded in a parked car (70 °C), 10 °C margin: TPU's 80 °C service limit would pass
    // on numbers alone, but a phone mount cannot become a rubber.
    let pla = softening::material("PLA").unwrap();
    let c = softening::check_in("phone_mount", pla, softening::environment("car").unwrap(), 0.0, Load::None, 10.0);
    let names: Vec<_> = c.alternatives.iter().map(|a| a.0).collect();
    assert!(!names.contains(&"TPU"), "{names:?}");
    assert!(!c.message.contains("TPU"), "{}", c.message);
    // A TPU part's alternatives stay flexible: none in the table, so it says how to cope.
    let tpu = softening::material("TPU").unwrap();
    let t = softening::check("gasket", tpu, 100.0, "in boiling water", Load::None, 10.0);
    assert_eq!(t.verdict, Verdict::Fail);
    assert!(t.alternatives.is_empty() && t.message.contains("keep it cooler"), "{}", t.message);
}

#[test]
fn chimney_through_very_large_openings_is_not_choked_by_the_solver() {
    // 200 x 200 mm openings, 0.2 m apart, 2 W: pressure differences of millipascals. The
    // solver's regularisation must not add resistance comparable to the openings'.
    let (cd, area, h, p, t_room) = (0.61, 40_000e-6, 0.2, 2.0, 20.0);
    let mut n = Network::default();
    let room = n.room("room", t_room);
    let bx = n.inside("hood", p);
    n.add("low", room, bx, BranchKind::Orifice { area_mm2: 40_000.0, cd }, 0.0);
    n.add("high", bx, room, BranchKind::Orifice { area_mm2: 40_000.0, cd }, h * 1000.0);
    let r = airflow::solve(&n).unwrap();
    assert!(r.converged, "{:?}", r.notes);
    let tk = t_room + 273.15;
    let rho = airflow::air_density(t_room);
    let q = ((cd * area) * (cd * area) * airflow::G * h * p / (rho * airflow::CP_AIR * tk)).powf(1.0 / 3.0) * 3600.0;
    let got = r.branch("low").unwrap().m3h;
    assert!(near(got, q, 0.03), "{got} vs {q}");
}

#[test]
fn a_network_with_a_dead_end_space_and_mixed_branches_still_converges() {
    // Fan into a case, through a filter into a duct to a second chamber, out a grille; a
    // battery bay hangs off the case by one slot (no throughflow, no heat): flow there is 0.
    let mut n = Network::default();
    let room = n.room("room", 25.0);
    let case = n.inside("case", 8.0);
    let ch = n.inside("chamber", 2.0);
    let bay = n.inside("bay", 0.0);
    n.add("fan", room, case, BranchKind::Fan { curve: vec![(0.0, 35.0), (8.0, 25.0), (16.0, 0.0)] }, 10.0);
    n.add("filter", case, ch, BranchKind::PowerLaw { pa: 8.0, at_m3h: 10.0, n: 0.8 }, 30.0);
    n.add("duct", case, ch, BranchKind::Duct { length_mm: 150.0, diameter_mm: 12.0, roughness_mm: 0.2, k_fittings: 1.2 }, 30.0);
    n.add("grille", ch, room, BranchKind::Orifice { area_mm2: 300.0, cd: 0.61 }, 60.0);
    n.add("slot", case, bay, BranchKind::Orifice { area_mm2: 40.0, cd: 0.61 }, 5.0);
    let r = airflow::solve(&n).unwrap();
    assert!(r.converged, "{:?}", r.notes);
    // Mass is conserved (volume grows as the air warms): each flow at its upwind density.
    let rho = |node: &str| airflow::air_density(r.node(node).unwrap().temp_c);
    let fan = r.branch("fan").unwrap().m3h;
    let grille = r.branch("grille").unwrap().m3h;
    assert!(fan > 1.0 && near(rho("room") * fan, rho("chamber") * grille, 1e-6), "{fan} vs {grille}");
    let inner = r.branch("filter").unwrap().m3h + r.branch("duct").unwrap().m3h;
    assert!(near(rho("case") * inner, rho("room") * fan, 1e-6));
    assert!(r.branch("slot").unwrap().m3h.abs() < 1e-3 * fan);
    // Energy: all 10 W leave with the air through the grille.
    let t_out = r.node("chamber").unwrap().temp_c;
    let w = airflow::air_density(25.0) * fan / 3600.0 * airflow::CP_AIR * (t_out - 25.0);
    assert!(near(w, 10.0, 0.01), "{w}");
}
