//! Gears chamfered for the first layer (E0904's gap): `gear(…, chamfer: 0.4)` builds the
//! bottom outline's chamfer with the gear, W0755 on a gear names it, and the edge-by-edge
//! `chamfer edges(g.bottom, g)` builds too.

use ploceus_eval::{Model, digest, evaluate};
use std::time::Instant;
use ploceus_eval_testmods::timing;

fn codes(m: &Model) -> Vec<&'static str> {
    m.diags.iter().map(|d| d.code).collect()
}
fn volume(m: &Model, part: &str) -> f64 {
    let p = m.parts.iter().find(|p| p.name == part).expect("part");
    ploceus_kernel::mass_props(p.body.as_ref().expect("body")).volume
}

/// On a gear with many teeth the two arcs of a flank meet almost smoothly: the chamfer's
/// corner there used to be refused (E0520, "the drafted corner could not be fitted").
#[test]
fn a_gear_with_many_teeth_takes_its_chamfer() {
    for gear in ["gear(teeth: 72, module: 1, h: 5, chamfer: 0.3)", "gear(teeth: 60, module: 1.5, h: 5, chamfer: 0.4)", "gear(teeth: 144, module: 1, h: 5, chamfer: 0.3)", "gear(teeth: 72, module: 1, h: 5, helix: 20 deg, chamfer: 0.3)"] {
        let src = format!("part p material PLA {{\n  g = {gear}\n}}\n");
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", digest(&m, &src, "t.weave"));
        let v = ploceus_kernel::validate(m.parts[0].body.as_ref().unwrap());
        assert!(v.problems.is_empty(), "{gear}: {v:?}");
    }
}

#[test]
fn a_chamfered_gear_builds_valid_and_prints_without_support() {
    for gear in ["gear(teeth: 20, module: 2, h: 8, chamfer: 0.4)", "gear(teeth: 24, module: 1.5, h: 6, helix: 20 deg, chamfer: 0.3)", "gear(teeth: 30, module: 2, h: 8, helix: -15 deg, chamfer: 0.4)"] {
        let src = format!("printer {{ material: PETG }}\npart p {{\n  g = {gear}\n}}\n");
        let plain = src.replace(", chamfer: 0.4", "").replace(", chamfer: 0.3", "");
        let slow = timing::starved();
        let t = Instant::now();
        let m = evaluate(&src);
        let ms = t.elapsed().as_millis();
        assert_eq!(m.errors(), 0, "{}", digest(&m, &src, "t.weave"));
        assert!(codes(&m).is_empty(), "{}", digest(&m, &src, "t.weave"));
        let p = &m.parts[0];
        assert!(p.features[0].summary.contains("bottom chamfered"), "{}", p.features[0].summary);
        let v = ploceus_kernel::validate(p.body.as_ref().unwrap());
        assert!(v.problems.is_empty(), "{gear}: {:?}", v.problems);
        // The chamfer takes about the outline's length times c²/2 (a few mm³).
        let cut = volume(&evaluate(&plain), "p") - volume(&m, "p");
        assert!(cut > 5.0 && cut < 40.0, "{gear}: took {cut} mm³");
        assert!((ms as f64) < timing::scale(8000.0, slow), "{gear}: {ms} ms");
    }
}

#[test]
fn a_chamfer_too_big_for_the_teeth_is_refused_with_one_that_builds() {
    let src = "part p material PLA {\n  g = gear(teeth: 20, module: 2, h: 8, chamfer: 1.5)\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0680").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let fix = d.fix.clone().unwrap();
    let arg = fix.split('`').nth(1).unwrap();
    let fixed = src.replace("chamfer: 1.5", arg);
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{}", digest(&m, &fixed, "t.weave"));
}

#[test]
fn meshing_gears_on_the_bed_are_told_to_chamfer_and_the_fix_clears_it() {
    let src = "printer { material: PETG }\npart a {\n  g = gear(teeth: 20, module: 2, h: 8, helix: 15 deg)\n}\npart b {\n  g = gear(teeth: 30, module: 2, h: 8, helix: -15 deg) at {x: 51.76, y: 0, z: 0} spin 6\n}\n";
    let m = evaluate(src);
    let w: Vec<_> = m.diags.iter().filter(|d| d.code == "W0755").collect();
    assert!(!w.is_empty(), "{}", digest(&m, src, "t.weave"));
    let fix = w[0].fix.clone().unwrap();
    assert!(fix.contains("add `chamfer: 0.4` to `g = gear(…)`"), "{fix}");
    let fixed = src.replace("helix: 15 deg)", "helix: 15 deg, chamfer: 0.4)").replace("helix: -15 deg)", "helix: -15 deg, chamfer: 0.4)");
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{}", digest(&m, &fixed, "t.weave"));
    assert!(!codes(&m).contains(&"W0755"), "{}", digest(&m, &fixed, "t.weave"));
}

