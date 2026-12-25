//! Strength checks the build's tiers must answer (eval u23, a 360 mm fan trellis of 6 mm
//! extruded ribs): every build skipped its `stress` check because FEA of the thin, slender part
//! ran out of the build's 2 s, the skip told the agent to "build again when the machine is less
//! busy" (it was not; it failed the same way every time), the reduced model refused the
//! branching part, and the part did not fit the bed Ploceus assumed without saying so.

use ploceus_eval::fixes;
use ploceus_eval::{Model, digest, evaluate};
use std::time::{Duration, Instant};

/// The agent's final design (without the printer it added by hand).
const TRELLIS: &str = r#"design fan_trellis "Five-rib fan trellis with spike for a 15 cm pot, prints flat"
param thick = 6 in 4..10
part trellis material PETG print: -y {
  stem = polygon([-12, 45], [-12, 0], [-3, -60, 1], [3, -60, 1], [12, 0], [12, 45], h: thick) at {x: 0, y: -thick/2, z: 0} along +y
  rib1 = add polygon([-12.50, 30], [-5.50, 30], [-82.50, 300, 3], [-89.50, 300, 3], h: thick) at {x: 0, y: -thick/2, z: 0} along +y
  rib2 = add polygon([-8.00, 30], [-1.00, 30], [-39.50, 300, 3], [-46.50, 300, 3], h: thick) at {x: 0, y: -thick/2, z: 0} along +y
  rib3 = add polygon([-3.50, 30], [3.50, 30], [3.50, 300, 3], [-3.50, 300, 3], h: thick) at {x: 0, y: -thick/2, z: 0} along +y
  rib4 = add polygon([1.00, 30], [8.00, 30], [46.50, 300, 3], [39.50, 300, 3], h: thick) at {x: 0, y: -thick/2, z: 0} along +y
  rib5 = add polygon([5.50, 30], [12.50, 30], [89.50, 300, 3], [82.50, 300, 3], h: thick) at {x: 0, y: -thick/2, z: 0} along +y
  bar1 = add polygon([-30.21, 105], spline([-21.58, 111.86], [-12.95, 116.43], [-4.32, 118.71], [4.32, 118.71], [12.95, 116.43], [21.58, 111.86]), [30.21, 105], [30.21, 111], spline([21.58, 117.86], [12.95, 122.43], [4.32, 124.71], [-4.32, 124.71], [-12.95, 122.43], [-21.58, 117.86]), [-30.21, 111], h: thick) at {x: 0, y: -thick/2, z: 0} along +y
  bar2 = add polygon([-53.46, 185], spline([-38.18, 191.86], [-22.91, 196.43], [-7.64, 198.71], [7.64, 198.71], [22.91, 196.43], [38.18, 191.86]), [53.46, 185], [53.46, 191], spline([38.18, 197.86], [22.91, 202.43], [7.64, 204.71], [-7.64, 204.71], [-22.91, 202.43], [-38.18, 197.86]), [-53.46, 191], h: thick) at {x: 0, y: -thick/2, z: 0} along +y
  bar3 = add polygon([-75.83, 262], spline([-54.16, 268.86], [-32.50, 273.43], [-10.83, 275.71], [10.83, 275.71], [32.50, 273.43], [54.16, 268.86]), [75.83, 262], [75.83, 268], spline([54.16, 274.86], [32.50, 279.43], [10.83, 281.71], [-10.83, 281.71], [-32.50, 279.43], [-54.16, 274.86]), [-75.83, 268], h: thick) at {x: 0, y: -thick/2, z: 0} along +y
}
fixed trellis.stem.side(2), trellis.stem.side(4)
load 5 N at {x: 0, y: 0, z: 300} toward +y
check stress(trellis) <= trellis.material.yield / 2
check safety_factor(trellis) >= 2
"#;

fn check<'a>(m: &'a Model, start: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check {start}"))
}

/// The number after " is " in a check's detail.
fn value(detail: &str) -> f64 {
    let after = detail.split(" is ").nth(1).unwrap_or_else(|| panic!("no value in {detail}"));
    let num: String = after.chars().take_while(|ch| ch.is_ascii_digit() || *ch == '.').collect();
    num.parse().unwrap_or_else(|_| panic!("no number in {detail}"))
}

