//! Steady conduction against closed forms: a slab with heat made inside it, a pin fin, a
//! cylinder with heat made inside it, a heater sealed in a box, a body cooling by radiation.

use ploceus_geom::{Vec3, v3};
use ploceus_sim::solidmesh::SolidMesh;
use ploceus_sim::thermal::*;
use std::time::Duration;

fn opts(cell: f64) -> ThermalOptions {
    ThermalOptions { cell: Some(cell), max_cells: 2_000_000, budget: Duration::from_secs(20), tol: 1e-9 }
}

fn bare(name: &str, mesh: SolidMesh, k: f64) -> ThermalPart {
    ThermalPart { name: name.into(), mesh, k, emissivity: 0.0, core: None, holds: 2.2e6 }
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs()
}

#[test]
fn slab_with_heat_inside_and_one_cold_end() {
    // 40 mm bar, 10 x 10 mm section, heat made evenly, x = 0 held at 20 °C, all else insulated:
    // T(x) = T0 + q/(2k) (2 L x - x²), hottest at the far end: T0 + P L / (2 k A).
    let (k, p, l, a) = (0.2, 0.05, 0.04, 1e-4);
    let mesh = SolidMesh::cuboid(v3(0.0, 0.0, 0.0), v3(40.0, 10.0, 10.0));
    let mut s = ThermalSetup::new(vec![bare("bar", mesh, k)], 20.0);
    s.h_outside = 0.0;
    s.sources.push(HeatSource { name: "heater".into(), part: 0, watts: p, region: Region::Whole });
    s.boundaries.push(Boundary::Fixed { region: Region::Box { lo: v3(-1.0, -1.0, -1.0), hi: v3(0.01, 11.0, 11.0) }, temp_c: 20.0 });
    let r = solve(&s, &opts(1.0)).unwrap();
    let exact_max = 20.0 + p * l / (2.0 * k * a);
    // The hottest cell centre is half a cell in from the end.
    let x = 0.0395;
    let q = p / (l * a);
    let exact_at_cell = 20.0 + q / (2.0 * k) * (2.0 * l * x - x * x);
    assert!(near(r.max_c - 20.0, exact_at_cell - 20.0, 0.01), "max {} vs {exact_at_cell} (end {exact_max})", r.max_c);
    assert!(r.at.x > 39.0);
    let mid = r.temp_at(v3(20.5, 5.5, 5.5)).unwrap();
    let xm = 0.0205;
    assert!(near(mid - 20.0, q / (2.0 * k) * (2.0 * l * xm - xm * xm), 0.01), "mid {mid}");
    assert!(near(r.watts_to_fixed, p, 1e-6));
    assert!(r.converged);
}

#[test]
fn pin_fin_with_convective_tip() {
    // Square pin 4 x 4 x 60 mm, k = 15, h = 10, base held at 100 °C in a 20 °C room.
    let (k, h, side, l) = (15.0, 10.0, 0.004, 0.06);
    let mesh = SolidMesh::cuboid(v3(0.0, 0.0, 0.0), v3(4.0, 4.0, 60.0));
    let mut s = ThermalSetup::new(vec![bare("pin", mesh, k)], 20.0);
    s.h_outside = h;
    s.boundaries.push(Boundary::Fixed { region: Region::Box { lo: v3(-1.0, -1.0, -1.0), hi: v3(5.0, 5.0, 0.01) }, temp_c: 100.0 });
    let r = solve(&s, &opts(0.5)).unwrap();
    let (pe, ac) = (4.0 * side, side * side);
    let m = (h * pe / (k * ac)).sqrt();
    let hk = h / (m * k);
    let theta_b = 80.0;
    let denom = (m * l).cosh() + hk * (m * l).sinh();
    let q_exact = (h * pe * k * ac).sqrt() * theta_b * ((m * l).sinh() + hk * (m * l).cosh()) / denom;
    let tip_exact = 20.0 + theta_b / denom;
    assert!(near(-r.watts_to_fixed, q_exact, 0.015), "Q {} vs {q_exact}", r.watts_to_fixed);
    assert!(near(r.watts_out, q_exact, 0.015));
    let tip = r.temp_at(v3(2.0, 2.0, 59.9)).unwrap();
    // Tip cell centre is 0.25 mm in from the tip: use the profile there.
    let x = l - 0.00025;
    let tip_cell = 20.0 + theta_b * ((m * (l - x)).cosh() + hk * (m * (l - x)).sinh()) / denom;
    assert!(near(tip - 20.0, tip_cell - 20.0, 0.015), "tip {tip} vs {tip_cell} (surface {tip_exact})");
}

