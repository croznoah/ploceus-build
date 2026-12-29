//! `moves` and `lands`: a part let go as modelled, against closed forms (friction angles,
//! jamming pegs, falls off low edges, baffles that pass a die and a ledge that catches it).

use ploceus_eval::{CheckReport, Model, evaluate};

fn checks(src: &str) -> Model {
    let m = evaluate(src);
    assert!(m.errors() == 0, "{:?}", m.diags);
    m
}
fn only(src: &str) -> CheckReport {
    checks(src).checks.into_iter().next().expect("a check")
}
/// The value a measure printed: "moves(x) is 0.35 mm …".
fn value(c: &CheckReport) -> f64 {
    c.detail.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("no value in {c:?}"))
}
/// The point printed after `key`: "with its centre at (x, y, z)".
fn point_after(c: &CheckReport, key: &str) -> [f64; 3] {
    let s = c.detail.split(key).nth(1).unwrap_or_else(|| panic!("no `{key}` in {c:?}"));
    let inner = s.trim_start().trim_start_matches('(').split(')').next().unwrap();
    let v: Vec<f64> = inner.split(',').map(|x| x.trim().parse().unwrap()).collect();
    [v[0], v[1], v[2]]
}

/// A 10 mm block lying flat on a ramp that rises at `deg` towards +x (both prisms along y,
/// so the faces meet exactly).
fn block_on_slope(deg: f64, friction: Option<f64>) -> String {
    let t = deg.to_radians();
    let (c, s) = (t.cos(), t.sin());
    let z = |x: f64| (x + 50.0) * t.tan();
    let p0 = (-c * 5.0, z(0.0) - s * 5.0);
    let p1 = (p0.0 + c * 10.0, p0.1 + s * 10.0);
    let p2 = (p1.0 - s * 10.0, p1.1 + c * 10.0);
    let p3 = (p0.0 - s * 10.0, p0.1 + c * 10.0);
    let f = |p: (f64, f64)| format!("[{:.6}, {:.6}]", p.0, p.1);
    let fr = friction.map(|m| format!(", friction: {m}")).unwrap_or_default();
    format!(
        "part ramp material PLA {{\n  w = polygon([-50, 0], [50, 0], [50, {:.6}], h: 40) at {{x: 0, y: 20, z: 0}} along -y\n}}\npart block reference {{\n  b = polygon({}, {}, {}, {}, h: 10) at {{x: 0, y: 5, z: 0}} along -y\n}}\ncheck moves(block{fr}) <= 1 mm\n",
        100.0 * t.tan(),
        f(p0),
        f(p1),
        f(p2),
        f(p3)
    )
}

#[test]
fn a_block_slides_past_the_friction_angle_and_holds_below_it() {
    // Friction 0.3 (the default): the friction angle is atan(0.3) = 16.7 deg.
    for (deg, friction, holds) in [(14.0, None, true), (19.0, None, false), (28.0, Some(0.6), true), (34.0, Some(0.6), false), (3.0, Some(0.0), false)] {
        let c = only(&block_on_slope(deg, friction));
        assert_eq!(c.pass, Some(holds), "{deg} deg, friction {friction:?}: {c:?}");
        if holds {
            assert!(value(&c) < 0.01 && c.detail.contains("stays put, held by `ramp.w`"), "{c:?}");
        } else {
            // Straight down the slope, without turning.
            assert!(c.detail.contains("comes loose: it slides toward -x along `ramp.w`") && !c.detail.contains("turning"), "{c:?}");
        }
    }
}

