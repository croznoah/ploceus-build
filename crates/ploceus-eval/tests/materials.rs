//! What parts are made of: the materials Ploceus knows, a design's own, and no stand-ins.

use ploceus_eval::Model;

fn build(src: &str) -> Model {
    let m = ploceus_eval::evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
    m
}

fn detail(m: &Model, k: usize) -> &str {
    &m.checks[k].detail
}

/// What a check found: the number after `is`.
fn found(m: &Model, k: usize) -> f64 {
    let d = detail(m, k);
    d.split(" is ").nth(1).and_then(|s| s.split([' ', '\u{a0}']).next()).and_then(|s| s.replace(',', "").parse().ok()).unwrap_or_else(|| panic!("no number in {d:?}"))
}

const ARM: &str = "{\n  b = box(100, 20, h: 10)\n}\nfixed arm.b.side(-x)\nload 100 N on arm.b.side(+x) toward -z\n";

fn arm(head: &str, checks: &str) -> Model {
    build(&format!("{head} {ARM}{checks}"))
}

#[test]
fn a_design_gives_its_own_material() {
    let m = arm("material my_alloy from al6061 { yield: 310 MPa, density: 2.72 g/cm3 }\npart arm material my_alloy", "check safety_factor(arm) >= 2\ncheck material(my_alloy).yield >= 310 MPa\ncheck fatigue(arm, cycles: 1000000) >= 1\n");
    assert!(m.checks[..2].iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
    assert!(m.checks[2].pass.is_none() && detail(&m, 2).contains("only an estimate, so no pass: it keeps the limit"), "{}", detail(&m, 2));
    assert!(detail(&m, 0).contains("my_alloy yield 310 MPa"), "{}", detail(&m, 0));
    // From nothing: what it needs to be said, and no more.
    let m = arm("material stuff { density: 1.5 g/cm3, E: 10 GPa, yield: 80 MPa }\npart arm material stuff", "check safety_factor(arm) >= 1\ncheck fatigue(arm, cycles: 1000) >= 1\n");
    assert_eq!(m.checks[0].pass, Some(true), "{}", detail(&m, 0));
    assert_eq!(m.checks[1].pass, None, "nothing says how it tires");
    assert!(detail(&m, 1).contains("no fatigue data"), "{}", detail(&m, 1));
    let m = ploceus_eval::evaluate("material stuff { density: 1.5 g/cm3 }\npart a material stuff {\n  b = box(1, 1, h: 1)\n}\n");
    assert!(m.errors() > 0);
}

#[test]
fn every_kind_of_material_answers_for_its_strength() {
    // The same arm, stronger and stiffer in better stuff.
    let mut was = 0.0;
    for (mat, yields) in [("silicone", 0.86), ("hdpe", 23.0), ("plywood", 35.0), ("oak", 105.0), ("al6061", 276.0), ("4140", 740.0), ("17-4", 1275.0)] {
        let m = arm(&format!("part arm material \"{mat}\""), "check safety_factor(arm) >= 0.001\n");
        // Bending: 100 N 100 mm out on 20 x 10 mm.
        let want = yields / (6.0 * 100.0 * 100.0 / (20.0 * 100.0));
        let got = found(&m, 0);
        // (What is soft keeps its volume: held at its end, more gathers there.)
        // (The rubber is near folding up as well, at 0.031 times the load, and bends the more for it.)
        let least = match mat {
            "silicone" => 0.6,
            "hdpe" => 0.85,
            _ => 0.9,
        };
        assert!(got / want > least && got / want < 1.1, "{mat}: {got}, not {want:.2}: {}", detail(&m, 0));
        assert!(got > was, "{mat}");
        was = got;
    }
}

#[test]
fn wood_is_weak_across_its_grain() {
    let along = arm("part arm material oak", "check safety_factor(arm) >= 0.01\ncheck deflection(arm) <= 1 m\n");
    let across = arm("part arm material oak grain: y", "check safety_factor(arm) >= 0.01\ncheck deflection(arm) <= 1 m\n");
    let r = found(&along, 0) / found(&across, 0);
    assert!((r - 105.0 / 5.5).abs() < 3.0, "strength {r}");
    let r = found(&across, 1) / found(&along, 1);
    assert!(r > 8.0 && r < 12.0, "stiffness {r}");
    // And tires as the same share of its strength either way.
    let tires = |head: &str| found(&arm(head, "check fatigue(arm, cycles: 1000) >= 0.001\n").clone(), 0);
    let r = tires("part arm material oak") / tires("part arm material oak grain: y").max(1e-9);
    assert!(r > 10.0, "{r}");
}

#[test]
fn nothing_is_taken_for_pla_that_is_not() {
    // A metal does not warp off a printer's bed, and has no infill.
    let m = arm("part arm material steel", "check mass(arm) >= 0.15 kg\n");
    assert_eq!(m.checks[0].pass, Some(true), "{}", detail(&m, 0));
    let said: String = m.notes.iter().map(|n| n.text.as_str()).chain(m.diags.iter().map(|d| d.message.as_str())).collect::<Vec<_>>().join("\n");
    for w in ["PLA", "filament", "infill", "nozzle", "layer"] {
        assert!(!said.contains(w), "`{w}` said of a steel part:\n{said}");
    }
    assert!(m.prints.is_empty());
    // A name no one knows is said to be one, not weighed as PLA.
    let m = ploceus_eval::evaluate("part a material unobtainium {\n  b = box(10, 10, h: 10)\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0622"), "{:?}", m.diags);
}