#[test]
fn a_flat_fan_of_ribs_answers_its_strength_checks() {
    let t0 = Instant::now();
    // (Half the limits: what the first mesh may be out by, when it is not refined, is 3.5 times.)
    let m = evaluate(&TRELLIS.replace("yield / 2", "yield").replace(">= 2", ">= 1"));
    let took = t0.elapsed();
    assert_eq!(m.errors(), 0);
    for start in ["stress(trellis", "safety_factor(trellis"] {
        let c = check(&m, start);
        // Before: skipped every build, "did not finish within its budget". (Its ribs are bars, about
        // as wide as thick: they twist more than a plate does, so it is FEA that answers.)
        assert_eq!(c.pass, Some(true), "{}", c.detail);
        assert!(c.detail.contains("FEA: "), "{}", c.detail);
    }
    // The hand calculation at the 24 x 6 stem where it leaves the spike: 6 M / (b t²) with
    // M = 5 N × 300 mm is 10.4 MPa; the rib roots just above it carry about that too.
    let s = value(&check(&m, "stress(trellis").detail);
    assert!((9.0..=15.0).contains(&s), "{s} MPa");
    let note = m.notes.iter().find(|n| n.text.starts_with("structural: `trellis`")).expect("structural note");
    assert!(note.text.contains("FEA:"), "{}", note.text);
    assert!(took < Duration::from_secs(20), "{took:?}");
}

/// A 24 x 6 mm strip 300 mm out from a spike held on its two flanks (no beam: held in two
/// places), 5 N across its tip. Beam theory: 6 M / (b t²) at the spike's top (M = 5 × 300) is
/// 10.4 MPa, and P L³ / (3 E I) at the tip is 52.1 mm (E 2000 MPa, I = 24 × 6³ / 12).
const SPIKE: &str = r#"design spike "a strip on a spike, held on the spike's flanks"
part s material PETG print: -y {
  stem = polygon([-12, 300], [-12, 0], [-3, -60], [3, -60], [12, 0], [12, 300], h: 6) at {x: 0, y: -3, z: 0} along +y
}
fixed s.stem.side(2), s.stem.side(4)
load 5 N at {x: 0, y: -3, z: 300} toward +y
check stress(s) <= 100 MPa
check deflection(s, at: {x: 0, y: -3, z: 300}) <= 500 mm
"#;

#[test]
fn the_plate_model_matches_beam_theory_where_beam_theory_holds() {
    let m = evaluate(SPIKE);
    assert_eq!(m.errors(), 0);
    let c = check(&m, "stress(s");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("flat plate"), "{}", c.detail);
    let s = value(&c.detail);
    assert!((9.8..=11.5).contains(&s), "{s} MPa: {}", c.detail);
    let c = check(&m, "deflection(s");
    assert!(c.detail.contains("flat plate") && c.detail.contains("at (0, -3, 300)"), "{}", c.detail);
    let d = value(&c.detail);
    assert!((50.0..=58.0).contains(&d), "{d} mm: {}", c.detail);
}

/// The fan with ribs thicker than its stem: not one thickness (no plate model), held on the two
/// flanks of its spike (no beam), branching (no beam past the stem).
const BRANCH: &str = r#"design fan "branching fan, ribs thicker than the stem"
part s material PETG print: -y {
  stem = polygon([-12, 45], [-12, 0], [-3, -60], [3, -60], [12, 0], [12, 45], h: 6) at {x: 0, y: -3, z: 0} along +y
  r1 = add polygon([-12.5, 30], [-5.5, 30], [-82.5, 300], [-89.5, 300], h: 8) at {x: 0, y: -4, z: 0} along +y
  r2 = add polygon([5.5, 30], [12.5, 30], [89.5, 300], [82.5, 300], h: 8) at {x: 0, y: -4, z: 0} along +y
  r3 = add polygon([-3.5, 30], [3.5, 30], [3.5, 300], [-3.5, 300], h: 8) at {x: 0, y: -4, z: 0} along +y
}
fixed s.stem.side(2), s.stem.side(4)
load 5 N at {x: 0, y: 0, z: 300} toward +y
"#;

#[test]
fn a_branching_part_no_model_takes_still_gets_a_bound_at_the_section_carrying_the_load() {
    // No check: no FEA runs, and the fact says what the stem carries.
    let m = evaluate(BRANCH);
    assert_eq!(m.errors(), 0);
    let note = m.notes.iter().find(|n| n.text.starts_with("structural: `s`")).expect("structural note");
    assert!(note.text.contains("not a clean beam, plate or pressure vessel"), "{}", note.text);
    // 6 M / (b t²) at the stem just above the spike: 6 × 5 × 300 / (24 × 36) = 10.4 MPa.
    let at = note.text.split("carries all the load past it to the supports: ").nth(1).unwrap_or_else(|| panic!("no bound: {}", note.text));
    let mpa: f64 = at.split(' ').next().unwrap().parse().unwrap();
    assert!((9.0..=11.5).contains(&mpa), "{mpa}: {}", note.text);
    assert!(note.text.contains("6 x 24 mm") && note.text.contains("at least that"), "{}", note.text);
    // A limit under that bound fails for certain, whatever FEA manages in the time.
    let src = format!("{BRANCH}check stress(s) <= 8 MPa\n");
    let m = evaluate(&src);
    let c = check(&m, "stress(s)");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    if c.detail.contains("at least") {
        assert!(c.detail.contains("bound at one section") && (9.0..=11.5).contains(&value(&c.detail)), "{}", c.detail);
    }
}

