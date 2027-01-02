//! What a check says of less than it was asked, or of something else: each of these had a clean answer once, and the wrong one.

use ploceus_eval::{CheckReport, evaluate};

/// The design's checks, in the order they stand.
fn checks(src: &str) -> Vec<CheckReport> {
    let m = evaluate(src);
    assert!(!m.checks.is_empty(), "{:#?}", m.diags);
    m.checks
}

fn number(c: &CheckReport, key: &str) -> f64 {
    let at = c.detail.find(key).unwrap_or_else(|| panic!("no `{key}` in {}", c.detail)) + key.len();
    let digits: String = c.detail[at..].trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    digits.parse().unwrap_or_else(|_| panic!("no number after `{key}` in {}", c.detail))
}

/// A question about one part that names two was answered for the first.
#[test]
fn of_two_parts_it_answers_for_none() {
    let two = "part a material PETG { b = box(40, 40, h: 10) at {x: 0, y: 0, z: 0} }\npart c material PETG { b = box(40, 40, h: 10) at {x: 100, y: 0, z: 0} }\n";
    for c in ["tip_angle(a, c) >= 10", "temperature(a, c) <= 90 degC", "safety_factor(a, c) >= 2", "stays_upright(a, c)", "plugs_in(a, c)"] {
        let got = checks(&format!("{two}check {c}\n"));
        assert_ne!(got[0].pass, Some(true), "{c}: {}", got[0].detail);
    }
}

/// Four walls alike at a rounded or chamfered foot: each of them let the other's thin place pass for its rim.
#[test]
fn walls_as_thick_as_each_other_hide_no_thinner_corner() {
    let box_of = |w: f64, foot: &str, inset: f64| format!("part a material PETG {{ b = box({w}, {w}, h: 30) at {{x: 0, y: 0, z: 0}}\n  k = {foot}\n  v = cut pocket(inset: {inset}, depth: {}) on b.top }}\ncheck min_wall(a) >= 0.1\n", 30.0 - inset);
    for (w, foot, inset, want) in [(60.0, "fillet b.bottom.edges 7", 3.0, 7.0 - 2f64.sqrt() * 4.0), (50.0, "chamfer b.bottom.edges 2.5", 2.0, 1.5 / 2f64.sqrt())] {
        let got = number(&checks(&box_of(w, foot, inset))[0], "min_wall(a) is");
        assert!((got - want).abs() < 0.03, "{foot}: {got} for {want}");
    }
}

/// What is left under the point of a pit: no two faces look at each other across it.
#[test]
fn a_pit_is_as_thin_as_what_is_left_under_its_point() {
    for cut in ["polygon([-4, 4.3], [0, 0.3], [4, 4.3], h: 20) at {x: 0, y: 10, z: 0} along -y", "cone(d1: 0, d2: 8, h: 4) at {x: 0, y: 0, z: 0.3}"] {
        let got = number(&checks(&format!("part a material PETG {{ b = box(40, 20, h: 4) at {{x: 0, y: 0, z: 0}}\n  v = cut {cut} }}\ncheck min_wall(a) >= 1\n"))[0], "min_wall(a) is");
        assert!((got - 0.3).abs() < 0.02, "{cut}: {got}");
    }
}

/// A thin pin right through a plate touches none of its edges.
#[test]
fn what_runs_right_through_a_part_is_no_gap_away() {
    let got = checks("part p material PETG { b = box(200, 200, h: 5) at {x: 0, y: 0, z: 0} }\npart n material s235 { b = cylinder(d: 0.3, h: 20) at {x: 33.3, y: 41.7, z: -7} }\ncheck gap(n, p) >= 0.01\n");
    assert_eq!(got[0].pass, Some(false), "{}", got[0].detail);
}

/// A closed wall between two of the places that were looked at.
#[test]
fn no_plug_goes_through_a_closed_wall() {
    let got = checks("part case material PETG { b = box(80, 60, h: 30) at {x: 0, y: 9.5, z: 0}\n  cav = cut box(76, 56, h: 28) at {x: 0, y: 9.5, z: 2} }\npart board reference { b = box(50, 30, h: 1.6) at {x: 0, y: 0, z: 10}\n  sock = add box(9, 8, h: 3.2) at {x: 0, y: -10, z: 11.6}\n  usb = cut port(8, 2.6) on sock.side(-y) }\ncheck plugs_in(board.usb)\n");
    assert_eq!(got[0].pass, Some(false), "{}", got[0].detail);
}