#[test]
fn a_part_says_how_it_is_made() {
    let made = |src: &str| build(src).parts[0].of.expect("a material").made.word();
    let part = |tail: &str| format!("part a {tail} {{\n  b = box(20, 20, h: 5)\n}}\n");
    assert_eq!(made(&part("material al6061")), "machined");
    assert_eq!(made(&part("material dx51d")), "sheet");
    assert_eq!(made(&part("material a380")), "cast");
    assert_eq!(made(&part("material PLA")), "printed");
    assert_eq!(made(&part("material pc")), "machined");
    // Plastic that prints, on a design that has a printer.
    assert_eq!(made(&format!("printer {{ nozzle: 0.4 mm }}\n{}", part("material pc"))), "printed");
    assert_eq!(made(&part("material abs made: moulded")), "moulded");
    // Moulded, it is as strong across as along.
    let m = build(&part("material abs made: moulded"));
    let row = m.parts[0].of.unwrap().row;
    assert_eq!((row.tensile_xy, row.name), (row.tensile_z, "ABS (moulded)"));
}

#[test]
fn a_plain_material_is_the_one_the_parts_are_of() {
    let m = ploceus_eval::evaluate("part a material al6061 { b = box(10, 10, h: 10) }\ncheck material.yield == 276 MPa\ncheck material.service >= 70 degC\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
    // A metal does not soften as a plastic does: it reads as what it is used up to.
    let m = ploceus_eval::evaluate("part a material al6061 { b = box(10, 10, h: 10) }\ncheck material.softening == material.service\n");
    assert_eq!((m.errors(), m.checks[0].pass), (0, Some(true)), "{:?}", m.diags);
    // Two kinds of parts: it has to say which.
    let two = "part a material al6061 { b = box(10, 10, h: 10) }\npart c material oak { b = box(10, 10, h: 10) at {x: 50, y: 0} }\n";
    let m = ploceus_eval::evaluate(&format!("{two}check material.yield >= 1 MPa\n"));
    assert!(m.checks[0].pass.is_none() && m.checks[0].detail.contains("does not say which"), "{:?}", m.checks);
    let m = ploceus_eval::evaluate(&format!("{two}check a.material.yield == 276 MPa\n"));
    assert_eq!(m.checks[0].pass, Some(true));
    // The printer's, where it has one.
    let m = ploceus_eval::evaluate("printer { material: PETG }\npart a { b = box(10, 10, h: 10) }\ncheck material.softening >= 60 degC\n");
    assert_eq!(m.checks[0].pass, Some(true));
}

/// A made part with no material is an error that names every one of them once; the printer's does
/// for them all, and a reference or a fixed part need not say.
#[test]
fn a_part_has_a_material() {
    let of = |src: &str| ploceus_eval::evaluate(src).diags.iter().filter(|d| d.code == "E0622").map(|d| d.message.clone()).collect::<Vec<_>>();
    let parts = "part a {\n  b = box(10, 10, h: 10)\n}\npart b {\n  b = box(10, 10, h: 10) at {x: 30}\n}\npart wall fixed {\n  b = box(10, 10, h: 10) at {x: 60}\n}\n";
    assert_eq!(of(parts), ["`a` and `b` have no material"]);
    assert!(of(&format!("printer {{ material: PETG }}\n{parts}")).is_empty());
    assert_eq!(of("part a material unobtainium {\n  b = box(10, 10, h: 10)\n}\n"), ["`unobtainium` is not a material Ploceus knows"]);
    assert!(of("part a reference material unobtainium {\n  b = box(10, 10, h: 10)\n}\n").is_empty());
    // Nothing is weighed as something it was not said to be.
    let m = ploceus_eval::evaluate("part a {\n  b = box(10, 10, h: 10)\n}\ncheck mass(a) < 100 g\n");
    assert!(m.checks[0].pass != Some(true) && m.checks[0].detail.contains("`a` has no material"), "{:?}", m.checks[0].detail);
}

/// What an `include` says of a file's parts goes for those that do not say it themselves.
#[test]
fn an_include_says_what_a_files_parts_are_of() {
    let dir = std::env::temp_dir().join(format!("ploceus-include-material-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("two.weave"), "part a {\n  b = box(10, 10, h: 10)\n}\npart b material steel {\n  b = box(10, 10, h: 10) at {x: 30}\n}\n").unwrap();
    let of = |line: &str| {
        let m = ploceus_eval::evaluate_in(line, Some(&dir));
        (m.errors(), m.parts.iter().map(|p| (p.name.clone(), p.reference, p.of.map(|o| o.row.name))).collect::<Vec<_>>())
    };
    let steel = ploceus_eval::material::lookup("steel").unwrap().name;
    assert_eq!(of("include \"two.weave\" as x\n").0, 1);
    assert_eq!(of("include \"two.weave\" as x material al6061 at {z: 5}\n"), (0, vec![("x_a".into(), false, Some("Aluminium 6061-T6")), ("x_b".into(), false, Some(steel))]));
    assert_eq!(of("include \"two.weave\" reference\n"), (0, vec![("a".into(), true, None), ("b".into(), true, Some(steel))]));
    std::fs::remove_dir_all(&dir).ok();
}

/// A shelf of glass that holds its load for a minute breaks under it in weeks: `creep` says so,
/// and the safety factor says what it is a factor of.
#[test]
fn glass_left_loaded_is_judged_by_how_long() {
    let shelf = |n: f64| build(&format!("part a material glass {{ b = box(100, 20, h: 5) }}\nfixed a.b.side(-x)\nload {n} N at a.b.side(+x) toward -z\ncheck creep(a, for: 10 years) <= 1 mm\ncheck safety_factor(a) >= 2.2\n"));
    let m = shelf(5.0);
    assert!(ploceus_eval::estimates::kept(&m.checks[0]) && m.checks[1].pass == Some(true), "{:?}", m.checks);
    assert!(detail(&m, 1).contains("break at 19 MPa: ask for 2.2 or more"), "{}", detail(&m, 1));
    let m = shelf(8.0);
    assert_eq!((m.checks[0].pass, m.checks[1].pass), (Some(false), Some(true)), "{:?}", m.checks);
    assert!(detail(&m, 0).contains("bears 7.22 MPa that long") && detail(&m, 0).contains("may break after about"), "{}", detail(&m, 0));
}
