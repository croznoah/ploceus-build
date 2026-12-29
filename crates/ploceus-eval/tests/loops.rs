//! Closed kinematic loops in the assembly language: a part's second joint line joins it to a
//! second part, and the loop is traced from its driver (four-bars, slider-cranks), checked
//! against the closed forms.

use ploceus_eval::{Model, evaluate};
use ploceus_sim::kinematics::FourBar;
use std::f64::consts::PI;

fn note<'a>(m: &'a Model, start: &str) -> &'a str {
    m.notes.iter().find(|n| n.starts_with(start)).unwrap_or_else(|| panic!("no `{start}` note in {:#?}\n{:#?}", m.notes, m.diags))
}
fn codes(m: &Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}
fn diag<'a>(m: &'a Model, code: &str) -> &'a ploceus_lang::Diag {
    m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("no {code} in {:#?}", m.diags))
}
/// The two numbers after `key` (`ranges -15.3° to 43.9°`).
fn range_after(s: &str, key: &str) -> (f64, f64) {
    let i = s.find(key).unwrap_or_else(|| panic!("no `{key}` in {s}")) + key.len();
    let nums: Vec<f64> = s[i..]
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter(|w| !w.is_empty() && w != &"-" && w != &".")
        .take(2)
        .map(|w| w.parse().unwrap())
        .collect();
    (nums[0], nums[1])
}
fn num_after(s: &str, key: &str) -> f64 {
    range_after(&format!("{s} 0"), key).0
}

/// Pivots (0, 0) and (40, 0); crank 15 up to (0, 15), coupler to (40, 35), rocker 35.
fn four_bar(extra: &str, base: &str) -> String {
    format!(
        "part base material PLA {{\n  plate = box(70, 20, h: 3) at {{x: 20, y: -14, z: -3}}\n{base}}}\npart crank material PLA {{\n  arm = box(6, 21, h: 4) at {{x: 0, y: 7.5, z: 0}}\n}}\npart rocker material PLA {{\n  arm = box(6, 41, h: 4) at {{x: 40, y: 17.5, z: 0}}\n}}\npart coupler material PLA {{\n  bar = polygon([-3, 13], [3, 12], [43, 32], [37, 38], h: 4) at {{z: 4}}\n}}\nassembly {{\n  crank hinge +z at {{x: 0, y: 0}} range [0, 360]\n  coupler hinge +z at {{x: 0, y: 15}} on crank\n  rocker hinge +z at {{x: 40, y: 0}}\n  coupler hinge +z at {{x: 40, y: 35}} on rocker\n}}\n{extra}"
    )
}

/// The rocker's swing over a full turn of the crank from the closed form, relative to where it
/// is built, on the branch it is built in.
fn rocker_swing(fb: &FourBar, crank0: f64, rocker0: f64) -> (f64, f64) {
    let open = fb.rocker_angle(crank0, true).is_some_and(|r| (r - rocker0).abs() < 1e-6);
    let wrap = |a: f64| (a + PI).rem_euclid(2.0 * PI) - PI;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for k in 0..=3600 {
        let t = crank0 + 2.0 * PI * k as f64 / 3600.0;
        let r = fb.rocker_angle(t, open).unwrap();
        let d = wrap(r - rocker0).to_degrees();
        lo = lo.min(d);
        hi = hi.max(d);
    }
    (lo, hi)
}

