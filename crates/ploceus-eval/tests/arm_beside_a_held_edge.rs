//! What holds a part has a spike in the stress round its edges, which does not count. How far that reaches goes by the
//! wall there, and ends where the wall does: a plate held by its back once took in all within a quarter of its width,
//! the root of an arm on its front as well, and the arm passed with 17% less stress than it has.

use ploceus_eval::evaluate;

/// The stress of an arm of 14 by 8 mm and `long` on a plate of `wide` by 6 by 50 held by its back, 40 N at the tip, MPa.
fn stress(wide: f64, x: f64, long: f64, material: &str) -> f64 {
    let m = evaluate(&format!("printer {{ infill: 100 }}\npart rail material {material} {{\n  plate = box({wide}, 6, h: 50) at {{x: 0, y: 0, z: 0}}\n  arm = add box(14, 8, h: {long}) on plate.side(+y) at {{x: {x}, z: 30}}\n}}\nfixed rail.plate.side(-y)\nload 40 N on rail.arm.top toward -z\ncheck stress(rail) <= 5 MPa\n"));
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let d = &m.checks[0].detail;
    d.split("is ").nth(1).unwrap_or_else(|| panic!("{d}")).chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap_or_else(|_| panic!("{d}"))
}

fn is(wide: f64, x: f64, long: f64, material: &str) {
    let _one = ploceus_eval::sim::fea::test_turn();
    // (Force times length over its section, and up to a fifth more beside the sharp corner at its root.)
    let by_hand = 40.0 * long / (14.0 * 8.0 * 8.0 / 6.0);
    let got = stress(wide, x, long, material);
    assert!((0.96 * by_hand..1.2 * by_hand).contains(&got), "{material}, plate {wide}: {got} MPa, by hand {by_hand:.2}");
}

#[test]
fn of_metal_near_the_end_of_a_wide_plate() {
    is(120.0, -40.0, 45.0, "al6061");
}

#[test]
fn of_plastic_there() {
    is(120.0, -40.0, 45.0, "PETG");
}

#[test]
fn in_the_middle_of_a_wider_one() {
    is(240.0, 0.0, 45.0, "al6061");
}

#[test]
fn a_round_arm_has_its_whole_moment_at_the_root() {
    let _one = ploceus_eval::sim::fea::test_turn();
    // (What was read beside the sharp edge there was 60% of it, and the nearest spot that counts 90%.)
    let m = evaluate("part rail material steel {\n  plate = box(60, 11, h: 40) at {x: 0, y: 0, z: 0}\n  arm = add cylinder(d: 9.4, h: 32) on plate.side(+y) at {x: 0, z: 16}\n}\nfixed rail.plate.bottom\nload 103 N on rail.arm.top toward +x\ncheck stress(rail) <= 5 MPa\n");
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let by_hand = 103.0 * 32.0 * 32.0 / (std::f64::consts::PI * 9.4f64.powi(3));
    let d = &m.checks[0].detail;
    let got: f64 = d.split("is ").nth(1).unwrap_or_else(|| panic!("{d}")).chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap_or_else(|_| panic!("{d}"));
    assert!((0.93 * by_hand..1.2 * by_hand).contains(&got), "{got} MPa, by hand {by_hand:.2}: {d}");
}

#[test]
fn a_pin_pushed_along_all_its_side_has_the_push_beside_its_root_too() {
    let _one = ploceus_eval::sim::fea::test_turn();
    // (By what its wall carries further off it was told as 774: what is pushed on nearer the root was missed. With a lug
    // that lay against the block a pin that bends to 516 MPa was told as 283, and passed.)
    let m = evaluate("part rig material steel {\n  back = box(30, 30, h: 20) at {x: 0, y: 0, z: -20}\n  pin = add cylinder(d: 4, h: 34) at {x: 0, y: 0, z: -20}\n}\nfixed rig.back.bottom\nload 800 N on rig.pin.side toward +y\ncheck stress(rig) <= 850 MPa\n");
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let by_hand = 800.0 * 7.0 * 32.0 / (std::f64::consts::PI * 64.0);
    let d = &m.checks[0].detail;
    let got: f64 = d.split("is ").nth(1).unwrap_or_else(|| panic!("{d}")).chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap_or_else(|_| panic!("{d}"));
    assert!((0.98 * by_hand..1.06 * by_hand).contains(&got), "{got} MPa, by hand {by_hand:.1}: {d}");
}

