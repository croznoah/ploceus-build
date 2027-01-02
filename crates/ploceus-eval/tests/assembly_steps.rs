//! `assembly { … }`: the steps a design gives for putting it together, and what it is told of them.

use ploceus_eval::guide::{Guide, guide};
use ploceus_eval::{Model, evaluate};

/// A box with its lid off, a shaft through a hole in its sides, a knob on that, and two feet.
const BOX: &str = "design b \"box\"
printer { material: PLA }
part tray {
  body = box(40, 40, h: 20)
  room = cut box(34, 34, h: 20) at {z: 3}
  hole = cut cylinder(d: 6.4, h: 60) at {x: -30, y: 0, z: 10} along +x
}
part lid { body = box(40, 40, h: 3) at {z: 20} }
part shaft { body = cylinder(d: 6, h: 56) at {x: -26, y: 0, z: 10} along +x }
part knob_left { body = cylinder(d: 14, h: 5) at {x: -26, y: 0, z: 10} along +x
  bore = cut cylinder(d: 6.2, h: 9) at {x: -28, y: 0, z: 10} along +x }
part knob_right { body = cylinder(d: 14, h: 5) at {x: 21, y: 0, z: 10} along +x
  bore = cut cylinder(d: 6.2, h: 9) at {x: 19, y: 0, z: 10} along +x }
part puck { body = box(20, 20, h: 3) at {z: 3} }
";

fn of(more: &str) -> (Model, Guide) {
    let m = evaluate(&format!("{BOX}{more}"));
    assert!(!m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error), "{:?}", m.diags);
    let g = guide(&m, 1000.0);
    (m, g)
}

fn said(m: &Model) -> Vec<String> {
    m.diags.iter().filter(|d| matches!(d.code, "W0691" | "W0692" | "W0693")).map(|d| format!("{} {} = {}", d.code, d.message, d.fix.as_deref().unwrap_or(""))).collect()
}

#[test]
fn the_steps_are_the_designs_own() {
    let (m, g) = of("assembly {
  tray
  puck \"Smooth side up.\"
  make axle \"Axle\" { shaft; knob_left }
  axle
  knob_right
  check \"Turn a knob: the other turns too.\"
  lid
}
glue puck to tray with superglue
");
    assert!(said(&m).is_empty(), "{:?}", said(&m));
    let labels: Vec<&str> = g.stages.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(labels, ["Tray", "Puck", "Shaft", "Knob", "Axle", "Knob", "Lid"]);
    assert_eq!(g.subs.len(), 1);
    assert_eq!((g.subs[0].name.as_str(), g.subs[0].title.as_str(), g.subs[0].count, g.subs[0].built), ("axle", "Axle", 1, 3));
    assert_eq!(g.stages[2].within, Some(0));
    assert_eq!(g.stages[4].brings, [0]);
    assert!(g.stages[1].text.ends_with("Smooth side up."), "{}", g.stages[1].text);
    assert_eq!(g.stages[1].glued[0].text, "Superglue on the marked face. Press for 30 seconds, then leave it alone for 5 minutes.");
    assert!(g.stages[1].glued[0].line.is_some(), "superglue is on the shopping list");
    assert_eq!(g.stages[5].tries, ["Turn a knob: the other turns too."]);
    assert!(g.stages.iter().all(|s| s.stuck.is_none()));
}

#[test]
fn what_has_no_way_in_is_said_with_an_order_that_works() {
    let (m, g) = of("assembly {
  tray
  lid
  puck
  shaft
  knob_left, knob_right
}
");
    let s = said(&m);
    assert_eq!(s.len(), 1, "{s:?}");
    assert!(s[0].contains("`puck` has no way in") && s[0].contains("`puck` in a step before `lid`"), "{s:?}");
    assert!(g.stages[2].stuck.is_some());
}

#[test]
fn one_too_many_in_a_make_is_named() {
    let (m, _) = of("assembly {
  tray
  puck
  make axle { shaft; knob_left, knob_right }
  axle
  lid
}
");
    let s = said(&m);
    assert_eq!(s.len(), 1, "{s:?}");
    assert!(s[0].contains("`axle` has no way in") && s[0].contains("take `knob_right` out of `make axle`"), "{s:?}");
}

#[test]
fn what_is_left_out_goes_in_last_and_is_named() {
    let (m, g) = of("assembly {
  tray
  shaft
  knob_left, knob_right
  lid
}
");
    assert!(m.notes.iter().any(|n| n.code == "N0691" && n.text.contains("`puck`")), "{:?}", m.notes.iter().map(|n| &n.text).collect::<Vec<_>>());
    assert_eq!(g.stages.len(), 5);
}

#[test]
fn twins_are_made_once() {
    let more = |t: &str| format!(
        "part cap1 {{ body = box(8, 8, h: 2) at {{x: 60}} }}
part cap2 {{ body = box(8, 8, h: 2) at {{x: 90}} }}
part pin1 {{ body = cylinder(d: 3, h: 9) at {{x: 60, z: 2}} }}
part pin2 {{ body = cylinder(d: 3, h: 9) at {{x: 90, z: 2}} }}
part bar {{ body = box(50, 8, h: 3) at {{x: 75, z: 11}} }}
assembly {{
  make foot_a{t} {{ cap1; pin1 }}
  make foot_b{t} {{ cap2; pin2 }}
  bar
  foot_a, foot_b
  tray; puck; shaft; knob_left, knob_right; lid
}}
"
    );
    for t in ["", " \"Foot\""] {
        let (_, g) = of(&more(t));
        assert_eq!(g.subs.len(), 1, "{t}: {:?}", g.subs);
        assert_eq!(g.subs[0].count, 2);
        let s = g.stages.iter().find(|s| !s.brings.is_empty()).unwrap();
        assert_eq!(s.brings, [0, 0]);
        assert!(s.text.contains("two feet") || s.text.contains("two foot"), "{}", s.text);
    }
}

#[test]
fn the_steps_can_be_read_back() {
    use ploceus_eval::budget::{DigestOpts, digest_with};
    let src = format!("{BOX}assembly {{ tray; puck; make axle \"Axle\" {{ shaft; knob_left }}; axle; knob_right; lid; check \"Turn a knob.\" }}\nglue puck to tray with superglue\n");
    let m = evaluate(&src);
    let text = |detail: &[&str]| digest_with(&m, &src, "b.weave", &DigestOpts { detail: detail.iter().map(|d| d.to_string()).collect(), ..Default::default() });
    assert!(text(&[]).contains("--detail steps") && !text(&[]).contains("Axle, by itself"), "{}", text(&[]));
    let read = text(&["steps"]);
    for what in ["  Axle, by itself:\n    3. ", "glue: Superglue", "try: Turn a knob."] {
        assert!(read.contains(what), "{what}: {read}");
    }
    assert!(read.trim_end().lines().last().unwrap().starts_with("end: "), "{read}");
}
