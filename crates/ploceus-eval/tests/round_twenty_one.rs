//! Faults met in round 21 of the agent runs.
use ploceus_eval::{Model, evaluate};

fn said<'a>(m: &'a Model, code: &str) -> Vec<&'a str> {
    m.diags.iter().filter(|d| d.code == code).map(|d| d.message.as_str()).collect()
}

fn fix<'a>(m: &'a Model, code: &str) -> &'a str {
    m.diags.iter().find(|d| d.code == code).and_then(|d| d.fix.as_deref()).unwrap_or("")
}

fn errors(m: &Model) -> Vec<&str> {
    m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).map(|d| d.message.as_str()).collect()
}

fn check(m: &Model, i: usize) -> (Option<bool>, &str) {
    (m.checks[i].pass, m.checks[i].detail.as_str())
}

// ---- Joints moved one after the other --------------------------------------------------------

/// A door that slides, and a bolt that stands in its way until it is pulled up.
fn door(more: &str) -> Model {
    evaluate(&format!(
        "design t\nprinter {{ material: PETG }}\npart door {{ body = box(40, 10, 40) at {{x: 10.5, y: 0, z: 0}} }}\npart bolt {{ body = box(8, 10, 30) at {{x: 35, y: 0, z: 0}} }}\nassembly {{\n  door slide +x range [0, 30]\n  bolt slide +z range [0, 50]\n}}\n{more}"
    ))
}

/// The motion check moves one joint with the others where they are drawn, so what is unlocked
/// first and then moved always ran into its lock, whatever the design did about it.
#[test]
fn joints_move_in_the_order_written() {
    let m = door("");
    assert_eq!(said(&m, "W0570").len(), 1, "{:?}", m.diags);
    assert!(fix(&m, "W0570").contains("check sequence(\"bolt=50\", \"door=30\")"), "{}", fix(&m, "W0570"));

    let m = door("check sequence(\"bolt=50\", \"door=30\")\n");
    let (pass, detail) = check(&m, 0);
    assert_eq!(pass, Some(true), "{detail}");
    assert!(detail.contains("`bolt` to 50 mm, then `door` to 30 mm"), "{detail}");
    // It stands in for the warning, and the note says what happens without the order.
    assert!(said(&m, "W0570").is_empty(), "{:?}", m.diags);
    assert!(m.notes.iter().any(|n| n.text.contains("in the order of the `sequence` check (moved on its own it runs into `bolt`)")), "{:?}", m.notes);

    // The same with values worked out.
    assert_eq!(check(&door("let up = 25\ncheck sequence({bolt: up*2}, {door: max})\n"), 0).0, Some(true));
}

#[test]
fn a_wrong_order_says_which_step_runs_into_what() {
    for (steps, step, at) in [("\"door=30\", \"bolt=50\"", 1, "`door` at"), ("\"bolt=20\", \"door=30\"", 2, "`door` at"), ("\"bolt=50\", \"door=30\", \"bolt=0\"", 3, "`bolt` at")] {
        let m = door(&format!("check sequence({steps})\n"));
        let (pass, detail) = check(&m, 0);
        assert_eq!(pass, Some(false), "{steps}: {detail}");
        assert!(detail.contains(&format!("in step {step} ")) && detail.contains("`door` runs into `bolt`") && detail.contains(at), "{steps}: {detail}");
        assert_eq!(said(&m, "W0570").len(), 1, "{steps}: {:?}", m.diags);
    }
    // Only a part of the way: the rest of the range is not looked at, and stays a warning.
    let m = door("check sequence(\"bolt=50\", \"door=10\")\n");
    assert_eq!((check(&m, 0).0, said(&m, "W0570").len()), (Some(true), 1), "{:?}", m.diags);
}

#[test]
fn steps_that_cannot_be_read_are_not_a_pass() {
    for (steps, says) in [("", "takes the steps in order"), ("\"bolt=50\", \"gate=3\"", "step 2: `gate` has no joint"), ("\"bolt=80\"", "outside its range")] {
        let m = door(&format!("check sequence({steps})\n"));
        assert!(check(&m, 0).0.is_none() && check(&m, 0).1.contains(says), "{steps}: {:?}", check(&m, 0));
    }
}

/// A long arm goes a long way in a degree: a thin post in its path was between two looks.
#[test]
fn a_thin_post_in_the_way_of_a_long_arm_is_not_passed_over() {
    let m = evaluate("design t\nprinter { material: PETG }\npart arm { body = box(600, 3, 10) at {x: 300, y: 0, z: 0} }\npart post { body = box(3, 3, 30) at {x: 400, y: 401, z: 0} }\nassembly { arm hinge +z at {x: 0, y: 0} range [0, 90] }\ncheck sequence(\"arm=90\")\n");
    let (pass, detail) = check(&m, 0);
    assert!(pass == Some(false) && detail.contains("`post`"), "{detail}");
}

// ---- Wood ------------------------------------------------------------------------------------