#[test]
fn far_from_the_held_edge_but_within_a_quarter_of_its_width() {
    let _one = ploceus_eval::sim::fea::test_turn();
    // (The short arm has 17.6 MPa at its root, the long tube a good deal less, and 10.7 was said of that.)
    let m = evaluate("part rail material al6061 {\n  plate = box(216, 9, h: 155) at {x: 0, y: 0, z: 0}\n  arm = add box(13.7, 8, h: 27) on plate.side(+y) at {x: -89.7, z: 18.7}\n  post = add tube(od: 19.5, id: 11.2, h: 104) on plate.side(+y) at {x: 97, z: 104}\n}\nfixed rail.plate.bottom\nload 95 N on rail.arm.top toward -z\nload 44 N on rail.post.top toward -z\ncheck stress(rail) <= 16.3 MPa\n");
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert_eq!(m.checks[0].pass, Some(false), "{}", m.checks[0].detail);
}

#[test]
fn a_hole_beside_the_root_does_not_make_it_hang_on_the_mesh() {
    let _one = ploceus_eval::sim::fea::test_turn();
    // (Read past the hole and carried on to the horn's foot, it came to 24 to 34 MPa by its size. The hole's rim has 20.)
    let at = |k: f64| {
        let l = |x: f64| x * k;
        let m = evaluate(&format!(
            "part lever material s355 {{\n  bar = box({}, {}, h: {}) at {{x: {}, y: 0, z: 0}}\n  horn = add box({}, {}, h: {}) at {{x: {}, y: 0, z: {}}}\n  bore = cut cylinder(d: {}, h: {}) at {{x: {}, y: 0, z: {}}} along +z\n}}\nfixed lever.bar.side(-x)\nload {} N on lever.horn.top toward +y\ncheck stress(lever) <= 100 MPa\n",
            l(61.2), l(23.94), l(16.88), l(30.6), l(16.88), l(23.94), l(39.14), l(52.76), l(16.88), l(13.38), l(50.6), l(33.66), l(-16.88), 148.6 * k * k
        ));
        assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let d = &m.checks[0].detail;
        d.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
    };
    let (a, b) = (at(1.0), at(0.9));
    assert!((a - 20.0).abs() < 1.0 && (b - a).abs() < 0.05 * a, "{a} {b}");
}

