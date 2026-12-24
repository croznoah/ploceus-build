//! Bugs the corpus runner (`ploceus corpus`, `ploceus sweep-all`) found, kept as tests.

use ploceus_eval::evaluate;
use ploceus_eval_testmods::timing;

/// A shelf bracket loaded at its arm's tip went to FEA, and the tetrahedral mesher's crease
/// protection indexed a triangle made by a split earlier in the same pass: a panic
/// (index out of bounds in `tetmesh.rs`) instead of a result.
#[test]
fn a_loaded_bracket_with_a_rib_meshes_without_a_panic() {
    let src = "design shelf_bracket \"Shelf bracket\"\nparam arm_l = 120 in 80..200\nparam plate_h = 100 in 70..160\nparam w = 25 in 18..40\nparam t = 6 in 4..10\n\npart bracket material PETG {\n  wall   = box(w, t, h: plate_h) at {x: 0, y: t / 2, z: 0}\n  arm    = add box(w, arm_l, h: t) at {x: 0, y: arm_l / 2, z: plate_h - t}\n  brace  = add rib(t: t) between arm.bottom and wall.side(+y)\n  screws = cut hole(M4 countersunk) on wall.side(+y) at [{x: 0, z: plate_h * 0.2}, {x: 0, z: plate_h * 0.5}] through\n}\nfixed bracket.wall.side(-y)\nload 100 N at bracket.arm.side(+y) toward -z\ncheck deflection(bracket, at: bracket.arm.side(+y)) <= 3 mm\ncheck safety_factor(bracket) >= 2\n";
    // Cold: no FEA result from the disk cache.
    let _turn = ploceus_eval::sim::fea::test_turn(timing::starved());
    ploceus_eval::sim::fea::set_cache_dir(None);
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
    let d = m.checks.iter().find(|c| c.text.starts_with("deflection")).expect("the deflection check ran");
    assert!(d.pass.is_some(), "the deflection check has an answer: {}", d.detail);
}

/// Every error carries a fix line: a feature name hidden by a param of the same name used to
/// give "a number has no `.bottom`" with nothing to do about it.
#[test]
fn a_field_of_a_number_says_what_to_change() {
    let src = "design t\nparam arm = 40 in 20..60\npart p material PLA {\n  base = box(40, 40, h: 4)\n  rib_ = add rib(t: 3) between arm.bottom and base.top\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0310").expect("E0310 for `arm.bottom`");
    assert!(d.fix.as_deref().is_some_and(|f| f.contains("rename")), "{:?}", d.fix);
}

/// E0904 (a blend the kernel does not build yet) always says what builds instead, even when
/// there is no earlier round to reorder.
#[test]
fn a_blend_not_built_yet_has_a_fix() {
    // A chamfer round a tab whose edges end on a lofted (spline) side: the end is not cut by
    // a spline face yet. (The corpus design that first showed it, fi4's chamfer ending in a
    // round, builds now: `chamfer_ending_in_a_round_builds` below.)
    let src = "part p material PLA {\n  body = loft(circle(d: 40), circle(d: 30), circle(d: 38), at: [0, 30, 50])\n  tab = add box(6, 30, h: 8) at {x: 0, y: -25, z: 20}\n  ch = chamfer edges(tab.top, tab) 1\n}\n";
    let m = evaluate(src);
    let e = m.diags.iter().filter(|d| d.code == "E0904").collect::<Vec<_>>();
    assert!(!e.is_empty(), "the design still meets E0904 (if the kernel now builds it, move this test to another case): {:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
    for d in e {
        assert!(d.fix.as_deref().is_some_and(|f| f.contains("outside")), "{}: {:?}", d.message, d.fix);
    }
}

/// The corpus design above used to meet E0904: a chamfer round a tab whose outline runs into
/// a hole's bore. Its edges now end on the bore, cut by it.
#[test]
fn chamfer_ending_in_a_round_builds() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/runs/fi4/x-split-edit"));
    let src = std::fs::read_to_string(dir.join("design.weave")).expect("the corpus design is there");
    let m = ploceus_eval::evaluate_in(&src, Some(dir));
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
    for p in &m.parts {
        if let Some(b) = &p.body {
            assert!(ploceus_kernel::check(b).problems.is_empty(), "{}: {:?}", p.name, ploceus_kernel::check(b).problems);
        }
    }
}

