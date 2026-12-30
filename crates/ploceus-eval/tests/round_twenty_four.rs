//! What rounds 23 and 24 of the agent tests found: checks that answered from half a model, and
//! notes that said what was not so.

use ploceus_eval::{Model, evaluate};

fn built(src: &str) -> Model {
    let m = evaluate(src);
    assert!(!m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error), "{:#?}", m.diags);
    m
}
fn check<'a>(m: &'a Model, of: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(of)).unwrap_or_else(|| panic!("no `{of}` in {:#?}", m.checks))
}
fn value(c: &ploceus_eval::CheckReport) -> f64 {
    c.detail.split(" is ").nth(1).and_then(|r| r.split([' ', ';']).next()).and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("no figure in {}", c.detail))
}

/// A tube squeezed between its ends carries force over area, whatever its foot is held by, and no
/// rib helps it.
#[test]
fn a_spacer_is_squeezed_and_not_bent() {
    let m = built("part s material steel {\n  body = tube(od: 20, id: 11, h: 25)\n  ease = chamfer body.bottom.edges 0.5\n  lead = chamfer body.top.edges 0.5\n}\nfixed s.body.bottom\nload 27000 N on s.body.top toward -z\ncheck safety_factor(s) >= 3\n");
    let c = check(&m, "safety_factor");
    // (Its ends are chamfered: they carry on that much less.)
    let hand = 235.0 / (27000.0 / (std::f64::consts::FRAC_PI_4 * (361.0 - 144.0)));
    let v = value(c);
    assert!(c.pass == Some(false) && v > 0.85 * hand && v < 1.05 * hand, "{hand}: {}", c.detail);
    let fix = &c.detail;
    assert!(fix.contains("squeezed or pulled straight along") && !fix.contains("rib"), "{fix}");
}

/// `>=` asks of the coldest point of a part.
#[test]
fn a_lower_limit_is_for_the_coldest_point() {
    let of = |c: &str| built(&format!("part bar material \"Stainless 304\" {{ body = box(120, 10, h: 10) }}\nambient 0 degC\nheat 8 W on bar.body.side(-x)\ncheck temperature(bar) {c}\n"));
    let (hot, cold) = (of("<= 500 degC"), of(">= 5 degC"));
    let (h, c) = (value(check(&hot, "temperature")), value(check(&cold, "temperature")));
    assert!(c < h - 20.0, "{c} {h}");
    assert!(check(&cold, "temperature").detail.contains("coldest"), "{}", check(&cold, "temperature").detail);
}

fn stack(hole: &str, spacer: &str) -> Model {
    built(&format!(
        "part cheek material \"Steel S235\" {{\n  body = box(60, 40, h: 10)\n  tap = cut hole(M8 tap) on body.top at {{x: 0, y: 0}} through\n}}\n{spacer}\npart arm material \"Steel S235\" {{\n  body = box(60, 40, h: 8) at {{z: 10}}\n  bore = cut {hole} on body.top at {{x: 0, y: 0}} through\n}}\nhardware M8x16 socket_head x1 at arm.bore\nfixed cheek.body.side(-x)\nload 200 N on arm.body.side(+x) toward -z\ncheck assembly_safety(arm, tight: 6000 N) >= 1\n"
    ))
}

/// The line that puts a screw in a plain hole says what is in it.
#[test]
fn a_screw_in_a_plain_hole_holds_too() {
    let plain = stack("hole(d: 9)", "");
    let a = check(&plain, "assembly_safety");
    assert!(a.pass == Some(true) && a.detail.contains("1 screw tightened to 6000 N"), "{}", a.detail);
    // (As with `hole(M8)`, which says the same to the last digit on every mesh and takes as long again.)
    assert!((value(a) / 2.81 - 1.0).abs() < 0.1, "{}", a.detail);
}

/// A bearing with no material is not in the solve: that what lies on it falls says nothing.
#[test]
fn what_was_left_out_is_named() {
    let m = built("part cheek material \"Steel S235\" {\n  body = box(60, 40, h: 5)\n  bore = cut hole(d: 8.4) on body.top at {x: 0, y: 0} through\n}\npart brg reference { m = tube(od: 22, id: 8, h: 7) at {z: 5} }\npart arm material \"Steel S235\" {\n  body = box(60, 40, h: 5) at {z: 12}\n  bore = cut hole(d: 8.4) on body.top at {x: 0, y: 0} through\n}\nhardware M8x30 hex bolt x1 at arm.bore nut: lock\nfixed cheek.body.side(-x)\nload 100 N on arm.body.side(+x) toward -z\ncheck assembly_safety(cheek, tight: 2000 N) >= 1\ncheck assembly_safety(arm, tight: 2000 N) >= 1\n");
    for of in ["assembly_safety(cheek", "assembly_safety(arm"] {
        let c = check(&m, of);
        assert!(c.pass.is_none() && c.detail.contains("`brg` against it has no `material`"), "{}", c.detail);
    }
}

