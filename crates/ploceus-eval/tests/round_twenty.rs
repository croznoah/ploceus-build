//! Faults met in round 20 of the agent runs.
use ploceus_eval::{Model, evaluate};

fn said<'a>(m: &'a Model, code: &str) -> Vec<&'a str> {
    m.diags.iter().filter(|d| d.code == code).map(|d| d.message.as_str()).collect()
}

/// Built and not simulated, for what the build alone says.
fn shaped(src: &str) -> Model {
    ploceus_eval::asked::with(ploceus_eval::asked::Run::known(), || evaluate(src))
}

fn codes(m: &Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}

fn note<'a>(m: &'a Model, code: &str) -> Vec<&'a str> {
    m.notes.iter().filter(|n| n.code == code).map(|n| n.text.as_str()).collect()
}

fn check(m: &Model, i: usize) -> (Option<bool>, &str) {
    (m.checks[i].pass, m.checks[i].detail.as_str())
}

// ---- Wood ------------------------------------------------------------------------------------

fn bench(screw: &str, leg: f64, load: &str) -> String {
    format!(
        "design t\npart board material pine made: cut grain: x {{\n  body = box(200, 100, 18)\n  holes = cut hole(d: 4.5, csk: 9) on body.top at [{{x: -80, y: 0}}, {{x: 80, y: 0}}] through\n}}\nfor i, s in [-1, 1] {{\n  part leg[i] material pine made: cut grain: z {{ body = box(40, 80, {leg}) at {{x: s*80, y: 0, z: -{leg}}} }}\n}}\nhardware {screw} wood screw x2 at board.holes\nfixed leg[1].body.bottom, leg[2].body.bottom\nloadcase sit {{ {load} }}\ncheck assembly_safety(board) >= 2\n"
    )
}

/// Wood screws in plain holes were on the parts list and held nothing: a board pulled up came
/// loose, whatever screws went through it.
#[test]
#[ignore = "nightly: ten minutes of contact"]
fn wood_screws_hold_what_they_go_through() {
    let m = evaluate(&bench("4x40", 120.0, "load 60 N on board.body.top toward +z"));
    let (pass, detail) = check(&m, 0);
    assert_eq!(pass, Some(true), "{detail}");
    assert!(!detail.contains("comes loose") && detail.contains("2 screws tightened"), "{detail}");
    assert!(note(&m, "N0201").iter().any(|n| n.contains("22.5 mm into `leg1`, `leg2`")), "{:?}", note(&m, "N0201"));
    assert!(said(&m, "W0541").is_empty() && said(&m, "W0730").is_empty(), "{:?}", m.diags);
    // (An 8 mm head goes half a millimetre down into a 9 mm countersink.)
}

#[test]
#[ignore = "nightly: minutes of contact"]
fn a_wood_screw_pulled_too_hard_is_what_gives() {
    // Pulled much harder it is the screw that gives, and it says what one holds. (A shorter one: with
    // 22 mm in the leg the board splits beside the head as soon.)
    let m = evaluate(&bench("3.5x25", 120.0, "load 1000 N on board.body.top toward +z"));
    let (pass, detail) = check(&m, 0);
    assert_eq!(pass, Some(false), "{detail}");
    assert!(detail.contains("the 3.5x25 wood screw `board.holes`: pulled with"), "{detail}");
}

#[test]
#[ignore = "nightly: minutes of contact"]
fn a_wood_screw_that_stops_in_the_board_holds_nothing() {
    let m = evaluate(&bench("4x16", 120.0, "load 60 N on board.body.top toward +z"));
    assert_ne!(check(&m, 0).0, Some(true), "{}", check(&m, 0).1);
    assert!(said(&m, "W0730").iter().any(|w| w.contains("does not reach the part behind")), "{:?}", m.diags);
}

#[test]
fn a_wood_screw_too_short_or_too_long_is_said() {
    let m = shaped(&bench("4x20", 120.0, "load 60 N on board.body.top toward -z"));
    assert!(said(&m, "W0730").iter().any(|w| w.contains("goes only 2.5 mm into `leg1`")), "{:?}", m.diags);
    let d = m.diags.iter().find(|d| d.code == "W0730").unwrap();
    assert!(d.fix.as_deref().unwrap_or("").contains("hardware 4x35 wood screw x2 at board.holes"), "{:?}", d.fix);
    let m = shaped(&bench("4x40", 10.0, "load 60 N on board.body.top toward -z"));
    assert!(said(&m, "W0730").iter().any(|w| w.contains("12.5 mm out of the far side")), "{:?}", m.diags);
}