/// Errors the parameter sweep met without a fix line, each at a param's end: every one now
/// says what to change.
#[test]
fn errors_met_at_the_ends_of_param_ranges_have_fixes() {
    let cases: &[(&str, &str)] = &[
        // A param for a lean that goes past what a feature on a face leans (0 is no lean).
        ("E0538", "design t\nparam lean = 80 in 0..80\npart p material PLA {\n  base = box(30, 30, h: 20)\n  arm = add box(10, 4, h: 20) on base.side(-y) at {z: 10} tilt lean toward +z\n}\n"),
        // Corner radii that outgrow the side between them.
        ("E0341", "design t\npart p material PLA {\n  body = polygon([0, 0], [20, 0, 3], [20, 4, 3], [0, 4], h: 5)\n}\n"),
        // A width worked out from params that goes below 0.
        ("E0324", "design t\nparam d = 4 in 4..10\npart p material PLA {\n  body = box(d - 6, 10, h: 5)\n}\n"),
        // A fillet param at 0.
        ("E0520", "design t\nparam r = 0 in 0..2\npart p material PLA {\n  body = box(20, 20, h: 10)\n  round = fillet body.top.edges r\n}\n"),
    ];
    for (code, src) in cases {
        let m = evaluate(src);
        let d = m.diags.iter().find(|d| d.code == *code && d.severity == ploceus_lang::Severity::Error);
        let Some(d) = d else { panic!("expected {code}: {:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>()) };
        assert!(d.fix.as_deref().is_some_and(|f| !f.trim().is_empty()), "{code} {}: no fix", d.message);
    }
}

/// A pocket whose corner radius is the box's corner radius less a wall of the same size
/// (`r: corner_r - wall` at its end) is square-cornered, not "profile segment has zero length".
#[test]
fn a_pocket_corner_radius_worked_out_to_zero_is_square() {
    let src = "design t\nparam wall = 3 in 2..3\nparam corner_r = 3 in 3..6\npart p material PLA {\n  body = rounded_box(60, 40, h: 20, r: corner_r)\n  cavity = cut pocket(inset: wall, depth: 16, r: corner_r - wall) on body.top\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
    // What the sweep met: the difference is not exactly 0 but a rounding error above it
    // (1.1 + 2.2 is 3.3000000000000003), which made corner arcs of zero length.
    let src = "design t\nparam wall = 3.3 in 2..4\nlet corner_r = 1.1 + 2.2\npart p material PLA {\n  body = rounded_box(60, 40, h: 20, r: corner_r)\n  cavity = cut pocket(inset: wall, depth: 16, r: corner_r - wall) on body.top\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
}

/// A chamfer round a knurled knob's top outline: the outline bevel (one ruled loft, for gear
/// bottoms) takes outlines that turn sharp corners beside curved walls, and refused this one
/// (the setback between 2 mm knurl grooves is narrower than twice the size). The edge-by-edge
/// blend builds it, so a refusal from the loft falls back to it.
#[test]
fn a_knurled_knobs_top_chamfer_builds() {
    let src = include_str!("../../../corpus/new/knob_d_shaft.weave");
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
}

/// `ploceus sweep-all` on runs/hb4-sonnet-review/h-mug.1 at d=60 h=70 wall=2: the handle pokes
/// above the rim, so the rim's outline turns sharp corners where the handle meets it, and the
/// rim fillet is refused as that corner (E0904, with where it is). When the failure record
/// replaced message parsing, the place where the blend's boolean lost track (edges crossing at
/// the rim's far side from the handle) was taken for the failure's place, and the refusal
/// became E0520 "could not rebuild face" with a fix about upright edges a mug does not have.
#[test]
fn a_mug_rim_round_meeting_its_handle_is_refused_at_the_corner() {
    let src = "design mug\nparam d = 60 in 60..100\nparam h = 70 in 70..120\nparam wall = 2 in 2..5\npart mug material PETG {\n  body   = cylinder(d: d, h: h)\n  handle = add tube(od: 64, id: 40, h: 10) at {x: 44, y: -5, z: 52} along +y\n  cavity = cut pocket(inset: wall, depth: h - 4) on body.top\n  rim    = fillet body.top.edges 1\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0904").unwrap_or_else(|| panic!("E0904 at the corner: {:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>()));
    assert!(d.message.contains("sharp corner") && d.message.contains("handle.top"), "{}", d.message);
    assert!(!m.diags.iter().any(|d| d.code == "E0520"), "{:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
}

/// The hook in runs/hb3-opus/h-hook at plate_h=95: the fillet fails where no ball touches both
/// faces, near a countersink, and the refusal names the outline's sharp corner within reach of
/// that place (body.side(+y) at the bore), not the first such corner anywhere on the part. The
/// kernel's record lost the place for "no ball of that size touches both faces", so another
/// corner was named.
#[test]
fn a_round_that_fits_no_ball_names_the_corner_near_where_it_failed() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/runs/hb3-opus"));
    let src = std::fs::read_to_string(dir.join("h-hook.weave")).expect("the corpus design is there");
    let src = src.lines().map(|l| if l.trim_start().starts_with("param plate_h") { l.split('=').next().unwrap().to_string() + "= 95 in 40..200" } else { l.to_string() }).collect::<Vec<_>>().join("\n");
    let m = ploceus_eval::evaluate_in(&src, Some(dir));
    let d = m.diags.iter().find(|d| d.code == "E0904").unwrap_or_else(|| panic!("{:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>()));
    assert!(d.message.contains("(2.25, 4.00, 95.00)") && d.message.contains("body.side(+y)"), "{}", d.message);
}
