//! The studies past plain strength, as checks: how a part rings, warms, holds up hot, bends far,
//! holds together with others, and what it can spare.

use ploceus_eval::{CheckReport, Model, evaluate};

fn check<'a>(m: &'a Model, start: &str) -> &'a CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check {start}: {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}

/// What it measured, as shown.
fn value(c: &CheckReport) -> f64 {
    let named = format!("{} is ", c.text.split('(').next().unwrap_or_default());
    let after = c.detail.split(" It is ").nth(1).or_else(|| c.detail.split(&named).nth(1)).or_else(|| c.detail.split(" is ").nth(1)).unwrap_or_else(|| panic!("no value in {}", c.detail));
    let num: String = after.chars().take_while(|ch| ch.is_ascii_digit() || matches!(ch, '.' | '-' | 'e')).collect();
    num.parse().unwrap_or_else(|_| panic!("no number in {}", c.detail))
}

fn near(got: f64, want: f64, rel: f64, what: &str) {
    assert!((got - want).abs() <= rel * want.abs(), "{what}: got {got}, wanted {want} (within {}%)", rel * 100.0);
}

/// Built and not simulated, for what the build alone says.
fn shaped(src: &str) -> Model {
    ploceus_eval::asked::with(ploceus_eval::asked::Run::known(), || evaluate(src))
}

fn built(src: &str) -> Model {
    // (What they answer is tested here, not how fast on a machine busy with other tests.)
    let _turn = ploceus_eval::sim::fea::test_turn();
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", m.diags.iter().map(|d| d.render(src, "t.weave")).collect::<String>());
    m
}

const STRIP: &str = "printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PLA, infill: 100 }
part strip { s = box(100, 12, h: 4) at {x: 50, y: 0, z: 0} }
fixed strip.s.side(-x)
";

fn pla() -> &'static ploceus_sim::material::Material {
    ploceus_sim::material::lookup("PLA").unwrap()
}

#[test]
fn a_strip_rings_as_a_cantilever_and_slower_with_a_weight_on_it() {
    let m = built(&format!("{STRIP}check natural_frequency(strip) >= 90 Hz\n"));
    // f = 1.875² / 2π · √(EI / ρA) / L²
    let (e, rho) = (pla().e_xy * 1e6, pla().density * 1000.0);
    let own = 1.875f64.powi(2) / std::f64::consts::TAU * (e * 0.004f64.powi(2) / 12.0 / rho).sqrt() / 0.01;
    let c = check(&m, "natural_frequency");
    near(value(c), own, 0.03, "a bare strip");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    let m = built(&format!("{STRIP}load 200 g on strip.s.side(+x) toward -z\ncheck natural_frequency(strip) >= 100 Hz\ncheck resonance_gap(strip, at: 600 rpm) >= 0.2\ncheck resonance_gap(strip) >= 0.2\n"));
    let k = 3.0 * e * 0.012 * 0.004f64.powi(3) / 12.0 / 0.1f64.powi(3);
    let strip = rho * 0.1 * 0.012 * 0.004;
    let with = (k / (0.2 + 0.236 * strip)).sqrt() / std::f64::consts::TAU;
    let c = check(&m, "natural_frequency");
    near(value(c), with, 0.03, "with 200 g at its end");
    assert!(c.detail.contains("200 g at `strip.s.side(+x)`"), "{}", c.detail);
    // Its middle 50 mm past the end, where the end's turning swings it further.
    let far = built(&format!("{STRIP}load 200 g on strip.s.side(+x) toward -z height 50 mm\ncheck natural_frequency(strip) >= 1 Hz\ncheck deflection(strip) <= 90 mm\n"));
    let (l, a, ei) = (0.1f64, 0.05f64, e * 0.012 * 0.004f64.powi(3) / 12.0);
    let gives = (l.powi(3) / 3.0 + a * l * l + a * a * l) / ei;
    let c = check(&far, "natural_frequency");
    near(value(c), (1.0 / gives / (0.2 + 0.236 * strip / (gives * k))).sqrt() / std::f64::consts::TAU, 0.03, "200 g past its end");
    assert!(c.detail.contains("its middle 50 mm off it"), "{}", c.detail);
    // It bends by the weight and by the twist of it standing off.
    near(value(check(&far, "deflection")), 1e3 * 0.2 * 9.80665 * (l.powi(3) / 3.0 + a * l * l / 2.0) / ei, 0.04, "how far it hangs");
    near(value(check(&m, "resonance_gap(strip, at")), (with / 10.0 - 1.0).abs(), 0.2, "from 10 Hz");
    assert!(check(&m, "resonance_gap(strip) ").pass.is_none());
}

#[test]
fn a_thin_leg_beside_a_slit_is_judged_at_its_root() {
    // Two legs 2 mm thick and 6 long, a sharp slit between them, one closed by 0.5 mm.
    let m = built("part plug material TPU { base = box(20, 10, h: 8)\nlegs = add box(6, 10, h: 6) on base.top\nslit = cut box(2, 10, h: 6) at {x: 0, y: 0, z: 8} }\nfixed plug.base.bottom\nload 0.5 mm on plug.legs.side(+x) within z 13..14 toward -x\ncheck flex_strain(plug) <= 0.3\n");
    // 2.6% over the section by a linear solve: the base gives way under it too. Beside the sharp
    // corner, where it is read, it is up to half as much again.
    let v = value(check(&m, "flex_strain"));
    assert!((0.025..0.042).contains(&v), "{v}");
}

#[test]
fn a_board_bends_easier_across_its_grain() {
    let board = |grain: &str| built(&format!("part board material oak grain: {grain} {{ b = box(300, 300, h: 12)\n hole = cut box(40, 40, h: 12) at {{x: 60, y: 0, z: 0}} }}\nfixed board.b.side(-x), board.b.side(+x)\nload 60 kg on board.b.top\ncheck safety_factor(board) >= 0.5\n"));
    let (along, across) = (board("x"), board("y"));
    let (a, b) = (value(check(&along, "safety_factor")), value(check(&across, "safety_factor")));
    assert!(a > 1.8 * b, "{a} along, {b} across");
}

#[test]
fn a_shaft_twisted_at_its_end_is_as_strong_as_by_hand() {
    let m = built("part shaft material \"steel S235\" { rod = cylinder(d: 10, h: 60) }\nfixed shaft.rod.bottom\ntorque 10 N*m on shaft.rod.top around +z\ncheck stress(shaft) <= 500 MPa\ncheck deflection(shaft) <= 1 mm\n");
    // Shear 16 T / pi d^3, and by von Mises root 3 times that; it turns by T L / G J.
    let shear = 16.0 * 10_000.0 / (std::f64::consts::PI * 1000.0);
    near(value(check(&m, "stress(shaft)")), 3f64.sqrt() * shear, 0.1, "stress");
    let turn = 10_000.0 * 60.0 / (210_000.0 / 2.6 * std::f64::consts::PI * 1e4 / 32.0);
    near(value(check(&m, "deflection(shaft)")), 5.0 * turn, 0.05, "how far it turns");
}

#[test]
fn a_strip_shaken_at_its_own_speed_swings_by_what_it_swallows() {
    let loaded = format!("{STRIP}load 200 g on strip.s.side(+x) toward -z\n");
    let m = built(&format!("{loaded}check natural_frequency(strip) >= 1 Hz\ncheck shake_distance(strip, at: 1 Hz..100 Hz, by: 0.5 gee, along: +z) <= 0.1 mm\ncheck shake_stress(strip, at: 1 Hz..100 Hz, by: 0.5 gee, along: +z) <= 1 MPa\ncheck shake_distance(strip, at: 100 rpm, by: 20 mm, along: +z) <= 9 mm\ncheck shake_safety(strip, at: 1 Hz..100 Hz, by: 0.5 gee, along: +z) >= 2\ncheck shake_safety(strip, by: truck) >= 2\ncheck shake_distance(strip, at: 1 Hz..100 Hz, by: 0.5 gee, along: +z, damping: 0.04) <= 9 mm\n"));
    let hz = value(check(&m, "natural_frequency"));
    // A weight on a spring, shaken at its own speed: `a / w²` times `1 / 2z`; most of what moves is
    // the weight, and the strip itself adds a little.
    let own = 0.5 * 9806.65 / (std::f64::consts::TAU * hz).powi(2) / 0.04;
    let far = check(&m, "shake_distance(strip, at: 1 Hz..100");
    near(value(far), own, 0.04, "at its own speed");
    assert_eq!(far.pass, Some(false));
    assert!(far.detail.contains("fix: move what it rings at") && far.detail.contains("assumed for"), "{}", far.detail);
    near(value(check(&m, "shake_distance(strip, at: 1 Hz..100 Hz, by: 0.5 gee, along: +z, damping")), own / 2.0, 0.04, "with twice the damping");
    // Its root takes what pushing the end that far does: `3 E c x / L²`.
    let root = 3.0 * pla().e_xy * 2.0 * value(far) / 1e4;
    near(value(check(&m, "shake_stress")), root, 0.15, "stress at its root");
    // Far below its own speed it goes along with what holds it, and little more.
    let slow = check(&m, "shake_distance(strip, at: 100 rpm");
    near(value(slow), 20.0 * (1.1 * 100.0 / 60.0 / hz).powi(2), 0.06, "far below its own speed");
    assert!(value(check(&m, "shake_safety(strip, at")) < 1.0);
    assert!(check(&m, "shake_safety(strip, by: truck").detail.contains("0.698 g over all speeds"), "{}", check(&m, "shake_safety(strip, by: truck").detail);
}

/// A thin tube with a lid is nearly of one thickness, and not quite: how it rings was "could not be worked out".
#[test]
fn a_thin_tube_with_a_lid_rings_as_a_cantilever_with_a_weight() {
    let m = built("printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PLA, infill: 100 }\npart post material PLA {\n  wall = cylinder(d: 20, h: 300)\n  lid = add cylinder(d: 28, h: 4) at {x: 0, y: 0, z: 300}\n  bore = cut cylinder(d: 17, h: 300)\n}\nfixed post.wall.bottom\ncheck natural_frequency(post) >= 1 Hz\n");
    let (e, rho) = (pla().e_z * 1e6, pla().density * 1000.0);
    let pi = std::f64::consts::PI;
    let (i, a) = (pi / 64.0 * (0.02f64.powi(4) - 0.017f64.powi(4)), pi / 4.0 * (0.02f64.powi(2) - 0.017f64.powi(2)));
    let lid = rho * pi / 4.0 * 0.028f64.powi(2) * 0.004;
    let by_hand = (3.0 * e * i / 0.3f64.powi(3) / (lid + 0.236 * rho * a * 0.3)).sqrt() / (2.0 * pi);
    near(value(check(&m, "natural_frequency")), by_hand, 0.03, "a tube with a lid");
}

/// A piece of a part that is joined to nothing and not held is told at once, by its name. (A hair away from the rest, the
/// elements between the two were a million, and it took minutes to say nothing.)
#[test]
fn a_piece_joined_to_nothing_is_named_and_not_worked_out() {
    let strip = |x: f64| built(&format!("part a material steel {{\n  base = box(180, 2, h: 30) at {{x: 90, y: 0, z: 0}}\n  end = add box(8, 6, h: 30) at {{x: {x}, y: 0, z: 0}}\n}}\nfixed a.base.side(-x)\nload 100 N on a.end.side(+x) toward -z\ncheck safety_factor(a) >= 1.5\ncheck natural_frequency(a) >= 1 Hz\n"));
    for x in [184.0002, 184.2] {
        for c in &strip(x).checks {
            assert!(c.pass.is_none() && c.detail.contains("`end` of `a` is joined to nothing (W0511) and nothing holds it"), "{x}: {}: {}", c.text, c.detail);
        }
    }
    assert!(strip(184.0).checks.iter().all(|c| c.pass == Some(true)));
}

#[test]
fn what_shakes_a_part_has_to_be_said() {
    let m = built(&format!("{STRIP}load 200 g on strip.s.side(+x) toward -z\ncheck shake_safety(strip) >= 2\ncheck shake_safety(strip, at: 50 Hz) >= 2\ncheck shake_safety(strip, by: truck, at: 50 Hz) >= 2\ncheck shake_safety(strip, at: 50 Hz, by: 3 N) >= 2\ncheck shake_safety(strip, by: boat) >= 2\n"));
    for (c, says) in [("shake_safety(strip) ", "the rides are `truck`"), ("shake_safety(strip, at: 50 Hz) ", "a weight only rides along"), ("shake_safety(strip, by: truck", "leave out `at`"), ("shake_safety(strip, at: 50 Hz, by: 3", "`0.2 mm`, or how hard"), ("shake_safety(strip, by: boat", "the rides are")] {
        let c = check(&m, c);
        assert!(c.pass.is_none() && c.detail.contains(says), "{}: {}", c.text, c.detail);
    }
    // Its own loads shake it when they are not weights.
    let m = built(&format!("{STRIP}load 2 N on strip.s.side(+x) toward -z\ncheck shake_distance(strip, at: 1 Hz) <= 9 mm\n"));
    let push = 2.0 * 1e6 / (3.0 * pla().e_xy * 64.0);
    near(value(check(&m, "shake_distance")), push, 0.04, "pushed slowly to and fro");
}

const WARM: &str = "printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }
part plate material PETG { p = box(60, 40, h: 5) }
part chip reference material aluminium { c = box(20, 20, h: 5) at {x: 0, y: 0, z: 5} }
fixed plate.p.side(-x), plate.p.side(+x)
heat 1 W in chip
ambient 25 degC
";

#[test]
fn a_chip_warms_and_cools_over_time() {
    let m = built(&format!("{WARM}check temperature(chip) <= 90 degC\ncheck temperature(chip, after: 2 min) <= 90 degC\ncheck temperature(chip, after: 10 h) <= 90 degC\ncheck heating_time(chip, to: 45 degC) >= 30 s\ncheck heating_time(chip, to: 200 degC) >= 10 h\ncheck cooling_time(chip, to: 35 degC) <= 5 h\ncheck cooling_time(chip, to: 10 degC) <= 5 h\n"));
    let end = value(check(&m, "temperature(chip) "));
    let soon = value(check(&m, "temperature(chip, after: 2 min)"));
    assert!(soon > 26.0 && soon < end - 3.0, "{soon} {end}");
    near(value(check(&m, "temperature(chip, after: 10 h)")), end, 0.05, "in the end");
    for (c, pass) in [("heating_time(chip, to: 45", true), ("heating_time(chip, to: 200", true), ("cooling_time(chip, to: 35", true), ("cooling_time(chip, to: 10", false)] {
        assert_eq!(check(&m, c).pass, Some(pass), "{}", check(&m, c).detail);
    }
    assert!(check(&m, "heating_time(chip, to: 200").detail.contains("never"));
}

#[test]
fn heat_presses_a_held_plate_and_softens_it() {
    let m = built(&format!("{}check heat_stress(plate) <= 30 MPa\ncheck heat_safety(plate) >= 1000\ncheck heat_safety(plate, at: 23 degC) >= 2\ncheck heat_stress(plate, at: 50 degC) <= 30 MPa\ncheck heat_deflection(plate, at: 50 degC) <= 1 mm\n", WARM.replace("material: PETG }", "material: PETG, infill: 100 }")));
    assert_eq!(check(&m, "heat_stress(plate) ").pass, Some(true));
    let hot = check(&m, "heat_safety(plate) ");
    assert!(hot.pass == Some(false) && hot.detail.contains("fix:"), "{}", hot.detail);
    // As made: nothing grows.
    assert_eq!(check(&m, "heat_safety(plate, at: 23").pass, Some(true));
    // Held at both ends it can only be pressed: E α ΔT, as stiff as it still is (over 1 - ν at the
    // ends, held sideways too).
    let mat = ploceus_sim::softening::material("PETG").unwrap();
    let e = ploceus_sim::material::lookup("PETG").unwrap().e_xy;
    let want = e * mat.cte * 27.0 * ploceus_sim::softening::keeps(mat, 50.0);
    let got = value(check(&m, "heat_stress(plate, at: 50"));
    // (Right at the clamped ends the wall is held every way, and takes that and half as much again.)
    assert!(got > want / (1.0 - 0.38) && got < 1.0 / (1.0 - 2.0 * 0.38) * want, "{got} {want}");
    // Nothing that warms it.
    let m = built(&format!("{STRIP}load 1 N on strip.s.side(+x) toward -z\ncheck heat_stress(strip) <= 5 MPa\n"));
    let c = check(&m, "heat_stress");
    assert!(c.pass.is_none() && c.detail.contains("at: 60 degC"), "{}", c.detail);
}

/// Held by a stretch of a wide face and warmed, a strap is stressed most at the end of that stretch, steeply so.
/// Two meshes finer all over agreed on 147 MPa there; CalculiX, on a mesh made elsewhere and read by the same rule, has 169.
#[test]
fn a_warmed_strap_held_by_a_stretch_of_its_face_is_not_said_to_take_more() {
    let m = built(
        "part strap material al6061 {
  bar = box(149.54373, 36.82101, h: 6.30092) at {x: 74.77186, y: 0, z: 0}
  rib = add box(52.34031, 9.20525, h: 6.30092) at {x: 107.67149, y: 0, z: -6.30092}
  hole = cut cylinder(d: 9.64653, h: 25.20367) at {x: 37.77921, y: 0, z: -12.60184} along +z
}
fixed strap.bar.bottom within x 0..30.062
check heat_stress(strap, at: 60 degC) <= 153 MPa
check heat_stress(strap, at: 60 degC) <= 200 MPa
",
    );
    let (close, clear) = (check(&m, "heat_stress(strap, at: 60 degC) <= 153"), check(&m, "heat_stress(strap, at: 60 degC) <= 200"));
    assert!(close.pass != Some(true), "{}", close.detail);
    assert_eq!(clear.pass, Some(true), "{}", clear.detail);
    // (Its stiffness there was that of cold metal; at 60 °C it has 0.975 of that.)
    near(value(clear), 0.975 * 169.0, 0.08, "its stress");
}

