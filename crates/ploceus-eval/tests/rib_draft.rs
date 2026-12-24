//! `draft` on ribs, gussets and webs: the two flat sides lean in going up from the floor, the
//! rib `t` thick at its root and thinner at its tip. Every face stays a plane, so the volume is
//! closed-form: the outline's area times its mean thickness.

use ploceus_eval::{Model, digest, evaluate};

fn ok(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.weave"));
    m
}
fn delta(m: &Model, feat: &str) -> f64 {
    let fs = &m.parts[0].features;
    let i = fs.iter().position(|f| f.name == feat).unwrap();
    fs[i].volume.unwrap() - if i == 0 { 0.0 } else { fs[i - 1].volume.unwrap() }
}
fn codes(m: &Model) -> Vec<&'static str> {
    m.diags.iter().map(|d| d.code).collect()
}
fn summary<'a>(m: &'a Model, feat: &str) -> &'a str {
    &m.parts[0].features.iter().find(|f| f.name == feat).unwrap().summary
}
fn valid(m: &Model) {
    let b = m.parts[0].body.as_ref().unwrap();
    let r = ploceus_kernel::check(b);
    assert!(r.is_valid(), "{r:?}");
}

const CORNER: &str = "part b material PLA {\n  base = box(40, 20, h: 3)\n  wall = add box(40, 3, h: 22) on base.top at {y: 8.5}\n  ribs = add rib(size: 10, t: 3) between base.top and wall.side(-y) DRAFT\n}\n";

/// A right-triangle rib with legs `la` (floor) and `lb` (up the wall), `t` thick at the floor,
/// its sides leaning `deg` each: area times (t - 2 tan(a) * mean height lb/3).
fn drafted_rib(la: f64, lb: f64, t: f64, deg: f64) -> f64 {
    la * lb / 2.0 * (t - 2.0 * deg.to_radians().tan() * lb / 3.0)
}

#[test]
fn a_rib_with_draft_thins_toward_its_tip() {
    for (draft, deg) in [("draft 2", 2.0), ("draft auto", 1.0), ("draft 3 deg", 3.0)] {
        let src = CORNER.replace("DRAFT", draft);
        let m = ok(&src);
        assert!(codes(&m).is_empty(), "{}", digest(&m, &src, "t.weave"));
        let want = drafted_rib(10.0, 10.0, 3.0, deg);
        let got = delta(&m, "ribs");
        assert!((got - want).abs() < 1e-6 * want, "{draft}: {got} against {want}");
        valid(&m);
        let tip = 3.0 - 2.0 * 10.0 * deg.to_radians().tan();
        let line = summary(&m, "ribs");
        assert!(line.contains(&format!("draft {deg}°: 3 mm at the floor, {} mm at the tip", (tip * 100.0).round() / 100.0)), "{line}");
    }
}

#[test]
fn a_drafted_rib_keeps_its_side_names_and_takes_a_root() {
    let src = CORNER.replace("t: 3)", "t: 3, root: auto)").replace("DRAFT", "draft 2");
    let m = ok(&src);
    assert!(!codes(&m).contains(&"W0651"), "{}", digest(&m, &src, "t.weave"));
    assert!(delta(&m, "ribs") > drafted_rib(10.0, 10.0, 3.0, 2.0) + 0.1);
    valid(&m);
    // The sides keep the names an undrafted rib's have, so later lines still find them.
    let src = CORNER.replace("DRAFT", "draft 2").replace("\n}\n", "\n  h = cut hole(d: 1, depth: 0.5) on ribs.side(+x)\n}\n");
    let m = ok(&src);
    valid(&m);
}

#[test]
fn a_web_with_draft_thins_going_up() {
    let src = "part f material PLA {\n  base = box(60, 40, h: 4)\n  a = add box(4, 40, h: 30) on base.top at {x: -20}\n  b = add box(4, 40, h: 30) on base.top at {x: 20}\n  w = add web(t: 3) between a.side(+x) and b.side(-x) draft auto\n}\n";
    let m = ok(src);
    assert!(codes(&m).is_empty(), "{}", digest(&m, src, "t.weave"));
    let (gap, h, t) = (36.0, 30.0, 3.0);
    let want = gap * h * (t - h * 1f64.to_radians().tan());
    let got = delta(&m, "w");
    assert!((got - want).abs() < 1e-6 * want, "{got} against {want}");
    assert!(summary(&m, "w").contains("3 mm at the bottom"), "{}", summary(&m, "w"));
    valid(&m);
}