#[test]
fn a_spur_gear_bottom_chamfered_edge_by_edge_builds() {
    let src = "part p material PLA {\n  g = gear(teeth: 20, module: 2, h: 8)\n  foot = chamfer edges(g.bottom, g) 0.4\n}\n";
    let slow = timing::starved();
    let t = Instant::now();
    let m = evaluate(src);
    let ms = t.elapsed().as_millis();
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.weave"));
    assert!(!codes(&m).contains(&"E0904"), "{}", digest(&m, src, "t.weave"));
    let v = ploceus_kernel::validate(m.parts[0].body.as_ref().unwrap());
    assert!(v.problems.is_empty(), "{:?}", v.problems);
    // About the outline's length L times c²/2 (Steiner; the corners move it a little). L from
    // the plain prism: its sides' area is L h.
    let plain = evaluate("part p material PLA {\n  g = gear(teeth: 20, module: 2, h: 8)\n}\n");
    let mp = ploceus_kernel::mass_props(plain.parts[0].body.as_ref().unwrap());
    let len = (mp.area - 2.0 * mp.volume / 8.0) / 8.0;
    let cut = mp.volume - volume(&m, "p");
    let want = len * 0.4 * 0.4 / 2.0;
    assert!((cut - want).abs() < 0.1 * want, "took {cut} mm³, L c²/2 = {want}");
    assert!((ms as f64) < timing::scale(8000.0, slow), "{ms} ms");
}

#[test]
fn a_round_along_spur_gear_teeth_builds_valid() {
    // The whole bottom outline in one rolling-ball band: tips, flanks and roots.
    let src = "part pinion material PLA {\n  g = gear(teeth: 20, module: 2, h: 8)\n  foot = fillet edges(g.bottom, g) 0.4\n}\n";
    let m = ploceus_eval::evaluate(src);
    let d = digest(&m, src, "t.weave");
    assert_eq!(m.errors(), 0, "{d}");
    assert!(d.contains("the solids are valid"), "{d}");
    let plain = volume(&ploceus_eval::evaluate("part pinion material PLA {\n  g = gear(teeth: 20, module: 2, h: 8)\n}\n"), "pinion");
    let took = plain - volume(&m, "pinion");
    // The round of a convex edge lies within its chamfer: (1 - pi/4) r^2 per mm of edge, less
    // where the roots are concave; the outline is about 2 pi 20 mm round.
    assert!(took > 0.0 && took < 0.5 * 0.16 * 2.0 * std::f64::consts::PI * 21.0, "took {took} mm³");
}

#[test]
fn a_round_along_helical_gear_teeth_points_to_the_gear_chamfer_and_that_builds() {
    let src = "part pinion material PLA {\n  g = gear(teeth: 20, module: 2, h: 8, helix: 20 deg)\n  foot = fillet edges(g.bottom, g) 0.4\n}\n";
    let m = ploceus_eval::evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0904").unwrap_or_else(|| panic!("{}", ploceus_eval::digest(&m, src, "t.weave")));
    let fix = d.fix.as_deref().unwrap();
    assert!(fix.contains("helical") && fix.contains("`chamfer: 0.4`") && fix.contains("`g = gear(…)`"), "{fix}");
    let fixed = "part pinion material PLA {\n  g = gear(teeth: 20, module: 2, h: 8, helix: 20 deg, chamfer: 0.4)\n}\n";
    let m = ploceus_eval::evaluate(fixed);
    assert_eq!(m.errors(), 0, "{}", ploceus_eval::digest(&m, fixed, "t.weave"));
}

#[test]
fn a_round_too_big_for_gear_teeth_is_refused_with_one_that_builds() {
    let src = "part pinion material PLA {\n  g = gear(teeth: 16, module: 1.5, h: 8)\n  r = fillet g.top.edges 1.2\n}\n";
    let m = ploceus_eval::evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0520").unwrap_or_else(|| panic!("{}", ploceus_eval::digest(&m, src, "t.weave")));
    assert!(d.message.contains("does not fit round this outline"), "{}", d.message);
    assert!(d.fix.as_deref().unwrap().contains("smaller radius"));
    // (The CLI tries smaller sizes for the fix: 0.9 builds.)
    let smaller = src.replace("1.2", "0.9");
    let m = ploceus_eval::evaluate(&smaller);
    assert_eq!(m.errors(), 0, "{}", ploceus_eval::digest(&m, &smaller, "t.weave"));
}

#[test]
fn fine_gears_are_offered_a_chamfer_they_take() {
    // Module 1 takes at most 0.3 mm: W0755 offers that, not the usual 0.4 (which E0680 refuses).
    let src = "printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PLA }\npart a {\n  g = gear(teeth: 12, module: 1, h: 4)\n}\npart b {\n  g = gear(teeth: 24, module: 1, h: 4) at {x: 18, y: 0, z: 0} spin -7.5\n}\n";
    let m = evaluate(src);
    let w: Vec<_> = m.diags.iter().filter(|d| d.code == "W0755").collect();
    assert!(!w.is_empty(), "{}", digest(&m, src, "t.weave"));
    let fix = w[0].fix.clone().unwrap();
    let arg = fix.split('`').nth(1).unwrap().to_string();
    assert_eq!(arg, "chamfer: 0.3", "{fix}");
    let fixed = src.replace("h: 4)", &format!("h: 4, {arg})"));
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{}", digest(&m, &fixed, "t.weave"));
    assert!(!codes(&m).contains(&"W0755"), "{}", digest(&m, &fixed, "t.weave"));
}

