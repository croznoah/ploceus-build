//! The strength results read a part lying the way the printing notes say it lies: one side down
//! for both, whether `print:` is left out, written or `auto`. And they say which walls and
//! infill they take, and that a core is not in the strength model.

use ploceus_eval::{Model, evaluate, sim::fea::field};

fn bracket(print: &str, printer: &str, core: &str) -> String {
    format!(
        "printer {{ material: PETG{printer} }}\npart b {print} {{\n  plate = box(50, 5, h: 60)\n  arm = add box(30, 12, h: 60) on plate.side(+y) at {{z: 45}}\n{core}}}\nfixed b.plate.side(-y)\nload 20 N on b.arm.side(+z) toward -z\ncheck safety_factor(b) >= 2\n"
    )
}

fn note<'a>(m: &'a Model, code: &str) -> &'a str {
    &m.notes.iter().find(|n| n.code == code).unwrap_or_else(|| panic!("no {code}")).text
}

#[test]
fn strength_and_printing_put_the_same_side_down() {
    for print in ["", "print: -x", "print: -y", "print: auto"] {
        let m = evaluate(&bracket(print, "", ""));
        assert_eq!(m.errors(), 0, "{print}");
        let side = m.prints[0].side.clone();
        assert!(note(&m, "N0604").contains(&format!("lies on its {side} side")), "{print}: {}", note(&m, "N0604"));
        let strength = note(&m, "N0600");
        assert!(strength.contains(&format!("its {side} side")), "{print}: {side}: {strength}");
        // The app's own solve, outside the build, too.
        let f = std::thread::scope(|s| s.spawn(|| field(&m, "b", "main")).join().unwrap()).unwrap();
        assert!(f.notes.iter().any(|n| n.contains(&format!("its {side} side"))), "{print}: {side}: {:?}", f.notes);
        // Along y, the arm is across the layers only lying on a y side.
        // (What it holds there, in MPa: 44 along the layers, 30 from one to the next.)
        // (Pulled across its layers at the root, it is they that decide.)
        let holds: f64 = strength.split("yield ").nth(1).or_else(|| strength.split("PETG holds ").nth(1)).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or_else(|| panic!("{print}: {strength}"));
        assert_eq!(holds < 35.0, side.ends_with('y'), "{print}: {strength}");
    }
}

#[test]
fn strength_takes_the_walls_and_infill_it_prints_with() {
    let plain = evaluate(&bracket("", "", ""));
    let sparse = evaluate(&bracket("", ", infill: 5", ""));
    let full = evaluate(&bracket("", ", infill: 100", ""));
    let cored = evaluate(&bracket("", "", "  core = cut gyroid(cell: 8, wall: 0.8, skin: 1.2)\n"));
    for (m, what) in [(&plain, "round 15% infill, as slicers print when the design gives none"), (&sparse, "round 5% infill"), (&full, "solid (100% infill)")] {
        assert!(note(m, "N0600").contains(what), "{}", note(m, "N0600"));
        assert!(m.checks[0].detail.contains(what), "{}", m.checks[0].detail);
    }
    // The less there is inside, the more its walls carry; more walls help.
    let stress = |m: &ploceus_eval::Model| m.strength[0].answer.as_ref().unwrap().stress;
    let walled = evaluate(&bracket("", ", infill: 15, walls: 5", ""));
    assert!(stress(&sparse) > stress(&plain) && stress(&plain) > stress(&walled) && stress(&walled) > stress(&full));
    assert!(cored.checks[0].detail.contains("core is not in the strength model"), "{}", cored.checks[0].detail);
    // A metal part is solid: nothing to say.
    let metal = evaluate(&bracket("material aluminium", "", ""));
    assert!(!metal.checks[0].detail.contains("infill"), "{}", metal.checks[0].detail);
}

#[test]
fn strength_comes_as_numbers_too() {
    let m = evaluate(&bracket("", "", ""));
    let [s] = m.strength.as_slice() else { panic!("one part in one case: {:?}", m.strength) };
    let a = s.answer.as_ref().expect("a plain beam is solved");
    assert_eq!((s.part.as_str(), s.case.as_str()), ("b", "main"));
    assert!((a.yields / a.stress / a.safety - 1.0).abs() < 1e-6, "{a:?}");
    assert!(s.solid.is_none());
    let i = s.inside.expect("it is printed");
    assert!(i.assumed && i.infill == 0.15 && i.walls == 2.0 && (i.sides - 0.9).abs() < 1e-9 && (i.flats - 0.8).abs() < 1e-9, "{i:?}");
}

/// A print is judged where it is nearest what it holds, not where its stress is highest: here a pull along the
/// layers beside the hole is the highest, and a fifth less partly across them, where it is held, is nearer.
/// (Which of the two a mesh had a hair more at decided it: 2.45 one way round and 3.0 the other.)
#[test]
fn a_print_is_judged_where_it_is_weakest_whichever_way_it_is_turned() {
    let safety = |turned: bool| {
        let size = |a: f64, b: f64| if turned { format!("{b}, {a}") } else { format!("{a}, {b}") };
        let at = |x: f64, z: f64| if turned { format!("{{x: 0, y: {x}, z: {z}}}") } else { format!("{{x: {x}, y: 0, z: {z}}}") };
        let along = if turned { "y" } else { "x" };
        let m = evaluate(&format!(
            "part strap material PETG {{\n  bar = box({}, h: 8.23931) at {}\n  rib = add box({}, h: 8.23931) at {}\n  hole = cut cylinder(d: 11.09389, h: 32.95723) at {} along +z\n}}\n\
             fixed strap.bar.bottom within {along} 0..18.7891\nload 83.65214 N on strap.bar.top within {along} 78.3702..87.3064 toward -z\ncheck safety_factor(strap) >= 1.5\n",
            size(96.60805, 39.65372), at(48.30403, 0.0), size(33.81282, 9.91343), at(69.5578, -8.23931), at(27.66425, -16.47861)
        ));
        assert_eq!(m.errors(), 0);
        let said = &m.checks[0].detail;
        let x: f64 = said.split("safety_factor(strap) is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or_else(|| panic!("{said}"));
        (x, said.clone())
    };
    let (a, b) = (safety(false), safety(true));
    assert!((a.0 / b.0 - 1.0).abs() < 0.05, "{a:?}\n{b:?}");
    assert!([&a, &b].iter().any(|s| s.1.contains("where it is nearest that")), "{a:?}\n{b:?}");
}