/// A pocket that is refused left the block it was to be cut from, and that kept every limit.
#[test]
fn a_part_that_lacks_a_cut_proves_nothing() {
    let got = checks("part a material PETG { b = box(60, 60, h: 30) at {x: 0, y: 0, z: 0}\n  v = cut pocket(inset: 1, depth: 28) on b.top draft 1 }\ncheck min_wall(a) >= 1.5\ncheck water_held(a) <= 1 ml\n");
    assert!(got.iter().all(|c| c.pass.is_none()), "{got:#?}");
}

/// 200 g at 100 mm from its hinge, hung the way the line says.
#[test]
fn an_arm_weighs_the_way_it_is_told_to() {
    let arm = "part base material s235 { b = box(300, 300, h: 5) at {x: 0, y: 0, z: -50} }\npart arm bought \"arm\" weighs 200 g { b = box(20, 10, h: 10) at {x: 100, y: 0, z: -5} }\nassembly {\n  arm hinge +z at {x: 0, y: 0} range [0, 90]\n}\nloadcase side { gravity toward -y }\n";
    for c in ["drive_torque(arm, gravity: -y) <= 10", "drive_torque(arm, case: side) <= 10"] {
        let got = checks(&format!("{arm}check {c}\n"));
        assert!((number(&got[0], "drive_torque is") - 196.1).abs() < 1.0, "{}", got[0].detail);
    }
}

/// A belt draws both its pulleys together, and the pins they turn on carry that.
#[test]
fn a_belt_pulls_on_the_pins_of_its_pulleys() {
    let drive = |p: f64, w: f64| format!("part plate material s235 {{ body = box(260, 100, h: 5) at {{x: 60, y: 0, z: -10}}\n  p1 = add cylinder(d: {p}, h: 30) at {{x: 0, y: 0, z: -5}}\n  p2 = add cylinder(d: {w}, h: 30) at {{x: 120, y: 0, z: -5}} }}\npart pin material nylon {{ g = cylinder(d: 40, h: 10) at {{x: 0, y: 0, z: 0}}\n  b = cut hole(d: {}) on g.top through }}\npart whl material nylon {{ g = cylinder(d: 80, h: 10) at {{x: 120, y: 0, z: 0}}\n  b = cut hole(d: {}) on g.top through }}\nassembly {{\n  pin hinge +z at {{x: 0, y: 0}} continuous\n  whl hinge +z at {{x: 120, y: 0}} belt pin\n}}\nloadcase lift {{ torque 3 N*m on whl.g around +z }}\ncheck drive_torque(pin, case: lift) <= 1.4 N*m\n", p + 0.2, w + 0.2);
    let [thin, thick] = [(4.0, 4.0), (20.0, 50.0)].map(|(p, w)| { let c = checks(&drive(p, w)); assert!(c[0].detail.contains("N·m"), "{}", c[0].detail); number(&c[0], "drive_torque is") });
    // (1.5 N·m with nothing rubbing, whatever it turns on.)
    assert!(thin > 1.5 && thick > thin + 0.5, "{thin} {thick}");
}

/// Two pins 200 mm apart in a bar that grows less than what they stand on.
#[test]
fn pins_side_by_side_bind_though_each_has_play() {
    let got = checks("part bar material al6061 { b = box(220, 20, h: 5) at {x: 0, y: 0, z: 0}\n  h = cut hole(d: 5.1) on b.top at [{x: -100, y: 0}, {x: 100, y: 0}] through }\npart plate material PETG { b = box(220, 20, h: 5) at {x: 0, y: 0, z: -5}\n  p = add cylinder(d: 5, h: 5) on b.top at [{x: -100, y: 0}, {x: 100, y: 0}] }\ncheck thermal_fit(plate, bar, 20 degC..60 degC)\n");
    assert_eq!(got[0].pass, Some(false), "{}", got[0].detail);
}