#[test]
fn cylinder_with_heat_inside_and_held_surface() {
    // R = 10 mm disc, 2 mm thick, ends insulated, round side held at 30 °C:
    // centre rises by q R² / (4 k).
    let (k, p, r0, hgt) = (0.2, 0.1, 0.01, 0.002);
    let mesh = SolidMesh::cylinder(Vec3::ZERO, 10.0, 2.0, 256);
    let mut s = ThermalSetup::new(vec![bare("disc", mesh, k)], 30.0);
    s.h_outside = 0.0;
    s.sources.push(HeatSource { name: "coil".into(), part: 0, watts: p, region: Region::Whole });
    s.boundaries.push(Boundary::Fixed { region: Region::Whole, temp_c: 30.0 });
    s.boundaries.push(Boundary::Insulated { region: Region::Box { lo: v3(-11.0, -11.0, -1.0), hi: v3(11.0, 11.0, 0.01) } });
    s.boundaries.push(Boundary::Insulated { region: Region::Box { lo: v3(-11.0, -11.0, 1.99), hi: v3(11.0, 11.0, 3.0) } });
    let r = solve(&s, &opts(0.25)).unwrap();
    let q = p / (std::f64::consts::PI * r0 * r0 * hgt);
    let exact = q * r0 * r0 / (4.0 * k);
    assert!(near(r.max_c - 30.0, exact, 0.03), "centre rise {} vs {exact}", r.max_c - 30.0);
    assert!(r.at.x.abs() < 0.5 && r.at.y.abs() < 0.5);
}

#[test]
fn heater_sealed_in_a_box_warms_the_air_between() {
    // Aluminium box 60 mm outside, 2 mm walls, a 10 mm aluminium cube floating in the middle
    // making 1 W. Resistances in series: heater film, inner wall film, outer wall film.
    let outer = 60.0;
    let wall = 2.0;
    let mesh = SolidMesh::from_voxels(Vec3::ZERO, 1.0, [60, 60, 60], |i, j, k| {
        let w = wall as usize;
        let n = outer as usize;
        i < w || j < w || k < w || i >= n - w || j >= n - w || k >= n - w
    });
    let heater = SolidMesh::cuboid(v3(25.0, 25.0, 25.0), v3(35.0, 35.0, 35.0));
    let mut s = ThermalSetup::new(vec![bare("box", mesh, 167.0), bare("heater", heater, 167.0)], 20.0);
    s.h_outside = 8.0;
    s.h_inside = 4.0;
    s.sources.push(HeatSource { name: "regulator".into(), part: 1, watts: 1.0, region: Region::Whole });
    let r = solve(&s, &opts(1.0)).unwrap();
    assert_eq!(r.cavities.len(), 1);
    let (a_heat, a_in, a_out) = (6.0 * 1e-4, 6.0 * 0.056 * 0.056, 6.0 * 0.06 * 0.06);
    let t_box = 20.0 + 1.0 / (8.0 * a_out);
    let t_air = t_box + 1.0 / (4.0 * a_in);
    let t_heat = t_air + 1.0 / (4.0 * a_heat);
    assert!(near(r.cavities[0].temp_c - 20.0, t_air - 20.0, 0.01), "air {} vs {t_air}", r.cavities[0].temp_c);
    assert!(near(r.max_c - 20.0, t_heat - 20.0, 0.01), "heater {} vs {t_heat}", r.max_c);
    assert_eq!(r.parts[r.hottest].name, "heater");
    assert!(near(r.parts[0].max_c - 20.0, t_box - 20.0, 0.02));
    // A vent carrying 0.05 W/K of air: the air node also loses heat to the room directly.
    s.vent_w_per_k = 0.05;
    let v = solve(&s, &opts(1.0)).unwrap();
    assert!(v.cavities[0].temp_c < r.cavities[0].temp_c - 5.0);
    let facts = r.facts().join("\n");
    assert!(facts.contains("hottest") && facts.contains("`heater`") && facts.contains("enclosed air 1"), "{facts}");
}