/// The same strap longer and thinner takes 139 MPa in CalculiX, and reads up to 154 here where its hold ends beside the hole: 134.9 is no pass.
#[test]
fn a_warmed_strap_over_its_limit_does_not_pass() {
    let m = built(
        "part strap material al6061 {
  bar = box(163.27333, 19.48686, h: 5.48068) at {x: 81.63666, y: 0, z: 0}
  rib = add box(57.14566, 4.87171, h: 5.48068) at {x: 117.55679, y: 0, z: -5.48068}
  hole = cut cylinder(d: 8.83028, h: 21.92272) at {x: 42.03244, y: 0, z: -10.96136} along +z
}
fixed strap.bar.bottom within x 0..34.9682
check heat_stress(strap, at: 60 degC) <= 134.9 MPa
check heat_stress(strap, at: 60 degC) <= 175 MPa
",
    );
    let (close, clear) = (check(&m, "heat_stress(strap, at: 60 degC) <= 134.9"), check(&m, "heat_stress(strap, at: 60 degC) <= 175"));
    assert_ne!(close.pass, Some(true), "{}", close.detail);
    assert_eq!(clear.pass, Some(true), "{}", clear.detail);
}

/// Shaken far slower than it rings, a part is loaded as by its own weight that many times over: the two are solved
/// apart, and say the same. (On meshes finer all over, the shaking read 8% more.)
#[test]
fn slow_shaking_is_weight_so_many_times_over() {
    let part = "part arm material al6061 {
  bush = box(26.06479, 70.08219, h: 26.06479) at {x: 0, y: 0, z: 0}
  front = add cylinder(d: 17.37653, h: 292.62908) at {x: 0, y: 22.0087, z: 13.0324} along +x
  rear = add cylinder(d: 17.37653, h: 292.62908) at {x: 0, y: -22.0087, z: 13.0324} along +x
  joint = add box(26.06479, 70.08219, h: 26.06479) at {x: 292.62908, y: 0, z: 0}
}
fixed arm.bush.side(-x)
";
    let weight = built(&format!("{part}gravity 100 toward -z\ncheck stress(arm) <= 80 MPa\n"));
    let shaken = built(&format!("{part}check shake_stress(arm, at: 0.5 Hz, by: 100 gee, along: +z) <= 80 MPa\n"));
    near(value(check(&shaken, "shake_stress")), value(check(&weight, "stress")), 0.04, "its stress");
}

#[test]
fn a_strip_bent_far_follows_the_elastica() {
    // 100 x 12 x 1 mm: bent by F L² / EI = 3, its end goes down 0.6033 of its length.
    let ei = pla().e_xy * 12.0 / 12.0;
    let f = 3.0 * ei / 1e4;
    let thin = STRIP.replace("h: 4)", "h: 1)");
    let m = built(&format!("{thin}load {f:.4} N on strip.s.side(+x) toward -z\ncheck flex(strip) <= 100 mm\ncheck flex_strain(strip) <= 0.05\ncheck deflection(strip) <= 200 mm\ncheck flex_force(strip) <= 1 N\n"));
    let c = check(&m, "flex(strip)");
    // (Down 60.33 and back 25.4.)
    near(value(c), 60.33f64.hypot(25.4), 0.03, "where its end goes");
    // M t / 2 EI at the root, with its arm shortened to 74.6 mm.
    near(value(check(&m, "flex_strain")), f * 74.6 * 0.5 / ei, 0.12, "at its root");
    assert!(value(check(&m, "deflection")) > 95.0);
    assert!(check(&m, "flex_force").pass.is_none());
}

/// A shallow arch goes sideways before it snaps straight down: at 604 N, by a beam that is followed as
/// it turns. (Its mesh has an element with nothing in it, which once ended the program.)
#[test]
fn an_arch_gives_way_where_it_first_loses_its_stiffness() {
    let m = built("part arch material al6061 {
  s = polygon([-50, -1.0072], [0, 4.9928], [50, -1.0072], [50, 1.0072], [0, 7.0072], [-50, 1.0072], h: 8) at {x: 0, y: 0, z: 0} along -y
  nub = add box(1, 8, h: 1.2) at {x: 0, y: -4, z: 6.8072}
}
fixed arch.s.side(-x)
fixed arch.s.side(+x)
load 920.909 N on arch.nub.top toward -z
check flex(arch) <= 1000 mm
");
    let c = check(&m, "flex(arch)");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    let at: f64 = c.detail.split("snaps through) at ").nth(1).and_then(|x| x.split('%').next()).unwrap().parse().unwrap();
    near(at * 9.20909, 604.4, 0.05, "where it gives way");
}

#[test]
fn a_snap_arm_pushed_a_set_way_says_the_force_it_takes() {
    let m = built("printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG, infill: 100 }
part clip print: -y {
  base = box(12, 10, h: 6)
  arm = add box(2, 10, h: 40) on base.top at {x: -4}
}
part pad material TPU { b = cylinder(d: 14, h: 24) at {x: 40, y: 0, z: 0} }
fixed clip.base.bottom
fixed pad.b.bottom
load 3 mm on clip.arm.top toward -x
load 60 N on pad.b.top toward -z
check flex_force(clip) <= 20 N
check flex_strain(clip) <= 0.02
check flex(pad) <= 2 mm
");
    let petg = ploceus_sim::material::lookup("PETG").unwrap();
    let f = 3.0 * petg.e_xy * (10.0 * 8.0 / 12.0) * 3.0 / 40f64.powi(3);
    near(value(check(&m, "flex_force")), f, 0.06, "3 EI y / L³");
    near(value(check(&m, "flex_strain")), 1.5 * 2.0 * 3.0 / 1600.0, 0.2, "1.5 t y / L²");
    let tpu = ploceus_sim::material::lookup("TPU").unwrap();
    let c = check(&m, "flex(pad)");
    assert!(c.detail.contains("as rubber"), "{}", c.detail);
    near(value(c), 60.0 / (std::f64::consts::PI * 49.0) * 24.0 / tpu.e_z.min(tpu.e_xy), 0.35, "about F h / E A");
}

const JOINED: &str = "printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }
part base material PETG {
  b = box(60, 40, h: 12)
  pilots = cut hole(d: 3.3, depth: 10) on b.top at {x: -20, y: -10}, {x: -20, y: 10}
}
part arm material PETG {
  a = box(100, 40, h: 6) at {x: 20, y: 0, z: 12}
  screws = cut hole(M4 clearance) on a.top at {x: -20, y: -10}, {x: -20, y: 10} through
}
part loner { l = box(10, 10, h: 10) at {x: 0, y: 100, z: 0} }
fixed base.b.bottom
load 25 N on arm.a.side(+x) toward +z
";

#[test]
#[ignore = "nightly: ten minutes of contact"]
fn an_arm_screwed_down_lifts_unless_it_is_glued() {
    let m = built(&format!("{JOINED}check assembly_safety(arm) >= 1.5\ncheck assembly_stress(base) <= 30 MPa\ncheck joint_gap(arm, base) <= 0.2 mm\n"));
    let c = check(&m, "assembly_safety(arm)");
    assert!(c.pass == Some(true) && c.detail.contains("2 screws tightened"), "{}", c.detail);
    assert_eq!(check(&m, "assembly_stress(base)").pass, Some(true));
    let c = check(&m, "joint_gap(arm, base) ");
    assert!(c.pass == Some(false) && value(c) < 5.0, "{}", c.detail);
}

/// By hand its screw keeps an arm from turning about it up to a push of 90 to 140 N, by how wide the two press on each other:
/// past that nothing does, though it goes on touching what it lies on.
#[test]
fn an_arm_on_one_screw_turns_about_it() {
    let m = built(&ON_ONE.replace("PUSH", "200"));
    let c = check(&m, "assembly_safety(arm");
    assert!(c.pass == Some(false) && value(c) == 0.0 && c.detail.contains("`arm` comes loose") && c.detail.contains("another screw"), "{}", c.detail);
}

/// Strong enough seven times over, it holds a push of 100 N and not half as much again.
#[test]
#[ignore = "nightly: many minutes of contact"]
fn what_friction_holds_is_not_as_safe_as_it_is_strong() {
    let m = built(&ON_ONE.replace("PUSH", "100"));
    let c = check(&m, "assembly_safety(arm");
    assert!(c.pass == Some(false) && (1.0..1.5).contains(&value(c)) && c.detail.contains("friction gives no more"), "{}", c.detail);
}

/// 50 N lie on the small block and 40 push it, twice what friction gives there: that the one beside it is pressed on by
/// 10 kN holds nothing of it. (The two were once taken as settled together, and it passed 404 times over.)
#[test]
fn a_block_slides_off_beside_one_that_is_pressed_hard() {
    let m = built(
        "part base material al6061 {
  b = box(80, 60, h: 15)
}
part big material al6061 {
  a = box(30, 20, h: 8) at {x: -22, y: 0, z: 15}
}
part block material al6061 {
  c = box(15, 15, h: 6) at {x: 20, y: 0, z: 15}
}
fixed base.b.bottom
load 10000 N on big.a.top toward -z
load 50 N on block.c.top toward -z
load 40 N on block.c.side(-x) toward +x
check assembly_safety(block) >= 1.5",
    );
    let c = check(&m, "assembly_safety(block");
    assert!(c.pass == Some(false) && value(c) == 0.0 && c.detail.contains("`block` comes loose"), "{}", c.detail);
}

/// Friction gives 400 N on it. Pushed with 300 that is not half as much again, however its edge presses, which no mesh
/// settles; with 275 it is within a few hundredths of it, which is more than can be told.
#[test]
fn how_sure_a_slide_is_has_nothing_to_do_with_the_stress_at_an_edge() {
    let says = |push: &str| {
        let m = built(
            &"part base material al6061 {
  b = box(60, 40, h: 15)
}
part block material al6061 {
  a = box(30, 20, h: 6) at {x: 0, y: 0, z: 15}
}
fixed base.b.bottom
load 1000 N on block.a.top toward -z
load PUSH N on block.a.side(-x) toward +x
check assembly_safety(block) >= 1.5"
                .replace("PUSH", push),
        );
        let c = check(&m, "assembly_safety(block");
        (c.pass, c.detail.clone())
    };
    let (slides, close) = (says("300"), says("275"));
    assert!(slides.0 == Some(false) && slides.1.contains("friction gives no more"), "{}", slides.1);
    assert!(close.0.is_none() && close.1.contains("comes apart under about the 1.5 times"), "{}", close.1);
}

const ON_ONE: &str = "part base material al6061 {
  b = box(60, 40, h: 15)
  tap = cut hole(M6 tap) on b.top at {x: -20, y: 0} through
}
part arm material al6061 {
  a = box(60, 20, h: 8) at {x: 0, y: 0, z: 15}
  hole = cut hole(M6 clearance) on a.top at {x: -20, y: 0} through
}
hardware M6x20 socket x1 at arm.hole
fixed base.b.bottom
load PUSH N on arm.a.side(+x) toward +y
check assembly_safety(arm, tight: 2000 N) >= 1.5
";

#[test]
#[ignore = "nightly: minutes of contact"]
fn the_same_arm_glued_does_not_lift() {
    let m = built(&format!("{JOINED}check joint_gap(arm, base, glued: [arm, base]) <= 0.01 mm\n"));
    assert_eq!(check(&m, "joint_gap(arm, base, glued").pass, Some(true));
}

#[test]
fn what_joins_nothing_and_what_is_not_checked_is_said() {
    let m = built(&format!("{JOINED}check assembly_safety(loner) >= 2\n"));
    assert!(check(&m, "assembly_safety(loner)").detail.contains("touches no other part"));
    // The arm is solved with what holds it: no need to say it is not checked.
    assert!(!shaped(&format!("{JOINED}check assembly_safety(arm) >= 1.5\n")).diags.iter().any(|d| d.code == "W0740"));
    let m = shaped(JOINED);
    assert!(m.diags.iter().any(|d| d.code == "W0740" && d.fix.as_ref().is_some_and(|f| f.contains("assembly_safety(arm)"))));
}

#[test]
fn a_thick_bracket_is_told_where_to_cut_and_the_cuts_hold() {
    let src = "printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }
part bracket print: -x { web = polygon([0, 0], [80, 50], [80, 60], [0, 60], h: 14) at {x: 0, y: 0, z: 0} along +y }
fixed bracket.web.side(-x)
load 60 N on bracket.web.side(+x) toward -z
";
    let m = built(&format!("{src}check spare_material(bracket, safety: 3) <= 0.2\ncheck spare_material(bracket, safety: 500) <= 0.2\n"));
    let c = check(&m, "spare_material(bracket, safety: 3)");
    assert!(c.pass == Some(false) && c.detail.contains("Tried and solved again") && c.detail.contains("along +y"), "{}", c.detail);
    assert!(check(&m, "spare_material(bracket, safety: 500)").detail.contains("nothing to spare"));
    // Its lines go in as they are, and the part is still strong enough.
    let lines: Vec<&str> = c.detail.split('`').filter(|s| s.starts_with("lighten")).collect();
    assert!(!lines.is_empty());
    let lighter = src.replace(" along +y }", &format!(" along +y\n{}\n}}", lines.join("\n")));
    let lighter = built(&format!("{lighter}check safety_factor(bracket) >= 3\n"));
    assert_eq!(check(&lighter, "safety_factor").pass, Some(true));
    let v = |m: &Model| m.parts[0].mass_props().unwrap().volume;
    assert!(v(&lighter) < 0.9 * v(&m), "{} {}", v(&lighter), v(&m));
}

#[test]
fn what_they_do_not_take_is_said() {
    let m = built(&format!("{STRIP}load 1 N on strip.s.side(+x) toward -z\ncheck flex(strip, at: 3) <= 5 mm\ncheck natural_frequency(strip, case: nope) >= 5 Hz\ncheck heating_time(strip) >= 5 min\n"));
    assert!(check(&m, "flex").detail.contains("no `at`"));
    assert!(check(&m, "natural_frequency").detail.contains("no load case `nope`"));
    assert!(check(&m, "heating_time").detail.contains("to what temperature"));
}

#[test]
#[ignore = "nightly: ten minutes of contact"]
fn a_check_says_what_it_asked_for_its_picture() {
    use ploceus_eval::studies::{Ask, Glued, WarmedBy, heat_stress, Warm};
    let src = format!("{JOINED}check joint_gap(arm, base, glued: [arm, base], tight: 300 N) <= 1 mm\ncheck heat_safety(base, at: 23 degC) >= 2\n");
    let m = built(&src);
    let of = |s: &str| m.studied.iter().find(|x| x.check.starts_with(s)).unwrap_or_else(|| panic!("{s}: {:?}", m.studied));
    let j = of("joint_gap");
    assert_eq!((j.part.as_str(), j.case.as_str(), &j.ask), ("arm", "main", &Ask::Holds { glued: Glued::These(vec!["arm".into(), "base".into()]), tight: Some(300.0), between: Some("base".into()) }));
    let Ask::Hot(WarmedBy::Even(t)) = &of("heat_safety").ask else { panic!("{:?}", m.studied) };
    assert!((t - 23.0).abs() < 1e-9);
    assert!(heat_stress(&m, "base", "main", &Warm::Even(*t)).is_ok());
}

/// Without a check, on the design as written.
#[test]
#[ignore = "nightly: minutes of solving"]
fn holes_tried_weigh_what_they_do_once_written_in() {
    use ploceus_eval::studies::{at_end_of, spare, try_holes};
    let src = "printer { material: PETG }\npart b { web = box(60, 14, h: 60) }\nfixed b.web.side(-x)\nload 30 N on b.web.side(+x) toward -z\ncheck safety_factor(b) >= 2\n";
    let m = built(src);
    let mut s = spare(&m, "b", &["main".into()], &Default::default()).unwrap();
    let t = try_holes(src, None, &m, "b", &["main".into()], &mut s).unwrap();
    assert!(t.weighs < 0.95 && t.safety >= 2.0, "{t:?} {:?}", s.lines);
    let (at, text) = at_end_of(src, "b", &s.lines).unwrap();
    let mut next = src.to_string();
    next.insert_str(at, &text);
    let n = built(&next);
    assert!((n.parts[0].mass_props().unwrap().volume / m.parts[0].mass_props().unwrap().volume - t.weighs).abs() < 1e-6, "{next}");
}