/// Each has 100 MPa at its root by hand, and once passed a limit of 93.
#[test]
fn what_each_root_carries_whatever_is_round_it() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let of = |what: &str, src: &str| {
        let m = evaluate(&format!("part p material steel {{\n{src}\ncheck stress(p) <= 93 MPa\n"));
        assert_eq!(m.errors(), 0, "{what}: {:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        // (Never passed. One read 2% over the limit, 95.3, may say it is not proven.)
        assert_ne!(m.checks[0].pass, Some(true), "{what}: {}", m.checks[0].detail);
        let d = &m.checks[0].detail;
        let v = d.split("stress(p) is ").nth(1).or_else(|| d.split("It is ").nth(1)).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{what}: {d}"));
        assert!((94.0..110.0).contains(&v), "{what}: {d}");
    };
    // A thin round arm: eight flats, each of which took the next for another edge. It read 89.
    of("round arm", "  blk = box(60, 20, h: 60) at {x: 0, y: 0, z: 0}\n  arm = add cylinder(d: 8, h: 24) on blk.side(+y) at {x: 0, z: 30}\n}\nfixed p.blk.side(-y)\nload 209.44 N on p.arm.top toward -z");
    // The same held by its own end: 89.
    of("shaft", "  rod = cylinder(d: 8, h: 24) at {x: 0, y: 0, z: 0}\n  disc = add cylinder(d: 60, h: 12) on rod.top\n}\nfixed p.rod.bottom\nload 139.626 N on p.disc.top toward +x");
    // A pin 1 mm from a thick wall, all of it within a quarter of that wall: 60.
    of("pin", "  base = box(80, 60, h: 30) at {x: 0, y: 0, z: 0}\n  wall = add box(80, 30, h: 40) on base.top at {x: 0, y: 15}\n  pin = add box(4, 4, h: 14) on base.top at {x: 0, y: -3}\n}\nfixed p.base.bottom\nload 76.19 N on p.pin.top toward +x");
    // A lug 4 mm above the face a thick block is held by: 45.
    of("lug", "  blk = box(80, 60, h: 60) at {x: 0, y: 0, z: 0}\n  arm = add box(6, 6, h: 24) on blk.side(+y) at {x: 0, z: 4}\n}\nfixed p.blk.bottom\nload 150 N on p.arm.top toward +x");
    // An arm shorter than it is thick: 79.
    of("stub", "  blk = box(60, 20, h: 60) at {x: 0, y: 0, z: 0}\n  arm = add box(10, 10, h: 8) on blk.side(+y) at {x: 0, z: 30}\n}\nfixed p.blk.side(-y)\nload 2083.333 N on p.arm.top toward -z");
    // One that tapers, 5.7 degrees a side: 93.
    of("taper", "  body = polygon(base: [-30, 0], [30, 0], [30, 20], [5, 20], tip: [3.8, 32], [-3.8, 32], [-5, 20], [-30, 20], h: 10)\n}\nfixed p.body.side(base)\nload 1388.892 N on p.body.side(tip) toward +x");
}

/// A pin that sticks out of a snug hole bends most at the hole's mouth, 100 MPa by hand. That is the edge of what presses on
/// it, and what is beside such an edge did not count: it was read a quarter of its width further out, where it has 89.
#[test]
fn a_pin_is_judged_by_what_it_carries_at_the_mouth_of_its_hole() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let m = evaluate(
        "part base material al6061 {\n  b = box(40, 20, h: 24) at {x: 0, y: 0, z: 0}\n  eye = cut cylinder(d: 6, h: 60) at {x: 0, y: -4, z: 12} along +y\n}\npart pin material al6061 {\n  p = cylinder(d: 6, h: 29) at {x: 0, y: -4, z: 12} along +y\n}\nfixed base.b.bottom\nload 141.372 N on pin.p.top toward -z\ncheck assembly_safety(pin) >= 2.9677\n",
    );
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let d = &m.checks[0].detail;
    assert_eq!(m.checks[0].pass, Some(false), "{d}");
    let v = d.split("peak ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"));
    assert!((96.0..112.0).contains(&v), "{d}");
}

/// A shaft held up to 1 mm from a shoulder with a round of 1 mm. The round has 1.9 times the 100 MPa beside it by Peterson's
/// charts, and more for a hold as stiff as this one: all of it was taken for the hold's own spike, and 140 was said.
#[test]
fn a_small_round_beside_what_holds_a_shaft_counts() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let m = evaluate(
        "part shaft material s355 {\n  small = cylinder(d: 20, h: 12)\n  big = add cylinder(d: 26, h: 30) on small.top\n  fil = fillet edges(small.side, big.bottom) 1\n}\nfixed shaft.small.side within z 0..10\nload 2534 N on shaft.big.top toward +x\ncheck stress(shaft) <= 176 MPa\n",
    );
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let d = &m.checks[0].detail;
    assert_eq!(m.checks[0].pass, Some(false), "{d}");
    let v = d.split("stress(shaft) is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"));
    assert!((185.0..250.0).contains(&v), "{d}");
}

