//! What a strength check says hangs on the design and nothing else: not on its limit, on the checks
//! beside it or on their order. A limit kept by less than the figure may be off by is not a pass.

use ploceus_eval::{CheckReport, evaluate};

/// An L of plastic, sharp inside, pushed down at its tip: no clean beam.
const L: &str = "part a material PLA print: -y {\n  up = box(6, 20, h: 50)\n  out = add box(34, 20, h: 6) at {x: 20, y: 0, z: 0}\n}\nfixed a.up.top\nload LOAD N on a.out.side(+x) toward -z\n";

fn alone() -> std::sync::MutexGuard<'static, ()> {
    let g = ploceus_eval::sim::fea::test_turn();
    ploceus_eval::sim::fea::set_cache_dir(None);
    ploceus_eval::sim::fea::clear_memo();
    g
}

fn ask(load: f64, checks: &[&str]) -> Vec<CheckReport> {
    ploceus_eval::sim::fea::clear_memo();
    let src = format!("{}{}", L.replace("LOAD", &load.to_string()), checks.iter().map(|c| format!("check {c}\n")).collect::<String>());
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    m.checks.clone()
}

fn value(c: &CheckReport) -> f64 {
    let after = c.detail.split(" It is ").nth(1).or_else(|| c.detail.split(" is ").nth(1)).or_else(|| c.detail.split("not proven: ").nth(1)).unwrap_or_else(|| panic!("no value in {}", c.detail));
    after.chars().take_while(|x| x.is_ascii_digit() || *x == '.').collect::<String>().parse().unwrap_or_else(|_| panic!("{}", c.detail))
}

#[test]
fn the_figure_does_not_hang_on_its_limit() {
    let _g = alone();
    let at: Vec<f64> = ["1", "8", "60"].iter().map(|l| value(&ask(10.0, &[&format!("stress(a) <= {l} MPa")])[0])).collect();
    assert!(at.iter().all(|v| *v == at[0]), "{at:?}");
}

#[test]
fn nor_on_the_checks_beside_it() {
    let _g = alone();
    let (s, d) = ("stress(a) <= 60 MPa", "deflection(a) <= 9 mm");
    let (one, two, back) = (ask(10.0, &[s]), ask(10.0, &[s, d]), ask(10.0, &[d, s]));
    assert_eq!(value(&one[0]), value(&two[0]));
    assert_eq!((value(&two[0]), value(&two[1])), (value(&back[1]), value(&back[0])));
}

#[test]
fn twice_the_load_is_twice_the_stress() {
    let _g = alone();
    let checks = ["stress(a) <= 90 MPa", "deflection(a) <= 90 mm", "safety_factor(a) >= 0.1"];
    let (a, b) = (ask(5.0, &checks), ask(10.0, &checks));
    for (k, want) in [(0, 2.0), (1, 2.0), (2, 0.5)] {
        let got = value(&b[k]) / value(&a[k]);
        assert!((got / want - 1.0).abs() < 0.02, "{}: {got} times", checks[k]);
    }
}

#[test]
fn a_limit_kept_by_a_hair_is_not_proven() {
    let _g = alone();
    let v = value(&ask(10.0, &["stress(a) <= 60 MPa"])[0]);
    let near = &ask(10.0, &[&format!("stress(a) <= {:.3} MPa", 1.01 * v)])[0];
    assert!(near.pass.is_none() && near.detail.contains("not proven") && near.detail.contains("more room"), "{}", near.detail);
    let over = &ask(10.0, &[&format!("stress(a) <= {:.3} MPa", 0.95 * v)])[0];
    assert_eq!(over.pass, Some(false), "{}", over.detail);
    let clear = &ask(10.0, &[&format!("stress(a) <= {:.3} MPa", 1.3 * v)])[0];
    assert_eq!(clear.pass, Some(true), "{}", clear.detail);
}

/// A box with something warm in it, and one with openings: what is asked of it.
fn warm(asks: &str) -> Vec<ploceus_eval::CheckReport> {
    evaluate(&format!("printer {{ infill: 100 }}\npart board material PETG {{ b = box(40, 30, h: 4) at {{z: 5}} }}\npart base material PETG {{ b = box(60, 50, h: 5) }}\nheat 2 W in board\n{asks}")).checks
}