#[test]
fn a_ball_dropped_on_a_tilted_plate_rolls_off_its_low_edge() {
    // The plate falls from z 30 at x = 50 to z 15 at x = -50; the floor's top is z 0.
    let src = "part floor material PLA {\n  f = box(200, 100, h: 5) at {x: 0, y: 0, z: -5}\n}\npart plate material PLA {\n  w = polygon([-50, 10], [50, 25], [50, 30], [-50, 15], h: 40) at {x: 0, y: 20, z: 0} along -y\n}\npart ball reference {\n  b = sphere(d: 12) at {x: 20, y: 0, z: 50}\n}\ncheck lands(ball, on: floor)\ncheck lands(ball, on: plate)\n";
    let m = checks(src);
    let (on_floor, on_plate) = (&m.checks[0], &m.checks[1]);
    assert_eq!(on_floor.pass, Some(true), "{on_floor:?}");
    assert!(on_floor.detail.contains("after touching `plate.w`"), "{on_floor:?}");
    let at = point_after(on_floor, "with its centre at");
    // Off the low edge, resting on the floor on its lowest point.
    assert!(at[0] < -50.0 && at[0] > -70.0 && (at[2] - 6.0).abs() < 0.1, "{at:?}");
    assert_eq!(on_plate.pass, Some(false), "{on_plate:?}");
    assert!(on_plate.detail.contains("stops on `floor.f`") && on_plate.detail.contains("never reaches `plate`"), "{on_plate:?}");
}

/// A peg through a hole in a board (axis along y, 40 mm up), `out` mm proud of the front and
/// `back` mm past the back face, with 1 kg hung 1 mm from its end.
fn peg(board_t: f64, hole_d: f64, peg_d: f64, out: f64, back: f64) -> String {
    format!(
        "part board reference {{\n  b = box(60, {board_t}, h: 60) at {{x: 0, y: 0, z: 0}}\n  hole = cut cylinder(d: {hole_d}, h: {}) at {{x: 0, y: {}, z: 40}} along +y\n}}\npart peg material PLA {{\n  p = cylinder(d: {peg_d}, h: {}) at {{x: 0, y: {}, z: 40}} along +y\n}}\ncheck moves(peg, load: 1 kg, at: {{x: 0, y: {}, z: 40}}) <= 1 mm\n",
        board_t + 10.0,
        -board_t / 2.0 - 5.0,
        board_t + out + back,
        -board_t / 2.0 - out,
        -board_t / 2.0 - out + 1.0
    )
}

#[test]
fn a_peg_in_a_short_loose_hole_turns_out_and_a_long_tight_one_holds() {
    // 5 mm peg, 6 mm hole, 3 mm board: 3 sin(a) + 5 cos(a) never reaches 6 (its most is
    // sqrt(34) = 5.83), so the peg never jams across the hole: the load turns it out.
    let short = only(&peg(3.0, 6.0, 5.0, 30.0, 0.0));
    assert_eq!(short.pass, Some(false), "{short:?}");
    assert!(short.detail.contains("under 9.8 N") && short.detail.contains("comes loose: it turns") && short.detail.contains("about `board"), "{short:?}");
    assert!(value(&short) > 20.0, "{short:?}");
    // 5 mm peg, 5.2 mm hole, 20 mm deep: it jams across the lips at about 0.2 / 20 rad, and
    // friction (0.3) holds it there. The end, 30 mm out, drops a few tenths of a millimetre.
    let long = only(&peg(20.0, 5.2, 5.0, 30.0, 5.0));
    assert_eq!(long.pass, Some(true), "{long:?}");
    assert!(long.detail.contains("held by `board"), "{long:?}");
    assert!((0.1..0.8).contains(&value(&long)), "{long:?}");
}

/// A chute with two baffles 35 deg down, the second one at `second` deg, standing on a tray;
/// a 10 mm die let go above the first.
fn tower(second: f64) -> String {
    let baffle = |x0: f64, x1: f64, top: f64, deg: f64| {
        let t = deg.to_radians();
        let drop = (x1 - x0).abs() * t.tan();
        let th = 2.0 / t.cos();
        let mut pts = vec![(x0, top), (x1, top - drop), (x1, top - drop - th), (x0, top - th)];
        if x1 < x0 {
            pts.reverse();
        }
        pts.iter().map(|p| format!("[{:.4}, {:.4}]", p.0, p.1)).collect::<Vec<_>>().join(", ")
    };
    format!(
        "part tray material PLA {{\n  floor = box(60, 40, h: 3) at {{x: 0, y: 0, z: 0}}\n}}\npart tower material PLA {{\n  body = box(36, 20, h: 120) at {{x: 0, y: 0, z: 3}}\n  chute = cut box(32, 16, h: 130) at {{x: 0, y: 0, z: -2}}\n  baffle1 = add polygon({}, h: 16) at {{x: 0, y: 8, z: 0}} along -y\n  baffle2 = add polygon({}, h: 16) at {{x: 0, y: 8, z: 0}} along -y\n}}\npart die reference {{\n  d = box(10, 10, h: 10) at {{x: -8, y: 0, z: 105}}\n}}\ncheck lands(die, in: tray)\n",
        baffle(-16.5, 2.0, 100.0, 35.0),
        baffle(16.5, -2.0, 70.0, second)
    )
}

