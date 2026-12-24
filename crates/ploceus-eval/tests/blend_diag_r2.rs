//! What the build says around rounds and outlines that cannot be made (eval round u6, the
//! whale tape dispenser): the line at fault is named, and each fix offered is one that builds.

use ploceus_eval::fixes::{self, BUILDS};
use ploceus_eval::{Model, Status, evaluate_in};
use std::time::Duration;

fn built(src: &str) -> Model {
    let mut m = evaluate_in(src, None);
    fixes::verify(&mut m, src, None, Duration::from_secs(120));
    m
}

/// The base fails, an `add` placed on its own still builds, and the cuts after it were each
/// reported as W0510 "the cutter misses the body", sending the agent after the cuts. They are
/// skipped because of the failed base, as they are when nothing else builds.
#[test]
fn cuts_after_a_failed_base_are_skipped_even_beside_an_independent_add() {
    let src = "part body material PLA {\n  shell  = polygon([0, 0], [80, 0], [80, 60, 14], spline([40, 80]), [0, 60], h: 50) at {x: 0, y: -25, z: 0} along +y\n  fin    = add box(x: 10, y: 10, z: 10) at {x: -20, y: 0, z: 90}\n  well   = cut cylinder(d: 30, h: 20) at {x: 40, y: -10, z: 30} along +y\n  ballast = cut box(x: 40, y: 30, z: 8) at {x: 40, y: 0, z: 0}\n}\n";
    let m = evaluate_in(src, None);
    let r = ploceus_eval::digest(&m, src, "base.weave");
    assert!(m.diags.iter().any(|d| d.code == "E0341"), "{r}");
    assert!(!m.diags.iter().any(|d| d.code == "W0510" || d.code == "W0511"), "{r}");
    let fs = &m.parts[0].features;
    assert!(matches!(fs.iter().find(|f| f.name == "fin").map(|f| &f.status), Some(Status::Ok)), "{r}");
    for cut in ["well", "ballast"] {
        assert!(matches!(fs.iter().find(|f| f.name == cut).map(|f| &f.status), Some(Status::Skipped(d)) if d == "shell"), "{cut}: {r}");
    }
}

/// A radius on a corner beside a `spline(…)` run (E0341) got the generic "go round once without
/// crossing". The fix now says what is wrong there, and leads with the outline rewritten so the
/// point is part of the run: tried, and it builds.
#[test]
fn a_rounded_corner_beside_a_smooth_run_gets_a_fix_that_builds() {
    let src = "part body material PLA {\n  shell  = polygon([0, 0], [80, 0], [80, 60, 14], spline([40, 80]), [0, 60], h: 50) at {x: 0, y: -25, z: 0} along +y\n}\n";
    let m = built(src);
    let d = m.diags.iter().find(|d| d.code == "E0341").expect("E0341");
    let fix = d.fix.as_deref().unwrap_or("");
    assert!(fix.contains("spline([80, 60], [40, 80])") && fix.contains(BUILDS), "{fix}");
    assert!(!fix.contains("go round once without crossing"), "{fix}");
    let offered = fixes::offered(fix);
    assert_eq!(offered.len(), 1, "{fix}");
    let fixed = fixes::apply_offered(&m, d, src, &offered[0]).expect("applies");
    assert_eq!(evaluate_in(&fixed, None).errors(), 0, "{fixed}");
}

/// A fillet on an added slab's cap edges, refused where that outline meets a corner of the base
/// beside a spline run (E0904). Its fix said "give the outline's corners a radius
/// (`rect(40, 40, r: 4)`)", which there leads straight into E0341, and did not say the corner is
/// the base's. It now names the base's point, and how to make it smooth beside a run.
#[test]
fn a_round_refused_at_another_features_corner_names_that_corner() {
    let src = "part body material PLA {\n  shell = polygon([-46, 0], [70, 0], [86, 70], spline([25, 101], [-20, 94]), [-48, 72], [-62, 50], spline([-60, 30]), [-52, 10], h: 50) at {x: 0, y: -25, z: 0} along +y\n  tail  = add polygon([-48, 72], spline([-66, 62], [-80, 74]), [-88, 101], [-98, 101], spline([-96, 70], [-80, 42]), [-55, 22], h: 26) at {x: 0, y: -13, z: 0} along +y\n  tl_r  = fillet tail.top.edges 4\n}\n";
    let m = evaluate_in(src, None);
    let d = m.diags.iter().find(|d| d.code == "E0904").expect("E0904");
    let fix = d.fix.as_deref().unwrap_or("");
    // Since the blend-family kernel fixes the first corner the kernel meets is the seam where
    // `tail`'s outline runs into `shell.side(7)` (before, `shell`'s own point 7): either way the
    // fix names the other feature and not `rect(40, 40, r: 4)`.
    if d.message.contains("shell.side(6) and shell.side(7)") {
        assert!(fix.contains("point 7 of `shell`'s outline, not of `tail`'s"), "{fix}");
        assert!(fix.contains("inside that `spline(…)`"), "{fix}");
    } else {
        assert!(d.message.contains("shell.side(7) and tail.side(5)"), "{}", d.message);
        assert!(fix.contains("where `shell` and `tail` meet, not a point of either outline"), "{fix}");
    }
    assert!(!fix.contains("rect(40, 40, r: 4)"), "{fix}");
}