/// Warmed for long enough, parts end at the temperatures the settled solve gives them.
#[test]
fn warming_ends_where_the_settled_heat_does() {
    let m = built("printer { material: PETG }\npart stand {\n  base = box(90, 44, h: 10)\n  post = add box(16, 44, h: 70) on base.top at {x: -30}\n}\npart motor reference material aluminium { m = box(16, 24, h: 18) at {x: -30, y: 0, z: 80} }\nheat 1.2 W in motor\nambient 25 degC\ncheck temperature(motor) <= 90 degC\ncheck temperature(motor, after: 5 h) <= 90 degC\n");
    let of = |s: &str| {
        let d = &check(&m, s).detail;
        d.split("temperature is ").nth(1).and_then(|r| r.split(' ').next()).and_then(|r| r.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
    };
    let (settled, late) = (of("temperature(motor)"), of("temperature(motor, after"));
    assert!((settled - late).abs() < 0.3 && settled > 45.0, "{settled} {late}");
}

const BOLTED: &str = "printer { infill: 100 }
part base material PETG { plate = box(60, 40, h: 10)
  hole = cut hole(M5 clearance) on plate.top at {x: 0, y: 0} through
  trap = cut hex(M5 nut) on plate.bottom at {x: 0, y: 0} }
part arm material PETG { bar = box(x: 90, y: 20, z: 8) at {x: 25, y: 0, z: 10}
  hole = cut hole(M5 clearance) on bar.top at {x: 0, y: 0} through }
hardware M5x20 socket x1 at arm.hole nut: base.trap
fixed base.plate.side(-x)
load 20 N on arm.bar.side(+x) toward +z
check assembly_safety(arm) >= 1
";

#[test]
#[ignore = "nightly: 12 minutes of solving"]
fn a_bolt_into_a_captive_nut_holds_what_it_goes_through() {
    let nut = check(&built(BOLTED), "assembly_safety").clone();
    assert!(nut.pass == Some(true) && nut.detail.contains("1 screw tightened"), "{}", nut.detail);
    // Not as well as the same bolt in a tapped hole ([`a_bolt_into_a_tapped_hole_holds_as_well_as_it_did`]): a nut pulls straight
    // against the rim of the hole, where a thread pulls all along its length. But not far from it.
    let of = value(&nut) / TAPPED;
    assert!((0.4..1.1).contains(&of), "{of}: {}", nut.detail);
}

/// What the plate of [`BOLTED`] holds with a thread in place of its nut.
/// (4.11 and 4.13 by two ways of solving, 2027-01-01, with 8.86 and 8.85 MPa where it is hardest.)
const TAPPED: f64 = 4.12;

#[test]
#[ignore = "nightly: 3 minutes of solving"]
fn a_bolt_into_a_tapped_hole_holds_as_well_as_it_did() {
    let tapped = check(&built(&BOLTED.replace("hole(M5 clearance) on plate.top", "hole(M5 tap) on plate.top").replace("  trap = cut hex(M5 nut) on plate.bottom at {x: 0, y: 0} }", "}").replace(" nut: base.trap", "")), "assembly_safety").clone();
    assert!((value(&tapped) / TAPPED - 1.0).abs() < 0.05, "{}", tapped.detail);
}

/// The head of a sunk bolt presses on the floor of its counterbore, not on the rim round it.
#[test]
fn a_snug_pin_pushed_down_its_hole_is_only_squeezed() {
    // (What lay between the facets of its side and the round they stand for was cut off as an arm of its own, with 300
    // times the stress: a sound pin failed.)
    let m = built("part block material steel {
  b = box(20, 20, h: 15) at {x: 0, y: 0, z: 0}
  seat = cut cylinder(d: 5, h: 9) at {x: 0, y: 0, z: 6}
}
part pin material steel { p = cylinder(d: 5, h: 15) at {x: 0, y: 0, z: 6} }
fixed block.b.bottom
load 1500 N on pin.p.top toward -z
check assembly_safety(pin) >= 2
");
    let c = check(&m, "assembly_safety");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    let by_hand = 235.0 / (1500.0 * 4.0 / (std::f64::consts::PI * 25.0));
    assert!((0.9..1.05).contains(&(value(c) / by_hand)), "by hand {by_hand:.2}: {}", c.detail);
}

#[test]
#[ignore = "nightly: 5 minutes of solving"]
fn a_sunk_bolt_presses_on_the_floor_of_its_counterbore() {
    let thick = BOLTED.replace("z: 8) at {x: 25, y: 0, z: 10}", "z: 12) at {x: 25, y: 0, z: 10}").replace("M5x20", "M5x25");
    // (The same bolt with its head on top: 5.03, three quarters of an hour to solve again.)
    let flush = 5.03;
    let sunk = check(&built(&thick.replace("hole(M5 clearance) on bar.top", "hole(M5 clearance, cbore: 10, cbore_depth: 5) on bar.top")), "assembly_safety").clone();
    assert!(sunk.detail.contains("1 screw tightened"), "{}", sunk.detail);
    // (Weaker, with 7 mm under the head in place of 12, but nowhere near what a rim would give.)
    let of = value(&sunk) / flush;
    assert!((0.35..1.0).contains(&of), "{of}: {}", sunk.detail);
}

const STACKED: &str = "printer { infill: 100 }
part a material PETG { p = box(30, 30, h: 5) }
part b material PETG { p = box(30, 30, h: 5) at {x: 0, y: 0, z: 5} }
part d material PETG { p = box(5, 5, h: 5) at {x: 100, y: 0, z: 0} }
fixed a.p.bottom
load 20 N on b.p.top toward +z
";

#[test]
fn a_part_pulled_straight_off_comes_loose_and_glue_joins_what_touches() {
    let m = built(&format!("{STACKED}check assembly_safety(b) >= 1\ncheck assembly_safety(b, glued: [a, d]) >= 1\ncheck assembly_safety(b, glued: [a, b]) >= 1\n"));
    let c: Vec<_> = m.checks.iter().collect();
    assert!(c[0].pass == Some(false) && c[0].detail.contains("`b` comes loose"), "{}", c[0].detail);
    assert!(c[1].pass.is_none() && c[1].detail.contains("which touches none of the others"), "{}", c[1].detail);
    // Joined, and by how strong a glue is not said.
    assert!(c[2].pass.is_none() && c[2].detail.contains("`glue a to b 15 MPa`"), "{}", c[2].detail);
}

#[test]
fn glue_as_strong_as_it_says_holds_a_part_pulled_straight_off() {
    let m = built(&format!("{STACKED}glue a to b 15 MPa\ncheck assembly_safety(b) >= 1\n"));
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
}

#[test]
fn a_least_force_is_judged_in_the_case_that_has_the_least() {
    let src = "part c material PETG { root = box(x: 6, y: 10, z: 10) at {x: -3, y: 0, z: 0}
  arm = add box(x: 40, y: 10, z: 1.6) at {x: 20, y: 0, z: 0} }
fixed c.root.side(-x)
loadcase little { load 1 mm on c.arm.side(+x) toward -z }
loadcase far { load 4 mm on c.arm.side(+x) toward -z }
check flex_force(c) >= 1 N
check flex_force(c) <= 1 N
";
    let m = built(src);
    assert!(m.checks[0].pass == Some(false) && m.checks[0].detail.contains("[case little]"), "{}", m.checks[0].detail);
    assert!(m.checks[1].pass == Some(false) && m.checks[1].detail.contains("[case far]"), "{}", m.checks[1].detail);
}

#[test]
fn an_answer_is_kept_for_the_next_command() {
    use ploceus_eval::sim::fea::{set_cache_dir, test_turn};
    let _turn = test_turn();
    let dir = std::env::temp_dir().join(format!("ploceus-study-{}", std::process::id()));
    set_cache_dir(Some(dir.clone()));
    // (A size no other test has, so nothing of it is in memory.)
    let src = |l: f64, most: f64| format!("part strip material PLA {{ s = box({l}, 11, h: 4) at {{x: {}, y: 0, z: 0}} }}\nfixed strip.s.side(-x)\ncheck natural_frequency(strip) >= {most} Hz\n", l / 2.0);
    // (A new comment each time, so no build is served whole from the one before.)
    let n = std::cell::Cell::new(0);
    let said = |src: &str| { n.set(n.get() + 1); let m = evaluate(&format!("// {}\n{src}", n.get())); let c = check(&m, "natural_frequency"); (c.pass, c.detail.clone()) };
    // (Only its own file: tests running beside this one write theirs here too.)
    let kept = |said: &str| std::fs::read_dir(&dir).map_or(Vec::new(), |d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "study") && std::fs::read_to_string(p).is_ok_and(|t| t.split_once(' ').is_some_and(|t| said.contains(t.1)))).collect::<Vec<_>>());
    let first = said(&src(93.0, 40.0));
    let files = kept(&first.1);
    assert_eq!(files.len(), 1, "{first:?}");
    assert_eq!(said(&src(93.0, 40.0)), first);
    // It is the file that answers: with another figure in it, that one is said.
    let text = std::fs::read_to_string(&files[0]).unwrap();
    // (A thread of an earlier build may still be writing its own, the same: over this one, then.)
    let mut other = first.clone();
    for _ in 0..5 {
        std::fs::write(&files[0], format!("{:016x} {}", 7.0f64.to_bits(), text.split_once(' ').unwrap().1)).unwrap();
        other = said(&src(93.0, 40.0));
        if other.0 != first.0 {
            break;
        }
    }
    // Another shape is another question; a file cut short is none.
    let longer = said(&src(94.0, 40.0));
    std::fs::write(&files[0], "12").unwrap();
    let again = said(&src(93.0, 40.0));
    set_cache_dir(None);
    let _ = std::fs::remove_dir_all(&dir);
    assert_ne!(other.0, first.0, "{other:?}");
    assert_ne!(longer.1, first.1);
    assert_eq!(again, first);
}

/// Welded parts ring and shake as the one piece they are, whichever of them is held: just as one
/// part of the same shape does.
#[test]
#[ignore = "nightly: ten minutes and more"]
fn a_welded_part_shakes_with_what_it_is_welded_to() {
    let ask = |p: &str| format!("check natural_frequency({p}) >= 40 Hz\ncheck shake_distance({p}, at: 50 Hz, by: 2 gee) <= 1 mm\ncheck shake_safety({p}, at: 50 Hz, by: 2 gee) >= 2\n");
    let (plate, post, foot) = ("box(120, 80, h: 6) at {x: 0, y: 0, z: 0}", "box(40, 6, h: 150) at {x: 0, y: 0, z: 6}", "box(30, 80, h: 10) at {x: 75, y: 0, z: 0}");
    let one = built(&format!("part all material S235 {{ plate = {plate}\npost = add {post}\nfoot = add {foot} }}\nfixed all.foot.bottom\nload 300 g on all.post.top\n{}", ask("all")));
    let src = format!("part post material S235 {{ p = {post} }}\npart plate material S235 {{ p = {plate} }}\npart foot material S235 {{ p = {foot} }}\nweld post to plate fillet 4 mm\nweld plate to foot butt\nfixed foot.p.bottom\nload 300 g on post.p.top\n");
    let three = built(&format!("{src}{}{}", ask("post"), ask("foot")));
    for (k, n) in ["natural_frequency", "shake_distance", "shake_safety"].iter().enumerate() {
        for from in [0, 3] {
            // (The most stress is at the foot of the post, a sharp corner, where the mesh has a say.)
            near(value(&three.checks[from + k]), value(check(&one, n)), if k == 2 { 0.12 } else { 0.02 }, n);
        }
    }
    let said = &three.checks[0].detail;
    assert!(said.contains("one piece with `plate` and `foot`, welded to it") && said.contains("with 300 g at"), "{said}");
    // With no weld nothing holds it, as before.
    let loose = built(&format!("{}{}", src.replace("weld post to plate fillet 4 mm\n", ""), ask("post")));
    assert!(loose.checks[0].pass.is_none() && loose.checks[0].detail.contains("nothing holds `post`"), "{}", loose.checks[0].detail);
}

/// What a material of the design's own bears, and how large a bead is, is in no solve: an answer kept
/// from before either changed is not the answer now.
#[test]
fn a_kept_answer_is_of_the_material_and_the_bead_as_they_are_now() {
    use ploceus_eval::sim::fea::{set_cache_dir, test_turn};
    let _turn = test_turn();
    let dir = std::env::temp_dir().join(format!("ploceus-study-own-{}", std::process::id()));
    set_cache_dir(Some(dir.clone()));
    let safety = |yields: f64, leg: f64, name: &str| {
        let m = evaluate(&format!("material my_steel from S235 {{ yield: {yields} MPa }}\npart base material my_steel {{ plate = box(118, 80, h: 10) }}\npart rib material my_steel {{ r = box(60, 10, h: 80) at {{x: 0, y: 0, z: 10}} }}\nweld rib to base fillet {leg} mm\nfixed base.plate.bottom\nload 1500 N on rib.r.top toward +y\ncheck assembly_safety(rib) >= 1\ncheck weld_safety(rib) >= 1\ncheck shake_safety(rib, at: 50 Hz, by: 2 gee) >= 1\n"));
        value(check(&m, name))
    };
    let (a, b) = (safety(150.0, 5.0, "assembly_safety"), safety(220.0, 5.0, "assembly_safety"));
    let (c, d) = (safety(150.0, 5.0, "weld_safety"), safety(150.0, 8.0, "weld_safety"));
    set_cache_dir(None);
    let _ = std::fs::remove_dir_all(&dir);
    near(b / a, 220.0 / 150.0, 0.01, "as strong as it is now said to be");
    assert!(d > 1.3 * c, "{c} {d}");
}

const TEE: &str = "part base material S235 { plate = box(120, 80, h: 10) }
part rib material S235 { r = box(60, 10, h: 80) at {x: 0, y: 0, z: 10} }
fixed base.plate.bottom
loadcase up { load 60000 N on rib.r.top toward +z }
loadcase side { load 1500 N on rib.r.top toward +y }
";

#[test]
#[ignore = "nightly: ten minutes and more"]
fn a_welded_plate_uses_its_beads_as_worked_out_by_hand() {
    let m = built(&format!("{TEE}weld rib to base fillet 5 mm\ncheck weld_safety(rib, case: up) >= 1.5\ncheck weld_safety(rib, case: side) >= 1.5\ncheck weld_fatigue(rib, cycles: 1000000, case: side) >= 1\n"));
    let a = 5.0 / 2f64.sqrt();
    // Pulled up: 60 kN over 140 mm of bead. S235 takes 360 / (0.8 · 1.25) = 360 MPa.
    near(value(check(&m, "weld_safety(rib, case: up)")), 360.0 / (2f64.sqrt() * 60_000.0 / 140.0 / a), 0.01, "pulled up");
    // Pushed over, 80 above: I of the bead round 60 × 10 about its middle.
    let i = 2.0 * 60.0 * 25.0 + 2.0 * 10f64.powi(3) / 12.0;
    let lifts = 1500.0 * 80.0 * 5.0 / i;
    near(value(check(&m, "weld_safety(rib, case: side)")), 360.0 / (2f64.sqrt() * lifts / a), 0.02, "pushed over");
    // Over and over, class 36: 45.4 MPa at a million times, less the 1.15.
    near(value(check(&m, "weld_fatigue")), 36.0 * 2f64.cbrt() / 1.15 / (lifts / a), 0.02, "over and over");
    assert_eq!(check(&m, "weld_fatigue").pass, Some(false));
    // It is held by its weld: it neither comes loose nor counts as held by nothing.
    assert!(!m.diags.iter().any(|d| d.code == "W0541") && m.diags.iter().any(|d| d.code == "W0740" && d.message.contains("welded to `base`")));
    let s = m.studied.iter().find(|s| s.check.starts_with("weld_fatigue")).unwrap();
    assert_eq!(s.ask, ploceus_eval::studies::Ask::Welds(Some(1e6)));
    // On one side only it bends open, and says it is shorter.
    let one = built(&format!("{TEE}weld rib to base fillet 5 mm on rib.r.side(+y)\ncheck weld_safety(rib, case: up) >= 1.5\n"));
    assert!((one.welds[0].length - 60.0).abs() < 0.1);
    assert!(value(check(&one, "weld_safety")) < 0.4 * value(check(&m, "weld_safety(rib, case: up)")));
}

/// A weld holds along its bead, not over all that touches. A cover welded round its rim and pushed up in its middle is a
/// plate held at its edge: 540 MPa by the plate formula, where it passed with 45 as one block with what it is on. A strip
/// welded at its two ends is a beam held at both, and pulls each bead open.
#[test]
#[ignore = "nightly: 3 minutes of solving"]
fn a_fillet_holds_along_its_bead_and_not_all_over() {
    let cover = |way: &str| built(&format!("part base material S355 {{ p = box(180, 180, h: 30) at {{x: 0, y: 0, z: -30}} }}\npart cover material S355 {{ s = box(120, 120, h: 6) }}\nweld cover to base fillet 5 mm\nfixed base.p.bottom\nload 16000 N on cover.s.top toward {way} within x -8..8, y -8..8\ncheck assembly_stress(cover) <= 355 MPa\ncheck weld_safety(cover) >= 1.5\n"));
    let up = cover("+z");
    near(value(check(&up, "assembly_stress")), 540.0, 0.05, "as a plate held at its edge");
    assert!(check(&up, "assembly_stress").detail.contains("away from the beads"), "{}", check(&up, "assembly_stress").detail);
    // (By what goes through all of it, 480 mm for 16 kN, it had 31.)
    let v = value(check(&up, "weld_safety"));
    assert!(v > 0.6 && v < 1.0, "{v}");
    // Pushed down it lies on what is under it.
    assert!(value(check(&cover("-z"), "assembly_stress")) < 70.0);
    let strap = built("part base material S355 { p = box(260, 80, h: 40) at {x: 0, y: 0, z: -40} }\npart strap material S355 { s = box(200, 30, h: 6) }\nweld strap to base fillet 5 mm on strap.s.side(+x), strap.s.side(-x)\nfixed base.p.bottom\nload 4000 N on strap.s.top toward +z within x -8..8\ncheck assembly_stress(strap) <= 355 MPa\ncheck weld_safety(strap) >= 1\n");
    // F L / 8 with ends that do not give, F L / 4 with ends that turn: 555 and 1111 MPa.
    let v = value(check(&strap, "assembly_stress"));
    assert!(v > 540.0 && v < 1111.0, "{v}");
    let v = value(check(&strap, "weld_safety"));
    assert!(v > 0.15 && v < 0.35, "{v}");
}

