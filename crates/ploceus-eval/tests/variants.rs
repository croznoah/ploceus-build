//! Configurations: `variant name { param: value }`, every variant built and checked with the
//! design, reported compactly per variant (TODO 5.4).

use ploceus_eval::{Model, digest, evaluate};

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

const TRAY: &str = "\
param width = 60 in 30..120
param wall = 2 in 0.6..4

part tray material PLA {
  body = box(width, 40, h: 15)
  cavity = cut pocket(inset: wall, depth: 12) on body.top
}

check width(tray) <= 100
check width(tray.cavity) >= 40
";

#[test]
fn every_variant_is_built_with_its_values() {
    let src = format!("{TRAY}variant small {{ width: 40 }}\nvariant big {{ width: 110, wall: 3 }}\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    assert_eq!(m.variants.len(), 2);
    let (small, big) = (&m.variants[0], &m.variants[1]);
    assert_eq!(small.name, "small");
    assert_eq!(small.given, [("width".to_string(), "40".to_string())]);
    // Sizes come from the variant's own build.
    let size = |v: &ploceus_eval::variant::VariantReport| v.parts[0].1.unwrap();
    assert_eq!(size(small)[0], 40.0);
    assert_eq!(size(big)[0], 110.0);
    // Each variant's checks: small's cavity is 36 wide (< 40); big is 110 wide (> 100).
    let pass = |v: &ploceus_eval::variant::VariantReport| v.checks.iter().map(|c| c.pass).collect::<Vec<_>>();
    assert_eq!(pass(small), [Some(true), Some(false)]);
    assert_eq!(pass(big), [Some(false), Some(true)]);
    // The design's own build is untouched.
    assert_eq!(m.checks.iter().map(|c| c.pass).collect::<Vec<_>>(), [Some(true), Some(true)]);
    assert_eq!(m.parts[0].body.as_ref().unwrap().bounds().unwrap().1.x, 30.0);
    let d = digest(&m, &src, "t.weave");
    assert!(d.contains("variants (2 built and checked with the design)"), "{d}");
    assert!(d.contains("  small (line 11: width 40): tray 40 x 40 x 15 mm; 1 of 2 checks FAILED; no problems the design does not have"), "{d}");
    assert!(d.contains("    FAIL  width(tray.cavity) >= 40  (width(tray.cavity) is 36 mm)"), "{d}");
    assert!(d.contains("  big (line 12: width 110, wall 3): tray 110 x 40 x 15 mm; 1 of 2 checks FAILED"), "{d}");
}

#[test]
fn a_variant_reports_the_problems_the_design_does_not_have() {
    // A wall of 0.6 mm is below what prints: W0530 in that variant only.
    let src = format!("{TRAY}variant thin {{ wall: 0.6 }}\n");
    let m = evaluate(&src);
    assert!(!m.diags.iter().any(|d| d.code == "W0530"), "{}", rendered(&m, &src));
    let v = &m.variants[0];
    assert!(v.diags.iter().any(|d| d.code == "W0530"), "{:?}", v.diags);
    let d = digest(&m, &src, "t.weave");
    assert!(d.contains("1 problem the design does not have (0 errors)"), "{d}");
    assert!(d.contains("    warning[W0530] line 4:"), "{d}");
}

#[test]
fn variant_values_may_use_the_designs_and_must_be_params_in_range() {
    let src = format!("{TRAY}variant double {{ width: width * 1.5 }}\n");
    let m = evaluate(&src);
    assert_eq!(m.variants[0].parts[0].1.unwrap()[0], 90.0);
    let src = format!("{TRAY}let half = width / 2\nvariant a {{ widht: 50 }}\nvariant b {{ half: 20 }}\nvariant c {{ width: 200 }}\nvariant a {{ width: 50 }}\n");
    let m = evaluate(&src);
    let r = rendered(&m, &src);
    assert!(r.contains("E0630") && r.contains("no param `widht`") && r.contains("did you mean `width`?"), "{r}");
    assert!(r.contains("`half` is worked out (`let`)"), "{r}");
    assert!(r.contains("E0401") && r.contains("`width` = 200 is outside its range 30..120"), "{r}");
    assert!(r.contains("E0631") && r.contains("variant `a` is defined twice"), "{r}");
    // The errors are the design's, at the variant's line.
    let line = src.lines().position(|l| l.contains("widht")).unwrap() + 1;
    assert!(r.contains(&format!("t.weave:{line}:")), "{r}");
    let d = digest(&m, &src, "t.weave");
    assert!(d.contains("1 error in its values (see problems)"), "{d}");
}

#[test]
fn bad_variant_lines_parse_with_fixes() {
    let src = "variant { width: 40 }\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("a variant name"), "{r}");
    let src = "param width = 40\nvariant small { width 40 }\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("`:` after the name") && r.contains("write `width: <value>`"), "{r}");
    let src = "param width = 40\nvariant small { width: 40, width: 50 }\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("`width` is given twice"), "{r}");
}

#[test]
fn variants_build_quickly_from_the_cache() {
    // Parts that do not read a changed param come straight from the rebuild cache.
    let src = format!("{TRAY}part lid material PLA {{\n  plate = box(30, 30, h: 2) at {{x: 0, y: 0, z: 40}}\n}}\nvariant small {{ width: 40 }}\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    assert_eq!(m.variants[0].parts.len(), 2);
    assert_eq!(m.variants[0].parts[1].1.unwrap()[0], 30.0);
}