/// Screw holes in a board are drilled: no saw or laser has to be able to cut them.
#[test]
fn holes_in_wood_are_drilled() {
    let part = |mat: &str, more: &str| evaluate(&format!("design t\npart p material {mat} made: cut {{\n  b = box(600, 90, h: 18)\n  {more}\n}}\n"));
    let ends = "holes = cut hole(d: 4.5, csk: 9) on b.top at [{x: -280, y: 25}, {x: 280, y: 25}] through\n  ends = cut hole(d: 3, depth: 40) on b.side(+x) at [{y: -25, z: 9}, {y: 25, z: 9}]";
    let m = part("pine", ends);
    assert!(said(&m, "W0768").is_empty() && said(&m, "W0769").is_empty(), "{:?}", m.diags);
    let m = part("steel", "holes = cut hole(d: 4.5) on b.top at {x: -280, y: 25} through");
    assert_eq!(said(&m, "W0769").len(), 1, "{:?}", m.diags);
    let m = part("pine", "g = cut box(600, 10, h: 6) on b.top at {x: 0, y: 0}");
    assert_eq!(said(&m, "W0768").len(), 1, "{:?}", m.diags);
}

// ---- Loads -----------------------------------------------------------------------------------

/// A push on the walls of a hole went whatever way was left over once they cancelled.
#[test]
fn a_push_on_faces_that_cancel_asks_which_way() {
    let with = |load: &str| evaluate(&format!("design t\npart bar material PLA {{\n  body = box(80, 20, 10)\n  rib = add box(6, 20, 8) on body.top\n  bore = cut hole(d: 6) on body.top at {{x: 25, y: 0}} through\n  dish = cut hole(d: 6, depth: 5) on body.top at {{x: -25, y: 0}}\n}}\nfixed bar.body.side(-x)\nload {load}\n"));
    for l in ["20 N on bar.rib", "20 N on bar.rib.top", "20 N on bar.bore", "20 N on bar.dish"] {
        assert_eq!(said(&with(l), "E0642").len(), 1, "{l}: {:?}", with(l).diags);
    }
    for l in ["20 N on bar.rib.top toward -z", "20 N on bar.bore toward -z", "2 kg on bar.bore", "20 N on bar.rib toward -z"] {
        assert!(said(&with(l), "E0642").is_empty(), "{l}: {:?}", with(l).diags);
    }
    // A feature's name takes in its sides, also those level with the bar's, and the digest says so.
    let text = ploceus_eval::digest(&with("20 N on bar.rib toward -z"), "", "t.weave");
    assert!(text.contains("(536 mm², 5 faces, x -3..3, y -10..10, z 10..18: `rib.side(+x)`, `rib.side(-x)`, `rib.top`, `rib.side(-y)`, `rib.side(+y)`)"), "{text}");
}

/// Deeper is no cure for a hole in the wrong place.
#[test]
fn a_part_weak_at_a_hole_is_told_which() {
    let m = evaluate("design t\npart arm material PLA {\n  body = box(100, 20, 6)\n  hole1 = cut hole(d: 10) on body.top at {x: -35, y: 0} through\n}\nfixed arm.body.side(-x)\nload 30 N on arm.body.side(+x) toward -z\ncheck safety_factor(arm) >= 5\n");
    let (pass, detail) = check(&m, 0);
    assert_eq!(pass, Some(false), "{detail}");
    assert!(detail.contains("the stress peaks at the edge of `hole1`"), "{detail}");
}

// ---- Checks ----------------------------------------------------------------------------------

const TWO: &str = "design t\npart a material PETG { b = box(20, 20, h: 5) }\npart w material PETG { b = box(20, 20, h: 7.5) at {x: 30, y: 0, z: 0} }\n";

/// `check top(a) - top(b) <= 0.01` was skipped: only one measure could be asked for at a time.
#[test]
fn measures_can_be_added_and_subtracted_in_a_check() {
    let ask = |c: &str| {
        let m = evaluate(&format!("{TWO}check {c}\n"));
        (m.checks[0].pass, m.checks[0].detail.clone())
    };
    for (c, want) in [
        ("top(w) - top(a) >= 1.5", true),
        ("top(w) - top(a) >= 2.6", false),
        ("top(w.b) - top(a.b) == 2.5", true),
        ("height(a) + height(w) <= 12", false),
        ("height(a) <= height(w)", true),
        ("height(w) / 2 >= height(a)", false),
        ("1 <= top(w) - top(a)", true),
        ("abs(top(w) - top(a) - 2.5) <= 0.01", true),
        ("volume(w) >= 2 * volume(a)", false),
    ] {
        assert_eq!(ask(c).0, Some(want), "{c}: {}", ask(c).1);
    }
    for c in ["top(w) - top(zz) >= 1", "top(w) - 3 g >= 5", "visible(a.b.top) - 3 >= 5"] {
        assert_eq!(ask(c).0, None, "{c}: {}", ask(c).1);
    }
}