/// The temperature a check's line gives.
fn degrees(c: &ploceus_eval::CheckReport) -> f64 {
    c.detail.split("temperature is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or_else(|| panic!("no value: {}", c.detail))
}

/// A temperature kept by less than its grid may be off by is not proven to be kept; with room it is.
#[test]
fn a_temperature_kept_by_a_hair_is_not_proven() {
    let c = warm("check temperature(board) <= 500 degC\n").remove(0);
    let t = degrees(&c);
    assert!(c.pass == Some(true) && c.detail.contains("good to"), "{}", c.detail);
    let c = warm(&format!("check temperature(board) <= {} degC\ncheck temperature(board) <= {} degC\ncheck temperature(board) <= {} degC\n", t + 0.051, t + 5.0, t - 5.0));
    assert_eq!(c.iter().map(|c| c.pass).collect::<Vec<_>>(), [None, Some(true), Some(false)], "{c:?}");
    assert!(c[0].detail.starts_with("not proven"), "{}", c[0].detail);
}

/// How long it takes to warm is as sure as the temperatures are.
#[test]
fn a_time_to_warm_is_as_sure_as_the_temperatures() {
    let c = warm("check heating_time(board, to: 30 degC) >= 1 s\ncheck heating_time(board, to: 30 degC) <= 100 h\n");
    assert!(c.iter().all(|c| c.pass == Some(true)), "{c:?}");
}

/// A slow motor takes its time: it is not said to stall because it was not waited for.
#[test]
fn a_slow_motor_gets_there() {
    let _g = alone();
    let c = evaluate("part post material PLA fixed { b = box(20, 20, h: 40) }\npart arm material PLA {\n  b = box(60, 8, h: 8) at {x: 45, y: 0, z: 30}\n}\nassembly { arm hinge +z at {x: 12, y: 0, z: 0} range [0, 90] }\ncheck drive_time(arm, motor: 2 N*m, speed: 1 rpm) <= 20 s\n").checks.remove(0);
    let t: f64 = c.detail.split("drive_time is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or(0.0);
    // A quarter of a turn at a turn a minute.
    assert!(c.pass == Some(true) && (t - 15.0).abs() < 0.1, "{}", c.detail);
}

/// One bolted down by a third screw near where it lifted: rounds solved too roughly to have felt the load
/// turned hundreds of points over, exact ones turned them back, and there was no answer.
#[test]
#[ignore = "nightly: minutes of contact"]
fn what_three_screws_hold_down_settles() {
    let _g = alone();
    let at = "{x: -20, y: -10}, {x: -20, y: 10}, {x: 22, y: 0}";
    let m = evaluate(&format!(
        "printer {{ walls: 2, infill: 100 }}\npart base material PETG {{\n  block = box(60, 40, h: 12)\n  pilots = cut hole(d: 3.3, depth: 10) on block.top at {at}\n}}\npart arm material PETG {{\n  bar = box(100, 40, h: 6) at {{x: 20, y: 0, z: 12}}\n  screws = cut hole(M4 clearance) on bar.top at {at} through\n}}\nfixed base.block.bottom\nload 25 N on arm.bar.side(+x) toward +z\ncheck joint_gap(arm, base) <= 0.1 mm\n"
    ));
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
}

fn strut(by: f64, limit: f64) -> (f64, Option<bool>) {
    let (w, t, od, id, h) = (48.18766 * by, 16.06255 * by, 16.06255 * by, 11.24379 * by, 187.21812 * by);
    let m = evaluate(&format!(
        "part foot material ss304 {{ b = box({w}, {w}, h: {t}) }}\npart rod material ss304 {{ r = tube(od: {od}, id: {id}, h: {h}) at {{x: 0, y: 0, z: {t}}} along +z }}\npart cap material ss304 {{ b = box({w}, {w}, h: {t}) at {{x: 0, y: 0, z: {}}} }}\nglue foot to rod 400 MPa\nglue rod to cap 400 MPa\nfixed foot.b.bottom\nload {} N on cap.b.top toward -z\ncheck assembly_safety(rod, glued: true) >= {limit}\n",
        t + h,
        19231.46787 * by * by
    ));
    (value(&m.checks[0]), m.checks[0].pass)
}

/// The depth a stress is read at beside a tube's end was measured into the air inside it or through its
/// wall by how its facets lay: twice as large and loaded to match, it held half as much.
#[test]
#[ignore = "nightly: minutes of solving"]
fn a_tube_twice_as_large_holds_four_times_as_much() {
    let _g = alone();
    // (It is all but at its limit, and what is right beside its glued end takes more elements to settle than
    // there is room for: either they agree, or it says so.)
    let ((one, holds), (two, too)) = (strut(1.0, 0.8), strut(2.0, 0.8));
    assert!((two / one - 1.0).abs() < 0.08 || holds.is_none() && too.is_none(), "{one} {holds:?} and {two} {too:?}");
    assert_eq!((strut(1.0, 9.0).1, strut(2.0, 9.0).1), (Some(false), Some(false)));
}

/// Bent levers off a hub, as drawn and turned a quarter: what is a corner and what a hole was read off
/// facets, which lie otherwise once turned.
#[test]
#[ignore = "nightly: minutes of solving"]
fn a_lever_turned_a_quarter_holds_as_much() {
    let _g = alone();
    let held = |turned: bool| {
        let at = |x: f64, y: f64| if turned { (-y, x) } else { (x, y) };
        let sized = |x: f64, y: f64| if turned { format!("{y}, {x}") } else { format!("{x}, {y}") };
        let ways = if turned { ["-x", "+y"] } else { ["+y", "+x"] };
        let (long, short, far, up) = (at(39.6, 0.0), at(0.0, 22.0), at(79.2, 0.0), at(0.0, 43.9));
        let m = evaluate(&format!(
            "part rocker material steel {{\n  hub = cylinder(d: 33.6, h: 24.9)\n  long = add box({}, h: 15.6) at {{x: {}, y: {}, z: 0}}\n  short = add box({}, h: 15.6) at {{x: {}, y: {}, z: 0}}\n  tip = add cylinder(d: 19.5, h: 15.6) at {{x: {}, y: {}, z: 0}}\n  end = add cylinder(d: 19.5, h: 15.6) at {{x: {}, y: {}, z: 0}}\n  pivot = cut cylinder(d: 18.7, h: 93) at {{x: 0, y: 0, z: -31}}\n  rod_eye = cut cylinder(d: 8.9, h: 93) at {{x: {}, y: {}, z: -31}}\n  damper_eye = cut cylinder(d: 8.9, h: 93) at {{x: {}, y: {}, z: -31}}\n}}\nfixed rocker.pivot\nload 1591 N on rocker.rod_eye toward {}\nload 2871 N on rocker.damper_eye toward {}\ncheck safety_factor(rocker) >= 9\n",
            sized(79.2, 10.65), long.0, long.1, sized(10.65, 43.9), short.0, short.1, far.0, far.1, up.0, up.1, far.0, far.1, up.0, up.1, ways[0], ways[1]
        ));
        assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        value(&m.checks[0])
    };
    let (one, two) = (held(false), held(true));
    assert!((two / one - 1.0).abs() < 0.08, "{one} and {two}");
}

/// A link on a pin in a fork, `s` times as large and pulled `s * s` times as hard: how much more it holds.
fn pinned(turned: bool, s: f64) -> f64 {
    let at = |x: f64, y: f64, z: f64| if turned { format!("{{x: {}, y: {}, z: {}}}", -y * s, x * s, z * s) } else { format!("{{x: {}, y: {}, z: {}}}", x * s, y * s, z * s) };
    let sized = |x: f64, y: f64, h: f64| if turned { format!("box({}, {}, h: {})", y * s, x * s, h * s) } else { format!("box({}, {}, h: {})", x * s, y * s, h * s) };
    let bar = |long: f64| format!("cylinder(d: {}, h: {}) at {} along {}", 8.4 * s, long * s, at(0.0, -0.5 * long, 13.5), if turned { "-x" } else { "+y" });
    let [root, tip, pull] = if turned { ["-y", "+y", "+y"] } else { ["-x", "+x", "+x"] };
    let m = evaluate(&format!(
        "part fork material al6061 {{\n  back = {} at {}\n  near = add {} at {}\n  far = add {} at {}\n  eye = cut {}\n}}\npart pin material steel {{\n  p = {}\n}}\npart link material al6061 {{\n  b = {} at {}\n  eye = cut {}\n}}\nfixed fork.back.side({root})\nload {} N on link.b.side({tip}) toward {pull}\ncheck assembly_safety(link) >= 1.5\n",
        sized(8.4, 21.6, 27.0), at(-16.0, 0.0, 0.0), sized(26.2, 6.2, 27.0), at(0.4, -7.7, 0.0), sized(26.2, 6.2, 27.0), at(0.4, 7.7, 0.0), bar(60.0), bar(21.6),
        sized(67.0, 9.0, 20.0), at(28.0, 0.0, 3.5), bar(36.0), 2600.0 * s * s
    ));
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    value(&m.checks[0])
}

/// Its pin rode on the corners of its hole's facets: turned a quarter it held a third of what it did as
/// drawn, and twice as large a hundredth.
#[test]
#[ignore = "nightly: minutes of solving"]
fn a_pinned_link_holds_as_much_turned() {
    let _g = alone();
    let (one, two) = (pinned(false, 1.0), pinned(true, 1.0));
    assert!((two / one - 1.0).abs() < 0.05, "{one} and {two}");
}

#[test]
#[ignore = "nightly: minutes of solving"]
fn a_pinned_link_holds_as_much_at_any_size() {
    let _g = alone();
    let (one, two) = (pinned(false, 1.0), pinned(false, 3.0));
    assert!((two / one - 1.0).abs() < 0.05, "{one} and {two}");
}

/// The most stressed place of a bracket held by the whole back of its leg is the root of its arm, just past
/// the rim of what holds it: 100 N at 52 mm from the leg over 25 x 3 mm bend it by 139 MPa there.
#[test]
fn the_root_of_an_arm_is_not_left_out_beside_a_held_face() {
    let _g = alone();
    let m = evaluate("part bracket material al6061 {\n  leg = box(3, 25, h: 50) at {x: 21.5, y: 0, z: 0}\n  arm = add box(60, 25, h: 3) at {x: 50, y: 0, z: 0}\n}\nfixed bracket.leg.side(-x)\nload 100 N at {x: 75, y: 0, z: 3} toward -z\ncheck stress(bracket) <= 276 MPa\n");
    let v = value(&m.checks[0]);
    assert!((125.0..155.0).contains(&v), "{}", m.checks[0].detail);
}

/// A 4 mm pin with a tenth of a millimetre of play in its holes, 100 N on the link in its middle: bent between
/// the fork's cheeks, 44 mm apart, it is at 163 MPa by hand and a little less held in its holes. What touched
/// was looked for in circles, and there was no answer.
#[test]
#[ignore = "nightly: minutes of contact"]
fn a_pin_with_play_finds_its_place() {
    let _g = alone();
    let m = evaluate("part fork material al6061 {\n  back = box(60, 25, h: 10) at {x: 0, y: 0, z: 30}\n  near = add box(8, 25, h: 35) at {x: -26, y: 0, z: 0}\n  far = add box(8, 25, h: 35) at {x: 26, y: 0, z: 0}\n  eye = cut cylinder(d: 4.1, h: 80) at {x: -40, y: 0, z: 10} along +x\n}\npart rod material \"steel S235\" {\n  p = cylinder(d: 4, h: 64) at {x: -32, y: 0, z: 10} along +x\n}\npart link material al6061 {\n  b = box(6, 20, h: 60) at {x: 0, y: 0, z: -40}\n  eye = cut cylinder(d: 4.1, h: 20) at {x: -10, y: 0, z: 10} along +x\n}\nfixed fork.back.top\nload 100 N on link.b.bottom toward -z\ncheck assembly_safety(rod) >= 1\n");
    let v = value(&m.checks[0]);
    assert!(m.checks[0].pass == Some(true) && (235.0 / 163.0..235.0 / 135.0).contains(&v), "{}", m.checks[0].detail);
}

/// A lid on two screws at one end, lifted at the other: it peels open by a strip a round, seventy of them.
#[test]
#[ignore = "nightly: minutes of contact"]
fn a_lid_that_peels_open_is_answered() {
    let _g = alone();
    let m = evaluate("printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart base {\n  block = box(60, 40, h: 12)\n  pilots = cut hole(d: 3.3, depth: 10) on block.top at {x: -20, y: -10}, {x: -20, y: 10}\n}\npart arm {\n  bar = box(100, 40, h: 6) at {x: 20, y: 0, z: 12}\n  screws = cut hole(M4 clearance) on bar.top at {x: -20, y: -10}, {x: -20, y: 10} through\n}\nfixed base.block.bottom\nload 25 N on arm.bar.side(+x) toward +z\ncheck assembly_safety(arm) >= 1.5\n");
    assert!(m.checks[0].pass == Some(true), "{}", m.checks[0].detail);
}