/// `grain: x` on a board cut from plywood: its plies were stood on edge, and it held a sixth.
#[test]
fn grain_along_a_sheet_leaves_it_lying() {
    let arm = |grain: &str| {
        let m = evaluate(&format!("design t\npart arm material plywood made: cut {grain}{{ body = box(x: 200, y: 60, z: 18) }}\nfixed arm.body.side(-x)\nload 60 N on arm.body.side(+x) toward -z\ncheck safety_factor(arm) >= 5\n"));
        (check(&m, 0).0, check(&m, 0).1.to_string())
    };
    let (pass, detail) = arm("grain: x ");
    assert!(pass == Some(true) && detail.contains("along the sheet"), "{detail}");
    // Across it is still across it.
    assert!(arm("grain: z ").1.contains("along the sheet"), "{}", arm("grain: z ").1);
}

/// A board held only by the pilot holes in its underside had no answer: "names no faces".
#[test]
fn a_board_held_by_blind_pilot_holes_is_solved() {
    let m = evaluate(
        "design t\npart flap material plywood made: cut {\n  board = box(x: 300, y: 150, z: 18)\n  pilots = cut hole(d: 3, depth: 12) on board.bottom at [for x in [-100, 100]: {x: x, y: 60}]\n}\nfixed flap.pilots\nload 5 N on flap.board.side(-y) toward -z\ncheck safety_factor(flap) >= 0.5\n",
    );
    let (pass, detail) = check(&m, 0);
    assert!(pass.is_some() && !detail.contains("names no faces"), "{detail}");
}

// ---- Making and printing ---------------------------------------------------------------------

/// The cone a drill leaves at the bottom of a hole is no corner for a cutter.
#[test]
fn a_drill_point_is_no_sharp_inside_corner() {
    let m = evaluate("design t\npart post material al6061 made: machined {\n  body = hex(af: 10, h: 25)\n  thread_a = cut hole(M4 tap, depth: 10) at {x: 0, y: 0, z: 25} along -z\n  thread_b = cut hole(M4 tap, depth: 10) at {x: 0, y: 0, z: 0} along +z\n}\ncheck makeable(post)\n");
    assert!(said(&m, "W0760").is_empty(), "{:?}", m.diags);
    assert_eq!(check(&m, 0).0, Some(true), "{}", check(&m, 0).1);
}

// ---- What is said ----------------------------------------------------------------------------

/// The effort at a crank was taken for the whole of it: a plain screw takes several times more.
#[test]
fn the_effort_of_a_drive_says_what_rubs() {
    let m = evaluate(
        "design t\nprinter { material: PETG }\npart nut { body = box(30, 30, 10) at {x: 0, y: 0, z: 40} }\npart crank { body = cylinder(d: 10, h: 100) at {x: 60, y: 0, z: 0} }\nassembly {\n  crank hinge +z at {x: 60, y: 0} continuous\n  nut slide +z follows crank steps [[0, 0], [360, 2]]\n}\nloadcase lift { load 100 N on nut.body.top toward -z }\ncheck drive_torque(crank, case: lift) <= 200 N*mm\n",
    );
    let (pass, detail) = check(&m, 0);
    assert!(pass == Some(false) && detail.contains("with nothing rubbing and") && detail.contains("the thread of `crank` d10") && detail.contains("not in it, as the design does not show it: what `crank` turns on"), "{detail}");
}

/// `load (f) N` was read and `torque (t) N*mm` was not.
#[test]
fn a_whole_unit_goes_after_a_bracket_on_a_load_line() {
    let of = |amount: &str| evaluate(&format!("design t\nparam t = 100\npart a material PLA {{ body = box(20, 20, 20) }}\nfixed a.body.bottom\ntorque {amount} on a.body.top around +z\ncheck safety_factor(a) >= 2\n"));
    let (a, b) = (of("(t * 2) N*mm"), of("200 N*mm"));
    assert!(errors(&a).is_empty(), "{:?}", a.diags);
    assert_eq!((a.loads[0].loads[0].magnitude, a.loads[0].loads[0].kind), (b.loads[0].loads[0].magnitude, b.loads[0].loads[0].kind));
    // So it is elsewhere, and all of the unit is read: a mass is not compared with a torque.
    let m = evaluate("design t\nlet t = 3\npart a material PLA { body = box(20, 20, 20) }\ncheck mass(a) <= (t) N*mm\n");
    assert!(m.checks[0].pass.is_none() && m.checks[0].detail.contains("not a torque or energy (N*mm"), "{}", m.checks[0].detail);
}

/// A heat source switched off by a param, and a room temperature that is one.
#[test]
fn heat_can_be_off_and_the_room_a_param() {
    let of = |w: &str| evaluate(&format!("design t\nparam room = 40 degC\npart a material PLA {{ body = box(20, 20, 20) }}\nambient room\nheat {w} W in a\ncheck temperature(a) <= 200 degC\n"));
    let m = of("0");
    assert!(errors(&m).is_empty() && check(&m, 0).0 == Some(true) && check(&m, 0).1.contains("40 °C"), "{:?} {}", m.diags, check(&m, 0).1);
    assert!(errors(&of("(0 - 1)")).iter().any(|e| e.contains("not below 0 W")));
    let m = evaluate("design t\npart a material PLA { body = box(20, 20, 20) }\nambient rom\nheat 1 W in a\ncheck temperature(a) <= 200 degC\n");
    assert!(said(&m, "E0671").iter().any(|e| e.contains("`rom` is not an environment")), "{:?}", m.diags);
}
