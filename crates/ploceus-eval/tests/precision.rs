//! How exact a part is to be made: `datum`, `tolerance` and `finish` lines.

use ploceus_eval::Model;
use ploceus_eval::precision::{General, Kind, What, general};

const ARM: &str = "part arm material al6061 made: machined {
  base = box(80, 50, h: 12)
  boss = add cylinder(d: 40, h: 18) on base.top
  bore = cut hole(d: 22) on boss.top through
  holes = cut hole(d: 6.6) on base.top at [{x: -32, y: -17}, {x: 32, y: 17}] through
}
";

fn build(src: &str) -> Model {
    let m = ploceus_eval::evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
    m
}

/// What the model makes of `lines` about the arm.
fn arm(lines: &str) -> Model {
    build(&format!("{ARM}{lines}\n"))
}

/// The one error `lines` give, and how to put it right.
fn wrong(lines: &str) -> (String, String) {
    let m = ploceus_eval::evaluate(&format!("{ARM}{lines}\n"));
    let e: Vec<_> = m.diags.iter().filter(|d| d.code == "E0646").collect();
    assert_eq!((e.len(), m.errors()), (1, 1), "{lines}: {:?}", m.diags);
    (e[0].message.clone(), e[0].fix.clone().unwrap_or_default())
}

fn limits(m: &Model, i: usize) -> (f64, f64) {
    match m.precise[i].what {
        What::Size { lo, hi, .. } | What::Length { lo, hi, .. } => (lo, hi),
        ref w => panic!("{w:?}"),
    }
}

#[test]
fn a_size_has_a_fit_or_limits_or_so_much_either_way() {
    let m = arm("tolerance arm.bore H7\ntolerance arm.holes limits [0, 0.2]\ntolerance width(arm) 0.1\ntolerance distance(arm.base.bottom, arm.base.top) limits [-0.1, 0]\ntolerance arm.boss h9");
    assert_eq!(limits(&m, 0), (0.0, 0.021));
    assert_eq!(limits(&m, 1), (0.0, 0.2));
    assert_eq!(limits(&m, 2), (-0.1, 0.1));
    assert_eq!(limits(&m, 3), (-0.1, 0.0));
    assert_eq!(limits(&m, 4), (-0.062, 0.0));
    let (whole, part) = (&m.precise[2].what, &m.precise[3].what);
    assert!(matches!(whole, What::Length { whole: true, .. }) && matches!(part, What::Length { whole: false, from: 0.0, to: 12.0, .. }), "{whole:?} {part:?}");
    assert_eq!(m.precise[0].said(), "Ø22 H7 (+0.021/0)");
}

#[test]
fn a_frame_names_its_datums_even_ones_written_below_it() {
    let m = arm("tolerance arm.holes position 0.2 to A, B\ndatum A arm.base.bottom\ndatum B arm.bore\ntolerance arm.boss.top parallelism 0.05 to A");
    let What::Form { kind: Kind::Position, zone, round: true, to } = &m.precise[0].what else { panic!("{:?}", m.precise[0]) };
    assert_eq!((*zone, to.as_slice()), (0.2, ['A', 'B'].as_slice()));
    // It is of both holes at once.
    assert_eq!(m.precise[0].place.as_ref().unwrap().faces.len(), 2);
    assert!(matches!(m.precise[3].what, What::Form { kind: Kind::Parallelism, round: false, .. }));
}