/// Plates welded to a wall down both sides and pushed down at a lever arm, tried until the weld broke (Beaulieu and Picard 1985,
/// in Kwan and Grondin 2008, table 3.6): thickness, length, lever arm, mean leg (mm), and what broke it (N). A plate as thick as
/// that tips about neither bead, so none is bent open at its root: judged so, the thick one held eleven times what was told.
#[test]
fn a_thick_plate_welded_down_both_sides_holds_as_it_was_measured() {
    for (thick, long, arm, leg, broke) in [(40.7, 248.4, 75.0, 8.7, 1_393_000.0), (40.7, 249.0, 375.0, 12.1, 416_000.0), (19.7, 249.8, 375.0, 7.7, 226_000.0)] {
        let m = built(&format!("part wall material S355 {{ p = box(x: 40, y: 200, z: {0}) at {{x: -20, y: 0, z: -{1}}} }}\npart arm material S355 {{ p = box(x: {2}, y: {thick}, z: {long}) at {{x: {3}, y: 0, z: -{4}}} }}\nweld arm to wall fillet {leg} mm on arm.p.side(+y), arm.p.side(-y)\nfixed wall.p.side(-x)\nload {broke} N on arm.p.top within x {5}..{6} toward -z\ncheck weld_safety(arm) >= 1\n", long + 150.0, 0.5 * long + 75.0, arm + 30.0, 0.5 * arm + 15.0, 0.5 * long, arm - 20.0, arm + 20.0));
        // (The 1.25 of the code taken out. It goes by the first of the bead to give; all of it holds 1.5 to 2 times that.)
        let over = 1.0 / (1.25 * value(check(&m, "weld_safety")));
        assert!(over > 1.3 && over < 3.2, "{thick} thick, {arm} out: broke at {over} of what is told");
    }
    // Pulled straight off, as the code has it: `sqrt(2) F / (2 a L)` for beads down both sides, and all round for more of it.
    let block = |high: f64, on: &str| value(check(&built(&format!("part wall material S355 {{ p = box(x: 20, y: 200, z: 300) at {{x: -10, y: 0, z: -150}} }}\npart arm material S355 {{ p = box(x: {high}, y: 40, z: 200) at {{x: {}, y: 0, z: -100}} }}\nweld arm to wall fillet 6 mm{on}\nfixed wall.p.side(-x)\nload 20000 N on arm.p.side(+x) toward +x\ncheck weld_safety(arm) >= 1\n", 0.5 * high)), "weld_safety"));
    near(block(100.0, " on arm.p.side(+y), arm.p.side(-y)"), 24.0, 0.03, "beads down both sides");
    near(block(100.0, ""), 30.1, 0.03, "a bead all round");
    near(block(30.0, ""), 30.1, 0.03, "a lower block, still stout");
    // A bead on one side only is bent open: the pull is 20 from it.
    assert!(block(100.0, " on arm.p.side(+y)") < 0.6);
}

/// What guides a part from the side only pushes on it, and takes nothing of what it presses down with: two guides beside a ram
/// took nine tenths of that, and the plate under it passed for a tenth of its load. Held by nothing but guides, it falls.
#[test]
fn guides_beside_a_ram_leave_it_its_push() {
    let of = |held: &str| built(&format!("part plate material S355 {{ b = box(40, 20, h: 6) at {{x: 0, y: 0, z: 0}} }}\npart ram material S355 {{ w = box(12, 16, h: 40) at {{x: 0, y: 0, z: 6}} }}\n{held}\nload 3400 N on ram.w.top toward -z\ncheck assembly_safety(plate) >= 1\n"));
    let free = value(check(&of("fixed plate.b.bottom"), "assembly_safety"));
    for guides in ["rests ram.w.side(+x)", "rests ram.w.side(+x)\nrests ram.w.side(-x)"] {
        near(value(check(&of(&format!("fixed plate.b.bottom\n{guides}")), "assembly_safety")), free, 0.12, guides);
    }
    assert!(check(&of("rests ram.w.side(+x)\nrests ram.w.side(-x)"), "assembly_safety").detail.contains("nothing holds"));
    // Pulled up instead, it comes off, however gently.
    let up = built("part plate material S355 { b = box(40, 20, h: 6) at {x: 0, y: 0, z: 0} }\npart ram material S355 { w = box(12, 16, h: 40) at {x: 0, y: 0, z: 6} }\nfixed plate.b.bottom\nrests ram.w.side(+x)\nrests ram.w.side(-x)\nload 50 N on ram.w.top toward +z\ncheck assembly_safety(ram) >= 1\n");
    assert!(check(&up, "assembly_safety").detail.contains("comes loose"), "{}", check(&up, "assembly_safety").detail);
}

/// What only stands on the part asked of, and tips or buckles under the load, is said to: not that it is weak.
#[test]
fn a_part_that_tips_on_another_is_said_to() {
    let m = built("part base material S355 { p = box(60, 60, h: 20) at {x: 0, y: 0, z: -20} }\npart post material S355 { r = box(4, 12, h: 150) }\nfixed base.p.bottom\nload 1500 N on post.r.top toward -z\ncheck assembly_safety(base) >= 1.5\n");
    let c = check(&m, "assembly_safety");
    assert!(value(c) > 5.0 && c.detail.contains(", where it buckles or tips over with the rest: check it too"), "{}", c.detail);
    let w = m.diags.iter().find(|d| d.code == "W0740").expect("a warning of the post");
    assert!(w.message.contains("`post`") && w.message.contains("tips over"), "{}", w.message);
}

/// A bead goes where there is room for one and somebody gets to it, and only once.
#[test]
fn a_bead_is_counted_where_one_can_be() {
    let of = |src: &str| {
        let m = evaluate(src);
        let said: Vec<String> = m.diags.iter().filter(|d| d.code.ends_with("0645")).map(|d| format!("{}: {}", d.code, d.message)).collect();
        (m.welds.iter().map(|w| w.length).collect::<Vec<_>>(), said.join("\n"))
    };
    let base = "part base material S355 { p = box(100, 100, h: 12) }\npart lug material S355 { r = box(60, 10, h: 60) at {x: 0, y: 6, z: 12} }\nweld lug to base fillet 5 mm\n";
    let (long, said) = of(base);
    assert!((long[0] - 140.0).abs() < 0.1 && said.is_empty(), "{long:?} {said}");
    // Another lug 2 mm beside it, or a bar in the corner.
    for (name, other) in [("twin", "box(60, 10, h: 60) at {x: 0, y: -6, z: 12}"), ("bar", "box(60, 20, h: 20) at {x: 0, y: -9, z: 12}")] {
        let (long, said) = of(&format!("{base}part {name} material S355 {{ r = {other} }}\nweld {name} to base fillet 5 mm\n"));
        assert!((long[0] - 80.0).abs() < 0.1 && said.contains(&format!("60 mm of its 140 mm has no room for a 5 mm bead: `{name}` is in the corner")), "{long:?} {said}");
    }
    // One that is not welded comes after the bead, and has to clear it.
    let (long, said) = of(&format!("{base}part board material S355 {{ r = box(60, 10, h: 60) at {{x: 0, y: -6, z: 12}} }}\n"));
    assert!((long[0] - 140.0).abs() < 0.1 && said.contains("a 5 mm bead runs into `board`"), "{long:?} {said}");
    // A bar through a closed box: outside only.
    let (long, said) = of("part tube material S355 {\n  body = box(60, 120, h: 60)\n  room = cut box(48, 108, h: 48) at {x: 0, y: 0, z: 6}\n  eye = cut cylinder(d: 20, h: 80) at {x: -40, y: 0, z: 30} along +x\n}\npart rod material S355 { bar = cylinder(d: 20, h: 200) at {x: -40, y: 0, z: 30} along +x }\nweld rod to tube fillet 5 mm\n");
    near(long[0], 2.0 * std::f64::consts::PI * 20.0, 0.01, "outside, at both walls");
    assert!(said.contains("shut in between the two"), "{said}");
    // Written twice, whichever is named first.
    let (long, said) = of(&format!("{base}weld base to lug fillet 5 mm\n"));
    assert!(long.len() == 1 && said.contains("E0645: weld base to lug: another line welds 140 mm of that corner already"), "{long:?} {said}");
    let (long, _) = of(&format!("{base}weld lug to base fillet 8 mm on lug.r.side(+y)\n"));
    assert!((long[0] - 80.0).abs() < 0.1 && (long[1] - 60.0).abs() < 0.1, "{long:?}");
}

/// Three square tubes, 40 × 40 × 3, welded into a gate 320 high and 360 wide, its feet held.
fn gate(end: f64) -> String {
    let tube = |name: &str, h: f64, at: &str| format!("part {name} material S235 {{ b = box(40, 40, h: {h}) at {at}\n c = cut box(34, 34, h: {h}) at {at} }}\n");
    let mut s = tube("a", 300.0, "{x: -180, y: 0, z: 0}") + &tube("b", 300.0, "{x: 180, y: 0, z: 0}");
    s += &tube("r", 400.0 + 2.0 * end, &format!("{{x: {}, y: 0, z: 320}} along +x", -200.0 - end));
    s + "weld a to r fillet 3 mm\nweld b to r fillet 3 mm\nfixed a.b.bottom, b.b.bottom\nload 2000 N on r.b.bottom toward +x\n"
}

#[test]
#[ignore = "nightly: 6 minutes of solving"]
fn a_welded_frame_of_tubes_is_solved_and_sways_as_a_frame_does() {
    let m = built(&(gate(20.0) + "check weld_safety(a) >= 1.5\ncheck assembly_stress(a) <= 235 MPa\n"));
    assert!(!m.diags.iter().any(|d| d.code == "W0645"), "a corner on both sides");
    let w = ploceus_eval::welds::welded(&m, "a", "main", None).unwrap();
    // A gate with stiff corners, pushed sideways: the corners take P h / 2 · 3k / (6k + 1), and the
    // legs pull and push with that over half the width.
    let (p, h, l): (f64, f64, f64) = (2000.0, 320.0, 360.0);
    let k = h / l;
    let up = p * h / 2.0 * 3.0 * k / (6.0 * k + 1.0) * 2.0 / l;
    for u in &w.welds {
        near(u.force, (p / 2.0).hypot(up), 0.05, "through each corner");
    }
    let c = check(&m, "assembly_stress(a)");
    assert!(c.detail.contains("`a` on `r` welded"), "{}", c.detail);
}

#[test]
#[ignore = "nightly: ten minutes and more"]
fn a_bead_on_one_side_only_is_pointed_out() {
    let m = built(&(gate(0.0) + "check weld_safety(a) >= 1.5\n"));
    // (As wide as the rail and flush with its end: only the inner side has a corner.)
    let said: Vec<_> = m.diags.iter().filter(|d| d.code == "W0645").collect();
    assert!(said.iter().any(|d| d.message.contains("a corner on one side only")), "{said:?}");
    let c = check(&m, "weld_safety(a)");
    // (Pushed this way the bead on `a` is pulled and the far wall leans on the rail: 135 N m over the 38 mm between them. It was
    // told 0.045, as if the bead alone were bent by that. The rail is thin between its walls: 17 of the 40 mm hold, by table 7.13.)
    assert_eq!(c.pass, Some(false));
    assert!(told(&(gate(0.0) + "check weld_safety(a) >= 0.5\n"), "weld_safety").0.is_some_and(|s| s > 0.9 && s < 2.0), "{}", c.detail);
}

/// A post on a plate's edge with a bead on its inner side only. Pushed towards the bead it turns about it, which bends the bead open
/// at its root: `6 M / a^2`. Pushed away, the bead is only pulled, and the far edge of the post leans on the plate.
#[test]
fn a_bead_on_one_side_is_bent_open_one_way_only() {
    let post = |load: f64, to: &str| told(&format!("part plate material S235 {{ b = box(60, 40, h: 10) at {{x: 0, y: 0, z: 0}} }}\npart post material S235 {{ b = box(10, 40, h: 60) at {{x: -25, y: 0, z: 10}} }}\nweld post to plate fillet 5 mm\nfixed plate.b.bottom\nload {load} N on post.b.top toward {to}\ncheck weld_safety(post) >= 1.5\n"), "weld_safety");
    let (root, a) = (300.0 * 60.0 / 40.0, 5.0 / 2f64.sqrt());
    // (What pulls square to the throat may be 0.9 fu / 1.25, of S235's 360 MPa.)
    let by_hand = 0.9 * 360.0 / 1.25 / (6.0 * root / (a * a));
    let open = post(300.0, "+x").0.unwrap();
    assert!(open > 0.7 * by_hand && open < 1.05 * by_hand, "{open}, {by_hand} by hand");
    let shut = post(300.0, "-x").0.unwrap();
    assert!(shut > 3.0 * open, "{shut}, and {open} the other way");
    let far = post(3000.0, "+x").1;
    assert!(far.contains("one line") && far.contains("`butt`") && !far.contains("(`fillet"), "{far}");
}

/// Welded parts ring as what their beads make of them: a cover as a plate held at its rim, a strip welded at its ends as a
/// beam. (As one piece wherever they touch they rang at 23.8 and 21 kHz.)
#[test]
fn welded_parts_ring_by_their_beads() {
    let hz = |parts: &str, part: &str| {
        let m = built(&format!("part base material S355 {{ p = box(240, 180, h: 30) at {{x: 0, y: 0, z: -30}} }}\n{parts}fixed base.p.bottom\ncheck natural_frequency({part}) >= 10 Hz\n"));
        value(check(&m, "natural_frequency"))
    };
    // A clamped edge gives nothing, and a bead and what is under it some: by the formula at most, and not a quarter less.
    let (e, rho, turn) = (210e3f64, 7.85e-9f64, 2.0 * std::f64::consts::PI);
    let plate = |h: f64, a: f64| 35.985 / (turn * a * a) * (e * h * h / 12.0 / (1.0 - 0.09) / rho).sqrt();
    let beam = |h: f64, l: f64| 22.373 / (turn * l * l) * (e * h * h / 12.0 / rho).sqrt();
    let cover = hz("part cover material S355 { s = box(120, 120, h: 4) }\nweld cover to base fillet 4 mm\n", "cover") / plate(4.0, 116.0);
    let strip = hz("part strip material S355 { s = box(200, 30, h: 5) }\nweld strip to base fillet 5 mm on strip.s.side(+x), strip.s.side(-x)\n", "strip") / beam(5.0, 195.0);
    assert!((0.75..1.0).contains(&cover) && (0.75..1.0).contains(&strip), "{cover} {strip}");
}

/// A rib held where it is welded on, to look at its own strength, rings held by its weld. (It could not be worked out at all.)
#[test]
fn a_hold_under_a_weld_is_the_welds() {
    let hz = |more: &str| {
        let m = built(&format!("part base material S355 {{ p = box(120, 60, h: 10) at {{x: 0, y: 0, z: -10}} }}\npart up material S355 {{ s = box(100, 8, h: 80) }}\nweld up to base fillet 5 mm\nfixed base.p.bottom\n{more}check natural_frequency(up) >= 10 Hz\n"));
        let c = check(&m, "natural_frequency");
        assert_eq!(c.detail.contains("which holds it where `fixed up.s.bottom` is said"), !more.is_empty(), "{}", c.detail);
        value(c)
    };
    near(hz("fixed up.s.bottom\n"), hz(""), 1e-9, "the same with it and without");
}