#[test]
fn a_crank_rocker_four_bar_matches_its_closed_form() {
    let src = four_bar("", "");
    let t = std::time::Instant::now();
    let m = evaluate(&src);
    let ms = t.elapsed().as_millis();
    assert_eq!(m.errors(), 0, "{:#?}", m.diags);
    assert!(!codes(&m).iter().any(|c| c.starts_with("W07")), "{:#?}", m.diags);
    let n = note(&m, "mechanism: closed loop");
    assert!(n.contains("`crank` turns all the way round"), "{n}");
    let fb = FourBar { ground: 40.0, crank: 15.0, coupler: (40f64 * 40.0 + 20.0 * 20.0).sqrt(), rocker: 35.0 };
    assert!(n.contains("frame 40 mm, `crank` 15 mm, `coupler` 44.72 mm, `rocker` 35 mm: a Grashof crank-rocker"), "{n}");
    // The rocker's swing, against the closed form (built at 90°, the crank at 90°).
    let (lo, hi) = range_after(n, "`rocker` ranges ");
    let (clo, chi) = rocker_swing(&fb, PI / 2.0, PI / 2.0);
    assert!((lo - clo).abs() < 0.3 && (hi - chi).abs() < 0.3, "rocker {lo}..{hi}, closed form {clo}..{chi}: {n}");
    // Its dead points (the rocker turning back) where crank and coupler line up.
    let toggles: Vec<f64> = fb.toggle_cranks(true).into_iter().chain(fb.toggle_cranks(false)).map(|(t, _)| (t.to_degrees() - 90.0).rem_euclid(360.0)).collect();
    let back = &n[n.find("`rocker` ranges").unwrap()..];
    let back = &back[..back.find(';').map(|i| back[i + 1..].find(';').map_or(back.len(), |j| i + 1 + j)).unwrap_or(back.len())];
    for key in ["at `crank` = "] {
        let mut rest = back;
        let mut found = 0;
        while let Some(i) = rest.find(key) {
            let v = num_after(&rest[i..], key);
            assert!(toggles.iter().any(|t| (t - v).abs() < 3.5), "dead point at crank {v} not among the closed form's {toggles:?}: {n}");
            found += 1;
            rest = &rest[i + key.len()..];
        }
        assert_eq!(found, 2, "{back}");
    }
    // Worst transmission angle against the closed form.
    let mut mu = f64::INFINITY;
    for k in 0..3600 {
        if let Some(a) = fb.transmission_angle(2.0 * PI * k as f64 / 3600.0) {
            mu = mu.min(a.min(PI - a).to_degrees());
        }
    }
    let got = num_after(n, "worst transmission angle at `coupler on rocker` ");
    assert!((got - mu).abs() < 1.0, "transmission {got} vs {mu}: {n}");
    assert!(n.contains("no parts run into each other over the cycle"), "{n}");
    // The loop's parts are not swept one joint at a time (a crank swung with its coupler fixed to
    // it would cut through the rocker), and their balance is left to the loop.
    assert!(!m.notes.iter().any(|x| x.starts_with("motion:") && x.contains("`rocker`")), "{:#?}", m.notes);
    assert!(!m.notes.iter().any(|x| x.starts_with("balance: `coupler`")), "{:#?}", m.notes);
    assert_eq!(m.loop_joints.len(), 1);
    eprintln!("four-bar traced in {ms} ms");
}

#[test]
fn the_cycle_check_drives_the_loop_as_a_whole() {
    let src = four_bar("check cycle(crank)\ncheck drive_torque(crank) <= 50 N*mm\n", "");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{:#?}", m.diags);
    let c = m.checks.iter().find(|c| c.text.starts_with("cycle(crank)")).unwrap();
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("`crank` turns all the way round") && !c.detail.contains("held where built"), "{}", c.detail);
    let d = m.checks.iter().find(|c| c.text.starts_with("drive_torque(crank)")).unwrap();
    assert!(d.pass.is_some(), "{}", d.detail);
}

/// A slider-crank: crank 10 along +x, rod 40 to the slider on the y axis. The slider's travel
/// is r cos θ + √(L² − r² sin² θ) along its line: from L − r to L + r.
fn slider_crank(range: &str) -> String {
    let y = (40f64 * 40.0 - 100.0).sqrt();
    format!(
        "part crank material PLA {{\n  arm = box(16, 6, h: 4) at {{x: 5, y: 0, z: 0}}\n}}\npart rod material PLA {{\n  bar = polygon([7, -3], [13, 1], [3, {a}], [-3, {b}], h: 4) at {{z: 4}}\n}}\npart slider material PLA {{\n  block = box(10, 10, h: 4) at {{x: 0, y: {y}, z: 8}}\n}}\nassembly {{\n  crank hinge +z at {{x: 0, y: 0}} range [0, 360]\n  rod hinge +z at {{x: 10, y: 0}} on crank\n  slider slide +y {range}\n  rod hinge +z at {{x: 0, y: {y}}} on slider\n}}\n",
        a = y + 3.0,
        b = y - 1.0,
    )
}