/// A rib over nearly half of a screw's head, between two of the places the driver was looked for at.
#[test]
fn a_rib_over_half_a_screw_head_is_in_the_drivers_way() {
    let with = |rib: &str| format!("part base material al6061 {{ b = box(60, 60, h: 20) at {{x: 0, y: 0, z: 0}}\n  t = cut hole(M8 tap, depth: 18) on b.top at {{x: 0, y: 0}} }}\npart cov material al6061 {{ b = box(60, 60, h: 8) at {{x: 0, y: 0, z: 20}}\n  h = cut hole(M8 clearance) on b.top at {{x: 0, y: 0}} through\n  w = add box(4, 60, h: 22) at [{{x: 28, y: 0, z: 28}}, {{x: -28, y: 0, z: 28}}]\n  {rib} }}\nhardware M8x20 socket x1 at cov.h\ncheck assembly_order()\n");
    assert_eq!(checks(&with("rib = add box(60, 5.5, h: 4) at {x: 0, y: 3.75, z: 48}"))[0].pass, Some(false));
    assert_eq!(checks(&with("rib = add box(60, 5.5, h: 4) at {x: 0, y: 23.75, z: 48}"))[0].pass, Some(true));
}

/// A die dropped on the edge of a tray lies on it, not in it.
#[test]
fn on_the_rim_is_not_in_the_tray() {
    let got = checks("part tray material PETG { b = box(100, 100, h: 20) at {x: 0, y: 0, z: 0}\n  c = cut box(90, 90, h: 17) at {x: 0, y: 0, z: 3} }\npart die material PETG { b = box(16, 16, h: 16) at {x: 0, y: 0, z: 60} }\npart die2 material PETG { b = box(16, 16, h: 16) at {x: 47, y: 0, z: 60} }\ncheck lands(die, in: tray)\ncheck lands(die2, in: tray)\ncheck lands(die2, on: tray)\n");
    assert_eq!(got.iter().map(|c| c.pass).collect::<Vec<_>>(), [Some(true), Some(false), Some(true)], "{got:#?}");
}

/// A wheel that turns on the tip of an arm is carried by it, and a post that holds the arm part way along holds it.
#[test]
fn an_arm_rings_with_the_wheel_on_it_and_not_as_if_nothing_held_it_further_out() {
    let arm = "part arm material al6061 made: machined { b = box(200, 20, h: 5) at {x: 100, y: 0, z: 0}\n  pin = add cylinder(d: 6, h: 20) on b.top at {x: 190, y: 0} }\n";
    let wheel = "part wheel material s235 { b = cylinder(d: 32, h: 16) at {x: 190, y: 0, z: 5.2}\n  h = cut hole(d: 6.2) on b.top at {x: 190, y: 0} through }\nassembly { wheel hinge +z at {x: 190, y: 0} on arm continuous }\n";
    let hz = |rest: &str| checks(&format!("{arm}{rest}fixed arm.b.side(-x)\ncheck natural_frequency(arm) >= 300 Hz\n")).remove(0);
    let (bare, with) = (number(&hz(""), "natural_frequency is"), number(&hz(wheel), "natural_frequency is"));
    assert!((90.0..110.0).contains(&bare) && (34.0..41.0).contains(&with), "{bare} {with}");
    let held = hz("part post material s235 { b = box(10, 20, h: 50) at {x: 120, y: 0, z: -50} }\nglue arm to post 30 MPa\nfixed post.b.bottom\n");
    assert!(held.pass.is_none() && held.detail.contains("`post`"), "{}", held.detail);
}

/// Heat put on the end of a tube warms it as much whichever way the tube leans.
#[test]
fn heat_on_a_slanted_face_goes_in_all_over_it() {
    let hot = |lean: &str| number(&checks(&format!("ambient 20 degC\npart tu material s235 {{ b = cylinder(d: 20, h: 50) at {{x: 0, y: 0, z: 0}}{lean}\n  c = cut cylinder(d: 10, h: 50) at {{x: 0, y: 0, z: 0}}{lean} }}\nheat 20 degC on tu.b.bottom\nheat 14.7 W on tu.b.top\ncheck temperature(tu) <= 85 degC\n"))[0], "temperature is");
    let (up, leaning) = (hot(""), hot(" tilt 45 toward +x"));
    assert!((leaning - up).abs() < 0.12 * (up - 20.0), "{leaning} for {up}");
}

/// Three bars of 2 mm over a plate of 200 cover 3% of it.
#[test]
fn thin_bars_cover_what_they_cover() {
    let got = checks("part plate material PETG { body = box(200, 200, h: 5) at {x: 0, y: 0, z: 0} }\npart bars material PETG { body = box(2, 220, h: 5) at [{x: -50, y: 0, z: 25}, {x: 1, y: 0, z: 25}, {x: 51, y: 0, z: 25}] }\ncheck visible(plate.body.top) >= 98\n");
    assert!((number(&got[0], "visible(plate.body.top) is") - 97.0).abs() < 0.11, "{}", got[0].detail);
}