#[test]
fn the_out_of_time_message_says_busy_only_when_the_run_was_starved() {
    use ploceus_sim::budget::CpuUse;
    use ploceus_sim::fea::FeaError;
    let e = |cpu: f64, waited: f64, load: f64| FeaError::OutOfTime {
        stage: "solving the first mesh".into(),
        budget: Duration::from_secs(2),
        used: Some(CpuUse { wall: Duration::from_secs_f64(3.5), cpu: Some(Duration::from_secs_f64(cpu)), waited: Some(Duration::from_secs_f64(waited)), load: Some((load, 8)) }),
    }
    .to_string();
    // 3.3 s of processor time in 3.5 s, no waiting, a quiet machine: too large, every build.
    let big = e(3.3, 0.0, 2.0);
    assert!(big.contains("too large for this budget") && !big.contains("machine was busy"), "{big}");
    assert!(!big.contains("less busy"), "{big}");
    // Starved: 1.3 s of processor time in 3.5 s, waiting for a core most of it, or a machine
    // with four runnable threads for every core.
    for busy in [e(1.3, 0.0, 2.0), e(3.3, 2.0, 2.0), e(14.9, 0.0, 32.0)] {
        assert!(busy.contains("the machine was busy"), "{busy}");
    }
}

#[test]
fn the_fine_line_offered_for_a_run_out_of_time_builds_and_answers() {
    // The skip offers the check line with `fine: true` (`ploceus_eval::sim::fea::LONGER` is the
    // generic form): applied to a part FEA must run on, it builds and answers.
    let src = r#"design hook_side "wall hook"
part hook material PETG {
  plate = box(40, 4, h: 50) at {x: 0, y: 2, z: 0}
  arm   = add box(10, 40, h: 8) at {x: 0, y: 24, z: 0}
  web   = add box(4, 20, h: 20) at {x: 0, y: 14, z: 10}
}
fixed hook.plate.side(-y)
load 15 N at {x: 5, y: 40, z: 0} toward +x
check safety_factor(hook, fine: true) >= 3
"#;
    let _turn = ploceus_eval::sim::fea::test_turn(ploceus_eval_testmods::timing::starved());
    let m = evaluate(src);
    let c = check(&m, "safety_factor(hook, fine: true)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("fine FEA"), "{}", c.detail);
}

#[test]
fn a_part_larger_than_the_assumed_bed_says_so_and_how_to_give_the_real_one() {
    let m = evaluate(TRELLIS);
    let d = m.diags.iter().find(|d| d.code == "W0630").unwrap_or_else(|| panic!("no W0630: {}", digest(&m, TRELLIS, "t.weave")));
    assert!(d.message.contains("177") && d.message.contains("360") && d.message.contains("220 x 220 x 250 mm bed Ploceus assumed"), "{}", d.message);
    let fix = d.fix.as_deref().unwrap();
    assert!(fix.contains("`printer { bed: size(400, 400, 250) }`"), "{fix}");
    // The printer line is tried: it builds and clears the warning.
    let mut m2 = evaluate(TRELLIS);
    fixes::verify(&mut m2, TRELLIS, None, Duration::from_secs(120));
    let d2 = m2.diags.iter().find(|d| d.code == "W0630").unwrap();
    assert!(d2.fix.as_deref().unwrap().contains(&format!("`printer {{ bed: size(400, 400, 250) }}`{}", fixes::BUILDS)), "{:?}", d2.fix);
    let fixed = format!("printer {{ bed: size(400, 400, 250) }}\n{TRELLIS}");
    let m3 = evaluate(&fixed);
    assert!(!m3.diags.iter().any(|d| d.code == "W0630" || d.code == "W0620"));
    // A bed written by the design is the design's: W0620 as before, no W0630.
    let small = format!("printer {{ bed: size(220, 220, 250) }}\n{TRELLIS}");
    let m4 = evaluate(&small);
    assert!(m4.diags.iter().any(|d| d.code == "W0620") && !m4.diags.iter().any(|d| d.code == "W0630"));
}

#[test]
fn a_plate_with_a_sharp_inside_corner_says_to_round_it() {
    // An L-shaped lid held along one edge: the inside corner of the L concentrates stress
    // without limit in plate theory, as at a sharp inside edge in FEA.
    let src = r#"design lp "an L-shaped lid plate held on one edge"
part p material PETG {
  body = polygon([0, 0], [200, 0], [200, 80], [90, 80], [90, 160], [0, 160], h: 3)
}
fixed p.body.side(1)
load 4 N at {x: 60, y: 150, z: 3} toward -z
check stress(p) <= 30 MPa
"#;
    let m = evaluate(src);
    let c = check(&m, "stress(p)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("flat plate") && c.detail.contains("sharp inside corner of its outline near (90, 80, 1.5)") && c.detail.contains("round that corner"), "{}", c.detail);
}

// Verification round: the same class in other shapes.

/// The u23 trellis pushed sideways, in its own plane (wind along the fence): before, the plate
/// model refused a load in its plane and FEA of the thin part ran out of the build's time, so
/// the check was skipped every build.
#[test]
fn a_flat_part_loaded_in_its_own_plane_answers_in_the_reduced_tier() {
    let src = TRELLIS.replace("toward +y", "toward +x");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0);
    let c = check(&m, "stress(trellis");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("reduced: flat plate 6 mm thick"), "{}", c.detail);
    let note = m.notes.iter().find(|n| n.text.starts_with("structural: `trellis`")).expect("structural note");
    assert!(note.text.contains("plane stress in its plane") && !note.text.contains("FEA:"), "{}", note.text);
}