#[test]
fn a_butt_weld_is_as_strong_as_its_plate() {
    let m = built("part a material S355 { p = box(100, 50, h: 8) at {x: -50, y: 0, z: 0} }
part b material S355 { p = box(100, 50, h: 8) at {x: 50, y: 0, z: 0} }
weld a to b butt checked
fixed a.p.side(-x)
load 60000 N on b.p.side(+x) toward +x
check weld_safety(b) >= 1.5
check weld_fatigue(b, cycles: 2000000) >= 1
");
    near(value(check(&m, "weld_safety")), 355.0 / 150.0, 0.02, "as strong as the plate");
    near(value(check(&m, "weld_fatigue")), 71.0 / 1.15 / 150.0, 0.02, "class 71");
}

#[test]
#[ignore = "nightly: 4 minutes of solving"]
fn a_tube_welded_all_round_breaks_beside_the_weld_in_soft_aluminium() {
    let m = built("part flange material al6061 {
  f = box(80, 80, h: 10)
  bore = cut hole(d: 40) on f.top through
}
part tube material al6061 {
  t = cylinder(d: 40, h: 150)
  b = cut hole(d: 36) on t.top through
}
weld tube to flange fillet 4 mm
fixed flange.f.side(+x), flange.f.side(-x), flange.f.side(+y), flange.f.side(-y)
load 800 N on tube.t.top toward +x
check weld_safety(tube) >= 1.5
");
    near(m.welds[0].length, std::f64::consts::PI * 40.0, 0.01, "all round the top, not where they end flush");
    let c = check(&m, "weld_safety");
    // The tube bends to 109 N m over 2.2 cm³ just past the bead, and takes 115 / 1.1 MPa there.
    assert!(c.detail.contains("the metal of `tube` beside it, soft from the heat"), "{}", c.detail);
    let w = std::f64::consts::PI * (40f64.powi(4) - 36f64.powi(4)) / 32.0 / 40.0;
    near(value(c), 115.0 / 1.1 / (800.0 * 136.0 / w), 0.1, "beside it");
}

#[test]
fn what_cannot_be_welded_says_why() {
    let says = |line: &str, b: &str| {
        let src = format!("part a material S355 {{ p = box(100, 50, h: 8) }}\npart b material {b} {{ p = box(20, 20, h: 8) at {{x: 0, y: 0, z: 8}} }}\n{line}\n");
        evaluate(&src).diags.iter().filter(|d| matches!(d.code, "E0645" | "W0645" | "E0101" | "E0100")).map(|d| format!("{}: {}", d.code, d.message)).collect::<String>()
    };
    assert!(says("weld b to a fillet 4 mm", "al6061").contains("brittle"));
    assert!(says("weld b to a fillet 4 mm", "PETG").contains("not welded with an arc"));
    assert!(says("weld b to a fillet", "S355").contains("needs its size"));
    assert!(says("weld b to a fillet 2 mm", "S355").contains("W0645: weld b to a: a 2 mm bead is too small"));
    assert!(says("weld b to a fillet 4 mm on b.p.top", "S355").contains("no corner"));
    assert_eq!(says("weld b to a fillet 5 mm", "S355"), "");
}

/// Six ways of ringing are the six slowest: one whose shape hardly showed in what the search began with was
/// left out between two that were found (6,496 and 7,207 Hz; CalculiX has 6,699 there).
#[test]
fn no_way_of_ringing_is_passed_over() {
    let m = built("part rocker material al6061 {\n  hub = cylinder(d: 32.69494, h: 14.51162) at {x: 0, y: 0, z: 0} along +z\n  long = add box(84, 10.58579, h: 9.06976) at {x: 42, y: 0, z: 0}\n  short = add box(10.58579, 52.62622, h: 9.06976) at {x: 0, y: 26.31311, z: 0}\n  tip = add cylinder(d: 19.40728, h: 9.06976) at {x: 84, y: 0, z: 0} along +z\n  end = add cylinder(d: 19.40728, h: 9.06976) at {x: 0, y: 52.62622, z: 0} along +z\n  pivot = cut cylinder(d: 18.16386, h: 54.41859) at {x: 0, y: 0, z: -18.13953} along +z\n  rod_eye = cut cylinder(d: 8.82149, h: 54.41859) at {x: 84, y: 0, z: -18.13953} along +z\n  damper_eye = cut cylinder(d: 8.82149, h: 54.41859) at {x: 0, y: 52.62622, z: -18.13953} along +z\n}\nfixed rocker.pivot\ncheck natural_frequency(rocker) >= 1 Hz\n");
    let c = check(&m, "natural_frequency");
    let said = c.detail.split("ways to ring: ").nth(1).and_then(|s| s.split(" Hz").next()).unwrap_or_else(|| panic!("{}", c.detail));
    let hz: Vec<f64> = said.split(", ").map(|x| x.parse().unwrap()).collect();
    let right = [1061.5, 1228.5, 2756.8, 3143.8, 6490.8, 6698.7];
    assert!(hz.len() == 6 && hz.iter().zip(right).all(|(a, b)| (a / b - 1.0).abs() < 0.01), "{hz:?}");
}

/// Where a weld holds went by points laid over the whole of the larger part, by a depth that let a hinge pass for a joint, and by
/// what was welded and not by what only touched. An audit found parts that passed with a fiftieth of what they take.
#[test]
fn a_weld_holds_no_more_for_what_it_is_on() {
    let safe = |src: &str| check(&built(src), "weld_safety").detail.clone();
    let is = |src: &str| -> f64 { let d = safe(src); d.split("weld_safety is ").nth(1).and_then(|t| t.split(' ').next()?.parse().ok()).unwrap_or_else(|| panic!("{d}")) };
    // A strap welded across its end, on a short block and on a long one.
    let strap = |long: f64| format!("part base material S355 {{ p = box({long}, 100, h: 20) at {{x: 0, y: 0, z: -20}} }}\npart strap material S355 {{ s = box(200, 30, h: 6) at {{x: 0, y: 0, z: 0}} }}\nweld strap to base fillet 5 mm on strap.s.side(+x)\nfixed base.p.bottom\nload 200 N on strap.s.top toward +z within x -100..-80\ncheck weld_safety(strap) >= 1\n");
    let (short, long) = (is(&strap(240.0)), is(&strap(2400.0)));
    assert!((long / short - 1.0).abs() < 0.25, "{short} on a short block, {long} on a long one");
    // A thin cover over an opening it laps by little: its edge turns on its bead. (By hand 1.3 to 2.)
    let cover = |hole: f64| format!("part base material S355 {{ p = box(110, 110, h: 20) at {{x: 0, y: 0, z: -20}}\n  o = cut box({hole}, {hole}, h: 30) at {{x: 0, y: 0, z: -25}} }}\npart cover material S355 {{ s = box(80, 80, h: 5) }}\nweld cover to base fillet 5 mm\nfixed base.p.bottom\nload 8000 N on cover.s.top toward +z within x -27..27, y -27..27\ncheck weld_safety(cover) >= 1\n");
    for hole in [54.0, 60.2] {
        assert!((1.3..2.2).contains(&is(&cover(hole))), "{}", safe(&cover(hole)));
    }
    // A plate across a flange with only its web behind it, one with ribs under all of it, and a flange that lies on something.
    let flange = |more: &str, held: &str| format!("part beam material S355 {{\n  low = box(300, 200, h: 10) at {{x: 0, y: 0, z: -190}}\n  web = add box(300, 6, h: 170) at {{x: 0, y: 0, z: -180}}\n{more}  top = add box(300, 200, h: 10) at {{x: 0, y: 0, z: -10}}\n}}\npart lug material S355 {{ p = box(10, 180, h: 100) }}\nweld lug to beam fillet 5 mm\nfixed beam.{held}.bottom\nload 250000 N on lug.p.top toward +z\ncheck weld_safety(lug) >= 1\n");
    let bare = flange("", "low");
    assert!((0.6..0.8).contains(&is(&bare)) && safe(&bare).contains("stiffeners behind"), "{}", safe(&bare));
    assert!((is(&flange("  ribs = add box(10, 200, h: 170) at {x: 0, y: 0, z: -180}\n", "low")) - 1.59).abs() < 0.05);
    assert!((is(&flange("", "top")) - 1.59).abs() < 0.05);
    // A load in a case that holds nothing is not left out.
    let cases = "part base material S355 { p = box(120, 80, h: 20) at {x: 0, y: 0, z: -20} }\npart lug material S355 { p = box(60, 10, h: 60) }\nweld lug to base fillet 5 mm\nloadcase down { fixed base.p.bottom\n  load 1000 N on lug.p.top toward -z }\nloadcase side { load 20000 N on lug.p.top toward +y }\ncheck weld_safety(lug) >= 1.5\ncheck assembly_safety(lug) >= 1\n";
    let m = built(cases);
    for name in ["weld_safety", "assembly_safety"] {
        assert!(check(&m, name).pass != Some(true) && check(&m, name).detail.contains("case side loads `lug` and nothing is held"), "{}", check(&m, name).detail);
    }
    // Nobody fills all that lies under a flat strap.
    let flat = "part base material S355 { p = box(240, 100, h: 20) at {x: 0, y: 0, z: -20} }\npart strap material S355 { s = box(200, 30, h: 6) at {x: 0, y: 0, z: 0} }\nweld strap to base butt\n";
    let m = evaluate(flat);
    assert!(m.diags.iter().any(|d| d.code == "E0645" && d.message.contains("nobody gets to the middle")));
}

/// Two of a frame that touch and are each welded to something else are not one piece where they touch.
#[test]
fn what_only_touches_does_not_ring_as_one() {
    let rings = |src: &str| -> f64 { let m = built(src); let d = check(&m, "natural_frequency").detail.clone(); d.split("natural_frequency is ").nth(1).and_then(|t| t.split(' ').next()?.parse().ok()).unwrap_or_else(|| panic!("{d}")) };
    let frame = |gap: f64| format!("part base material S355 {{ p = box(260, 60, h: 30) at {{x: 0, y: 0, z: -60}} }}\npart one material S355 {{ p = box(30, 40, h: 30) at {{x: -100, y: 0, z: -30}} }}\npart two material S355 {{ p = box(30, 40, h: {}) at {{x: 100, y: 0, z: -30}} }}\npart strip material S355 {{ s = box(230, 25, h: 6) }}\nweld one to base fillet 6 mm\nweld two to base fillet 6 mm\nweld strip to one fillet 5 mm\nfixed base.p.bottom\ncheck natural_frequency(strip) >= 10 Hz\n", 30.0 - gap);
    let (touching, apart) = (rings(&frame(0.0)), rings(&frame(1.0)));
    assert!((touching / apart - 1.0).abs() < 0.05, "{touching} Hz touching, {apart} Hz apart");
    // A rib with a bead on one side only hinges on it, just as thick as two legs or a little more.
    let rib = |thick: f64| format!("part base material S355 {{ p = box(200, 80, h: 20) at {{x: 0, y: 0, z: -20}} }}\npart up material S355 {{ r = box(60, {thick}, h: 80) }}\nweld up to base fillet 5 mm on up.r.side(+y)\nfixed base.p.bottom\ncheck natural_frequency(up) >= 10 Hz\n");
    let (a, b) = (rings(&rib(10.0)), rings(&rib(11.0)));
    assert!((a / b - 1.0).abs() < 0.15, "{a} Hz 10 thick, {b} Hz 11 thick");
}

/// A cap that only lies on a post, in the load case where something else is pushed: how its nothing is spread over what it lies
/// on was looked for a hundred seconds and never found, so the post had no answer.
#[test]
fn what_only_lies_there_does_not_keep_the_rest_from_an_answer() {
    let of = |more: &str| format!("part post material S235 {{ base = box(40, 40, h: 6)\n  post = add box(10, 10, h: 40) on base.top }}\npart cap material S235 {{ lid = box(14, 14, h: 4) at {{x: 0, y: 0, z: 46}} }}\nfixed post.base.bottom\nloadcase sit {{ load 200 N on cap.lid.top toward -z }}\nloadcase knock {{ load 200 N on post.post.side(+x) toward -x }}\n{more}");
    let m = built(&of("check assembly_safety(post, case: knock) >= 1.1\n"));
    let alone = built(&of("check safety_factor(post, case: knock) >= 1.1\n"));
    let c = check(&m, "assembly_safety");
    assert!(c.pass == Some(true) && c.detail.contains("`cap` lies there with nothing on it") && c.detail.contains("solved by itself"), "{}", c.detail);
    near(value(c), value(check(&alone, "safety_factor")), 0.12, "the post by itself");
    // With its load on it, it is in.
    let m = built(&of("check assembly_safety(post, case: sit) >= 1.1\n"));
    assert!(check(&m, "assembly_safety").detail.contains("2 parts solved together"), "{}", check(&m, "assembly_safety").detail);
}

/// What an answer says it is, or why there is none.
fn told(src: &str, name: &str) -> (Option<f64>, String) {
    let m = built(src);
    let d = check(&m, name).detail.clone();
    (d.split(&format!("{name} is ")).nth(1).and_then(|t| t.split(' ').next()?.parse().ok()), d)
}

/// A load on 40 mm of a rail is held by the weld near it, not by all of a metre of it.
#[test]
fn a_long_weld_holds_a_load_where_it_is() {
    let rail = |long: f64, x: f64, n: f64| told(&format!("part base material S355 {{ p = box({}, 60, h: 30) at {{x: 0, y: 0, z: -30}} }}\npart rail material S355 {{ r = box({long}, 6, h: 30) }}\nweld rail to base fillet 3 mm\nfixed base.p.bottom\nload {n} N on rail.r.top toward +z within x -{x}..{x}\ncheck weld_safety(rail) >= 1\n", long + 40.0), "weld_safety").0.unwrap();
    let (short, long) = (rail(100.0, 20.0, 80000.0), rail(1000.0, 20.0, 80000.0));
    assert!((long / short - 1.0).abs() < 0.2, "{short} on 100 mm, {long} on a metre");
    // Pulled over all of its length it holds as it did: `sqrt(2) F / (2 a L)`.
    let whole = rail(1000.0, 500.0, 400000.0);
    let hand = 470.0 / 0.9 / 1.25 / (2f64.sqrt() * 400000.0 / (2012.0 * 3.0 / 2f64.sqrt()));
    near(whole, hand, 0.06, "all of it pulled");
    // Two flanges with a bead along the outside of each keep each other from being bent open, stretch by stretch as well.
    // (Dawe and Kulak 1972, A-5: it broke at 105 kN, 1.8 times what is told without the code's 1.25.)
    let v = told("part wall material S355 { p = box(x: 19.1, y: 347, z: 299.1) at {x: -9.55, y: 0, z: -149.55} }\npart arm material S355 {\n  f1 = box(x: 406.4, y: 10.9, z: 199.1) at {x: 203.2, y: 118.05, z: -99.55}\n  f2 = add box(x: 406.4, y: 10.9, z: 199.1) at {x: 203.2, y: -118.05, z: -99.55}\n  web = add box(x: 381.0, y: 236.1, z: 9) at {x: 215.9, y: 0, z: -4.5}\n  end = add box(x: 12.7, y: 247, z: 199.1) at {x: 412.25, y: 0, z: -99.55}\n}\nweld arm to wall fillet 7.6 mm on arm.f1.side(+y), arm.f2.side(-y)\nfixed wall.p.side(-x)\nload 105000 N on arm.end.side(+x) toward +z\ncheck weld_safety(arm) >= 1\n", "weld_safety").0.unwrap();
    near(v, 0.452, 0.05, "a bracket of two flanges");
}

/// A frame welded by one of its feet is not held by the other, which only stands there, or a hair above.
#[test]
#[ignore = "nightly: 3 minutes of solving"]
fn a_foot_without_a_bead_is_not_welded() {
    let feet = |gap: f64, what: &str, limit: &str| told(&format!("part base material S355 {{ p = box(300, 60, h: 30) at {{x: 0, y: 0, z: -30}} }}\npart arm material S355 {{\n  one = box(8, 40, h: 20) at {{x: -100, y: 0, z: 0}}\n  two = add box(8, 40, h: {}) at {{x: 100, y: 0, z: {gap}}}\n  top = add box(208, 40, h: 8) at {{x: 0, y: 0, z: 20}}\n}}\nweld arm to base fillet 5 mm on arm.one.side(+x), arm.one.side(-x)\nfixed base.p.bottom\nload 500 N on arm.two.side(+x) toward +z\ncheck {what}(arm) {limit}\n", 20.0 - gap), what).0.unwrap();
    let apart = feet(1.0, "assembly_stress", "<= 355 MPa");
    for gap in [0.0, 0.3] {
        near(feet(gap, "assembly_stress", "<= 355 MPa"), apart, 0.1, "stress");
    }
    near(feet(0.0, "natural_frequency", ">= 10 Hz"), feet(1.0, "natural_frequency", ">= 10 Hz"), 0.1, "how it rings");
}

/// A rod through a deep hole, welded at one end of it, is free down the hole: its neck in there carries all of the pull.
#[test]
#[ignore = "nightly: 2 minutes of solving"]
fn a_rod_is_held_where_its_weld_is() {
    let rod = |neck: f64| told(&format!("part base material S355 {{ p = box(60, 60, h: 60) at {{x: 0, y: 0, z: 0}}\n  h = cut cylinder(d: 20, h: 80) at {{x: 0, y: 0, z: -10}} }}\npart rod material S355 {{ a = cylinder(d: 20, h: 30) at {{x: 0, y: 0, z: -10}}\n  neck = add cylinder(d: {neck}, h: 20) at {{x: 0, y: 0, z: 20}}\n  b = add cylinder(d: 20, h: 60) at {{x: 0, y: 0, z: 40}} }}\nweld rod to base fillet 6 mm on base.p.bottom\nfixed base.p.side(+x)\nload 50000 N on rod.b.top toward +z\ncheck assembly_safety(rod) >= 1\n"), "assembly_safety").0.unwrap();
    // 50 kN over 78.5 mm2: 637 MPa, and a little more where it gets narrow.
    let thin = rod(10.0);
    assert!(thin > 0.45 && thin < 0.57, "{thin}");
    // As thick all through, its bead gives first: `sqrt(2) F / (a L)`.
    let v = rod(20.0);
    assert!(v > 1.4 && v < 1.75, "{v}");
}

/// Each bead by its own legs, each place by what lies there, and what the codes say of the corner and what is behind it.
#[test]
fn beads_are_judged_each_by_itself() {
    let safe = |src: &str| told(src, "weld_safety").0.unwrap_or_else(|| panic!("{}", told(src, "weld_safety").1));
    // A larger bead on the far side does nothing for the small one.
    let strip = |far: f64| safe(&format!("part base material S355 {{ p = box(200, 80, h: 20) at {{x: 0, y: 0, z: -20}} }}\npart strip material S355 {{ s = box(160, 44, h: 12) }}\nweld strip to base fillet {far} mm on strip.s.side(+y)\nweld strip to base fillet 3 mm on strip.s.side(-y)\nfixed base.p.bottom\nload 40000 N on strip.s.top toward +z within y -22..-14\ncheck weld_safety(strip) >= 1\n"));
    near(strip(12.0), strip(8.0), 0.05, "the small bead");
    // More of a bead does not make it weaker.
    let rib = |more: &str| safe(&format!("part base material S355 {{ p = box(200, 80, h: 20) at {{x: 0, y: 0, z: -20}} }}\npart rib material S355 {{ r = box(100, 5, h: 60) }}\nweld rib to base fillet 5 mm on rib.r.side(+y){more}\nfixed base.p.bottom\nload 300 N on rib.r.top toward +y\ncheck weld_safety(rib) >= 1\n"));
    let line = rib("");
    assert!(rib(", rib.r.side(+x)") > 0.98 * line && rib(", rib.r.side(+x), rib.r.side(-x)") > 0.98 * line);
    // A plate that leans by 15 degrees has its bead on both sides (EN 1993-1-8, 4.3.2.1).
    let lean = |by: f64| safe(&format!("part base material S355 {{ p = box(160, 120, h: 20) at {{x: 0, y: 0, z: -20}} }}\npart up material S355 {{ s = box(80, 10, h: 90) at {{x: 0, y: 0, z: -10}} tilt {by} toward +y\n  c = cut box(200, 200, h: 40) at {{x: 0, y: 0, z: -40}} }}\nweld up to base fillet 6 mm\nfixed base.p.bottom\nload 20000 N on up.s.top toward {{x: 0, y: {}, z: {}}}\ncheck weld_safety(up) >= 1\n", by.to_radians().sin(), by.to_radians().cos()));
    assert!(lean(15.0) > 7.0 && lean(15.0) < 12.0, "{}", lean(15.0));
    // The web under a flange is behind it as well when the two are welded and not one part.
    let low = "  low = box(400, 150, h: 8) at {x: 0, y: 0, z: -166}\n  web = add box(400, 6, h: 150) at {x: 0, y: 0, z: -158}\n";
    let rest = |on: &str| format!("part lug material S355 {{ p = box(10, 140, h: 100) }}\nweld lug to {on} fillet 5 mm\nfixed beam.low.bottom\nload 115000 N on lug.p.top toward +z\ncheck weld_safety(lug) >= 1\n");
    let one = safe(&format!("part beam material S355 {{\n{low}  top = add box(400, 150, h: 8) at {{x: 0, y: 0, z: -8}}\n}}\n{}", rest("beam")));
    let two = safe(&format!("part beam material S355 {{\n{low}}}\npart flange material S355 {{ top = box(400, 150, h: 8) at {{x: 0, y: 0, z: -8}} }}\nweld flange to beam fillet 5 mm\n{}", rest("flange")));
    near(two, one, 0.05, "a flange welded on");
    // And the walls of a box that is a little wider than the plate on it.
    let v = safe("part tube material S355 { o = box(400, 100, h: 100) at {x: 0, y: 0, z: -100}\n  i = cut box(420, 90, h: 90) at {x: 0, y: 0, z: -95} }\npart lug material S355 { p = box(10, 90, h: 80) }\nweld lug to tube fillet 5 mm\nfixed tube.o.bottom\nload 60000 N on lug.p.top toward +z\ncheck weld_safety(lug) >= 1\n");
    // (EN 1993-1-8, table 7.13: 22.5 mm of the 90, on both sides: 0.785.)
    assert!(v > 0.72 && v < 0.82, "{v}");
    // A flat foot is not filled all under it because an upright of the same part would be.
    let m = evaluate("part base material S355 { p = box(300, 200, h: 30) at {x: 0, y: 0, z: -30} }\npart brk material S355 {\n  up = box(10, 150, h: 60) at {x: -60, y: 0, z: 0}\n  foot = add box(60, 60, h: 5) at {x: 60, y: 0, z: 0}\n  link = add box(180, 10, h: 10) at {x: 0, y: 0, z: 5}\n}\nweld brk to base butt\n");
    assert!(m.diags.iter().any(|d| d.code == "E0645" && d.message.contains("nobody gets to the middle")));
}

/// A gusset on the edge of a plate halves what that takes over and over; the same on the middle of a plate does not (EN 1993-1-9,
/// table 8.4: 40 and 80 MPa at two million).
#[test]
fn a_gusset_on_an_edge_tires_its_plate_sooner() {
    let of = |plate: &str| told(&format!("part bar material S355 {{ p = {plate} }}\npart gus material S355 {{ g = box(45, 8, h: 40) }}\nweld gus to bar fillet 5 mm\nfixed bar.p.side(-x)\nload 72000 N on bar.p.side(+x) toward +x\ncheck weld_fatigue(gus, cycles: 2000000) >= 1\n"), "weld_fatigue").0.unwrap();
    let (edge, middle) = (of("box(300, 20, h: 60) at {x: 0, y: 0, z: -60}"), of("box(300, 100, h: 12) at {x: 0, y: 0, z: -12}"));
    assert!(edge > 0.45 && edge < 0.6, "{edge}");
    assert!(middle > 0.8 && middle < 1.05, "{middle}");
}

/// A load in a case that does not hold the part asked of is said, whatever is asked, and its own weight is a load.
#[test]
fn a_case_that_holds_nothing_is_not_left_out() {
    let plain = "part base material S355 { p = box(80, 60, h: 20) at {x: 0, y: 0, z: -20} }\npart arm material S355 { a = box(40, 8, h: 80) }\n";
    let other = "loadcase small { fixed arm.a.bottom\n  load 5 N on arm.a.top toward +y }\nloadcase big { fixed base.p.bottom\n  load 5000 N on arm.a.top toward +y }\n";
    for (name, ask) in [("heat_safety", "heat_safety(arm, at: 60 degC) >= 1"), ("natural_frequency", "natural_frequency(arm) >= 50 Hz"), ("safety_factor", "safety_factor(arm) >= 1")] {
        let d = told(&format!("{plain}{other}check {ask}\n"), name).1;
        assert!(d.contains("case big loads `arm` too"), "{name}: {d}");
    }
    let welded = "weld arm to base fillet 5 mm\nloadcase small { fixed base.p.bottom\n  load 5 N on arm.a.top toward +y }\nloadcase big { load 5000 N on arm.a.top toward +y }\n";
    let d = told(&format!("{plain}{welded}check shake_safety(arm, at: 600 rpm) >= 1\n"), "shake_safety").1;
    assert!(d.contains("case big loads `arm` and nothing is held"), "{d}");
    let own = "loadcase own { gravity toward +y }\nloadcase tip { fixed arm.a.bottom\n  load 10 N on arm.a.top toward +y }\n";
    let d = told(&format!("{plain}{own}check safety_factor(arm) >= 1\n"), "safety_factor").1;
    assert!(d.contains("case own loads `arm` and nothing is held"), "{d}");
}

/// Aluminium in the heat holds less than cold, and past what is known of it there is no answer. A case that says nothing of how
/// warm it is goes by the warmest that do, whichever is written first.
#[test]
fn hot_metal_holds_less() {
    let arm = "part arm material al6061 { a = box(20, 8, h: 100) }\nfixed arm.a.bottom\n";
    let at = |t: f64| told(&format!("{arm}load 350 N on arm.a.top toward +y\ncheck heat_safety(arm, at: {t} degC) >= 1\n"), "heat_safety");
    assert!(at(150.0).0.unwrap() < 0.85 * at(20.0).0.unwrap());
    assert!(at(150.0).1.contains("it still takes 207 MPa"), "{}", at(150.0).1);
    assert!(at(250.0).0.is_none() && at(250.0).1.contains("not proven"), "{}", at(250.0).1);
    let order = |first: &str, second: &str| told(&format!("{arm}load 50 N on arm.a.top toward +y\n{first}{second}loadcase heavy {{ load 1500 N on arm.a.top toward +y }}\ncheck heat_safety(arm) >= 1\n"), "heat_safety").1;
    let (cool, warm) = ("loadcase cool { ambient 20 degC }\n", "loadcase warm { ambient 100 degC }\n");
    for d in [order(cool, warm), order(warm, cool)] {
        assert!(d.contains("in case heavy") && d.contains("100 °C room"), "{d}");
    }
}

/// Two plates lapped over a third and pulled till a weld broke (University of Alberta: Ng and others 2002, T20; Deng and others 2003,
/// L1 and F1): welded across the pull, along it, and at 45 degrees. By the hand formula they held 1.6, 1.7 and 2.2 times what the
/// code has without its 1.25. (They held 10, 3.3 and 18 times what was told: the plates lean on each other behind the bead, and
/// the bead was asked to hold that as well.)
#[test]
fn a_lapped_plate_holds_as_it_was_measured() {
    for (what, hand, src) in [
        ("across", 1.63, "part main material S355 { p = box(180, 76, h: 25.4) at {x: 91.5, y: 0, z: -12.7} }\npart up material S355 { s = box(76, 76, h: 15.9) at {x: 38, y: 0, z: 12.7} }\npart low material S355 { s = box(76, 76, h: 15.9) at {x: 38, y: 0, z: -28.6} }\nweld up to main fillet 13.45 mm on up.s.side(+x)\nweld low to main fillet 13.45 mm on low.s.side(+x)\nfixed up.s.side(-x), low.s.side(-x)\nload 870000 N on main.p.side(+x) toward +x\ncheck weld_safety(main) >= 1\n"),
        ("along", 1.65, "part main material S355 { p = box(200, 95.3, h: 31.8) at {x: 100, y: 0, z: -15.9} }\npart up material S355 { s = box(89.4, 50.8, h: 31.8) at {x: 4.699999999999999, y: 0, z: 15.9} }\npart low material S355 { s = box(89.4, 50.8, h: 31.8) at {x: 4.699999999999999, y: 0, z: -47.7} }\nweld up to main fillet 10.74 mm on up.s.side(+y), up.s.side(-y)\nweld low to main fillet 10.74 mm on low.s.side(+y), low.s.side(-y)\nfixed up.s.side(-x), low.s.side(-x)\nload 744000 N on main.p.side(+x) toward +x\ncheck weld_safety(main) >= 1\n"),
        ("slanted", 2.23, "part main material S355 { p = box(200, 51.407, h: 50.8) at {x: 101.6, y: 0, z: -25.4} }\npart up material S355 { s = polygon([0, -25.703], [70, -25.703], [121.407, 25.703], [0, 25.703], h: 25.4) at {x: 0, y: 0, z: 25.4} }\npart low material S355 { s = polygon([0, -25.703], [70, -25.703], [121.407, 25.703], [0, 25.703], h: 25.4) at {x: 0, y: 0, z: -50.8} }\nweld up to main fillet 10.08 mm on up.s.side(2)\nweld low to main fillet 10.08 mm on low.s.side(2)\nfixed up.s.side(-x), low.s.side(-x)\nload 765000 N on main.p.side(+x) toward +x\ncheck weld_safety(main) >= 1\n"),
    ] {
        let held = 1.0 / (1.25 * told(src, "weld_safety").0.unwrap());
        assert!(held > hand && held < 1.8 * hand, "{what}: held {held} times what is told, {hand} by the hand formula");
    }
}

/// A bar pulled off its weld over a short stretch: it bends, and the weld tears from there outwards. No more can hold than the bar
/// as a beam with three plastic hinges brings to it, `4 sqrt(M w) + w s`, and no less than what is within its own height of the load.
#[test]
fn a_low_bar_is_held_by_the_weld_near_its_load() {
    for (most, src) in [(1.03, "part base material S355 { p = box(560, 100, h: 40) at {x: 0, y: 0, z: -40} }\npart bar material S355 { r = box(500, 30, h: 15) }\nweld bar to base fillet 8 mm\nfixed base.p.bottom\nload 270000 N on bar.r.top toward +z within x -15..15\ncheck weld_safety(bar) >= 1\ncheck assembly_safety(bar) >= 1\n"), (1.01, "part base material S355 { p = box(260, 60, h: 30) at {x: 0, y: 0, z: -30} }\npart rail material S355 { r = box(200, 12, h: 12) }\nweld rail to base fillet 3 mm\nfixed base.p.bottom\nload 80000 N on rail.r.top toward +z within x -10..10\ncheck weld_safety(rail) >= 1\ncheck assembly_safety(rail) >= 1\n"), (1.19, "part base material S355 { p = box(460, 60, h: 30) at {x: 0, y: 0, z: -30} }\npart rail material S355 { r = box(400, 12, h: 12) }\nweld rail to base fillet 5 mm\nfixed base.p.bottom\nload 120000 N on rail.r.top toward +z within x -17..17\ncheck weld_safety(rail) >= 1\ncheck assembly_safety(rail) >= 1\n")] {
        let s = told(src, "weld_safety").0.unwrap();
        assert!(s < most && s > 0.55 * most, "{s}, {most} at most");
    }
}

/// What is on a part that only lies on another pushes on that too: asked of the one alone, it is said and not left out.
#[test]
fn a_load_that_comes_through_another_part_is_not_left_out() {
    let arm = "part arm material S355 { a = box(120, 30, h: 10) at {x: 60, y: 0, z: -5} }\npart cap material S355 { c = box(30, 30, h: 10) at {x: 105, y: 0, z: 5} }\n";
    let own = "fixed arm.a.side(-x)\nload 20 N on arm.a.top toward -z within x 80..90\n";
    let asked = "check safety_factor(arm) >= 1\ncheck stress(arm) <= 355 MPa\ncheck shake_safety(arm, at: 600 rpm) >= 1\ncheck heat_safety(arm, at: 60 degC) >= 1\n";
    for loads in [format!("{own}load 6000 N on cap.c.top toward -z\n"), format!("loadcase small {{ {own} }}\nloadcase big {{ fixed arm.a.side(-x)\nload 6000 N on cap.c.top toward -z }}\n")] {
        let m = built(&format!("{arm}{loads}{asked}"));
        for n in ["safety_factor(arm)", "stress(arm)", "shake_safety(arm", "heat_safety(arm"] {
            let c = check(&m, n);
            assert!(c.pass.is_none() && c.detail.contains("through `cap`"), "{n}: {}", c.detail);
        }
        let note = m.notes.iter().find(|n| n.text.contains("structural: `arm`") && n.text.contains("WITHOUT"));
        // (In a case of its own the note of the other is right as it is.)
        assert!(loads.contains("loadcase") || note.is_some_and(|n| n.text.contains("6000 N on `cap`")), "{:?}", m.notes.iter().map(|n| &n.text).collect::<Vec<_>>());
    }
    // (Nor is one that only lies against something, one held far off and loaded over the arm, or a small one a long way out.)
    let big = "part arm material S355 { a = box(600, 30, h: 20) at {x: 300, y: 0, z: -10} }\npart cap material S355 { c = box(30, 30, h: 10) at {x: 585, y: 0, z: 10} }\nfixed arm.a.side(-x)\nload 60000 N on arm.a.top toward -z within x 2..12\nload 1100 N on cap.c.top toward -z\n";
    let beam = arm.replace("part cap material S355 { c = box(30, 30, h: 10) at {x: 105", "part cap material S355 { c = box(400, 30, h: 20) at {x: 290");
    for src in [format!("{arm}{own}rests cap.c.side(+x)\nload 6000 N on cap.c.top toward -z\n"), format!("{beam}{own}fixed cap.c.side(+x)\nload 6000 N on cap.c.top toward -z within x 100..130\n"), big.to_string()] {
        let m = built(&format!("{src}check safety_factor(arm) >= 1\n"));
        let c = check(&m, "safety_factor(arm)");
        assert!(c.pass.is_none() && c.detail.contains("through `cap`"), "{}", c.detail);
    }
    // (Nor is one pushed off what it lies on, unless it is welded to it.)
    let up = format!("{beam}{own}fixed cap.c.side(+x)\nload 6000 N on cap.c.top toward +z within x 100..130\n");
    for (more, told) in [("", false), ("weld cap to arm fillet 4 mm\n", true)] {
        let m = built(&format!("{up}{more}check safety_factor(arm) >= 1\n"));
        assert_eq!(check(&m, "safety_factor(arm)").detail.contains("through `cap`"), told, "{more}: {}", check(&m, "safety_factor(arm)").detail);
    }
    // (By where they touch, not by where the load is; and one pushed sideways, or twisted, that tips onto what is under it.)
    let long = "part arm material S355 { b = box(200, 20, h: 10) at {x: 100, y: 0, z: 0}\n  u = add box(10, 20, h: 200) at {x: 195, y: 0, z: 0} }\nfixed arm.b.side(-x)\nload 5 N on cap.c.side(+y) toward -y\nfixed cap.c.side(+x)\ncheck safety_factor(cap) >= 1\n";
    let (over, under) = ("part cap material S355 { c = box(60, 8, h: 8) at {x: 160, y: 0, z: 10} }\n", "part cap material S355 { c = box(60, 8, h: 8) at {x: 160, y: 0, z: -8} }\n");
    for (lies, load) in [(over, "load 4000 N on arm.u.top toward +z"), (under, "load 300 N on arm.u.side(+x) toward +x within z 190..200"), (under, "torque 60 N*m on arm.b.side(+x) around +y")] {
        let m = built(&format!("{lies}{long}{load}\n"));
        assert!(check(&m, "safety_factor(cap)").detail.contains("through `arm`"), "{load}: {}", check(&m, "safety_factor(cap)").detail);
    }
    let high = "part arm material S355 { b = box(200, 20, h: 10) at {x: 100, y: 0, z: 0}\n  u = add box(10, 20, h: 200) at {x: 100, y: 0, z: 0} }\npart cap material S355 { c = box(60, 8, h: 8) at {x: 210, y: 0, z: 10} }\nfixed arm.b.side(-x)\nfixed cap.c.side(+x)\nload 4000 N on arm.u.top toward +z\nload 5 N on cap.c.top toward +z\ncheck safety_factor(cap) >= 1\n";
    assert!(check(&built(high), "safety_factor(cap)").detail.contains("through `arm`"), "from high up");
    // (One with nothing on it, and one that is held itself, change nothing. Nor does one that is not near.)
    for more in ["", "fixed cap.c.top\nload 10 N on cap.c.side(+x) toward -x\n", "part far material S355 { f = box(30, 30, h: 10) at {x: 105, y: 0, z: 40} }\nload 6000 N on far.f.top toward -z\n"] {
        let c = built(&format!("{arm}{own}{more}check safety_factor(arm) >= 1\n"));
        assert_eq!(check(&c, "safety_factor(arm)").pass, Some(true), "{}", check(&c, "safety_factor(arm)").detail);
    }
}

/// Glue between two parts that are welded too counts for nothing: it held a cover up all over, and was never judged.
#[test]
#[ignore = "nightly: 3 minutes of solving"]
fn glue_beside_a_weld_is_not_counted() {
    let with = "part base material S355 { p = box(200, 200, h: 20) at {x: 0, y: 0, z: -20}\n  h = cut cylinder(d: 20, h: 40) at {x: 0, y: 0, z: -30} }\npart cover material S355 { s = box(120, 120, h: 4) }\nweld cover to base fillet 4 mm\nglue cover to base 0.1 MPa\nfixed base.p.bottom\nload 7000 N on cover.s.bottom toward +z within x -9..9, y -9..9\ncheck weld_safety(cover) >= 1\ncheck assembly_safety(cover) >= 1\n";
    let (a, b) = (told(with, "assembly_safety").0.unwrap(), told(&with.replace("glue cover to base 0.1 MPa\n", ""), "assembly_safety").0.unwrap());
    assert!((a / b - 1.0).abs() < 1e-6 && a < 0.75, "{a} with, {b} without");
}

/// A bar held at both ends is pulled as it shrinks: a load that says nothing of heat is tried in the coldest room too.
#[test]
fn the_coldest_room_counts_too() {
    let s = told("part bar material al6061 { b = box(100, 20, h: 10) }\nfixed bar.b.side(-x)\nfixed bar.b.side(+x)\nload 10 N on bar.b.top toward -z\nloadcase frost { ambient -40 degC }\nloadcase summer { ambient 40 degC }\nloadcase heavy { load 4500 N on bar.b.top toward -z within x -10..10 }\ncheck heat_safety(bar) >= 1\ncheck heat_safety(bar, case: heavy) >= 1\n", "heat_safety").0.unwrap();
    assert!((s - 0.748).abs() < 0.02, "{s}");
}

/// What shakes it is put on the mesh it rings on, whatever stretch of a face it is on.
#[test]
fn a_welded_arm_shaken_on_a_stretch_is_answered() {
    let at = |within: &str| told(&format!("part wall material S355 {{ p = box(20, 100, h: 100) at {{x: -10, y: 0, z: -50}} }}\npart arm material S355 {{ a = box(120, 30, h: 10) at {{x: 60, y: 0, z: -5}} }}\nweld arm to wall fillet 5 mm\nfixed wall.p.side(-x)\nload 20 N on arm.a.top toward -z{within}\ncheck shake_safety(arm, at: 600 rpm) >= 1\n"), "shake_safety").0.unwrap();
    // (At 85 mm, and at 60 on average.)
    let (far, all) = (at(" within x 80..90"), at(""));
    assert!((all / far - 85.0 / 60.0).abs() < 0.2, "{far} {all}");
}

/// Thick pieces pulled straight up off beads down their sides: how far those are bent open, by a plane model with the fillet drawn
/// and its root open (the pads), and one of a square tube, whose walls have only air between them.
#[test]
fn a_pad_pulled_straight_up_hardly_bends_its_beads() {
    let pad = |w: f64, h: f64| told(&format!("part base material S355 {{ p = box(80, 70, h: 20) at {{x: 0, y: 0, z: -20}} }}\npart pad material S355 {{ s = box({w}, 30, h: {h}) }}\nweld pad to base fillet 6 mm on pad.s.side(+x), pad.s.side(-x)\nfixed base.p.bottom\nload 12000 N on pad.s.side(+y), pad.s.side(-y) toward +z\ncheck weld_safety(pad) >= 1\n"), "weld_safety").0.unwrap();
    for (w, h, by_plane) in [(26.0, 12.0, 3.37), (40.0, 12.0, 2.68)] {
        near(pad(w, h), by_plane, 0.2, "a pad");
    }
    let tube = "part wall material S355 { p = box(x: 10, y: 40, z: 300) at {x: -5, y: 0, z: -150} }\npart arm material S355 { p = box(x: 200, y: 40, z: 40) at {x: 100, y: 0, z: -20}\n h = cut box(x: 220, y: 34, z: 34) at {x: 100, y: 0, z: -17} }\nweld arm to wall fillet 3 mm\nfixed wall.p.side(-x)\nload 500 N on arm.p.side(+x) toward -z\ncheck weld_safety(arm) >= 1\n";
    let s = told(tube, "weld_safety").0.unwrap();
    assert!(s < 3.3, "{s}: by its two beads alone 3.3");
}

/// A tube cut to sit on a round one: its bead goes along the seam between the two, 128 mm here, not round the one it sits on.
#[test]
fn a_coped_tube_is_welded_along_its_seam() {
    let up = "part chord material S355 { o = cylinder(d: 80, h: 200) at {x: -100, y: 0, z: 0} along +x\n  i = cut cylinder(d: 68, h: 220) at {x: -110, y: 0, z: 0} along +x }\npart brace material S355 { o = cylinder(d: 40, h: 90) at {x: 0, y: 0, z: 10}\n  i = cut cylinder(d: 32, h: 120) at {x: 0, y: 0, z: 0}\n  s = cut cylinder(d: 80, h: 200) at {x: -100, y: 0, z: 0} along +x }\nweld brace to chord fillet 4 mm\nfixed chord.o.bottom\nfixed chord.o.top\nload 10000 N on brace.o.top toward +z\ncheck weld_safety(brace) >= 1\n";
    let (s, said) = told(up, "weld_safety");
    assert!(said.contains("128 mm long"), "{said}");
    // (10 kN over that, with a throat of 2.83 mm, all as shear: 48 MPa. All of the length counts, by joints of round tubes that were
    // pulled until their welds broke: Tousignant and Packer. Where the corner narrows the bead counts for less, 13% here.)
    near(s.unwrap(), 418.0 / 47.8, 0.2, "pulled");
    let (t, _) = told("part brace material S355 { o = cylinder(d: 40, h: 90) at {x: 0, y: 0, z: 10}\n  i = cut cylinder(d: 32, h: 120) at {x: 0, y: 0, z: 0}\n  s = cut cylinder(d: 80, h: 200) at {x: -100, y: 0, z: 0} along +x }\npart chord material S355 { o = cylinder(d: 80, h: 200) at {x: -100, y: 0, z: 0} along +x\n  i = cut cylinder(d: 68, h: 220) at {x: -110, y: 0, z: 0} along +x }\nweld chord to brace fillet 4 mm\nfixed chord.o.bottom\nfixed chord.o.top\nload 10000 N on brace.o.top toward +z\ncheck weld_safety(brace) >= 1\n", "weld_safety");
    near(t.unwrap(), s.unwrap(), 1e-3, "the other way about");
}

/// A tightened screw beside a weld presses all the time: what comes and goes on the weld is the load alone.
#[test]
#[ignore = "nightly: 3 minutes of solving"]
fn a_tightened_screw_does_not_tire_the_weld_beside_it() {
    let strap = |hole: &str, screw: &str| told(&format!("part base material S355 {{ p = box(120, 80, h: 20) at {{x: 0, y: 0, z: -20}}\n  t = cut hole(M12 tap, depth: 18) on p.top at {{x: 0, y: 0}} }}\npart strap material S355 {{ s = box(80, 24, h: 8)\n{hole} }}\nweld strap to base fillet 4 mm on strap.s.side(+y), strap.s.side(-y)\n{screw}fixed base.p.bottom\nload 1000 N on strap.s.side(+x) toward +x\ncheck weld_fatigue(strap, cycles: 2000000) >= 1\n"), "weld_fatigue").0.unwrap();
    let hole = "  h = cut hole(M12 clearance) on s.top at {x: 0, y: 0} through";
    let (with, without) = (strap(hole, "hardware M12x25 hex x1 at strap.h\n"), strap(hole, ""));
    assert!(with > 0.8 * without && with < 1.5 * without, "{with} with the screw, {without} without");
}

/// EN 1993-1-9, table 8.5: a plate welded right through onto a block tires sooner the thicker that is. And which part a weld
/// names first says nothing about which of them stands.
#[test]
#[ignore = "nightly: 4 minutes of solving"]
fn a_tee_on_a_thick_block_tires_sooner() {
    let tee = |thick: f64, way: &str| told(&format!("part base material S355 {{ p = box(140, 60, h: {thick}) at {{x: 0, y: 0, z: -{thick}}} }}\npart post material S355 {{ s = box(12, 60, h: 80) }}\nweld {way} butt checked\nfixed base.p.bottom\nload 30000 N on post.s.top toward +z\ncheck weld_fatigue(post, cycles: 2000000) >= 1\n"), "weld_fatigue").0.unwrap();
    for (thick, class) in [(30.0, 71.0), (90.0, 63.0), (110.0, 56.0), (140.0, 56.0)] {
        near(tee(thick, "post to base"), class / 1.15 / (30000.0 / 720.0), 0.1, "a tee");
    }
    near(tee(110.0, "base to post"), tee(110.0, "post to base"), 1e-3, "named the other way about");
    let foot = |way: &str| told(&format!("part base material S355 {{ p = box(140, 60, h: 30) at {{x: 0, y: 0, z: -30}} }}\npart post material S355 {{ s = box(8, 60, h: 80) }}\nweld {way} fillet 8 mm\nfixed base.p.bottom\nload 500 N on post.s.top toward +x\ncheck weld_fatigue(post, cycles: 2000000) >= 1\n"), "weld_fatigue").0.unwrap();
    near(foot("base to post"), foot("post to base"), 0.01, "a fillet named the other way about");
}

/// A rod with a slot down each side has two round faces: the rim of its hole met both, and its weld was told twice as long.
#[test]
fn a_slotted_rod_has_one_weld_round_it() {
    let rod = |slots: &str| built(&format!("part base material S355 {{ p = box(60, 60, h: 12)\n  h = cut cylinder(d: 20, h: 40) at {{x: 0, y: 0, z: -10}} }}\npart rod material S355 {{ a = cylinder(d: 20, h: 60)\n{slots} }}\nweld rod to base fillet 5 mm on base.p.top\nfixed base.p.bottom\nload 30000 N on rod.a.top toward +z\ncheck weld_safety(rod) >= 1\n"));
    let (whole, slotted) = (rod(""), rod("  g1 = cut box(2, 4, h: 80) at {x: 0, y: 10, z: -5}\n  g2 = cut box(2, 4, h: 80) at {x: 0, y: -10, z: -5}\n"));
    near(slotted.welds[0].length, whole.welds[0].length, 0.1, "as long as round a whole one");
    let value = |m: &Model| check(m, "weld_safety").detail.split("weld_safety is ").nth(1).and_then(|t| t.split(' ').next()?.parse::<f64>().ok()).unwrap();
    near(value(&slotted), value(&whole), 0.15, "and as strong");
}

/// The floor of a tray bends between its two beads, however high its walls are (a plane model with the fillets drawn: 1.9 and 2.6
/// for floors of 4 and 6, and 4.6 for 10, some 15% under the model the rule is from).
#[test]
fn a_trays_floor_lets_its_beads_bend() {
    let of = |floor: f64| told(&format!("part base material S355 {{ p = box(120, 120, h: 20) at {{x: 0, y: 0, z: -20}} }}\npart tray material S355 {{ o = box(60, 100, h: 40)\n  i = cut box(44, 120, h: 60) at {{x: 0, y: 0, z: {floor}}} }}\nweld tray to base fillet 6 mm on tray.o.side(+x), tray.o.side(-x)\nfixed base.p.bottom\nload 20000 N on tray.o.top toward +z\ncheck weld_safety(tray) >= 1\n"), "weld_safety").0.unwrap();
    for (floor, plane) in [(4.0, 1.9), (6.0, 2.6), (10.0, 4.6)] {
        let s = of(floor);
        assert!(s > plane && s < 1.3 * plane, "{floor}: {s} for {plane}");
    }
}

/// A rod welded right through to a plate it goes through is sheared off that where it is pushed along itself.
#[test]
fn a_rod_butt_welded_in_its_hole_is_sheared() {
    let s = told("part plate material S355 { p = box(80, 80, h: 10)\n  h = cut hole(d: 20) on p.top through }\npart rod material S355 { r = cylinder(d: 20, h: 60) at {x: 0, y: 0, z: -10} }\nweld rod to plate butt\nfixed plate.p.side(+x), plate.p.side(-x), plate.p.side(+y), plate.p.side(-y)\nload 50000 N on rod.r.top toward -z\ncheck weld_safety(rod) >= 1\n", "weld_safety").0.unwrap();
    let by_hand = 355.0 / (3f64.sqrt() * 50_000.0 / (std::f64::consts::PI * 20.0 * 10.0));
    assert!((s / by_hand - 1.0).abs() < 0.03, "{s} for {by_hand}");
}

/// What a butt weld stands on tires beside it as beside a fillet, and one of thick plates sooner than one of thin.
#[test]
fn a_butt_weld_tires_what_it_stands_on_and_sooner_where_thick() {
    let edge = told("part plate material S355 { p = box(300, 10, h: 80) }\npart gus material S355 { g = box(100, 8, h: 50) at {x: 0, y: 0, z: 80} }\nweld gus to plate butt checked\nfixed plate.p.side(-x)\nload 60000 N on plate.p.side(+x) toward +x\ncheck weld_fatigue(gus, cycles: 2000000) >= 1\n", "weld_fatigue").0.unwrap();
    let by_hand = 40.0 / 1.15 / 75.0;
    assert!(edge < 1.05 * by_hand && edge > 0.75 * by_hand, "{edge} for {by_hand} on the edge of a pulled plate");
    let thick = told("part a material S355 { p = box(200, 100, h: 100) at {x: -100, y: 0, z: 0} }\npart b material S355 { p = box(200, 100, h: 100) at {x: 100, y: 0, z: 0} }\nweld a to b butt checked\nfixed a.p.side(-x)\nload 500000 N on b.p.side(+x) toward +x\ncheck weld_fatigue(b, cycles: 2000000) >= 1\n", "weld_fatigue").0.unwrap();
    assert!((thick / (71.0 / 1.15 / 50.0 * 0.25f64.powf(0.2)) - 1.0).abs() < 0.03, "{thick}");
}

/// A hole a good way past a lap is not beside its weld: a strap is as thick as it is high.
#[test]
fn a_hole_past_a_lap_is_not_beside_its_weld() {
    let of = |hole: &str| told(&format!("part base material S355 {{ p = box(80, 70, h: 20) at {{x: 0, y: 0, z: -20}} }}\npart strap material S355 {{ s = box(140, 40, h: 10) at {{x: 40, y: 0, z: 0}}\n{hole} }}\nweld strap to base fillet 6 mm\nfixed base.p.bottom\nload 10000 N on strap.s.side(+x) toward +x\ncheck weld_fatigue(strap, cycles: 2000000) >= 1\n"), "weld_fatigue").0.unwrap();
    let (with, without) = (of("  h = cut cylinder(d: 20, h: 30) at {x: 80, y: 0, z: -5}"), of(""));
    assert!((with / without - 1.0).abs() < 0.1, "{with} with, {without} without");
}

/// What bends a wall of what is welded by itself counts: a flange in its own plane, as the post it is of is twisted (with the pull
/// alone, which cancels out over a flange, 6.1 and 4.3 for 0.91 and about 0.77 by full plastic bending), and the wall of an angle
/// out of its plane, by a shelf on it (3.8 for 0.54 to 0.74). A fin welded all round is not weaker than one with two beads.
#[test]
fn a_wall_bent_by_itself_bends_its_weld() {
    let safe = |src: String| told(&src, "weld_safety").0.unwrap();
    let post = |weld: &str, n: f64| safe(format!("part base material S355 {{ p = box(200, 240, h: 40) at {{x: 0, y: 0, z: -40}} }}\npart post material S355 {{ f1 = box(100, 8, h: 300) at {{x: 0, y: 71, z: 0}}\n  f2 = add box(100, 8, h: 300) at {{x: 0, y: -71, z: 0}}\n  w = add box(6, 140, h: 300) }}\nweld post to base {weld}\nfixed base.p.bottom\nload {n} N on post.f1.side(+x) toward -x within z 290..300\nload {n} N on post.f2.side(+x) toward +x within z 290..300\ncheck weld_safety(post) >= 1\n"));
    let (butt, fillet) = (post("butt", 28000.0), post("fillet 3 mm", 17000.0));
    assert!(butt > 0.7 && butt < 0.95, "butt {butt}");
    assert!(fillet > 0.6 && fillet < 0.85, "fillet {fillet}");
    let angle = safe("part base material S355 { p = box(260, 260, h: 30) at {x: 0, y: 0, z: -30} }\npart angle material S355 { a = box(8, 160, h: 60)\n  b = add box(100, 8, h: 60) at {x: -46, y: 76, z: 0}\n  s = add box(60, 100, h: 15) at {x: 34, y: -30, z: 10} }\nweld angle to base butt\nfixed base.p.bottom\nload 35000 N on angle.s.top toward -z within x 44..52\ncheck weld_safety(angle) >= 1\n".into());
    assert!(angle > 0.45 && angle < 0.74, "angle {angle}");
    let fin = |on: &str| safe(format!("part tube material S355 {{ r = box(200, 200, h: 300)\n  c = cut box(190, 190, h: 320) at {{x: 0, y: 0, z: -10}} }}\npart fin material S355 {{ a = box(80, 8, h: 100) at {{x: 140, y: 0, z: 100}} }}\nweld fin to tube fillet 4 mm{on}\nfixed tube.r.bottom\nfixed tube.r.top\nload 30000 N on fin.a.side(+x) toward +x\ncheck weld_safety(fin) >= 1\n"));
    let (all, two) = (fin(""), fin(" on fin.a.side(+y), fin.a.side(-y)"));
    assert!(all > 0.95 * two && all < 1.6 * two, "{all} all round, {two} on two sides");
}

/// A snap arm that cracks the first time it bends fails, however much the limit lets it.
#[test]
fn a_snap_arm_that_cracks_the_first_time_never_passes() {
    let of = |l: f64| { let m = built(&format!("printer {{ material: PLA }}\npart lid {{ plate = box(30, 30, h: 3)\n  clip = add snap_hook(w: 8, overlap: 1.5, l: {l}) on plate.top at {{x: 0, y: 0}} toward +y }}\ncheck snap_strain(lid.clip) <= 0.03\n")); check(&m, "snap_strain").clone() };
    let (short, long) = (of(14.0), of(40.0));
    assert!(short.pass == Some(false) && short.detail.contains("cracks the first time"), "{short:?}");
    assert!(long.pass == Some(true), "{long:?}");
}

/// All of what crosses a hinge's groove folds, and is strained by how thick it is (`t a / 2 L`); two webs in a row share the fold
/// by how stiff each is, all across; and strips between slits right through are no hinge.
#[test]
fn a_hinge_is_judged_by_all_that_folds() {
    let of = |cuts: &str, angle: f64| { let m = built(&format!("printer {{ nozzle: 0.4 mm, layer: 0.2 mm, bed: size(220, 220, 250), material: PETG }}\npart a {{ body = box(90, 40, h: 3)\n{cuts} }}\ncheck hinge_strain(a.g, angle: {angle} deg) <= 0.03\n")); let c = check(&m, "hinge_strain").clone(); (c.pass, c.pass.map_or(0.0, |_| value(&c)), c.detail) };
    let turn = std::f64::consts::FRAC_PI_2;
    let whole = of("  g = cut box(20, 50, h: 2.6) at {x: 0, y: 0, z: 0.4}", 90.0);
    assert!(whole.0 == Some(true) && (whole.1 - 0.4 * turn / 40.0).abs() < 2e-4, "{whole:?}");
    for cuts in ["  g = cut box(20, 30, h: 2.6) at {x: 0, y: 0, z: 0.4}", "  g = cut box(20, 50, h: 2.6) at {x: 0, y: 0, z: 0.4}\n  rib = add box(60, 2, h: 3) at {x: 0, y: 9, z: 0}"] {
        let held = of(cuts, 90.0);
        assert!(held.0 == Some(false) && (held.1 - 3.0 * turn / 40.0).abs() < 0.002 && held.2.contains("crosses the groove"), "{cuts}: {held:?}");
    }
    let two = of("  g = cut box(2, 50, h: 2.6) at [{x: -2, y: 0, z: 0.4}, {x: 2, y: 0, z: 0.4}]\n  n = cut box(2, 15, h: 3) at [{x: 2, y: -12.5, z: 0}, {x: 2, y: 12.5, z: 0}]", 30.0);
    assert!(two.0 == Some(false) && (two.1 - 0.8 * 0.4 * turn / 3.0 / 4.0).abs() < 0.001, "{two:?}");
    let slits = of("  g = cut box(1, 30, h: 5) at row(7, 3) + {x: 0, y: 0, z: -1}", 45.0);
    assert!(slits.0.is_none() && slits.2.contains("side by side"), "{slits:?}");
}

/// Of the copies of a hook the one nearest what it takes counts, however many there are: round a hub two of four stand across the
/// layers. And one whose edge is grown to a wall is held by it.
#[test]
fn every_copy_of_a_hook_is_judged_as_it_stands() {
    let of = |part: &str| { let m = built(&format!("printer {{ nozzle: 0.4 mm, layer: 0.2 mm, bed: size(220, 220, 250), material: PETG }}\npart a {part}\ncheck snap_strain(a.hooks, once: true) <= 0.03\n")); check(&m, "snap_strain").clone() };
    let round = of("{ hub = cylinder(d: 40, h: 20) at {x: 0, y: 0, z: 30} along +x\n  hooks = add snap_hook(w: 8, overlap: 0.8) on hub.side at around(4, x: 10) toward +x }");
    assert!(round.pass == Some(false) && round.detail.contains("across the layers"), "{round:?}");
    let row = |rib: &str| of(&format!("print: -x {{ body = box(20, 160, h: 10)\n  hooks = add snap_hook(w: 3, overlap: 0.8) on body.top at grid(1, 30, 5) toward +x{rib} }}"));
    let (plain, last) = (row(""), row("\n  rib = add box(4, 1, h: 10) at {x: -2.5, y: 72.5, z: 10}"));
    assert!(plain.pass == Some(true) && last.pass == Some(false), "{plain:?} {last:?}");
    let wall = |x: f64| of(&format!("print: -x {{ body = box(40, 40, h: 10)\n  hooks = add snap_hook(w: 8, overlap: 0.8) on body.top at {{x: 0, y: 0}} toward +y\n  wall = add box(2, 12, h: 14) at {{x: {x}, y: 0, z: 10}} }}"));
    let (free, grown) = (wall(5.5), wall(5.0));
    // 1.5 t y / l² and as much again by 1 / w²
    assert!(free.pass == Some(true) && grown.pass == Some(false) && (value(&grown) - 1.2 * 1.6 * (0.01 + 1.0 / 64.0)).abs() < 0.001, "{free:?} {grown:?}");
}

/// A plate that leans is bent by its own thickness, not by the longer slanted cut its weld fills; and one with a fillet down both its
/// sides is not open at its root. (By hand `6 m / t²`, 600 MPa; and 0.79 to 0.98 by the directional method.)
#[test]
fn a_leaning_plate_bends_by_its_own_thickness() {
    let of = |(c, s): (f64, f64), weld: &str| told(&format!("part base material S355 {{ p = box(400, 300, h: 40) at {{x: 60, y: 0, z: -40}} }}\npart leaf material S355 {{ b = box(200, 10, h: 130) at {{x: {}, y: 0, z: {}}} along [{c}, 0, {s}]\n  s = cut box(600, 400, h: 100) at {{x: 0, y: 0, z: -100}} }}\nweld leaf to base {weld}\nfixed base.p.bottom\nload 20000 N on leaf.b.top toward [{s}, 0, {}]\ncheck weld_safety(leaf) >= 1\n", -30.0 * c, -30.0 * s, -c), "weld_safety").0.unwrap();
    for lean in [(0.70711, 0.70711), (0.5, 0.86603)] {
        near(of(lean, "butt"), 355.0 / 600.0, 0.08, "butt");
    }
    let fillet = of((0.5, 0.86603), "fillet 5 mm");
    assert!((0.79..0.98).contains(&fillet), "{fillet}");
}

const BESIDE_BOLTS: &str = r#"part base material S355 { p = box(300, 100, h: 20) at {x: 0, y: 0, z: -20}
  h = cut hole(d: 13) on p.top at [{x: 20, y: 20}, {x: 20, y: -20}] through }