/// An argument a check does not have was dropped without a word, and the check passed.
#[test]
fn an_argument_a_check_does_not_have_is_no_pass() {
    for c in ["makeable(a, foo: 3)", "height(a, foo: 3) == 5", "single_solid(a, foo: 3)"] {
        let m = evaluate(&format!("{TWO}check {c}\n"));
        assert_ne!(m.checks[0].pass, Some(true), "{c}: {}", m.checks[0].detail);
        assert!(m.checks[0].detail.contains("foo"), "{c}: {}", m.checks[0].detail);
    }
}

// ---- Loops -----------------------------------------------------------------------------------

#[test]
fn two_loops_may_each_have_their_own_let() {
    let m = evaluate("design t\nfor i in 1..3 {\n  let n = i * 10\n  part a[i] material PETG { b = box(8, 8, h: n) at {x: n, y: 0, z: 0} }\n}\nfor i in 1..3 {\n  let n = i * 12\n  part c[i] material PETG { b = box(8, 8, h: n) at {x: n, y: 30, z: 0} }\n}\ncheck height(a[2]) == 20\ncheck height(c[2]) == 24\n");
    assert!(m.diags.is_empty(), "{:?}", m.diags);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
}

#[test]
fn a_loop_that_cannot_be_says_why() {
    let part = |lines: &str| evaluate(&format!("design t\npart d material PETG {{\n  b = box(260, 60, h: 4)\n  {lines}\n}}\n"));
    let m = part("for s in [-1, 1] { m = add box(3, 3, h: 3) on b.top at {x: s*20, y: 0} }");
    assert!(said(&m, "E0201").iter().any(|e| e.contains("made again by each pass of the `for`")), "{:?}", m.diags);
    let m = part("for i in 0..600 { t[i] = add box(0.2, 3, h: 1) on b.top at {x: i/3 - 100, y: 0} }");
    assert!(said(&m, "E0303").iter().any(|e| e.contains("601") && e.contains("500")), "{:?}", m.diags);
    let m = part("for i in 1..2, j in 1..2 { m[i, j] = add box(3, 3, h: 3) on b.top at {x: i*20, y: j*10} }");
    assert!(said(&m, "E0101").iter().any(|e| e.contains("has two numbers: a name takes one")), "{:?}", m.diags);
}

// ---- Motion ----------------------------------------------------------------------------------

/// A lever on a carriage that it drives along ran into the whole carriage: its own frame was
/// moved from under it.
#[test]
fn a_driver_rides_on_what_it_drives() {
    let ride = |post: &str| evaluate(&format!("design t\n{post}part bar material PETG {{ b = box(200, 10, h: 10) }}\npart carriage material PETG {{ b = box(40, 20, h: 10) at {{x: 0, y: 0, z: 10.3}}\n  pin = add cylinder(d: 6, h: 10) at {{x: 0, y: -10, z: 15}} along -y }}\npart lever material PETG {{ b = box(10, 5, h: 60) at {{x: 0, y: -13.7, z: 11}}\n  bore = cut hole(d: 6.6) through at {{x: 0, y: -17, z: 15}} along +y }}\nassembly {{\n  lever hinge +y at {{x: 0, z: 15}} on carriage range [0, 40]\n  carriage slide +x follows lever ratio 1.5\n}}\n"));
    assert!(said(&ride(""), "W0570").is_empty(), "{:?}", ride("").diags);
    // What it only meets because the carriage has taken it there is found.
    let m = ride("part post material PETG { b = box(6, 5, h: 30) at {x: 60, y: -13.7, z: 40} }\n");
    assert!(said(&m, "W0570").iter().any(|w| w.contains("`lever` runs into `post`")), "{:?}", m.diags);
}