#[test]
fn small_block_cooled_only_by_radiation() {
    // Black 10 mm cube, high conductivity, no convection: P = ε σ A (T⁴ - Ta⁴).
    let mesh = SolidMesh::cuboid(Vec3::ZERO, v3(10.0, 10.0, 10.0));
    let part = ThermalPart { name: "block".into(), mesh, k: 200.0, emissivity: 1.0, core: None, holds: 2.2e6 };
    let mut s = ThermalSetup::new(vec![part], 25.0);
    s.h_outside = 0.0;
    s.sources.push(HeatSource { name: "led".into(), part: 0, watts: 0.3, region: Region::Whole });
    let r = solve(&s, &opts(1.0)).unwrap();
    let ta = 298.15f64;
    let t = (0.3 / (SIGMA * 6e-4) + ta.powi(4)).powf(0.25) - 273.15;
    assert!(near(r.max_c - 25.0, t - 25.0, 0.01), "{} vs {t}", r.max_c);
}

#[test]
fn refusals_say_what_to_change() {
    let mesh = SolidMesh::cuboid(Vec3::ZERO, v3(10.0, 10.0, 10.0));
    let mut s = ThermalSetup::new(vec![bare("block", mesh, 0.2)], 25.0);
    s.h_outside = 0.0;
    s.sources.push(HeatSource { name: "led".into(), part: 0, watts: 0.3, region: Region::Whole });
    let e = solve(&s, &ThermalOptions::default()).unwrap_err();
    assert!(matches!(e, ThermalError::NowhereToGo { .. }));
    assert!(e.to_string().contains("h_outside"));
    s.h_outside = 10.0;
    s.sources[0].region = Region::Sphere { center: v3(50.0, 0.0, 0.0), radius: 2.0 };
    let e = solve(&s, &ThermalOptions::default()).unwrap_err();
    assert!(e.to_string().contains("outside `block`"), "{e}");
}

#[test]
fn enclosure_with_board_solves_fast_at_auto_resolution() {
    // A PETG box 100 x 80 x 40 mm, 2 mm walls, open-air standoffs, a board with a 2 W chip.
    let wall = 2.0;
    let cell = 0.5;
    let (nx, ny, nz) = (200, 160, 80);
    let w = (wall / cell) as usize;
    let shell = SolidMesh::from_voxels(Vec3::ZERO, cell, [nx, ny, nz], |i, j, k| i < w || j < w || k < w || i >= nx - w || j >= ny - w || k >= nz - w);
    let posts = [(20.0, 20.0), (80.0, 20.0), (20.0, 60.0), (80.0, 60.0)];
    let mut standoffs = SolidMesh::default();
    for (x, y) in posts {
        standoffs = standoffs.merged(&SolidMesh::cylinder(v3(x, y, 2.0), 3.0, 6.0, 24));
    }
    let board = SolidMesh::cuboid(v3(15.0, 15.0, 8.0), v3(85.0, 65.0, 9.6));
    let parts = vec![
        ThermalPart::new("case", shell, 0.2),
        ThermalPart::new("standoffs", standoffs, 0.2),
        ThermalPart::new("board", board, 20.0), // copper planes spread heat along a board
    ];
    let mut s = ThermalSetup::new(parts, 25.0);
    s.sources.push(HeatSource { name: "chip".into(), part: 2, watts: 2.0, region: Region::Box { lo: v3(45.0, 35.0, 8.0), hi: v3(55.0, 45.0, 9.6) } });
    let t = std::time::Instant::now();
    let r = solve(&s, &Default::default()).unwrap();
    let ms = t.elapsed().as_millis();
    eprintln!("{}\n{ms} ms", r.facts().join("\n"));
    assert!(r.converged);
    assert_eq!(r.parts[r.hottest].name, "board");
    assert!((r.at.x - 50.0).abs() < 6.0 && (r.at.y - 40.0).abs() < 6.0, "hot spot at the chip: {:?}", r.at);
    assert!(r.max_c > r.cavities[0].temp_c && r.cavities[0].temp_c > r.parts[0].mean_c && r.parts[0].mean_c > 25.0);
    assert!(near(r.watts_out, 2.0, 0.01));
}