#[test]
fn a_slider_crank_travels_from_rod_minus_crank_to_rod_plus_crank() {
    let src = slider_crank("range [-20, 20]");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{:#?}", m.diags);
    assert!(!codes(&m).iter().any(|c| c.starts_with("W07")), "{:#?}", m.diags);
    let n = note(&m, "mechanism: closed loop");
    let y0 = (40f64 * 40.0 - 100.0).sqrt();
    let (lo, hi) = range_after(n, "`slider` ranges ");
    assert!((lo - (30.0 - y0)).abs() < 0.02 && (hi - (50.0 - y0)).abs() < 0.02, "slider {lo}..{hi} vs {}..{}: {n}", 30.0 - y0, 50.0 - y0);
    // Its ends (dead centres) where crank and rod line up: crank at 90° and 270° from +x, so
    // 90° and 270° from where it is built.
    let back = &n[n.find("`slider` ranges").unwrap()..];
    assert!(back.contains("at `crank` = 90°") && back.contains("at `crank` = 270°"), "{back}");
}

#[test]
fn a_slider_that_runs_into_what_it_slides_on_is_a_collision() {
    // The block's far side goes from 43.7 to 55 mm out, between two rails it fits closely.
    let cycle = |post: f64, soft: &str| {
        let base = format!("part base material PLA fixed {{\n  plate = box(60, 140, h: 3) at {{x: 0, y: 20, z: -4}}\n  rail_a = add box(4, 100, h: 13.5) at {{x: 21, y: 20, z: -1.5}}\n  rail_b = add box(4, 100, h: 13.5) at {{x: -21, y: 20, z: -1.5}}\n}}\npart post{soft} material PLA {{\n  body = cylinder(d: 3, h: 13) at {{x: 0, y: {post}, z: -1}}\n}}\n");
        let src = slider_crank("range [-20, 20]").replace("box(10, 10, h: 4)", "box(37.8, 10, h: 4)");
        let m = evaluate(&format!("{base}{src}check cycle(crank)\n"));
        m.checks.into_iter().find(|c| c.text.starts_with("cycle(crank)")).expect("a cycle check")
    };
    let c = cycle(60.0, "");
    assert!(c.pass == Some(true), "{c:?}");
    // (What is soft gives way.)
    let c = cycle(56.0, " soft");
    assert!(c.pass == Some(true) && (num_after(&c.detail, "it has to by up to ") - 0.5).abs() < 0.03, "{c:?}");
    let c = cycle(56.0, "");
    assert!(c.pass == Some(false) && c.detail.contains("`slider`") && (num_after(&c.detail, "up to ") - 0.5).abs() < 0.03, "{c:?}");
}

/// A crank whose long arm goes close over the ground is as near to it all the way round: a post it runs into between two
/// looks is found all the same.
#[test]
fn an_arm_close_over_the_ground_does_not_slip_through_a_post() {
    for over in [0.0, 0.2, 3.0] {
        let src = format!(
            "part base material PLA fixed {{\n  plate = box(420.0, 420.0, h: 3) at {{x: 0, y: 0, z: -3}}\n  post = add cylinder(d: 3.0, h: 14.0) at {{x: 71.69310, y: 132.04227, z: -1.5}}\n}}\npart crank material PLA {{\n  b = polygon([170.00000, 2.00000], [172.00000, 2.00000], [172.00000, -2.00000], [0.00000, -2.00000], [-2.00000, -2.00000], [-2.00000, 2.00000], h: 8.0) at {{z: {over}}}\n}}\npart coupler material PLA {{\n  b = polygon([44.62553, 37.71715], [45.79220, 39.34161], [49.04113, 37.00828], [21.62447, -1.16667], [20.45780, -2.79113], [17.20887, -0.45780], h: 4) at {{z: {}}}\n}}\npart rocker material PLA {{\n  b = polygon([44.42248, 37.36298], [45.23498, 39.19050], [48.89002, 37.56550], [31.82752, -0.81250], [31.01502, -2.64002], [27.35998, -1.01502], h: 4) at {{z: {}}}\n}}\nassembly {{\n  crank hinge +z at {{x: 0, y: 0}} range [0, 360]\n  coupler hinge +z at {{x: 20.000000, y: 0.000000}} on crank\n  rocker hinge +z at {{x: 30.000000, y: 0}}\n  coupler hinge +z at {{x: 46.250000, y: 36.550479}} on rocker\n}}\ncheck cycle(crank)\n",
            over + 9.0,
            over + 14.0
        );
        let m = evaluate(&src);
        let c = &m.checks[0];
        assert!(c.pass == Some(false) && (num_after(&c.detail, "up to ") - 2.0).abs() < 0.02 && (num_after(&c.detail, "from `crank` = ") - 60.2).abs() < 0.3, "{over}: {c:?}");
    }
}

/// A peg on the crank that stands in the coupler's way is in it however near it is to the pin that joins them.
#[test]
fn a_stop_beside_a_hinge_of_a_loop_is_in_the_way() {
    let cycle = |off: f64| {
        let src = format!(
            "part base material PLA fixed {{\n  plate = box(200, 200, h: 3) at {{x: 0, y: 0, z: -5}}\n}}\npart crank material PLA {{\n  b = polygon([20.00000, 7.00000], [27.00000, 7.00000], [27.00000, -7.00000], [0.00000, -7.00000], [-7.00000, -7.00000], [-7.00000, 7.00000], h: 4) at {{z: 0}}\n  peg = add cylinder(d: 2.0, h: 5.5) at {{x: {}, y: {}, z: 3}}\n}}\npart coupler material PLA {{\n  b = polygon([44.21942, 38.00881], [45.67775, 40.03939], [49.73892, 37.12273], [22.03058, -1.45833], [20.57225, -3.48892], [16.51108, -0.57225], h: 4) at {{z: 4.5}}\n}}\npart rocker material PLA {{\n  b = polygon([43.96560, 37.56610], [44.98122, 39.85051], [49.55003, 37.81926], [32.28440, -1.01562], [31.26878, -3.30003], [26.69997, -1.26878], h: 4) at {{z: 9}}\n}}\nassembly {{\n  crank hinge +z at {{x: 0, y: 0}} range [0, 360]\n  coupler hinge +z at {{x: 20.000000, y: 0.000000}} on crank\n  rocker hinge +z at {{x: 30.000000, y: 0}}\n  coupler hinge +z at {{x: 46.250000, y: 36.550479}} on rocker\n}}\ncheck cycle(crank)\n",
            20.0 - 0.5832 * off,
            -0.8123 * off
        );
        evaluate(&src).checks.remove(0)
    };
    for off in [4.0, 5.2] {
        let c = cycle(off);
        assert!(c.pass == Some(false) && c.detail.contains("`crank` hits `coupler`"), "{off}: {c:?}");
    }
    // (Round the pin itself, as the pin does.)
    let c = cycle(0.0);
    assert!(c.pass == Some(true), "{c:?}");
}

#[test]
fn a_loop_driving_a_joint_past_its_written_range_says_so() {
    let src = slider_crank("range [-5, 5]");
    let m = evaluate(&src);
    let d = diag(&m, "W0721");
    assert!(d.message.contains("`slider`") && d.message.contains("past its range [-5, 5]"), "{}", d.message);
    let fix = d.fix.as_deref().unwrap();
    assert!(fix.contains("range [-9, 12]"), "{fix}");
    // Taking the fix: the warning goes.
    let fixed = evaluate(&slider_crank("range [-9, 12]"));
    assert!(!codes(&fixed).contains(&"W0721"), "{:#?}", fixed.diags);
}

/// A bar 6 wide and 4 thick from `p` to `q` (with 3 mm past each pin), its bottom at `z`.
fn bar(p: (f64, f64), q: (f64, f64), z: f64) -> String {
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let l = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = (dx / l, dy / l);
    let (nx, ny) = (-uy * 3.0, ux * 3.0);
    let (a, b) = ((p.0 - ux * 3.0, p.1 - uy * 3.0), (q.0 + ux * 3.0, q.1 + uy * 3.0));
    let f = |x: f64| (x * 1000.0).round() / 1000.0;
    format!("polygon([{}, {}], [{}, {}], [{}, {}], [{}, {}], h: 4) at {{z: {z}}}", f(a.0 + nx), f(a.1 + ny), f(a.0 - nx), f(a.1 - ny), f(b.0 - nx), f(b.1 - ny), f(b.0 + nx), f(b.1 + ny))
}

#[test]
fn a_double_rocker_driven_all_the_way_round_locks_with_a_fix() {
    // Frame 40, crank 30, coupler 15, rocker 35: the coupler is shortest, so the crank only swings.
    let src = format!(
        "part crank material PLA {{\n  arm = {}\n}}\npart coupler material PLA {{\n  b = {}\n}}\npart rocker material PLA {{\n  arm = {}\n}}\nassembly {{\n  crank hinge +z at {{x: 0, y: 0}} range [0, 360]\n  coupler hinge +z at {{x: 18, y: 24}} on crank\n  rocker hinge +z at {{x: 40, y: 0}}\n  coupler hinge +z at {{x: 29.659, y: 33.438}} on rocker\n}}\n",
        bar((0.0, 0.0), (18.0, 24.0), 0.0),
        bar((18.0, 24.0), (29.659, 33.438), 4.0),
        bar((40.0, 0.0), (29.659, 33.438), 0.0)
    );
    let m = evaluate(&src);
    let d = diag(&m, "W0711");
    assert!(d.message.contains("the loop locks at"), "{}", d.message);
    let fix = d.fix.as_deref().unwrap();
    assert!(fix.contains("range [0, ") && fix.contains("at most"), "{fix}");
    let n = note(&m, "mechanism: closed loop");
    assert!(n.contains("a Grashof double-rocker"), "{n}");
    // The closed form: the crank stops where coupler and rocker line up.
    let fb = FourBar { ground: 40.0, crank: 30.0, coupler: 15.0, rocker: 35.0 };
    let to = num_after(fix, "range [0, ");
    let lim: Vec<f64> = fb.crank_limits().iter().flat_map(|l| [l.to_degrees(), 360.0 - l.to_degrees()]).map(|a| (a - 24f64.atan2(18.0).to_degrees()).rem_euclid(360.0)).collect();
    assert!(lim.iter().any(|a| (a - to).abs() < 2.0), "locks at {to}, closed form {lim:?}");
    // The range it gives builds without the warning.
    let fixed = evaluate(&src.replace("range [0, 360]", &format!("range [0, {to}]")));
    assert!(!codes(&fixed).contains(&"W0711"), "{:#?}", fixed.diags);
}

#[test]
fn a_post_in_the_rockers_path_is_a_collision_over_the_cycle() {
    // A post standing where the rocker swings (it starts at 90° and swings to about 134°).
    let src = four_bar("", "  post = add box(6, 6, h: 10) on plate.top at {x: 20, y: 25}\n").replace("box(70, 20, h: 3) at {x: 20, y: -14, z: -3}", "box(70, 60, h: 3) at {x: 20, y: 10, z: -3}");
    let src = src.replace("on plate.top at {x: 20, y: 25}", "on plate.top at {x: 12, y: 16}");
    let m = evaluate(&src);
    let d = diag(&m, "W0720");
    assert!(d.message.contains("runs into") && d.message.contains("over the cycle"), "{}", d.message);
    assert!(d.fix.as_deref().unwrap().contains("limit `crank` to `range ["), "{:?}", d.fix);
}

/// A post on the base in the crank's path: both the crank and the coupler above it hit it. Each
/// moving part gets its own warning (at its own line), naming the part that stands still, and
/// the range in the fix builds without the warning.
#[test]
fn every_part_that_hits_a_standing_part_is_named_and_the_range_fix_builds() {
    let src = four_bar("", "  post = add box(8, 8, h: 12) on plate.top at {x: -12, y: 0}\n").replace("box(70, 20, h: 3) at {x: 20, y: -14, z: -3}", "box(90, 70, h: 3) at {x: 20, y: 10, z: -3}");
    let m = evaluate(&src);
    let hits: Vec<&ploceus_lang::Diag> = m.diags.iter().filter(|d| d.code == "W0720").collect();
    assert_eq!(hits.len(), 2, "{:#?}", m.diags);
    for (part, d) in ["crank", "coupler"].iter().zip(&hits) {
        assert!(d.message.contains(&format!("`{part}` runs into `base` (it stands still)")), "{}", d.message);
        assert!(!d.message.contains("the rest"), "{}", d.message);
    }
    let fix = hits[0].fix.as_deref().unwrap();
    let i = fix.find("`range [").unwrap() + 1;
    let range = &fix[i..i + fix[i..].find('`').unwrap()];
    let fixed = evaluate(&src.replace("range [0, 360]", range));
    assert!(!codes(&fixed).contains(&"W0720"), "{range}: {:#?}", fixed.diags);
}

/// Hinges about crossed axes leave a four-bar no motion: one warning that says why, not a lock
/// with a zero range to "fix" it.
#[test]
fn a_loop_with_crossed_hinge_axes_cannot_move() {
    let src = four_bar("", "").replace("rocker hinge +z at {x: 40, y: 0}", "rocker hinge +x at {x: 40, y: 0}");
    let m = evaluate(&src);
    assert!(diag(&m, "W0722").message.contains("cannot move"), "{:#?}", m.diags);
    assert!(!codes(&m).contains(&"W0711"), "{:#?}", m.diags);
}

#[test]
fn bad_closing_lines_are_refused_with_a_fix() {
    let base = four_bar("", "");
    let no_at = base.replace("coupler hinge +z at {x: 40, y: 35} on rocker", "coupler hinge +z on rocker");
    let m = evaluate(&no_at);
    let d = diag(&m, "E0720");
    assert!(d.message.contains("closing hinge needs its point"), "{}", d.message);
    let coupled = base.replace("coupler hinge +z at {x: 40, y: 35} on rocker", "coupler hinge +z at {x: 40, y: 35} follows rocker");
    let m = evaluate(&coupled);
    assert!(diag(&m, "E0720").message.contains("not a gear, belt, cam or `follows`"));
    // Joined to a part that stands still: the frame.
    let still = base.replace("  rocker hinge +z at {x: 40, y: 0}\n", "").replace("on rocker", "on base");
    let m = evaluate(&still);
    // crank, coupler pinned to the frame at (40, 35): a three-bar with one free motion short: locked.
    assert!(codes(&m).contains(&"W0722") || codes(&m).contains(&"W0711"), "{:#?}\n{:#?}", m.diags, m.notes);
}

#[test]
fn a_range_that_begins_out_of_reach_fails_its_cycle_check() {
    // Frame 40, crank 30, coupler 15, rocker 35: the crank swings from 29.0° to 90°, and is drawn at 53.1°.
    let cycle = |range: &str| {
        let m = evaluate(&format!(
            "part crank material PLA {{\n  arm = {}\n}}\npart coupler material PLA {{\n  b = {}\n}}\npart rocker material PLA {{\n  arm = {}\n}}\nassembly {{\n  crank hinge +z at {{x: 0, y: 0}} range {range}\n  coupler hinge +z at {{x: 18, y: 24}} on crank\n  rocker hinge +z at {{x: 40, y: 0}}\n  coupler hinge +z at {{x: 29.659, y: 33.438}} on rocker\n}}\ncheck cycle(crank)\n",
            bar((0.0, 0.0), (18.0, 24.0), 0.0),
            bar((18.0, 24.0), (29.659, 33.438), 4.5),
            bar((40.0, 0.0), (29.659, 33.438), 0.0)
        ));
        m.checks.into_iter().find(|c| c.text.starts_with("cycle(crank)")).expect("a cycle check")
    };
    let c = cycle("[-60, 30]");
    assert!(c.pass == Some(false) && c.detail.contains("cannot get to -60°, where its range begins"), "{c:?}");
    assert!((num_after(&c.detail, "it gets to about ") + 24.1).abs() < 0.5, "{c:?}");
}