/// An explicit round that the kernel builds closed and valid but that leaves a 0 mm fin beside
/// a notch (its end running out on the curved top): refused at the line (E0700), with the
/// largest smaller size that builds.
#[test]
fn an_explicit_round_that_leaves_a_fin_is_refused_with_a_size_that_builds() {
    let src = "part body material PLA {\n  shell  = polygon([-60, 0], [80, 0], [80, 70], spline([25, 101], [-20, 94]), [-60, 60], h: 50) at {x: 0, y: -25, z: 0} along +y\n  well_o = cut box(x: 70, y: 23, z: 80) at {x: 0, y: 0, z: 50}\n  pin_l  = cut box(x: 6.5, y: 29, z: 80) at {x: 0, y: 0, z: 50}\n  soft   = fillet edges(pin_l, well_o) 2.5\n}\n";
    let m = built(src);
    let r = ploceus_eval::digest(&m, src, "notch.weave");
    let d = m.diags.iter().find(|d| d.code == "E0700").expect("E0700");
    assert!(d.message.contains("leaves a wall 0 mm thick"), "{r}");
    assert!(!m.diags.iter().any(|d| d.code == "W0530"), "{r}");
    let offered = fixes::offered(d.fix.as_deref().unwrap_or(""));
    assert!(offered.first().is_some_and(|l| l.starts_with("soft   = fillet edges(pin_l, well_o) ")), "{r}");
    let fixed = fixes::apply_offered(&m, d, src, &offered[0]).expect("applies");
    let after = evaluate_in(&fixed, None);
    assert_eq!(after.errors(), 0, "{fixed}");
    assert!(!after.diags.iter().any(|d| d.code == "W0530"), "{fixed}");
}

/// The "checked" note said "walls at least 0.8 mm thick" even when W0530 had just found a
/// thinner one.
#[test]
fn the_checked_note_does_not_claim_walls_w0530_found_too_thin() {
    let src = "part plate material PLA {\n  body = box(20, 0.5, h: 10)\n}\n";
    let m = evaluate_in(src, None);
    let r = ploceus_eval::digest(&m, src, "plate.weave");
    assert!(m.diags.iter().any(|d| d.code == "W0530"), "{r}");
    assert!(r.contains("walls at least 0.8 mm thick: not everywhere, see W0530"), "{r}");
}

/// Following the E0904 fix (the shell's corner put into its spline run), the tail's cap round
/// stops at the corner where the tail runs into the shell: a seam between two features, not a
/// point of either outline. The generic fix said to give the outline's corners a radius
/// (`rect(40, 40, r: 4)`), which no point can take there. It says what that corner is.
#[test]
fn a_round_refused_where_two_features_meet_does_not_ask_for_a_radius() {
    let src = "part body material PLA {\n  shell = polygon([-46, 0], [70, 0], [86, 70], spline([25, 101], [-20, 94]), [-48, 72], spline([-62, 50], [-60, 30]), [-52, 10], h: 50) at {x: 0, y: -25, z: 0} along +y\n  tail  = add polygon([-48, 72], spline([-66, 62], [-80, 74]), [-88, 101], [-98, 101], spline([-96, 70], [-80, 42]), [-55, 22], h: 26) at {x: 0, y: -13, z: 0} along +y\n  tl_r  = fillet tail.top.edges 4\n}\n";
    let m = built(src);
    let r = ploceus_eval::digest(&m, src, "seam.weave");
    let d = m.diags.iter().find(|d| d.code == "E0904").unwrap_or_else(|| panic!("E0904 expected\n{r}"));
    let fix = d.fix.as_deref().unwrap_or("");
    assert!(fix.contains("where `shell` and `tail` meet") || fix.contains("where `tail` and `shell` meet"), "{r}");
    assert!(!fix.contains("rect(40, 40, r: 4)"), "{r}");
}