#[test]
fn motor_mount_hot_spot_feeds_the_softening_check() {
    // A PLA plate with a 3 W motor face held against one end (motor case at 70 °C) and a
    // regulator dissipating 0.5 W at the other: the check reads the plate's hottest point.
    use ploceus_sim::softening::{self, Load, Verdict};
    let plate = SolidMesh::cuboid(Vec3::ZERO, v3(60.0, 40.0, 4.0));
    let mut s = ThermalSetup::new(vec![ThermalPart::new("mount", plate, 0.13)], 25.0);
    s.boundaries.push(Boundary::Fixed { region: Region::Box { lo: v3(-1.0, 5.0, -1.0), hi: v3(0.01, 35.0, 5.0) }, temp_c: 70.0 });
    s.sources.push(HeatSource { name: "regulator".into(), part: 0, watts: 0.5, region: Region::Sphere { center: v3(55.0, 20.0, 2.0), radius: 4.0 } });
    let r = solve(&s, &Default::default()).unwrap();
    assert!(r.converged);
    let pla = softening::material("PLA").unwrap();
    let checks = softening::check_solved(&r, &[pla], Load::Light, 10.0);
    eprintln!("{}\n{}", r.facts().join("\n"), checks[0].message);
    assert!(r.max_c > 55.0, "{}", r.max_c);
    assert_eq!(checks[0].verdict, Verdict::Fail);
    assert!(checks[0].message.contains("`mount` (PLA, lightly loaded)"));
}

#[test]
fn fan_flow_from_the_airflow_network_cools_the_enclosed_air() {
    // The airflow network gives the air exchange (W/K) of a fan-cooled box; the conduction
    // solve takes it as the enclosed air's vent. Hotter without the fan, by the air's share.
    use ploceus_sim::airflow::{self, BranchKind, Network};
    let mut net = Network::default();
    let room = net.room("room", 25.0);
    let bx = net.inside("box", 1.0);
    net.add("fan", room, bx, BranchKind::Fan { curve: vec![(0.0, 20.0), (6.0, 0.0)] }, 30.0);
    net.add("grille", bx, room, BranchKind::Orifice { area_mm2: 150.0, cd: 0.61 }, 30.0);
    let flow = airflow::solve(&net).unwrap();
    let vent = flow.vent_w_per_k[bx];
    assert!(vent > 0.3 && vent < 3.0, "{vent}");

    let mesh = SolidMesh::from_voxels(Vec3::ZERO, 1.0, [60, 60, 60], |i, j, k| i < 2 || j < 2 || k < 2 || i >= 58 || j >= 58 || k >= 58);
    let heater = SolidMesh::cuboid(v3(25.0, 25.0, 25.0), v3(35.0, 35.0, 35.0));
    let mut s = ThermalSetup::new(vec![bare("box", mesh, 0.2), bare("heater", heater, 167.0)], 25.0);
    s.sources.push(HeatSource { name: "driver".into(), part: 1, watts: 1.0, region: Region::Whole });
    let sealed = solve(&s, &opts(1.0)).unwrap();
    s.vent_w_per_k = vent;
    let cooled = solve(&s, &opts(1.0)).unwrap();
    // The air node now also passes heat straight out: its rise over the room falls.
    let air_rise = |r: &ThermalResult| r.cavities[0].temp_c - 25.0;
    assert!(air_rise(&cooled) < 0.5 * air_rise(&sealed), "{} vs {}", air_rise(&cooled), air_rise(&sealed));
    assert!(near(cooled.watts_out, 1.0, 0.01));
}

