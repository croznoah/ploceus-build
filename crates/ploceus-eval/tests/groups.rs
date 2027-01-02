//! `group drivetrain { mid_gear, axle_gear }`: which parts a design says belong together.

use ploceus_eval::edit::{self, Op};
use ploceus_eval::{Model, evaluate, evaluate_in};

const PARTS: &str = "design g \"groups\"
printer { material: PLA }
part base { body = box(20, 20, h: 3) }
part post { body = box(4, 4, h: 20) at {x: 40} }
for i in 1..3 {
  part peg[i] { body = box(3, 3, h: 6) at {x: 60 + 10 * i} }
}
part peg_board { body = box(5, 5, h: 2) at {x: 120} }
";

fn groups(m: &Model) -> Vec<(&str, Vec<&str>)> {
    m.groups.iter().map(|g| (g.title.as_deref().unwrap_or(&g.name), g.parts.iter().map(String::as_str).collect())).collect()
}

fn said(m: &Model) -> Vec<String> {
    m.diags.iter().filter(|d| d.code == "W0690").map(|d| format!("{} ({})", d.message, d.fix.as_deref().unwrap_or(""))).collect()
}

#[test]
fn a_group_has_its_parts_and_every_copy_a_loop_makes() {
    let m = evaluate(&format!("{PARTS}group frame \"Main frame\" {{ base, post }}\ngroup pegs {{\n  peg\n  peg_board,\n}}\n"));
    assert!(said(&m).is_empty(), "{:?}", m.diags);
    assert_eq!(groups(&m), [("Main frame", vec!["base", "post"]), ("pegs", vec!["peg1", "peg2", "peg3", "peg_board"])]);
    assert_eq!(m.groups[0].name, "frame");
}

#[test]
fn a_group_can_name_one_copy() {
    let m = evaluate(&format!("{PARTS}group a {{ peg[1], peg2 }}\n"));
    assert!(said(&m).is_empty(), "{:?}", m.diags);
    assert_eq!(groups(&m), [("a", vec!["peg1", "peg2"])]);
}

#[test]
fn what_is_wrong_with_a_group_is_a_warning_and_the_rest_of_it_stands() {
    let m = evaluate(&format!("{PARTS}group frame {{ base, pots }}\ngroup other {{ base, post }}\ngroup frame {{ peg }}\n"));
    let s = said(&m);
    assert_eq!(s.len(), 3, "{s:?}");
    assert!(s.iter().any(|s| s.contains("names `pots`") && s.contains("did you mean `post`?")), "{s:?}");
    assert!(s.iter().any(|s| s.contains("`base` is in two groups, `frame` and `other`")), "{s:?}");
    assert!(s.iter().any(|s| s.contains("two groups `frame`")), "{s:?}");
    assert_eq!(groups(&m), [("frame", vec!["base"]), ("other", vec!["post"])]);
}

/// Each group as the path to it, with its parts.
fn tree(m: &Model) -> Vec<String> {
    let path = |name: &str| {
        let up = |n: &str| m.groups.iter().find(|g| g.name == n).unwrap();
        let mut l: Vec<&str> = std::iter::successors(Some(up(name)), |g| g.inside.as_deref().map(up)).map(|g| g.title.as_deref().unwrap_or(&g.name)).collect();
        l.reverse();
        l.join("/")
    };
    m.groups.iter().map(|g| format!("{}: {}", path(&g.name), g.parts.join(" "))).collect()
}

fn notes(m: &Model) -> Vec<&str> {
    m.notes.iter().filter(|n| n.code == "N0690").map(|n| n.text.as_str()).collect()
}

#[test]
fn a_group_has_groups_inside_it_written_there_or_named() {
    let want = ["Frame: base", "Frame/pegs: peg1 peg2 peg3", "Frame/Uprights: post"];
    for src in [
        "group frame \"Frame\" {\n  base\n  group pegs { peg }\n  group up \"Uprights\" { post }\n}\n",
        "group frame \"Frame\" { base, group pegs { peg }, group up \"Uprights\" { post } }\n",
        "group pegs { peg }\ngroup up \"Uprights\" { post }\ngroup frame \"Frame\" { base, pegs, up }\n",
        // (Named by both, a part is in the one inside.)
        "group frame \"Frame\" { base, peg, post, group pegs { peg }, group up \"Uprights\" { post } }\n",
    ] {
        let m = evaluate(&format!("{PARTS}{src}"));
        assert!(said(&m).is_empty(), "{:?}", m.diags);
        assert_eq!(tree(&m), want, "{src}");
    }
    // Each side has its own `ends`.
    let m = evaluate(&format!("{PARTS}group a {{ group ends {{ base }} }}\ngroup b {{ group ends {{ post }} }}\n"));
    assert!(said(&m).is_empty(), "{:?}", m.diags);
    assert_eq!(m.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["a", "ends", "b", "b_ends"]);
    // In each other, and in two.
    let m = evaluate(&format!("{PARTS}group a {{ base, b }}\ngroup b {{ post, a }}\ngroup c {{ peg, b }}\n"));
    let s = said(&m);
    assert!(s.len() == 2 && s[0].contains("`a` is inside itself") && s[1].contains("`b` is in two groups, `a` and `c`"), "{s:?}");
    assert_eq!(tree(&m), ["a: base", "a/b: post", "c: peg1 peg2 peg3"]);
}