const TALL: &str = "part b material PLA {\n  base = box(60, 50, h: 3)\n  wall = add box(60, 3, h: 45) on base.top at {y: 23.5}\n  r = add rib(size: 40, t: 1.6) between base.top and wall.side(-y) DRAFT\n}\n";

#[test]
fn draft_auto_eases_off_to_keep_a_tall_thin_rib_printable() {
    let src = TALL.replace("DRAFT", "draft auto");
    let m = ok(&src);
    assert!(codes(&m).is_empty(), "{}", digest(&m, &src, "t.weave"));
    // 1° would leave 0.2 mm at the tip: eased to 0.5° (0.1° steps), the tip 0.8 mm or more.
    let line = summary(&m, "r");
    assert!(line.contains("draft 0.5° (eased from 1° to keep the tip 0.8 mm thick)"), "{line}");
    let want = drafted_rib(40.0, 40.0, 1.6, 0.5);
    assert!((delta(&m, "r") - want).abs() < 1e-6 * want);
    valid(&m);
}

#[test]
fn a_draft_that_leaves_a_thin_tip_is_warned_with_a_fix_that_builds() {
    let src = TALL.replace("DRAFT", "draft 1");
    let m = ok(&src);
    let w = m.diags.iter().find(|d| d.code == "W0653").unwrap_or_else(|| panic!("{}", digest(&m, &src, "t.weave")));
    let fix = w.fix.clone().unwrap();
    assert!(fix.starts_with("`draft 0.5`"), "{fix}");
    valid(&m);
    let fixed = TALL.replace("DRAFT", "draft 0.5");
    let m = ok(&fixed);
    assert!(codes(&m).is_empty(), "{}", digest(&m, &fixed, "t.weave"));
    // The digest tries it.
    let text = digest(&evaluate(&src), &src, "t.weave");
    assert!(text.contains("`draft 0.5`"), "{text}");
}

#[test]
fn a_draft_whose_sides_meet_before_the_tip_is_refused_with_one_that_builds() {
    let src = TALL.replace("DRAFT", "draft 5");
    let m = evaluate(&src);
    let e = m.diags.iter().find(|d| d.code == "E0657").unwrap_or_else(|| panic!("{}", digest(&m, &src, "t.weave")));
    let fix = e.fix.clone().unwrap();
    let code = fix.split('`').nth(1).unwrap();
    assert_eq!(code, "draft 0.5");
    let m = ok(&TALL.replace("DRAFT", code));
    assert!(codes(&m).is_empty());
}

#[test]
fn drafted_ribs_fuzz_valid_with_closed_form_volumes() {
    // Sizes, thicknesses and angles an agent writes: every one builds valid, and the volume is
    // the closed form (or the eased draft's, said in the line).
    for &(size, t, deg) in &[(6.0, 2.0, 1.0), (8.0, 2.5, 2.0), (10.0, 4.0, 5.0), (12.0, 3.0, 3.0), (5.0, 1.6, 0.5), (9.0, 2.2, 1.5)] {
        let src = format!("part b material PLA {{\n  base = box(40, 20, h: 3)\n  wall = add box(40, 3, h: 22) on base.top at {{y: 8.5}}\n  ribs = add rib(size: {size}, t: {t}) between base.top and wall.side(-y) draft {deg}\n}}\n");
        let m = ok(&src);
        valid(&m);
        let tip = t - 2.0 * size * f64::to_radians(deg).tan();
        if tip >= 0.8 {
            let want = drafted_rib(size, size, t, deg);
            assert!((delta(&m, "ribs") - want).abs() < 1e-6 * want, "size {size} t {t} draft {deg}");
        }
    }
}