/// A 24 x 6 strip on a spike, pushed along its width (in its plane): beam theory on the strip,
/// bending about its 6 mm side: 6 M / (t w²) with M = 5 N × 294 mm (judged 6 mm above the
/// clamp's end) is 2.55 MPa; P L³ / (3 E I) with I = 6 × 24³ / 12 is 3.26 mm at the tip.
#[test]
fn in_its_plane_the_plate_model_matches_beam_theory() {
    let src = SPIKE.replace("toward +y", "toward +x");
    let m = evaluate(&src);
    let c = check(&m, "stress(s");
    assert!(c.detail.contains("flat plate"), "{}", c.detail);
    let s = value(&c.detail);
    assert!((2.4..=3.0).contains(&s), "{s} MPa: {}", c.detail);
    let c = check(&m, "deflection(s");
    let d = value(&c.detail);
    assert!((3.1..=3.6).contains(&d), "{d} mm: {}", c.detail);
    // Pushed on the diagonal, the two add: the stress is at least the across-only one (and the
    // deflection the vector sum, about the across-only one times 1/√2 across).
    let across = value(&check(&evaluate(SPIKE), "stress(s").detail);
    let diag = SPIKE.replace("toward +y", "toward {x: 1, y: 1, z: 0}");
    let s2 = value(&check(&evaluate(&diag), "stress(s").detail);
    assert!(s2 > 0.70 * across && s2 < 0.71 * across + 3.0, "{s2} vs {across}");
}

/// A flat sign bracket screwed to a wall through two holes: the round hole walls are faceted
/// differently in the held face's mesh and the part's, and the plate model refused it ("its
/// supports are not on its edges") and left it to FEA.
#[test]
fn a_flat_plate_held_at_its_screw_holes_is_a_plate() {
    let src = r#"design sign "flat sign bracket screwed to a wall at two holes"
part b material PETG print: -z {
  plate = box(160, 60, h: 4)
  holes = cut hole(d: 5) on plate.top at {x: -70, y: -20}, {x: -70, y: 20} through
}
fixed b.holes
load 3 N at {x: 78, y: 0, z: 4} toward -z
check stress(b) <= 40 MPa
"#;
    let m = evaluate(src);
    let c = check(&m, "stress(b)");
    assert!(c.detail.contains("reduced: flat plate 4 mm thick"), "{}", c.detail);
    let note = m.notes.iter().find(|n| n.text.starts_with("structural: `b`")).expect("structural note");
    assert!(note.text.contains("clamped along `b.holes`"), "{}", note.text);
    // At least the nominal bending across the plate at the holes: 6 M / (w t²) with
    // M = 3 N × 148 mm, w = 60 mm, t = 4 mm is 2.8 MPa; the screw holes concentrate it.
    assert!(value(&c.detail) > 2.8, "{}", c.detail);
}