#[test]
fn the_parts_in_no_group_are_said_where_there_are_groups() {
    let m = evaluate(&format!("{PARTS}part desk reference {{ body = box(99, 99, h: 1) at {{z: -1}} }}\ngroup pegs {{ peg, peg_board }}\n"));
    let n = notes(&m);
    assert!(n.len() == 1 && n[0].contains("`base`, `post` are in no group") && !n[0].contains("desk"), "{n:?}");
    assert!(notes(&evaluate(PARTS)).is_empty());
    assert!(notes(&evaluate(&format!("{PARTS}group all {{ base, post, peg, peg_board }}\n"))).is_empty());
}

#[test]
fn a_group_written_wrong_says_how() {
    let m = evaluate(&format!("{PARTS}group frame: base, post\n"));
    let d = m.diags.iter().find(|d| d.fix.as_deref().is_some_and(|f| f.contains("group drivetrain"))).unwrap_or_else(|| panic!("{:?}", m.diags));
    assert_eq!(d.severity, ploceus_lang::Severity::Error);
}

#[test]
fn a_part_renamed_or_deleted_is_so_in_its_group() {
    let src = format!("{PARTS}group frame {{ base, post, peg_board }}\n");
    let out = edit::apply(&src, &[Op::Rename { target: "post".into(), to: "mast".into() }], None).unwrap().src;
    assert!(out.contains("group frame { base, mast, peg_board }"), "{out}");
    let gone = |src: &str, t: &str| edit::apply(src, &[Op::Delete { target: t.into() }], None).unwrap().src;
    assert!(gone(&src, "base").contains("group frame { post, peg_board }"));
    assert!(gone(&src, "post").contains("group frame { base, peg_board }"));
    assert!(gone(&src, "peg_board").contains("group frame { base, post }"));
    assert!(edit::clear(&src, "post").unwrap().src.contains("group frame { base, peg_board }"));
    // One to a line, and the last one of a group.
    let src = format!("{PARTS}group frame {{\n  base,\n  post\n}}\ngroup one {{ peg_board }}\n");
    assert!(gone(&src, "post").contains("group frame {\n  base\n}\n"), "{}", gone(&src, "post"));
    assert!(gone(&src, "base").contains("group frame {\n  post\n}\n"), "{}", gone(&src, "base"));
    assert!(!gone(&src, "peg_board").contains("group one"));
    // In a group inside another.
    let src = format!("{PARTS}group frame {{\n  base\n  group inner {{ post }}\n}}\ngroup out {{\n  group only {{ peg_board }}\n}}\n");
    let out = edit::apply(&src, &[Op::Rename { target: "post".into(), to: "mast".into() }], None).unwrap().src;
    assert!(out.contains("group inner { mast }"), "{out}");
    assert!(gone(&src, "post").contains("group frame {\n  base\n}\n"), "{}", gone(&src, "post"));
    assert!(!gone(&src, "peg_board").contains("group out") && !gone(&src, "peg_board").contains("only"), "{}", gone(&src, "peg_board"));
}

#[test]
fn an_included_file_brings_its_groups_and_can_be_one() {
    let dir = std::env::temp_dir().join(format!("ploceus-groups-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("leg.weave"), "design leg\npart foot { body = box(5, 5, h: 5) }\npart shin { body = box(5, 5, h: 20) at {z: 5} }\npart cap { body = box(5, 5, h: 1) at {z: 25} }\ngroup bones \"Bones\" { foot, shin }\n").unwrap();
    std::fs::write(dir.join("one.weave"), "design one\npart knob { body = box(5, 5, h: 5) }\n").unwrap();
    let src = "design d\ninclude \"leg.weave\" as left\ninclude \"leg.weave\" as right at {x: 40}\npart base { body = box(5, 5, h: 1) at {x: 80} }\ngroup right_leg { right }\n";
    let m = evaluate_in(src, Some(&dir));
    assert!(said(&m).is_empty(), "{:?}", m.diags);
    // (A group of only that is it, by another name.)
    assert_eq!(tree(&m), ["right_leg: right_cap", "right_leg/Bones: right_foot right_shin", "left: left_cap", "left/Bones: left_foot left_shin"]);
    let of = |lines: &str| tree(&evaluate_in(&format!("design d\n{lines}"), Some(&dir)));
    let base = "part base { body = box(5, 5, h: 1) at {x: 80} }\n";
    // Both in one, one part that is no group, and the file's own where it is all there is.
    assert_eq!(of(&format!("include \"leg.weave\" as left\ninclude \"one.weave\" as top at {{x: 40}}\n{base}group legs {{ left, top }}\n")), ["legs: top", "legs/left: left_cap", "legs/left/Bones: left_foot left_shin"]);
    assert_eq!(of(&format!("include \"one.weave\" as top\n{base}")), [""; 0]);
    assert_eq!(of("include \"leg.weave\" as left\n"), ["Bones: left_foot left_shin"]);
    assert_eq!(of(&format!("include \"leg.weave\"\n{base}group all {{ bones, base }}\n")), ["all: base", "all/Bones: foot shin"]);
    // A part the design puts elsewhere.
    assert_eq!(of(&format!("include \"leg.weave\" as left\n{base}group low {{ base, left_foot }}\n")), ["low: base left_foot", "left: left_cap", "left/Bones: left_shin"]);
    std::fs::remove_dir_all(&dir).unwrap();
}