fn note(m: &Model, start: &str) -> String {
    m.notes.iter().find(|n| n.text.starts_with(start)).map(|n| n.text.clone()).unwrap_or_default()
}

/// What stops a joint is what it meets first, not what is first in the file.
#[test]
fn the_nearest_stop_is_named() {
    let m = built("part far material steel { b = box(10, 10, h: 10) at {x: 40, y: 0, z: -32} }\npart near material steel { b = box(4, 10, h: 4) at {x: 25, y: 0, z: -9} }\npart arm material steel { b = box(50, 8, h: 4) at {x: 25, y: 0, z: 0} }\nassembly { arm hinge +y at {x: 0, y: 0, z: 0} range [-40, 8] }\n");
    let n = note(&m, "motion: `arm`");
    assert!(n.contains("`arm` meets `near`") && !n.contains("`far`"), "{n}");
}

/// A lid that folds down through the table the box stands on.
#[test]
fn nothing_swings_through_the_table() {
    let of = |more: &str, low: f64| built(&format!("part body material PLA {{ b = box(60, 60, h: 30) }}\npart lid material PLA {{ t = box(60, 60, h: 3) at {{z: 30.2}} }}\n{more}\nassembly {{ lid hinge +x at {{x: 0, y: 34, z: 32}} range [{low}, 0] }}\n"));
    let bad = of("", -265.0);
    let d = bad.diags.iter().find(|d| d.code == "W0570").expect("a warning");
    assert!(d.message.contains("goes down through what the design stands on"), "{d:?}");
    for (more, low) in [("mounted on wall", -265.0), ("part desk reference { b = box(300, 300, h: 20) at {z: -20} }", -190.0), ("", -190.0)] {
        assert!(of(more, low).diags.iter().all(|d| d.code != "W0570"), "{more} {low}");
    }
}

/// `"arm={a}"` in a pose, and a negative value of a loop in a text.
#[test]
fn a_pose_takes_values_in_braces() {
    let m = built("let far = 30\npart base material steel { b = box(20, 20, h: 10) }\npart arm material steel { b = box(6, 6, h: 40) at {z: 14} }\nassembly { arm hinge +y at {x: 0, y: 0, z: 14} range [-30, 30] }\nfor a in [-30, 30] { check gap(arm, base, pose: \"arm={a}\") >= 0 }\ncheck gap(arm, base, pose: \"arm={-far / 2}\") >= 0\n");
    assert_eq!(m.checks.iter().filter(|c| c.pass == Some(true)).count(), 3, "{:#?}", m.checks);
}

/// A `}` too many: which part it ended.
#[test]
fn a_brace_too_many_names_the_part() {
    let m = evaluate("part base material PLA {\n  b = box(20, 20, h: 5)\n}\n  groove = cut box(5, 5, h: 2) on b.top\n}\n");
    let d = m.diags.iter().find(|d| d.code == "E0103").expect("an error");
    assert!(d.fix.as_deref().is_some_and(|f| f.contains("`base`'s has ended above this line")), "{d:?}");
}

/// Fingers pushed the same way, one eight times as stiff: each goes all the way and takes its own.
#[test]
fn loose_fingers_take_their_own_force() {
    let of = |t: f64| {
        let m = built(&format!("printer {{ infill: 100 }}\npart f material PETG {{\n  foot = box(40, 10, h: 6)\n  a = add box(8, 2, h: 40) at {{x: -12, y: 0, z: 6}}\n  b = add box(8, {t}, h: 40) at {{x: 12, y: 0, z: 6}}\n}}\nfixed f.foot.bottom\nload 1 mm on f.a.top, f.b.top toward -y\ncheck flex_force(f) <= 100 N\n"));
        value(check(&m, "flex_force"))
    };
    let one = 0.5 * of(2.0);
    for t in [0.5, 4.0] {
        let hand = one * (1.0 + (t / 2.0_f64).powi(3));
        assert!((of(t) / hand - 1.0).abs() < 0.06, "{t}: {} {hand}", of(t));
    }
}