/// The bound at the section all the load passes through names that section's own sizes, not
/// its extent along the load: the 24 x 6 stem pushed on the diagonal said "21.2 x 21.2 mm".
#[test]
fn the_bound_section_is_named_by_its_own_sizes_whatever_the_load_direction() {
    let src = BRANCH.replace("toward +y", "toward {x: 1, y: 1, z: 0}");
    let m = evaluate(&src);
    let note = m.notes.iter().find(|n| n.text.starts_with("structural: `s`")).expect("structural note");
    assert!(note.text.contains("(6 x 24 mm, 144 mm²) carries all the load"), "{}", note.text);
}

/// With a printer block that gives no bed, the assumed bed is still a guess: W0630 says the
/// printer gives no `bed:`, the line is to go in that block (one per design), and the bed it
/// offers never shrinks a size of the assumed one.
#[test]
fn the_assumed_bed_warning_fits_a_printer_without_a_bed_and_never_shrinks_the_bed() {
    let src = "printer { material: PETG, nozzle: 0.6 mm }\npart r {\n  b = box(40, 40, h: 300)\n}\n";
    let mut m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "W0630").unwrap_or_else(|| panic!("no W0630: {}", digest(&m, src, "t.weave")));
    assert!(d.message.contains("the printer gives no `bed:`"), "{}", d.message);
    let fix = d.fix.as_deref().unwrap();
    assert!(fix.contains("`printer { bed: size(220, 220, 300) }`") && fix.contains("one `printer` block"), "{fix}");
    fixes::verify(&mut m, src, None, Duration::from_secs(120));
    let fix = m.diags.iter().find(|d| d.code == "W0630").unwrap().fix.clone().unwrap();
    assert!(fix.contains(&format!("`printer {{ bed: size(220, 220, 300) }}`{}", fixes::BUILDS)), "{fix}");
}

/// A reduced answer that stands because FEA did not finish (within 30% of the limit) gives the
/// same check line with `fine: true` as a skip does, not the generic "put `fine: true` on the
/// check".
#[test]
fn a_reduced_answer_standing_for_fea_out_of_time_gives_the_fine_line() {
    let src = SPIKE.replace("check stress(s) <= 100 MPa", "check stress(s) <= 12 MPa");
    // FEA starved on purpose (its budgets times 0.01: under what a first mesh needs, so it is
    // not started; at 0.05 a quiet machine still solves the first mesh inside the wall-clock
    // limit, budget and a second, and answers).
    let _turn = ploceus_eval::sim::fea::test_turn(0.01);
    ploceus_eval::sim::fea::set_cache_dir(None);
    ploceus_eval::sim::fea::clear_memo();
    let m = evaluate(&src);
    let c = check(&m, "stress(s)");
    assert!(c.detail.contains("flat plate"), "{}", c.detail);
    assert!(c.detail.contains("FEA did not run"), "{}", c.detail);
    assert!(c.detail.contains("write the check as `check stress(s, fine: true) <= 12 MPa`"), "{}", c.detail);
    assert!(!c.detail.contains("put `fine: true` on the check"), "{}", c.detail);
}

/// Printed with infill, the plate model counts the walls round the outline and the skins on both
/// faces: it agrees with FEA of the same walls.
#[test]
fn a_sparse_plate_agrees_with_fea() {
    let _turn = ploceus_eval::sim::fea::test_turn(ploceus_eval_testmods::timing::starved());
    for (way, off) in [("toward +y", 0.12), ("toward +x", 0.15)] {
        let src = SPIKE.replace("\npart s ", "\nprinter { infill: 15 }\npart s ").replace("toward +y", way);
        let quick = evaluate(&src);
        let fine = evaluate(&src.replace("z: 300}) <=", "z: 300}, fine: true) <=").replace("stress(s)", "stress(s, fine: true)"));
        for what in ["deflection(s", "stress(s"] {
            let (a, b) = (check(&quick, what), check(&fine, what));
            assert!(a.detail.contains("reduced: flat plate") && b.detail.contains("FEA:"), "{}\n{}", a.detail, b.detail);
            let (x, y) = (value(&a.detail), value(&b.detail));
            // (In its plane the plate smears the wall at the edge over an element, and says up to 1.6
            // times what walls and skins carry by hand, 6.2 MPa: on the safe side.)
            let good = if what.starts_with("stress") { (0.75..1.65).contains(&(x / y)) } else { (x / y - 1.0).abs() < off };
            assert!(good, "{way}: {x} against {y}\n{}\n{}", a.detail, b.detail);
        }
    }
}