/// A drawer as wide as its slot: the 2 mm over it are not the play it has.
#[test]
fn what_touches_on_both_sides_is_said_to() {
    let with = |wide: f64| checks(&format!("part carcass material oak {{ b = box(140, 100, h: 60) at {{x: 0, y: 0, z: 0}}\n  s = cut box(100, 120, h: 30) at {{x: 0, y: 0, z: 10}} }}\npart drawer material oak {{ b = box({wide}, 100, h: 28) at {{x: 0, y: 0, z: 10}} }}\ncheck clearance(drawer, carcass) >= 0.2 mm\n")).remove(0).detail;
    assert!(with(100.0).contains("both sides along x: no play at all that way"), "{}", with(100.0));
    assert!(!with(99.0).contains("both sides"), "{}", with(99.0));
}

/// A pin with play in a fork and a link: pulled, the link goes across the play until it lies on the pin, and is not thrown off for how far
/// it went in the round before it did. (The pin "came apart" at 1.11 times the pull, where the same one half as large took twice of it.)
#[test]
#[ignore = "nightly: a minute and a half"]
fn a_link_that_comes_to_lie_on_its_pin_stays_on_it() {
    let got = checks("part fork material ss304 {\n  back = box(31.92553, 94.07117, h: 102.16169) at {x: -60.6585, y: 0, z: 0}\n  near = add box(98.96914, 26.98622, h: 102.16169) at {x: 1.59628, y: -33.54248, z: 0}\n  far = add box(98.96914, 26.98622, h: 102.16169) at {x: 1.59628, y: 33.54248, z: 0}\n  eye = cut cylinder(d: 31.92553, h: 266.73981) at {x: 0, y: -133.36991, z: 51.08085} along +y\n}\npart pin material steel {\n  p = cylinder(d: 31.69939, h: 94.07117) at {x: 0, y: -47.03558, z: 51.08085} along +y\n}\npart link material ss304 {\n  b = box(190.58805, 39.69874, h: 82.45629) at {x: 74.54243, y: 0, z: 9.8527}\n  eye = cut cylinder(d: 31.92553, h: 158.79495) at {x: 0, y: -79.39747, z: 51.08085} along +y\n}\nfixed fork.back.side(-x)\nloadcase pull {\n  load 43385.67955 N on link.b.side(+x) toward +x\n}\ncheck assembly_safety(pin) >= 1.5\n");
    let safe = number(&got[0], "assembly_safety is");
    assert!((safe / 2.19 - 1.0).abs() < 0.03 && got[0].pass == Some(true), "{}", got[0].detail);
}

/// What stands in front of a socket is in the way of its plug when it is of the socket's own part too; a bought part may be the plug.
#[test]
fn a_sockets_own_part_is_in_the_way_of_its_plug_too() {
    let socket = |more: &str| checks(&format!("part phone reference {{ body = box(75, 30, h: 150)\n  usb = cut port(9, 3.2) on body.bottom\n{more}\ncheck plugs_in(phone.usb)\n"));
    let own = socket("  low = add box(75, 30, h: 5) at {x: 0, y: 0, z: -15}\n  arm = add box(5, 30, h: 15) at {x: 35, y: 0, z: -15}\n}");
    assert_eq!(own[0].pass, Some(false), "{}", own[0].detail);
    let bought = socket("}\npart cell bought { b = box(40, 20, h: 8) at {x: 0, y: 0, z: -20} }");
    assert!(bought[0].pass == Some(true) && bought[0].detail.contains("`cell`, which is not made here, is 12 mm in front"), "{}", bought[0].detail);
    let free = socket("}");
    assert!(free[0].pass == Some(true) && !free[0].detail.contains("in front of it:"), "{}", free[0].detail);
}

/// Two loads that cancel move a bar by nothing, and that is far inside any limit, whatever share of it each mesh changes.
#[test]
#[ignore = "nightly: a minute or two"]
fn what_moves_by_nothing_keeps_its_limit() {
    let got = checks("part bar material al6061 made: machined { b = box(200, 20, h: 5) at {x: 100, y: 0, z: 0} }\nfixed bar.b.side(-x)\nload 10 N on bar.b.side(+x) toward -z\nload 10 N on bar.b.side(+x) toward +z\ncheck deflection(bar) <= 1.9 mm\n");
    assert_eq!(got[0].pass, Some(true), "{}", got[0].detail);
}