#[test]
fn a_dice_tower_delivers_the_die_and_a_flat_ledge_catches_it() {
    let ok = only(&tower(35.0));
    assert_eq!(ok.pass, Some(true), "{ok:?}");
    assert!(ok.detail.contains("comes to rest on `tray`") && ok.detail.contains("`tower.baffle1`") && ok.detail.contains("`tower.baffle2`"), "{ok:?}");
    // On the tray's top (z 3), under the gap the second baffle leaves (x -16..-2).
    let at = point_after(&ok, "with its centre at");
    assert!((at[2] - 8.0).abs() < 0.1 && at[0] < -2.0 && at[0] > -16.0, "{at:?}");
    let caught = only(&tower(0.0));
    assert_eq!(caught.pass, Some(false), "{caught:?}");
    assert!(caught.detail.contains("stops on `tower.baffle2`") && caught.detail.contains("never reaches `tray`"), "{caught:?}");
    // It sits flat on the ledge (top z 70): its centre 5 mm above.
    let at = point_after(&caught, "with its centre at");
    assert!((at[2] - 75.0).abs() < 0.1, "{at:?}");
}

#[test]
fn loads_and_mistakes_read_plainly() {
    // Forces in N, or the weight of a mass.
    let m = checks("param a = 5 kg\nrequire a > 49 N\nrequire a < 49.1 N\nrequire 500 g < 5 N\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
    let base = "part shelf material PLA {\n  s = box(40, 40, h: 4) at {x: 0, y: 0, z: 10}\n}\npart post reference {\n  p = box(10, 10, h: 10) at {x: 0, y: 0, z: 0}\n}\n";
    // Resting flat on a post under its middle: it stays put; a heavy load at its corner tips it.
    let flat = only(&format!("{base}check moves(shelf) <= 0.1 mm\n"));
    assert_eq!(flat.pass, Some(true), "{flat:?}");
    let tipped = only(&format!("{base}check moves(shelf, load: 1 kg at {{x: 19, y: 0, z: 14}}) <= 0.1 mm\n"));
    assert_eq!(tipped.pass, Some(false), "{tipped:?}");
    assert!(tipped.detail.contains("comes loose: it turns"), "{tipped:?}");
    let no_load = only(&format!("{base}check moves(shelf, at: {{x: 19, y: 0, z: 14}}) <= 1 mm\n"));
    assert_eq!(no_load.pass, None);
    assert!(no_load.detail.contains("give the load too"), "{no_load:?}");
    let sunk = only("part a material PLA {\n  b = box(10, 10, h: 10)\n}\npart c reference {\n  d = box(4, 4, h: 4) at {x: 0, y: 0, z: 8}\n}\ncheck lands(c, on: a)\n");
    assert_eq!(sunk.pass, None);
    assert!(sunk.detail.contains("overlaps `a.b`"), "{sunk:?}");
    let unknown = only(&format!("{base}check moves(shelf, weight: 2 kg) <= 1 mm\n"));
    assert!(unknown.detail.contains("has no `weight:`"), "{unknown:?}");
}

/// A blade that goes past a thin pin near where it is drawn passes as a snap, and `cycle` says so.
#[test]
fn a_cycle_says_what_it_snaps_past() {
    let c = only(
        "part base material PETG fixed { plate = box(200, 100, h: 8) at {x: 0, y: 0, z: -10}\n  pin = add cylinder(d: 0.4, h: 13) at {x: 8.31, y: 0, z: -2.5} }\n\
         part bolt material PETG { b = box(0.3, 20, h: 10) at {x: 0, y: 0, z: 0} }\n\
         assembly { bolt slide +x range [0, 60] }\ncheck cycle(bolt)\n",
    );
    assert!(c.detail.contains("snaps past `base`") && !c.detail.contains("closest approach"), "{c:?}");
}