#[test]
fn a_gear_chamfered_edge_by_edge_after_its_bore_points_to_the_gear_chamfer() {
    // The bore's rim on the bottom face is not picked, so the outline bevel does not take it;
    // the refusal offers the gear's own chamfer, which builds with the bore.
    let src = "part pinion material PLA {\n  g = gear(teeth: 15, module: 1.5, h: 6)\n  bore = cut hole(d: 5) on g.top through\n  ch = chamfer edges(g.bottom, g) 0.4\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0904").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let fix = d.fix.as_deref().unwrap();
    assert!(fix.contains("add `chamfer: 0.4` to `g = gear(…)` and leave out this line"), "{fix}");
    let fixed = src.replace("h: 6)", "h: 6, chamfer: 0.4)").replace("  ch = chamfer edges(g.bottom, g) 0.4\n", "");
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{}", digest(&m, &fixed, "t.weave"));
    assert!(m.parts[0].features[0].summary.contains("bottom chamfered 0.4"));
    let v = ploceus_kernel::validate(m.parts[0].body.as_ref().unwrap());
    assert!(v.problems.is_empty(), "{:?}", v.problems);
}

#[test]
fn a_helical_gear_chamfered_edge_by_edge_is_quick_and_matches_the_gear_chamfer() {
    // The band and the gear above meet on the cut's own outline: joined there without a
    // boolean, so the twisted flanks are not intersected again (8 s before, about 1 s now).
    let src = "part p material PLA {\n  g = gear(teeth: 12, module: 2, h: 8, helix: 20 deg)\n  ch = chamfer edges(g.bottom, g) 0.5\n}\n";
    let slow = timing::starved();
    let t = Instant::now();
    let m = evaluate(src);
    let ms = t.elapsed().as_millis();
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.weave"));
    let v = ploceus_kernel::validate(m.parts[0].body.as_ref().unwrap());
    assert!(v.problems.is_empty(), "{:?}", v.problems);
    let own = evaluate("part p material PLA {\n  g = gear(teeth: 12, module: 2, h: 8, helix: 20 deg, chamfer: 0.5)\n}\n");
    let (a, b) = (volume(&m, "p"), volume(&own, "p"));
    assert!((a - b).abs() < 0.05, "edge by edge {a} against the gear's own {b}");
    assert!((ms as f64) < timing::scale(4000.0, slow), "{ms} ms");
}

#[test]
fn a_round_on_part_of_a_spur_gear_outline_ends_on_the_flanks() {
    // The tips alone: each round runs on past its corner and is cut by the flank it meets
    // there (`blend_end`), so it ends where its surface leaves the tooth through the flank
    // (it was refused as unbuilt, with the whole outline as the fix). It takes less than the
    // whole outline's round and more than nothing; the whole outline still builds.
    let src = "part pinion material PLA {\n  g = gear(teeth: 18, module: 2, h: 8)\n  r = fillet edges(g.top, g.tip) 0.5\n}\n";
    let m = ploceus_eval::evaluate(src);
    assert_eq!(m.errors(), 0, "{}", ploceus_eval::digest(&m, src, "t.weave"));
    let v = ploceus_kernel::validate(m.parts[0].body.as_ref().unwrap());
    assert!(v.problems.is_empty(), "{:?}", v.problems);
    let bare = ploceus_eval::evaluate("part pinion material PLA {\n  g = gear(teeth: 18, module: 2, h: 8)\n}\n");
    let whole = src.replace("edges(g.top, g.tip)", "g.top.edges");
    let mw = ploceus_eval::evaluate(&whole);
    assert_eq!(mw.errors(), 0, "{}", ploceus_eval::digest(&mw, &whole, "t.weave"));
    let (v0, vt, vw) = (volume(&bare, "pinion"), volume(&m, "pinion"), volume(&mw, "pinion"));
    assert!(vt < v0 && vt > vw, "tips {vt}, bare {v0}, whole outline {vw}");
}

#[test]
fn a_round_far_too_big_for_gear_teeth_is_refused_for_its_size() {
    // Past the radius where the moved outline first crosses itself the rounds' corners cannot
    // be followed: still refused for its size, not as unbuilt.
    for r in ["1.9", "2.5"] {
        let src = format!("part pinion material PLA {{\n  g = gear(teeth: 18, module: 2, h: 8)\n  r = fillet g.top.edges {r}\n}}\n");
        let m = ploceus_eval::evaluate(&src);
        let d = m.diags.iter().find(|d| d.code == "E0520").unwrap_or_else(|| panic!("{}", ploceus_eval::digest(&m, &src, "t.weave")));
        assert!(d.message.contains("does not fit round this outline"), "{}", d.message);
    }
}