/// The temperatures are a function of the setup only: a budget too short refuses the solve
/// (`OutOfTime`), never returns a solve stopped early (which read low by how busy the machine
/// was). Budgets from far too short to ample: the same temperatures, bit for bit, or a refusal.
#[test]
fn a_short_budget_refuses_or_gives_the_same_temperatures() {
    let cell = 0.5;
    let (nx, ny, nz) = (200, 160, 80);
    let w = 4;
    let shell = SolidMesh::from_voxels(Vec3::ZERO, cell, [nx, ny, nz], |i, j, k| i < w || j < w || k < w || i >= nx - w || j >= ny - w || k >= nz - w);
    let board = SolidMesh::cuboid(v3(15.0, 15.0, 8.0), v3(85.0, 65.0, 9.6));
    let mut s = ThermalSetup::new(vec![ThermalPart::new("case", shell, 0.2), ThermalPart::new("board", board, 20.0)], 25.0);
    s.sources.push(HeatSource { name: "chip".into(), part: 1, watts: 2.0, region: Region::Box { lo: v3(45.0, 35.0, 8.0), hi: v3(55.0, 45.0, 9.6) } });
    let opts = |budget| ThermalOptions { budget, ..ThermalOptions::default() };
    let full = solve(&s, &opts(Duration::from_secs(600))).unwrap();
    let mut refused = 0;
    for ms in [0, 1, 5, 20, 100, 400] {
        match solve(&s, &opts(Duration::from_millis(ms))) {
            Ok(r) => {
                assert_eq!(r.max_c.to_bits(), full.max_c.to_bits(), "{ms} ms: {} vs {}", r.max_c, full.max_c);
                assert_eq!((r.iterations, r.cells), (full.iterations, full.cells), "{ms} ms");
            }
            Err(e) => {
                assert!(matches!(e, ThermalError::OutOfTime { .. }), "{ms} ms: {e:?}");
                assert!(e.to_string().contains("did not finish within its budget"), "{e}");
                refused += 1;
            }
        }
    }
    assert!(refused >= 1, "a 0 ms budget must refuse");
}