/// A thread drawn plain in its own tapped hole is as deep in it as the thread: no collision.
#[test]
fn a_screw_turns_in_its_own_tapped_hole() {
    let press = |l: f64, range: &str| evaluate(&format!("design t\npart beam material steel made: machined {{\n  b = box(40, 22, h: 18)\n  t = cut hole(M10 tap) on b.top at {{x: 0, y: 0}} through\n}}\npart screw material steel made: machined {{\n  shank = thread(M10, l: {l}) at {{x: 0, y: 0, z: -20}}\n  head = add cylinder(d: 16, h: 6) on shank.top\n}}\nassembly {{ screw screw +z at {{x: 0, y: 0}} range [{range}] lead 1.5 }}\n"));
    let m = press(60.0, "0, 2400");
    assert!(m.diags.is_empty(), "{:?}", m.diags);
    // Its head driven into the beam is one.
    assert!(!said(&press(60.0, "-5600, 0"), "W0570").is_empty());
    assert!(!said(&press(20.0, "-1200, 0"), "W0520").is_empty());
}

/// `accept W0520 screw.shank` names what the warning calls `screw`.
#[test]
fn a_feature_accepts_its_parts_overlap() {
    let m = evaluate("design t\npart a material PETG { b = box(20, 20, h: 5) }\npart w material PETG { b = box(20, 20, h: 5) at {x: 15, y: 0, z: 0} }\naccept W0520 w.b \"pressed together\"\n");
    assert!(said(&m, "W0591").is_empty() && said(&m, "W0520").is_empty(), "{:?}", m.diags);
}

// ---- Parts and putting them together ---------------------------------------------------------

/// A bought board does not bend: the case it snaps into does, or does not go on.
#[test]
fn only_what_can_bend_bends_for_a_snap() {
    let case = |wide: f64, ledge: f64, x: f64| evaluate(&format!("design t\npart pi reference material fr4 {{ b = box(85, 56, h: 1.6) at {{x: 0, y: 0, z: 5}} }}\npart case material PETG {{\n  b = box({wide}, 66, h: 30)\n  room = cut box(86, 57, h: 28) at {{x: 0, y: 0, z: 2}}\n  posts = add box(6, 6, h: 3) at [{{x: -39, y: -24, z: 2}}, {{x: 39, y: 24, z: 2}}, {{x: -39, y: 24, z: 2}}, {{x: 39, y: -24, z: 2}}]\n  ledge = add box({ledge}, 40, h: 5) at [{{x: {x}, y: 0, z: 9}}, {{x: -{x}, y: 0, z: 9}}]\n}}\ncheck assembly_order()\n"));
    let m = case(89.0, 1.0, 42.6);
    let (pass, detail) = check(&m, 0);
    assert_eq!(pass, Some(true), "{detail}");
    assert!(detail.contains("`case` bends for it"), "{detail}");
    // A wall nearly four times as thick would stretch too far for the same catch.
    let m = case(97.0, 1.0, 42.6);
    assert!(check(&m, 0).0 == Some(false) && check(&m, 0).1.contains("`case` would bend about"), "{}", check(&m, 0).1);
    let m = case(89.0, 2.4, 42.0);
    assert_eq!(check(&m, 0).0, Some(false), "{}", check(&m, 0).1);
}

/// A set screw at the end of a hole that stops short of the shaft holds nothing; one that reaches
/// it holds.
#[test]
fn a_set_screw_holds_only_what_it_reaches() {
    let grub = |deep: f64| evaluate(&format!("design t\npart rod reference material steel {{ b = cylinder(d: 8, h: 60) at {{x: 0, y: 0, z: -20}} }}\npart collar material PETG {{\n  b = cylinder(d: 34, h: 14)\n  bore = cut hole(d: 8.2) on b.top through\n  ins = cut hole(M4 tap, depth: {deep}) at {{x: 17, y: 0, z: 7}} along -x\n}}\nhardware M4x8 set screw x1 at collar.ins\n"));
    let m = grub(9.0);
    assert!(said(&m, "W0730").iter().any(|w| w.contains("4 mm short of `rod`")), "{:?}", m.diags);
    let m = grub(15.0);
    assert!(said(&m, "W0730").is_empty() && said(&m, "W0541").is_empty(), "{:?}", m.diags);
}

