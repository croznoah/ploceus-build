//! Simulated checks one at a time: a build solves none, `test` those it is asked for, and an answer
//! is told again only for as long as nothing it was worked out from has changed.

use ploceus_eval::asked::{Run, with};
use ploceus_eval::{Model, evaluate, evaluate_in};

const TWO: &str = "param push = 10\npart a material PLA print: -y {\n  up = box(6, 20, h: 30)\n  out = add box(24, 20, h: 6) at {x: 15, y: 0, z: 0}\n}\npart other material PLA { b = box(10, 10, h: 10) at {x: 100, y: 0, z: 0} }\nfixed a.up.top\nload push N on a.out.side(+x) toward -z\ncheck height(a) == 30\ncheck safety_factor(a) >= 1.5\ncheck deflection(a) <= 3 mm\n";

/// (The answers go to a folder of the test's own.)
fn alone(name: &str) -> (std::sync::MutexGuard<'static, ()>, std::path::PathBuf) {
    let g = ploceus_eval::sim::fea::test_turn();
    let dir = std::env::temp_dir().join(format!("ploceus_asked_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    ploceus_eval::sim::fea::set_cache_dir(Some(dir.clone()));
    ploceus_eval::sim::fea::clear_memo();
    (g, dir)
}

fn over(dir: &std::path::Path) {
    ploceus_eval::sim::fea::set_cache_dir(None);
    let _ = std::fs::remove_dir_all(dir);
}

fn known(src: &str) -> Model {
    with(Run::known(), || evaluate(src))
}

fn test(src: &str, words: &[&str]) -> Model {
    with(Run::named(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>()), || evaluate(src))
}

/// Of each check: `+`, `-`, `?` or, where it is not run, `.`.
fn marks(m: &Model) -> String {
    m.checks.iter().map(|c| match c.pass { _ if c.waits() => '.', Some(true) => '+', Some(false) => '-', None => '?' }).collect()
}

#[test]
fn a_build_solves_nothing_and_a_test_what_it_is_asked() {
    let (_g, dir) = alone("one");
    assert_eq!(marks(&known(TWO)), "+..");
    let one = test(TWO, &["safety_factor"]);
    assert_eq!(marks(&one), "++.");
    // Told again by the next build, word for word, and the other still open.
    let next = known(TWO);
    assert_eq!((marks(&next).as_str(), &next.checks[1].detail), ("++.", &one.checks[1].detail));
    // On its own a check says what it says among the others.
    ploceus_eval::sim::fea::clear_memo();
    let all = with(Run::all(), || evaluate(TWO));
    let figure = |m: &Model| m.checks[1].detail.split(" [").next().unwrap().to_string();
    assert_eq!((marks(&all).as_str(), figure(&all)), ("+++", figure(&one)));
    over(&dir);
}

#[test]
fn an_answer_holds_until_what_it_is_of_changes() {
    let (_g, dir) = alone("stale");
    assert_eq!(marks(&test(TWO, &[])), "+++");
    // Another part, another line above, another check: nothing of it.
    for (from, to) in [("box(10, 10, h: 10)", "box(12, 10, h: 10)"), ("param push", "// why\n\nparam push"), ("check height(a) == 30\n", "")] {
        let src = TWO.replace(from, to);
        assert!(marks(&known(&src)).ends_with("++"), "{from} -> {to}: {}", marks(&known(&src)));
    }
    // Its shape, its material, how it prints, what pushes it and how hard, what holds it.
    for (from, to) in [
        ("h: 6) at", "h: 7) at"),
        ("part a material PLA", "part a material PETG"),
        ("print: -y", "print: -z"),
        ("push = 10", "push = 11"),
        ("toward -z", "toward +z"),
        ("fixed a.up.top", "fixed a.up.side(-x)"),
        ("check height", "printer { nozzle: 0.6 mm, layer: 0.3 mm }\ncheck height"),
    ] {
        let src = TWO.replacen(from, to, 1);
        assert_ne!(src, TWO);
        let m = known(&src);
        assert_eq!(marks(&m), "+..", "{from} -> {to}");
        assert!(m.checks[1].detail.contains("since the design changed; before that it passed"), "{}", m.checks[1].detail);
    }
    // Back as it was, it holds again.
    assert_eq!(marks(&known(TWO)), "+++");
    over(&dir);
}

/// A push given as a distance needs a solve for its force: not on a build, nor for another check.
#[test]
fn a_push_by_distance_waits_for_a_check_of_it() {
    let (_g, dir) = alone("push");
    let src = "part a material PLA print: -y {\n  up = box(4, 20, h: 40)\n}\npart c material PLA { up = box(6, 20, h: 30) at {x: 60, y: 0, z: 0} }\nloadcase bent { fixed a.up.bottom\n load 1 mm on a.up.top toward +x }\nloadcase pushed { fixed c.up.bottom\n load 5 N on c.up.top toward +x }\ncheck stress(a, case: bent) <= 90 MPa\ncheck stress(c, case: pushed) <= 30 MPa\n";
    let force = |m: &Model| m.loads.iter().find(|c| c.name == "bent").map(|c| (c.refused.clone(), c.loads[0].magnitude)).unwrap();
    let m = known(src);
    assert_eq!((marks(&m).as_str(), force(&m).0.as_deref()), ("..", Some("not run")));
    let m = test(src, &["c"]);
    assert_eq!((marks(&m).as_str(), force(&m).0.as_deref()), (".+", Some("not run")));
    let m = test(src, &["a"]);
    // 3 E I d / L^3 of the bar.
    let (why, f) = force(&m);
    let e = 3500.0 * (20.0 * 4f64.powi(3) / 12.0) * 3.0 / 40f64.powi(3);
    assert!(marks(&m) == "++" && why.is_none() && (0.6..1.4).contains(&(f / e)), "{} {why:?} {f} for {e}", marks(&m));
    assert_eq!(marks(&known(src)), "++");
    over(&dir);
}

/// The check is of a part another file holds: that file's part is what it hangs on.
#[test]
fn an_answer_about_a_part_of_another_file_goes_by_that_file() {
    let (_g, dir) = alone("files");
    let at = std::env::temp_dir().join(format!("ploceus_asked_design_{}", std::process::id()));
    std::fs::create_dir_all(&at).unwrap();
    let arm = "part a material PLA { up = box(6, 20, h: 30) }\ncheck stays_put(a, slope: 3 deg)\ncheck survives_drop(a, from: 0.1 m)\n";
    let src = "include \"arm.weave\"\npart b material PLA { b = box(5, 5, h: 5) at {x: 50, y: 0, z: 0} }\ncheck stays_put(b, slope: 5 deg)\n";
    std::fs::write(at.join("arm.weave"), arm).unwrap();
    let ask = |run: Run| with(run, || evaluate_in(src, Some(&at)));
    let done = ask(Run::named(&[]));
    assert!(done.checks.len() == 3 && !marks(&done).contains(['.', '?']), "{} {:?}", marks(&done), done.checks);
    assert_eq!(marks(&ask(Run::known())), marks(&done));
    std::fs::write(at.join("arm.weave"), arm.replace("box(6,", "box(7,")).unwrap();
    let after = ask(Run::known());
    for c in &after.checks {
        assert_eq!(c.waits(), !c.text.contains("(b"), "{c:?}");
    }
    let _ = std::fs::remove_dir_all(&at);
    over(&dir);
}

#[test]
fn a_build_after_a_test_tells_the_strength_that_was_solved() {
    let (_g, dir) = alone("facts");
    // (Bent like a hook: no beam formula answers it closely.)
    let fea = |m: &Model| m.strength.iter().filter(|s| s.part == "a").map(|s| s.answer.as_ref().is_some_and(|a| a.fea)).collect::<Vec<_>>();
    assert_eq!(fea(&known(TWO)), [false]);
    let tested = test(TWO, &["safety_factor"]);
    assert_eq!((marks(&tested), fea(&tested)), ("++.".to_string(), vec![true]));
    ploceus_eval::sim::fea::clear_memo();
    let after = known(TWO);
    assert_eq!((marks(&after), fea(&after)), ("++.".to_string(), vec![true]));
    let safety = |m: &Model| m.strength[0].answer.as_ref().unwrap().safety.to_bits();
    assert_eq!(safety(&tested), safety(&after));
    // Asked for again, it is solved again, and what is known of the others is still told.
    let again = with(Run::again(&["deflection(a)".into()]), || evaluate(TWO));
    assert_eq!(marks(&again), "+++");
    over(&dir);
}

#[test]
fn how_warm_it_gets_waits_like_a_check() {
    let (_g, dir) = alone("heat");
    let src = "part box1 material PLA { b = box(40, 40, h: 10) }\nheat 1 W in box1\n";
    let m = known(src);
    assert!(m.heat_waits && m.heat.is_empty());
    let m = with(Run::again(&[ploceus_eval::asked::HEAT.into()]), || evaluate(src));
    assert!(!m.heat_waits && m.heat.len() == 1);
    let m = evaluate(src);
    assert!(!m.heat_waits && m.heat.len() == 1);
    over(&dir);
}