part strap material S355 { s = box(200, 70, h: 10) at {x: 70, y: 0, z: 0}
  h = cut hole(d: 13) on s.top at [{x: 20, y: 20}, {x: 20, y: -20}] through }
hardware M12x45 hex bolt x2 at strap.h nut: lock
weld strap to base fillet 4 mm on strap.s.side(-x)
fixed base.p.side(-x)
load 60000 N on strap.s.side(+x) toward +x
check weld_safety(strap) >= 1
"#;

/// A bead beside bolts holds all of what goes through the two, as nothing says the bolts are preloaded so as not to slip
/// (EN 1993-1-8, 2.4 and 3.9.3): by the directional method 0.90, with the bolts and without.
#[test]
#[ignore = "nightly: bolts in clearance holes, solved twice"]
fn a_bead_beside_bolts_holds_all_of_it() {
    let s = told(BESIDE_BOLTS, "weld_safety").0.unwrap();
    near(s, 0.90, 0.05, "beside two M12");
}

/// A butt weld round a rod in a hole says how deep it is counted, and where that is deeper than a groove gets to.
#[test]
fn a_butt_weld_round_a_rod_says_how_deep_it_counts() {
    let rod = |deep: f64| told(&format!("part base material S355 {{ p = box(80, 80, h: {deep})\n  h = cut cylinder(d: 20, h: 100) at {{x: 0, y: 0, z: -10}} }}\npart rod material S355 {{ a = cylinder(d: 20, h: {}) }}\nweld rod to base butt\nfixed base.p.side(-x), base.p.side(+x)\nload 60000 N on rod.a.top toward +z\ncheck weld_safety(rod) >= 1\n", deep + 40.0), "weld_safety");
    let ((thin, says), (_, far)) = (rod(10.0), rod(60.0));
    // `sqrt(3) F / (pi d t)`
    near(thin.unwrap(), 355.0 / (3f64.sqrt() * 60000.0 / (std::f64::consts::PI * 200.0)), 0.03, "10 mm deep");
    assert!(says.contains("10 mm deep round a rod") && !says.contains("down the hole"), "{says}");
    assert!(far.contains("60 mm deep round a rod") && far.contains("all 60 mm down the hole count"), "{far}");
}

