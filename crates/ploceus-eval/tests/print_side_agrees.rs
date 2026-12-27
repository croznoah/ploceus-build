//! The strength results read a part lying the way the printing notes say it lies: one side down
//! for both, whether `print:` is left out, written or `auto`. And they say they are for solid
//! plastic, since neither infill nor a core is in the strength model.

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
        let holds: f64 = strength.split("yield ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or_else(|| panic!("{print}: {strength}"));
        assert_eq!(holds < 35.0, side.ends_with('y'), "{print}: {strength}");
    }
}

#[test]
fn strength_takes_the_walls_and_infill_it_prints_with() {
    let plain = evaluate(&bracket("", "", ""));
    let sparse = evaluate(&bracket("", ", infill: 5", ""));
    let full = evaluate(&bracket("", ", infill: 100", ""));
    let cored = evaluate(&bracket("", "", "  core = cut gyroid(cell: 8, wall: 0.8, skin: 1.2)\n"));
    for (m, what) in [(&plain, "solid, as the design gives no infill"), (&sparse, "round 5% infill"), (&full, "solid (100% infill)")] {
        assert!(note(m, "N0600").contains(what), "{}", note(m, "N0600"));
        assert!(m.checks[0].detail.contains(what), "{}", m.checks[0].detail);
    }
    // The less there is inside, the more its walls carry; more walls help.
    let stress = |m: &ploceus_eval::Model| m.strength[0].answer.as_ref().unwrap().stress;
    let walled = evaluate(&bracket("", ", infill: 15, walls: 5", ""));
    assert!(stress(&sparse) > stress(&walled) && stress(&walled) > stress(&full) && stress(&full) == stress(&plain));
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
    assert!(i.assumed && i.infill == 1.0 && i.walls == 2.0 && (i.sides - 0.9).abs() < 1e-9 && (i.flats - 0.8).abs() < 1e-9, "{i:?}");
}