/// A bar pulled along, with a notch of radius `r` cut out by a wedge that ends `past` mm past that round.
fn nicked(r: f64, past: f64) -> String {
    let (sin, cos) = 7.5f64.to_radians().sin_cos();
    let (x, y) = (4.0 + r - (r + past) * cos, (r + past) * sin);
    let wide = y + 0.1317 * (10.0 - x);
    let m = evaluate(&format!(
        "part p material s355 {{\n  b = box(18, 1.5, h: 40)\n  s = cut polygon([{x:.7}, {:.7}], [10, {:.6}], [10, {:.6}], [{x:.7}, {:.7}], h: 40) at {{x: 0, y: 20, z: 0}} along -y\n  c = cut cylinder(d: {}, h: 40) at {{x: {}, y: 20, z: 20}} along -y\n}}\nfixed p.b.bottom\nload 1000 N on p.b.top toward +z\ncheck stress(p) <= 350 MPa\n",
        20.0 + y, 20.0 + wide, 20.0 - wide, 20.0 - y, 2.0 * r, 4.0 + r
    ));
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert_ne!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    m.checks[0].detail.clone()
}

/// A wedge that ends 0.00003 mm past a round of 0.5: the nick is nothing, but its edges are sharp, all of the round was taken for
/// their spike, and the bar passed with 275 MPa. Without the nick it has 420.
#[test]
fn a_nick_at_the_root_of_a_notch_does_not_hide_the_notch() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let of = |past: f64| {
        let d = nicked(0.5, past);
        d.split("stress(p) is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
    };
    let (clean, nicked) = (of(-0.01), of(0.00003));
    assert!((0.95..1.1).contains(&(nicked / clean)), "{nicked} MPa with the nick, {clean} without");
}

/// A notch whose round ends 15 degrees short of its flanks: at that kink both faces go on, and all of the round was left out for it,
/// 42 MPa for 165. The peak of the round is as high as without (by a solve of the flat shape 171 with the kink, 169 without).
#[test]
fn a_kink_where_a_round_meets_its_flanks_does_not_hide_the_round() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let on = |deg: f64| { let (sin, cos) = deg.to_radians().sin_cos(); (4.0 + cos, sin) };
    let (x, y) = on(30.0);
    let round: Vec<String> = (1..15).map(|k| on(30.0 - 4.0 * k as f64)).map(|(x, y)| format!("[{x:.6}, {:.6}]", 60.0 + y)).collect();
    let m = evaluate(&format!(
        "part p material s355 {{\n  b = box(30, 4, h: 120) at {{x: 15, y: 0, z: 0}}\n  n = cut polygon([-1, {:.6}], [{x:.6}, {:.6}], spline({}), [{x:.6}, {:.6}], [-1, {:.6}], h: 4) at {{x: 0, y: 2, z: 0}} along -y\n}}\nfixed p.b.bottom\nload 3000 N on p.b.top toward +z\ncheck stress(p) <= 60 MPa\n",
        61.0 + y + x, 60.0 + y, round.join(", "), 60.0 - y, 59.0 - y - x
    ));
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let d = &m.checks[0].detail;
    let got = d.split("stress(p) is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"));
    assert!((158.0..182.0).contains(&got), "{got} MPa: {d}");
}

/// The same with so short an arc between the kinks (34 degrees) that what was left out for either met: 46 MPa. Smooth it has 160.
#[test]
fn a_short_round_between_two_kinks_is_judged() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let m = evaluate("part p material s355 {\n  b = box(30, 4, h: 120) at {x: 15, y: 0, z: 0}\n  n = cut polygon([-1, 69.824452], [4.956305, 60.292372], spline([4.970678, 60.240382], [4.982228, 60.187693], [4.990919, 60.134458], [4.996728, 60.080832], [4.999636, 60.026970], [4.999636, 59.973030], [4.996728, 59.919168], [4.990919, 59.865542], [4.982228, 59.812307], [4.970678, 59.759618]), [4.956305, 59.707628], [-1, 50.175548], h: 4) at {x: 0, y: 2, z: 0} along -y\n}\nfixed p.b.bottom\nload 3000 N on p.b.top toward +z\ncheck stress(p) <= 60 MPa\n");
    let d = &m.checks[0].detail;
    let got = d.split("stress(p) is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"));
    assert!((150.0..182.0).contains(&got), "{got} MPa: {d}");
}

/// The same at a round of 0.05 mm, which no mesh fits: solved on elements as flat as the nick, it ran for hours, or read 3 GPa for 1.2.
#[test]
fn a_nick_no_mesh_fits_is_told_with_its_place() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let d = nicked(0.05, 0.0002);
    assert!(d.contains("a strip of its surface is only") && d.contains("near (4, ") && d.contains("no mesh fits that"), "{d}");
}