/// A bead shorter than the code relies on (EN 1993-1-8, 4.5.1 (2): 30 mm, with its two ends off) is told of, and one that goes
/// round is not.
#[test]
fn a_bead_too_short_for_the_code_is_told_of() {
    let of = |wide: f64, on: &str| told(&format!("part base material S355 {{ p = box(120, 80, h: 20) at {{x: 0, y: 0, z: -20}} }}\npart tab material S355 {{ t = box({wide}, 8, h: 40) }}\nweld tab to base fillet 5 mm{on}\nfixed base.p.bottom\nload 5000 N on tab.t.top toward +z\ncheck weld_safety(tab) >= 1\n"), "weld_safety").1;
    let sides = " on tab.t.side(+y), tab.t.side(-y)";
    let short = of(20.0, sides);
    assert!(short.contains("a run of its bead is 12.9 mm long") && short.contains("none under 30"), "{short}");
    for (wide, on) in [(40.0, sides), (20.0, "")] {
        assert!(!of(wide, on).contains("a run of its bead"), "{wide}{on}: {}", of(wide, on));
    }
}

/// A butt weld holds a load on a short stretch of it by that stretch, one at the end of a bar by less, and one across a thin
/// tube by what is over its walls. (Rails: no more than three plastic hinges bring, 3.1, and one, 1.33. The lug: EN 1993-1-8,
/// table 7.13, 0.85.) And a fillet at the end of a bar: 0.92 by one hinge.
#[test]
fn a_butt_weld_holds_by_what_is_under_the_load() {
    let rail = |weld: &str, on: &str| told(&format!("part base material S355 {{ p = box(1060, 60, h: 30) at {{x: 0, y: 0, z: -30}} }}\npart rail material S355 {{ r = box(1000, 12, h: 40) }}\nweld rail to base {weld}\nfixed base.p.bottom\nload 150000 N on rail.r.top toward +z within x {on}\ncheck weld_safety(rail) >= 1\n"), "weld_safety").0.unwrap();
    for (weld, on, hinges) in [("butt", "-15..15", 3.12), ("butt", "470..500", 1.33), ("fillet 6 mm", "470..500", 0.92)] {
        let s = rail(weld, on);
        assert!(s < hinges && s > 0.8 * hinges, "{weld} at {on}: {s} for {hinges}");
    }
    let lug = told("part tube material S355 { o = box(100, 300, h: 100) at {x: 0, y: 0, z: -100}\n  i = cut box(92, 320, h: 92) at {x: 0, y: 0, z: -96} }\npart lug material S355 { l = box(90, 10, h: 80) }\nweld lug to tube butt\nfixed tube.o.bottom\nload 60000 N on lug.l.top toward +z\ncheck weld_safety(lug) >= 1\n", "weld_safety").0.unwrap();
    assert!((lug / 0.85 - 1.0).abs() < 0.06, "{lug}");
}