/// A cut right through left two pieces, and only the part's line said so.
#[test]
fn a_cut_that_parts_a_part_is_a_warning() {
    let bar = |more: &str| evaluate(&format!("design t\npart bar material PLA {{\n  body = box(80, 20, 10)\n  gap = cut box(4, 30, 20) at {{x: 0, y: 0, z: -5}}\n{more}}}\n"));
    assert!(said(&bar(""), "W0511").iter().any(|w| w.contains("`gap` cuts `bar` into 2 pieces")), "{:?}", bar("").diags);
    let m = bar("  back = add box(20, 20, 5)\n");
    assert!(said(&m, "W0511").is_empty(), "{:?}", m.diags);
}

/// What covers an opening: not a foot under a trimmed side, nor a hook set in its own root.
#[test]
fn only_an_opening_is_covered() {
    let m = evaluate("design t\npart a material PETG {\n  hub = cylinder(d: 30, h: 20)\n  flats = intersect box(24, 40, h: 20)\n  base = add box(40, 40, h: 4) at {x: 0, y: 0, z: -4}\n  arm = add box(6, 40, h: 10) at {x: 12, y: 0, z: 0}\n}\npart c material PETG {\n  b = box(60, 40, h: 20) at {x: 100, y: 0, z: 0}\n  roots = cut box(6, 6, h: 8) on b.top at [{x: 80, y: 0}, {x: 120, y: 0}]\n  hooks = add box(4, 5, h: 30) at [{x: 80, y: 0, z: 12}, {x: 120, y: 0, z: 12}]\n  hole = cut hole(d: 8, depth: 10) on b.side(-y)\n  tab = add box(20, 4, h: 8) at {x: 100, y: -22, z: 0}\n}\n");
    assert_eq!(said(&m, "W0518"), ["`tab` covers part of the opening of `hole`"], "{:?}", codes(&m));
}

/// A groove that a later line fills says so where it is listed.
#[test]
fn a_cut_filled_in_again_is_told() {
    let m = evaluate("design t\npart a material PETG {\n  b = box(60, 40, h: 10)\n  line = cut box(50, 1, h: 1) on b.top at {x: 0, y: 0}\n  over = add box(40, 20, h: 2) at {x: 5, y: 0, z: 9}\n}\n");
    let text = ploceus_eval::digest(&m, "", "t.weave");
    assert!(text.lines().any(|l| l.trim_start().starts_with("line") && l.contains("filled by `over`, added later")), "{text}");
}

/// Tabs at both ends of a tray are two strokes of the press with flat sheet between them; a bend
/// with a hole in it is one.
#[test]
fn bends_are_one_line_only_where_no_sheet_lies_between() {
    let bends = |lines: &str| {
        let m = evaluate(&format!("design t\npart p material al5052 made: sheet {{\n  floor = box(200, 100, h: 1)\n{lines}}}\n"));
        let n = note(&m, "N0760").concat();
        assert!(said(&m, "E0101").is_empty() && n.contains("bend"), "{n} {:?}", m.diags);
        n.split(" bend").next().unwrap().rsplit(' ').next().unwrap().to_string()
    };
    let lip = |y: f64, w: f64| format!("add stroke([100, 0.5], [102.5, 0.5], [102.5, 20], w: 1, r: 1.5, h: {w}) at {{x: 0, y: {y}, z: 0}} along -y\n");
    let two = format!("  one = {}  two = {}", lip(50.0, 20.0), lip(-30.0, 20.0));
    assert_eq!(bends(&two), "1");
    assert_eq!(bends(&format!("{two}  tongue = add box(10, 40, h: 1) at {{x: 104.9, y: 0, z: 0}}\n")), "2");
}

/// Two rows of screws that meet inside a cleat: not "too long", in each other's way.
#[test]
fn wood_screws_that_cross_are_said() {
    let shelf = |y: f64| evaluate(&format!("design t\npart cleat material pine made: cut grain: y {{\n  body = box(18, 180, h: 40)\n  holes = cut hole(d: 4.5, csk: 9) on body.side(+x) at [{{y: -60, z: 20}}, {{y: 60, z: 20}}] through\n}}\npart board material pine made: cut grain: x {{\n  body = box(200, 200, h: 18) at {{x: 0, y: 0, z: 40}}\n  holes = cut hole(d: 4.5, csk: 9) on body.top at [{{x: 0, y: -{y}}}, {{x: 0, y: {y}}}] through\n}}\nhardware 4x40 wood screw x2 at board.holes\n"));
    assert!(said(&shelf(60.0), "W0730").iter().any(|w| w.contains("crosses its way in `cleat`")), "{:?}", shelf(60.0).diags);
    assert!(said(&shelf(30.0), "W0730").is_empty(), "{:?}", shelf(30.0).diags);
}
