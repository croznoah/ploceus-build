//! Bugs the corpus runner (`panda corpus`, `panda sweep-all`) found, kept as tests.

use panda_eval::evaluate;

/// A shelf bracket loaded at its arm's tip went to FEA, and the tetrahedral mesher's crease
/// protection indexed a triangle made by a split earlier in the same pass: a panic
/// (index out of bounds in `tetmesh.rs`) instead of a result.
#[test]
fn a_loaded_bracket_with_a_rib_meshes_without_a_panic() {
    let src = "design shelf_bracket \"Shelf bracket\"\nparam arm_l = 120 in 80..200\nparam plate_h = 100 in 70..160\nparam w = 25 in 18..40\nparam t = 6 in 4..10\n\npart bracket material PETG {\n  wall   = box(w, t, h: plate_h) at {x: 0, y: t / 2, z: 0}\n  arm    = add box(w, arm_l, h: t) at {x: 0, y: arm_l / 2, z: plate_h - t}\n  brace  = add rib(t: t) between arm.bottom and wall.side(+y)\n  screws = cut hole(M4 countersunk) on wall.side(+y) at [{x: 0, z: plate_h * 0.2}, {x: 0, z: plate_h * 0.5}] through\n}\nfixed bracket.wall.side(-y)\nload 100 N at bracket.arm.side(+y) toward -z\ncheck deflection(bracket, at: bracket.arm.side(+y)) <= 3 mm\ncheck safety_factor(bracket) >= 2\n";
    // Cold: no FEA result from the disk cache.
    panda_eval::sim::fea::set_cache_dir(None);
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
    let d = m.checks.iter().find(|c| c.text.starts_with("deflection")).expect("the deflection check ran");
    assert!(d.pass.is_some(), "the deflection check has an answer: {}", d.detail);
}

/// Every error carries a fix line: a feature name hidden by a param of the same name used to
/// give "a number has no `.bottom`" with nothing to do about it.
#[test]
fn a_field_of_a_number_says_what_to_change() {
    let src = "design t\nparam arm = 40 in 20..60\npart p {\n  base = box(40, 40, h: 4)\n  rib_ = add rib(t: 3) between arm.bottom and base.top\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0310").expect("E0310 for `arm.bottom`");
    assert!(d.fix.as_deref().is_some_and(|f| f.contains("rename")), "{:?}", d.fix);
}

/// E0904 (a blend the kernel does not build yet) always says what builds instead, even when
/// there is no earlier round to reorder.
#[test]
fn a_blend_not_built_yet_has_a_fix() {
    // The corpus design that showed it: a chamfer around a tab whose outline meets a round.
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/runs/fi4/x-split-edit.panda"));
    let Ok(src) = src else { return };
    let m = panda_eval::evaluate_in(&src, Some(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/runs/fi4"))));
    for d in m.diags.iter().filter(|d| d.code == "E0904") {
        assert!(d.fix.as_deref().is_some_and(|f| !f.trim().is_empty()), "{}: {:?}", d.message, d.fix);
    }
}
