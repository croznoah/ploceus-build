//! A deflection asked for at a point that is not in the part's material (a face's middle over
//! a slot, as `at: hook.arm.top` is on a forked arm) has no displacement of its own. FEA used
//! to answer 0 mm there, a pass whatever the load; it answers with the peak and says why.

#[test]
fn a_probe_over_a_gap_answers_with_the_peak_not_zero() {
    let src = "printer { material: PLA }\npart hook print: -y {\n  plate = box(4, 40, h: 30)\n  arm = add box(18, 5, h: 60) on plate.side(+x) at {z: 15}\n  fork = cut box(6, 5, h: 50) on arm.top\n}\nfixed hook.plate.side(-x)\nload 10 N at hook.arm.top toward -z\ncheck deflection(hook, at: hook.arm.top) <= 0.05 mm\n";
    let m = ploceus_eval::evaluate(src);
    let c = m.checks.iter().find(|c| c.text.starts_with("deflection(hook")).unwrap();
    assert!(c.detail.contains("[FEA"), "{}", c.detail);
    assert_eq!(c.pass, Some(false), "the prongs bend well over 0.05 mm under 10 N: {}", c.detail);
    assert!(c.detail.contains("not in the part's material") && c.detail.contains("its peak"), "{}", c.detail);
    assert!(!c.detail.contains(" is 0 mm"), "{}", c.detail);
}