/// What a rigid clamp does to a thin or hollow end is no more than statics have the whole section carry there, with what von
/// Mises makes of the pull along the edge. By hand: a flat bar and a wide plate of 100 MPa, a leaf spring of 469, a square
/// tube of 52.2, that read 115, 111, 551 and 64.
#[test]
fn a_thin_or_hollow_held_end_is_judged_by_what_its_section_carries() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let of = |what: &str, src: &str, hand: f64, over: f64| {
        let m = evaluate(&format!("part p material steel {{\n{src}\ncheck stress(p) <= 5 MPa\n"));
        assert_eq!(m.errors(), 0, "{what}: {:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let d = &m.checks[0].detail;
        let v = d.split("stress(p) is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{what}: {d}"));
        assert!((0.96 * hand..over * hand).contains(&v), "{what}: {v} for {hand}: {d}");
    };
    of("flat bar", "  b = box(40, 4, h: 60)\n}\nfixed p.b.bottom\nload 177.78 N on p.b.top toward +y", 100.0, 1.06);
    of("wide plate", "  b = box(80, 4, h: 60)\n}\nfixed p.b.bottom\nload 355.56 N on p.b.top toward +y", 100.0, 1.06);
    of("leaf", "  b = box(60, 12, h: 0.8) at {x: 30, y: 0, z: 0}\n}\nfixed p.b.side(-x)\nload 10 N on p.b.side(+x) toward -z", 468.8, 1.06);
    of("square tube", "  b = box(300, 40, h: 60) at {x: 150, y: 0, z: 0}\n  c = cut box(300, 32, h: 52) at {x: 150, y: 0, z: 4}\n}\nfixed p.b.side(-x)\nload 2000 N on p.b.side(+x) toward -z", 52.2, 1.10);
}

/// A thin printed strap that is only pulled does not buckle, and its strength is proven.
#[test]
fn a_pulled_strap_is_not_unproven_for_its_buckling() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let m = evaluate("printer { material: PETG }\npart strap {\n  body = box(80, 15, h: 1.5) at {x: 40, y: 0, z: 0}\n}\nfixed strap.body.side(-x)\nload 250 N on strap.body.side(+x) toward +x\ncheck safety_factor(strap) >= 3.56\n");
    assert_eq!(m.errors(), 0);
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
}

/// A plywood arm held at its end, by beam theory: a short one goes by its plies sliding over each other (1.5 V / A), a long
/// one by bending.
#[test]
fn a_held_plywood_arm_is_judged_as_a_beam_is() {
    let _one = ploceus_eval::sim::fea::test_turn();
    for (l, by, hand, off) in [(60.0, "its plies sliding", 2.22 / (1.5 * 1000.0 / 1080.0), 0.07), (120.0, "along the sheet", 35.0 / (6.0 * 1000.0 * 120.0 / (60.0 * 324.0)), 0.03)] {
        let m = evaluate(&format!("part arm material plywood made: cut {{\n  b = box(x: {l}, y: 60, z: 18) at {{x: {}, y: 0, z: 0}}\n}}\nfixed arm.b.side(-x)\nload 1000 N on arm.b.side(+x) toward -z\ncheck safety_factor(arm) >= 1\n", l / 2.0));
        assert_eq!(m.errors(), 0);
        let d = &m.checks[0].detail;
        let v = d.split("safety_factor(arm) is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"));
        assert!((v / hand - 1.0).abs() < off && d.contains(by), "{v} for {hand}: {d}");
    }
}