#[test]
fn what_cannot_be_meant_is_an_error_that_shows_the_line_to_write() {
    let a = "datum A arm.base.bottom\n";
    for (lines, says, fix) in [
        ("tolerance arm.bore g6".to_string(), "is a hole", "`G6`"),
        ("tolerance arm.bore H4".into(), "no grade 4", "limits [0, 0.02]"),
        ("tolerance arm.base.top H7".into(), "no one size across", "distance(arm.base.top"),
        ("tolerance arm 0.1".into(), "whole part", "tolerance arm general fine"),
        ("tolerance arm.bore limits [0.2, 0.1]".into(), "not under the most", "limits [-0.01, 0.02]"),
        ("tolerance arm.bore perpendicularity 0.02".into(), "none is named", "to A"),
        ("tolerance arm.bore perpendicularity 0.02 to A".into(), "no datum `A`", "datum A arm."),
        (format!("{a}tolerance arm.base.top perpendicularity 0.02 to A"), "never be square to it", "parallelism"),
        (format!("{a}tolerance arm.base.top flatness 0.02 to A"), "measured from nothing", "leave out"),
        (format!("{a}tolerance arm.bore coaxiality 0.02 to A"), "is flat", "something round"),
        (format!("{a}datum A arm.base.top"), "already has a datum A", "next letter"),
        ("datum b arm.base.top".into(), "capital letter", "datum A"),
        ("tolerance arm.bore H7\ntolerance arm.bore 0.1".into(), "already has", "one of the two"),
        ("finish arm.base.top 1.6".into(), "Ra", "Ra 1.6"),
    ] {
        let (s, f) = wrong(&lines);
        assert!(s.contains(says) && f.contains(fix), "{lines}: {s} / {f}");
    }
}

#[test]
fn a_wrong_datum_is_one_error_not_one_for_each_line_that_names_it() {
    let m = ploceus_eval::evaluate(&format!("{ARM}datum A arm.base.nope\ntolerance arm.bore perpendicularity 0.02 to A\ntolerance arm.boss.top parallelism 0.05 to A\n"));
    assert_eq!(m.errors(), 1, "{:?}", m.diags);
}

#[test]
fn what_is_finer_than_a_shop_holds_is_told() {
    let m = arm("tolerance width(arm) 0.001\nfinish arm.base.bottom Ra 0.1\ncheck makeable(arm)");
    let d: Vec<_> = m.diags.iter().filter(|d| d.code == "W0773").collect();
    assert_eq!(d.len(), 1, "{:?}", m.diags);
    assert!(d[0].message.contains("`width(arm)`") && d[0].message.contains("Ra 0.4 at its best"), "{}", d[0].message);
    // Asked whether it can be made as it is written, the answer is no.
    assert_eq!(m.checks[0].pass, Some(false), "{}", m.checks[0].detail);
    // What a mill holds is no trouble.
    let m = arm("tolerance arm.bore H7\ntolerance width(arm) 0.05\nfinish arm.bore Ra 0.8");
    assert!(!m.diags.iter().any(|d| d.code == "W0773"), "{:?}", m.diags);
    // Off a printer it is told with the printing.
    let m = build("part p material PLA {\n  b = box(40, 20, h: 10)\n  h = cut hole(d: 8) on b.top through\n}\ntolerance p.h H7\n");
    assert!(m.diags.iter().any(|d| d.code == "W0646" && d.message.contains("this printer")), "{:?}", m.diags);
}

#[test]
fn a_stack_up_adds_what_the_lines_say() {
    let src = |lines: &str| format!("part base material al6061 made: machined {{\n  b = box(40, 40, h: 10)\n  w = add box(4, 40, h: 20) on b.top at {{x: -18, y: 0}}\n}}\npart block material al6061 made: machined {{\n  b = box(20, 20, h: 8) at {{x: 4, y: 0, z: 10}}\n}}\npart lid material al6061 made: machined {{\n  b = box(40, 40, h: 5) at {{x: 0, y: 0, z: 30}}\n}}\n{lines}check stackup(block, lid) >= 1\n");
    let worst = |m: &Model| m.checks[0].detail.clone();
    let plain = worst(&build(&src("")));
    let told = worst(&build(&src("tolerance height(block) limits [-0.02, 0]\n")));
    assert!(told.contains("from its `tolerance` line"), "{told}");
    assert!(!plain.contains("`tolerance` line"), "{plain}");
    let class = worst(&build(&src("tolerance block general fine\n")));
    assert!(class.contains("±0.1 (ISO 2768-1 f)"), "{class}");
}

#[test]
fn a_drawing_is_held_to_the_class_named_or_to_what_shops_hold() {
    let of = |src: &str| { let m = build(src); general(&m, &m.parts[0]) };
    assert_eq!(of(ARM), Some(General::Medium));
    assert_eq!(of(&format!("{ARM}tolerance arm general fine\n")), Some(General::Fine));
    assert_eq!(of("part p material PLA {\n  b = box(40, 20, h: 10)\n}\n"), None);
}