/// What comes and goes on a short stretch tires the weld where it is stressed most (a plane model of the rail: 77 mm hold it, 0.78
/// of a butt weld).
#[test]
#[ignore = "nightly: 4 minutes of solving"]
fn a_short_load_that_comes_and_goes_tires_the_weld_under_it() {
    let of = |weld: &str, f: f64| told(&format!("part base material S355 {{ p = box(460, 80, h: 40) at {{x: 0, y: 0, z: -40}} }}\npart rail material S355 {{ r = box(400, 12, h: 60) }}\nweld rail to base {weld}\nfixed base.p.bottom\nload {f} N on rail.r.top toward +z within x -5..5\ncheck weld_fatigue(rail, cycles: 2000000) >= 1\n"), "weld_fatigue").0.unwrap();
    let (butt, fillet) = (of("butt", 40000.0), of("fillet 4 mm", 20000.0));
    assert!(butt > 0.7 && butt < 0.86, "{butt}");
    assert!(fillet > 0.65 && fillet < 0.9, "{fillet}");
}

/// Each wall of what stands there is judged by itself, by how high and thick it is there, the way it runs there, whichever part is named
/// first. (Audit of 2026-12-31: slices straight across the whole joint passed all of these several times over.)
#[test]
fn a_weld_is_judged_wall_by_wall() {
    let of = |src: String, check: &str| told(&format!("{src}\n{check} >= 1\n"), check.split(['(', ' ']).nth(1).unwrap()).0.unwrap();
    let near = |got: f64, want: f64, by: f64, what: &str| assert!((got / want - 1.0).abs() < by, "{what}: {got} for {want}");
    let base = |x: f64, y: f64, t: f64| format!("part base material S355 {{ p = box({x}, {y}, h: {t}) at {{x: 0, y: 0, z: -{t}}} }}\nfixed base.p.bottom\n");
    // The long wall of a box pushed outward by itself: 0.566 by the two solved together, 0.564 of that wall standing alone.
    let boxed = format!("{}part tube material S355 {{ r = box(300, 100, h: 40)\n  c = cut box(290, 90, h: 120) at {{x: 0, y: 0, z: -10}} }}\nweld tube to base butt\nload 8000 N on tube.r.side(+y) toward +y within x -20..20, z 25..40\n", base(400.0, 200.0, 40.0));
    near(of(boxed, "check weld_safety(tube)"), 0.566, 0.12, "a wall of a box");
    // A tooth cut free by slots almost down to the weld: 0.88 as a beam with hinges.
    let comb = format!("{}part rail material S355 {{ r = box(400, 12, h: 60)\n  a = cut box(4, 20, h: 60) at {{x: -12, y: 0, z: 6}}\n  b = cut box(4, 20, h: 60) at {{x: 12, y: 0, z: 6}} }}\nweld rail to base fillet 3 mm\nload 60000 N on rail.r.top toward +z within x -10..10\n", base(500.0, 100.0, 40.0));
    let s = of(comb, "check weld_safety(rail)");
    assert!(s > 0.6 && s < 1.0, "a tooth: {s}");
    // A ring, the same wherever on it the load is.
    let ring = |at: &str| of(format!("{}part ring material S355 {{ r = cylinder(d: 300, h: 15)\n  c = cut cylinder(d: 276, h: 40) at {{x: 0, y: 0, z: -10}} }}\nweld ring to base butt\nload 58000 N on ring.r.top toward +z within {at}\n", base(400.0, 400.0, 40.0)), "check weld_safety(ring)");
    let (x, y) = (ring("x 130..151, y -15..15"), ring("y 130..151, x -15..15"));
    near(x, y, 0.03, "a ring");
    // Two plates end to end, whichever is named first.
    let parts = ["part big material S355 { p = box(150, 300, h: 10) at {x: 75, y: 0, z: 0} }\n", "part strip material S355 { p = box(20, 300, h: 10) at {x: -10, y: 0, z: 0} }\n"];
    let ends = [[0, 1], [1, 0]].map(|o| of(format!("{}{}weld strip to big butt checked\nfixed big.p.side(+x)\nload 25000 N on strip.p.side(-x) toward -x within y -10..10\n", parts[o[0]], parts[o[1]]), "check weld_safety(strip)"));
    near(ends[0], ends[1], 0.03, "end to end");
    // A square tube with a thick wall pulled straight up: `sqrt(2) F / (l a)`, 4.32.
    let square = format!("{}part tube material S355 {{ r = box(100, 100, h: 100)\n  c = cut box(88, 88, h: 200) at {{x: 0, y: 0, z: -10}} }}\nweld tube to base fillet 3 mm\nload 58000 N on tube.r.top toward +z\n", base(200.0, 200.0, 40.0));
    near(of(square, "check weld_safety(tube)"), 4.32, 0.05, "a square tube");
    // A plate across the middle of a square tube's face: 12 of its 60 mm hold (EN 1993-1-8, table 7.13), 0.75 without its ends.
    let lug = "part rhs material S355 { o = box(400, 100, h: 100) at {x: 0, y: 0, z: -100}\n  i = cut box(420, 92, h: 92) at {x: 0, y: 0, z: -96} }\npart lug material S355 { l = box(8, 60, h: 60) }\nweld lug to rhs fillet 3 mm\nfixed rhs.o.bottom\nload 20000 N on lug.l.top toward +z\n".to_string();
    near(of(lug, "check weld_safety(lug)"), 0.8, 0.1, "across a tube's face");
}

/// A beam held at its far end that lies on an arm and is loaded half way: a third of that is the arm's, and its own check says so.
#[test]
fn a_beam_that_leans_on_an_arm_is_told_of() {
    let (_, said) = told("part arm material S355 { a = box(200, 30, h: 10) at {x: 100, y: 0, z: -10} }\npart beam material S355 { b = box(400, 30, h: 20) at {x: 390, y: 0, z: 0} }\nfixed arm.a.side(-x)\nfixed beam.b.side(+x)\nload 20 N on arm.a.top toward -z within x 100..120\nload 6000 N on beam.b.top toward -z within x 375..405\ncheck safety_factor(arm) >= 1\n", "safety_factor");
    assert!(said.contains("through `beam`"), "{said}");
}

/// Round a tube cut to sit on another one the corner narrows here and there: such a bead has not to hold as much for each mm as the
/// rest. (Taken so it was 1.56.)
#[test]
fn a_small_bead_on_a_coped_tube_is_not_all_of_it() {
    let s = told("part chord material S355 { o = cylinder(d: 80, h: 200) at {x: -100, y: 0, z: 0} along +x\n  i = cut cylinder(d: 68, h: 220) at {x: -110, y: 0, z: 0} along +x }\npart brace material S355 { o = cylinder(d: 40, h: 90) at {x: 0, y: 15, z: 10}\n  i = cut cylinder(d: 32, h: 120) at {x: 0, y: 15, z: 0}\n  s = cut cylinder(d: 80, h: 200) at {x: -100, y: 0, z: 0} along +x }\nweld brace to chord fillet 4 mm\nfixed chord.o.bottom\nfixed chord.o.top\nload 10000 N on brace.o.top toward +z\ncheck weld_safety(brace) >= 1\n", "weld_safety").0.unwrap();
    assert!(s > 2.5 && s < 3.8, "{s}");
}
