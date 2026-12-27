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
    let after = c.detail.split(" is ").nth(1).or_else(|| c.detail.split("not proven: ").nth(1)).unwrap_or_else(|| panic!("no value in {}", c.detail));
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
    let over = &ask(10.0, &[&format!("stress(a) <= {:.3} MPa", 0.97 * v)])[0];
    assert_eq!(over.pass, Some(false), "{}", over.detail);
    let clear = &ask(10.0, &[&format!("stress(a) <= {:.3} MPa", 1.3 * v)])[0];
    assert_eq!(clear.pass, Some(true), "{}", clear.detail);
}

/// A box with something warm in it, and one with openings: what is asked of it.
fn warm(asks: &str) -> Vec<ploceus_eval::CheckReport> {
    evaluate(&format!("part board material PETG {{ b = box(40, 30, h: 4) at {{z: 5}} }}\npart base material PETG {{ b = box(60, 50, h: 5) }}\nheat 2 W in board\n{asks}")).checks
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
    assert!(c.pass == Some(true) && c.detail.contains("a coarser grid says the same within"), "{}", c.detail);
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
    // A quarter of a turn (all but the last fiftieth) at a turn a minute.
    assert!(c.pass == Some(true) && (t - 0.98 * 15.0).abs() < 0.3, "{}", c.detail);
}

/// One bolted down by a third screw near where it lifted: rounds solved too roughly to have felt the load
/// turned hundreds of points over, exact ones turned them back, and there was no answer.
#[test]
#[ignore = "nightly: minutes of contact"]
fn what_three_screws_hold_down_settles() {
    let _g = alone();
    let at = "{x: -20, y: -10}, {x: -20, y: 10}, {x: 22, y: 0}";
    let m = evaluate(&format!(
        "part base material PETG {{\n  block = box(60, 40, h: 12)\n  pilots = cut hole(d: 3.3, depth: 10) on block.top at {at}\n}}\npart arm material PETG {{\n  bar = box(100, 40, h: 6) at {{x: 20, y: 0, z: 12}}\n  screws = cut hole(M4 clearance) on bar.top at {at} through\n}}\nfixed base.block.bottom\nload 25 N on arm.bar.side(+x) toward +z\ncheck joint_gap(arm, base) <= 0.1 mm\n"
    ));
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
}

fn strut(by: f64) -> f64 {
    let (w, t, od, id, h) = (48.18766 * by, 16.06255 * by, 16.06255 * by, 11.24379 * by, 187.21812 * by);
    let m = evaluate(&format!(
        "part foot material ss304 {{ b = box({w}, {w}, h: {t}) }}\npart rod material ss304 {{ r = tube(od: {od}, id: {id}, h: {h}) at {{x: 0, y: 0, z: {t}}} along +z }}\npart cap material ss304 {{ b = box({w}, {w}, h: {t}) at {{x: 0, y: 0, z: {}}} }}\nfixed foot.b.bottom\nload {} N on cap.b.top toward -z\ncheck assembly_safety(rod, glued: true) >= 9\n",
        t + h,
        19231.46787 * by * by
    ));
    value(&m.checks[0])
}

/// The depth a stress is read at beside a tube's end was measured into the air inside it or through its
/// wall by how its facets lay: twice as large and loaded to match, it held half as much.
#[test]
#[ignore = "nightly: minutes of solving"]
fn a_tube_twice_as_large_holds_four_times_as_much() {
    let _g = alone();
    let (one, two) = (strut(1.0), strut(2.0));
    assert!((two / one - 1.0).abs() < 0.08, "{one} and {two}");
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