/// Where the load itself pulls one place of a held edge harder than the rest, all of it counts, and is not taken for what
/// the clamp does. Against thin plates worked out with conforming elements (which give a clamped square plate 19.21 where
/// the handbook has 19.24): a plate pushed at one spot reads up to nearly three times what its whole section says.
#[test]
fn a_load_near_one_spot_of_a_held_edge_counts_in_full() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let of = |src: &str, what: &str| {
        let m = evaluate(src);
        assert_eq!(m.errors(), 0, "{src}");
        let d = &m.checks[0].detail;
        d.split(what).nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
    };
    // (The highest is 4 mm from its side: 19.4 MPa, a factor of 1.55, or 1.67 as a thick plate. Read 10 mm off its side it was 1.82.)
    let printed = of("printer { material: PLA, infill: 100 }\npart p {\n  rod = box(80, 4, h: 40)\n}\nfixed p.rod.bottom\nload 40 N at {x: 38, y: -2, z: 36} toward +y\ncheck safety_factor(p) >= 1.95\n", "safety_factor(p) is ");
    assert!((1.5..1.72).contains(&printed), "{printed}");
    // (95 as a thin plate, 90 as a thick one; it was 78.5, and passed. Twice as long: 117; it was 101.)
    for (long, least, most) in [(40.0, 88.0, 99.0), (80.0, 111.0, 122.0)] {
        let corner = of(&format!("part p material steel {{\n  rod = box(80, 4, h: {long})\n}}\nfixed p.rod.bottom\nload 200 N at {{x: 38, y: -2, z: {}}} toward +y\ncheck stress(p) <= 60 MPa\n", long - 4.0), "stress(p) is ");
        assert!((least..most).contains(&corner), "{long} long: {corner}");
    }
    let middle = of("part p material steel {\n  rod = box(80, 4, h: 40)\n}\nfixed p.rod.bottom\nload 200 N at {x: 0, y: -2, z: 36} toward +y\ncheck stress(p) <= 60 MPa\n", "stress(p) is ");
    assert!((0.96 * 44.3..1.05 * 44.3).contains(&middle), "{middle}");
    let round = of("part p material steel {\n  plate = box(100, 100, h: 4)\n}\nfixed p.plate.side(-x), p.plate.side(+x), p.plate.side(-y), p.plate.side(+y)\npressure 0.1 MPa on p.plate.top\ncheck stress(p) <= 18 MPa\n", "stress(p) is ");
    assert!((0.96 * 19.24..1.05 * 19.24).contains(&round), "{round}");
}

/// The tips of an I-beam's flanges, where it is held and bent the weak way: 100 MPa by M c / I. They were passed over, and
/// the answer was what the first spot clear of the held face had, 83 to 92 MPa.
#[test]
fn the_tips_of_a_held_flange_are_judged() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let m = evaluate("part p material steel {\n  web = box(4, 40, h: 160)\n  top = add box(40, 4, h: 160) at {x: 0, y: 22, z: 0}\n  bot = add box(40, 4, h: 160) at {x: 0, y: -22, z: 0}\n}\nfixed p.web.bottom, p.top.bottom, p.bot.bottom\nload 1346 N on p.web.top, p.top.top, p.bot.top toward +x\ncheck stress(p) <= 93 MPa\n");
    assert_eq!(m.errors(), 0);
    let d = &m.checks[0].detail;
    let v = d.split("stress(p) is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"));
    assert!((97.0..105.0).contains(&v), "{v}: {d}");
}

/// A held end carries at least what the force and the moment through its section give, by M c / I: a round bar 100 MPa (it
/// read 97.5), and a cone held at its small end 25.5 (it read 22.9). A square bar bent two ways at once has 150 in one corner
/// of its root, which no way through its walls comes to (132).
#[test]
fn a_held_end_carries_no_less_than_its_whole_section_does() {
    let _one = ploceus_eval::sim::fea::test_turn();
    for (what, src, hand, off) in [
        ("round", "  c = cylinder(d: 20, h: 160)\n}\nfixed p.c.bottom\nload 490.87 N on p.c.top toward +x", 100.0, 0.98),
        ("cone", "  c = cone(d1: 20, d2: 40, h: 30)\n  cap = add cylinder(d: 40, h: 10) at {z: 30}\n}\nfixed p.c.bottom\nload 500 N on p.cap.top toward +x", 25.5, 0.94),
        ("bent two ways", "  b = box(20, 20, h: 120)\n}\nfixed p.b.bottom\nload 1111.1 N on p.b.top toward +x\nload 555.56 N on p.b.top toward +y", 150.0, 0.97),
    ] {
        let m = evaluate(&format!("part p material steel {{\n{src}\ncheck stress(p) <= 60 MPa\n"));
        assert_eq!(m.errors(), 0, "{what}");
        let d = &m.checks[0].detail;
        let v = d.split("stress(p) is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{what}: {d}"));
        assert!((off * hand..1.05 * hand).contains(&v), "{what}: {v} for {hand}: {d}");
    }
}