/// Two upright plates 100 mm square, one held at 300 °C: the other is warmed by radiation alone.
/// How much of it lands there is the textbook's view factor for two squares (Howell C-11), and
/// how warm it gets is where that is what it gives the air and the room, worked out by hand.
#[test]
fn a_hot_plate_warms_the_one_across_from_it() {
    let plate = |x: f64| SolidMesh::cuboid(v3(x, 0.0, 0.0), v3(x + 4.0, 100.0, 100.0));
    let with = |eps: f64, gap: f64| {
        let part = |n: &str, x: f64| ThermalPart { emissivity: eps, ..ThermalPart::new(n, plate(x), 15.0) };
        let mut s = ThermalSetup::new(vec![part("hot", 0.0), part("cold", 4.0 + gap)], 25.0);
        s.still = true;
        s.boundaries.push(Boundary::Fixed { region: Region::Box { lo: v3(-1.0, -1.0, -1.0), hi: v3(4.01, 101.0, 101.0) }, temp_c: 300.0 });
        solve(&s, &opts(2.0)).unwrap()
    };
    let t4 = |c: f64| (c + 273.15).powi(4);
    for (gap, factor, by_hand) in [(10.0, 0.827, 141.3), (20.0, 0.690, 126.8), (60.0, 0.354, 85.6), (100.0, 0.200, 63.1)] {
        let r = with(0.9, gap);
        let cold = r.parts[1].mean_c;
        // (Its rims, left out by hand, cool it a little more.)
        assert!(cold < by_hand + 1.0 && cold > by_hand - 6.0, "{gap}: {cold} for {by_hand}");
        // Two greys of 0.9 pass 0.818 of what two blacks would.
        let seen = r.glow / (0.01 * 0.818 * SIGMA * (t4(300.0) - t4(cold)));
        assert!((seen - factor).abs() < 0.02, "{gap}: sees {seen} for {factor}");
        // All of it comes from the held plate, and goes to the room: from the other, and what that
        // throws back past the first.
        assert!(near(r.watts_out, -r.watts_to_fixed, 0.01) && near(r.glow * (1.0 + 0.1 / 0.9 * (1.0 - factor)), r.watts_out, 0.02), "{gap}: {} W out, {} held, {} across", r.watts_out, r.watts_to_fixed, r.glow);
    }
    // Bare metal gives and takes far less.
    assert!(with(0.1, 10.0).parts[1].mean_c < 60.0);
}

/// Two bare blocks side by side, and one shut in a bare box: what one gives the other is what it
/// sends out times the share the other takes up in the end, however often it is thrown back. That
/// share is by following rays until they are taken up, and in the box by the textbook's formula.
/// (Counted as two wide plates that see only each other, the blocks passed half as much again;
/// with what the box throws back at itself left out, it took up half.)
#[test]
fn bare_parts_throw_heat_back_at_the_room_and_at_themselves() {
    let t4 = |c: f64| (c + 273.15).powi(4);
    let glows = |hot: SolidMesh, other: SolidMesh, eps: (f64, f64), hi: Vec3| {
        let part = |n: &str, m: SolidMesh, eps: f64| ThermalPart { emissivity: eps, ..ThermalPart::new(n, m, 200.0) };
        let mut s = ThermalSetup::new(vec![part("hot", hot, eps.0), part("other", other, eps.1)], 20.0);
        s.still = true;
        s.sources.push(HeatSource { name: "heat".into(), part: 0, watts: 60.0, region: Region::Box { lo: v3(-1.0, -1.0, -1.0), hi } });
        let r = solve(&s, &opts(2.0)).unwrap();
        r.glow / (6.0 * 0.04 * 0.04 * SIGMA * (t4(r.parts[0].mean_c) - t4(r.parts[1].mean_c)))
    };
    let cube = |x: f64| SolidMesh::cuboid(v3(x, 0.0, 0.0), v3(x + 40.0, 40.0, 40.0));
    for (eps, share) in [((0.3, 0.3), 0.0405), ((0.4, 0.8), 0.0889)] {
        let got = glows(cube(0.0), cube(50.0), eps, v3(41.0, 41.0, 41.0)) / eps.0;
        assert!((got / share - 1.0).abs() < 0.08, "{eps:?}: takes up {got} for {share}");
    }
    let n = 44;
    let shell = SolidMesh::from_voxels(v3(-24.0, -24.0, -24.0), 2.0, [n, n, n], |i, j, k| [i, j, k].iter().any(|&x| x < 2 || x + 2 >= n));
    for eps in [(0.9, 0.9), (0.3, 0.3), (0.8, 0.05)] {
        let got = glows(cube(0.0), shell.clone(), eps, v3(41.0, 41.0, 41.0));
        let want = 1.0 / (1.0 / eps.0 + (40.0f64 / 80.0).powi(2) * (1.0 / eps.1 - 1.0));
        assert!((got / want - 1.0).abs() < 0.06, "{eps:?} in a box: {got} for {want}");
    }
}