/// A bar held by a mitred end is given no hand formula: cut level with that end it had 9.67 MPa, where it has 18.
#[test]
fn a_mitred_end_has_no_beam_formula() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let m = evaluate("part p material steel {\n  bar = polygon([0,0],[100,0],[100,10],[10,10], h: 30)\n}\nfixed p.bar.side(4)\nload 100 N on p.bar.side(+x) toward -y\ncheck stress(p) <= 60 MPa\n");
    assert_eq!(m.errors(), 0);
    let d = &m.checks[0].detail;
    assert!(d.contains("degrees from square to the face it is held by") && !d.contains("the reduced model"), "{d}");
}

/// Nor is a wide shelf pushed at one spot close by: a beam has 33.7 MPa where thin plate theory has 42 to 44. Pushed as far out
/// as it is wide it is one.
#[test]
fn a_wide_shelf_pushed_at_one_spot_has_no_beam_formula() {
    let _one = ploceus_eval::sim::fea::test_turn();
    for (long, beam) in [(40, false), (80, true)] {
        let m = evaluate(&format!("part p material steel {{\n  rod = box(80, 4, h: {long})\n}}\nfixed p.rod.bottom\nload 200 N at {{x: 0, y: -2, z: {}}} toward +y\ncheck stress(p) <= 100 MPa\n", long - 4));
        assert_eq!(m.errors(), 0);
        let d = &m.checks[0].detail;
        assert_eq!((d.contains("cantilever beam"), d.contains("flat plate")), (beam, !beam), "{long}: {d}");
    }
}

/// A thin tube on a thick foot of its own part: the foot keeps it from getting narrower, and its wall bends for that just there.
/// That carries nothing, and is over once the metal gives a little: what counts is M c / I, 163.6 MPa. (It read 225.)
#[test]
fn a_tube_on_a_thick_foot_is_judged_by_what_it_carries() {
    let read = {
        let m = evaluate("part stand material s235 {\n  foot = box(60, 60, h: 16)\n  col = add tube(od: 25, id: 21, h: 180) at {x: 0, y: 0, z: 16}\n}\nfixed stand.foot.bottom\nload 700 N on stand.col.top toward +y\ncheck stress(stand) <= 235 MPa\n");
        assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let d = m.checks[0].detail.clone();
        d.split("is ").nth(1).unwrap_or_else(|| panic!("{d}")).chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse::<f64>().unwrap_or_else(|_| panic!("{d}"))
    };
    assert!((158.0..177.0).contains(&read), "{read}");
}

/// The same with a groove round it just above the foot: what the foot makes of the wall ends where the wall changes. The bending in the
/// groove is 2300 N x 53.5 mm x 11.96 mm / 6523 mm4 = 226 MPa, and the groove's own peak 1.22 times that by plane finite elements
/// round the axis (276). It passed at 185, by the section at the foot.
#[test]
fn a_groove_just_above_a_thick_foot_counts_for_itself() {
    let m = evaluate("part stand material s235 {\n  foot = box(44, 44, h: 10)\n  col = add revolve(polygon([10.5, 0], [12.5, 0], [12.5, 3], [11.8, 6.5, r: 8], [12.5, 10], [12.5, 60], [10.5, 60])) at {x: 0, y: 0, z: 10}\n}\nfixed stand.foot.bottom\nload 2300 N on stand.col.top toward +y\ncheck stress(stand) <= 235 MPa\ncheck stress(stand) >= 255 MPa\ncheck stress(stand) <= 295 MPa\n");
    let ok: Vec<Option<bool>> = m.checks.iter().map(|c| c.pass).collect();
    assert_eq!(ok, [Some(false), Some(true), Some(true)], "{:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
}