/// A bare block that stands at 45 degrees to the cells radiates as one that stands along them. (Its sides are steps there,
/// each in the way of the next: taken for hollows that see themselves, they gave off a quarter more.)
#[test]
fn a_turned_block_radiates_as_it_does_straight() {
    let warm = |turned: bool| {
        let mut mesh = SolidMesh::cuboid(v3(-20.0, -20.0, 0.0), v3(20.0, 20.0, 60.0));
        if turned {
            let c = 0.5f64.sqrt();
            mesh.positions.iter_mut().for_each(|p| *p = v3(c * (p.x - p.y), c * (p.x + p.y), p.z));
        }
        let mut set = ThermalSetup::new(vec![ThermalPart { emissivity: 0.3, ..ThermalPart::new("block", mesh, 200.0) }], 20.0);
        set.still = true;
        set.sources.push(HeatSource { name: "heat".into(), part: 0, watts: 40.0, region: Region::Box { lo: v3(-40.0, -40.0, -1.0), hi: v3(40.0, 40.0, 61.0) } });
        solve(&set, &opts(2.0)).unwrap().parts[0].mean_c
    };
    let (straight, turned) = (warm(false), warm(true));
    assert!((turned / straight - 1.0).abs() < 0.02, "{turned} for {straight}");
}

/// A round rod held warm at one end and cooled by the air along it: as warm at the other as the formula for a fin says.
/// (Its surface is steps of cells, a quarter larger than itself: cooled by all of that, the end was a tenth too cool,
/// on every finer grid.)
#[test]
fn a_round_rod_gives_the_air_heat_by_its_own_surface() {
    let (d, l, k, h) = (17.0, 200.0, 54.0, 10.0);
    // (Aslant to the cells what passes along it is a matter of their size: 4.6% off at 1.4 mm, 1.4% at half a mm.)
    for (along, turned, cell, by) in [("z", false, 1.4, 0.01), ("aslant", true, 0.5, 0.02)] {
        let mut mesh = SolidMesh::cylinder(v3(0.0, 0.0, 0.0), d / 2.0, l, 96);
        let way = if turned { v3(1.0, 1.0, 1.0).normalized() } else { v3(0.0, 0.0, 1.0) };
        if turned {
            let x = way.any_perpendicular();
            let y = way.cross(x);
            mesh.positions.iter_mut().for_each(|p| *p = x * p.x + y * p.y + way * p.z);
        }
        let mut p = ThermalPart::new("rod", mesh, k);
        p.emissivity = 0.0;
        let mut s = ThermalSetup::new(vec![p], 0.0);
        s.h_outside = h;
        s.sources = vec![HeatSource { name: "end".into(), part: 0, watts: 5.0, region: Region::Sphere { center: way * 4.0, radius: 6.0 } }];
        let r = solve(&s, &ThermalOptions { cell: Some(cell), max_cells: 2_000_000, ..Default::default() }).unwrap();
        // (By the heat that goes in: all of it leaves by the surface.)
        let m = (4.0 * h / (k * d * 1e-3)).sqrt();
        let (at, to) = (r.temp_at(way * 40.0).unwrap(), r.temp_at(way * (l - 3.0)).unwrap());
        let fin = |x: f64| { let c = (l + d / 4.0 - x) * 1e-3 * m; c.exp() + (-c).exp() };
        let want = fin(l - 3.0) / fin(40.0);
        assert!((to / at / want - 1.0).abs() < by, "{along}: {to:.3} of {at:.3} is {:.4}, by the formula {want:.4}", to / at);
        let area = std::f64::consts::PI * (d * l + d * d / 2.0) * 1e-6;
        let mean = r.parts[0].mean_c;
        assert!((mean * h * area / 5.0 - 1.0).abs() < 0.015, "{along}: gives off {:.3} W of 5", mean * h * area);
    }
}
