//! What round 22 of the agent tests found: checks that passed on half an answer, words that were
//! refused, and a hinge that turns.

use ploceus_eval::{Model, evaluate};

fn built(src: &str) -> Model {
    let m = evaluate(src);
    assert!(!m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error), "{:#?}", m.diags);
    m
}
fn check<'a>(m: &'a Model, of: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(of)).unwrap_or_else(|| panic!("no `{of}` in {:#?}", m.checks))
}
fn warned(m: &Model, code: &str) -> usize {
    m.diags.iter().filter(|d| d.code == code).count()
}

/// A post was 7.8 times strong enough by hand formulas, and 1.7 by the solve another check ran on
/// it: every check goes by the solve, alone or beside others.
#[test]
fn a_part_has_one_strength() {
    let of = |checks: &str| {
        built(&format!(
            "part stand material PETG {{\n  foot = cylinder(d: 110, h: 4)\n  post = add cylinder(d: 34, h: 236) on foot.top\n  bore = cut cylinder(d: 26, h: 236) on post.top\n}}\nfixed stand.foot.bottom\nload 30 N on stand.post.side toward +x\n{checks}"
        ))
    };
    let alone = of("check safety_factor(stand) >= 1.01\ncheck deflection(stand) <= 50 mm\n");
    assert!(check(&alone, "safety_factor").detail.contains("[FEA"), "{}", check(&alone, "safety_factor").detail);
    let bends = check(&alone, "deflection").detail.split(" mm").next().and_then(|s| s.rsplit(' ').next()).and_then(|s| s.parse::<f64>().ok()).expect("how far it bends");
    let near = of(&format!("check safety_factor(stand) >= 1.01\ncheck deflection(stand) <= {} mm\n", bends * 1.1));
    for c in ["safety_factor", "deflection"] {
        assert!(check(&near, c).detail.contains("[FEA"), "{}", check(&near, c).detail);
    }
}

/// Two plates with a bolt through both: without its nut it holds nothing, and says so.
fn plates(nut: &str, checks: &str) -> Model {
    built(&format!(
        "part low material \"Steel S235\" {{\n  b = box(60, 60, h: 5)\n  h = cut hole(M6) on b.top at {{x: 0, y: 0}} through\n}}\npart top_ material \"Steel S235\" {{\n  b = box(60, 60, h: 5) on low.b.top\n  h = cut hole(M6) on b.top at {{x: 0, y: 0}} through\n}}\nhardware M6x20 hex bolt x1 at top_.h {nut}\nfixed low.b.bottom\nload 50 N on top_.b.side(+x) toward -x\n{checks}"
    ))
}

#[test]
fn a_bolt_right_through_wants_its_nut() {
    let bare = plates("", "");
    let d = bare.diags.iter().find(|d| d.code == "W0730").expect("a warning");
    assert!(d.message.contains("no nut there") && d.fix.as_deref().is_some_and(|f| f.contains("at top_.h nut: lock")), "{d:?}");
    assert_eq!(warned(&plates("nut: lock", ""), "W0730"), 0);
    // Its nut on a line of its own, at the same hole.
    assert_eq!(warned(&plates("\nhardware M6 lock nut x1 at low.h", ""), "W0730"), 0);
    assert_eq!(warned(&plates("\nhardware \"M6 nyloc nut\" x1 at low.h", ""), "W0730"), 0);
    // Into a wall that is not in the design: nothing to say.
    let wall = built("part hook material PETG {\n  b = box(40, 40, h: 5)\n  h = cut hole(M5) on b.top at {x: 0, y: 0} through\n}\nhardware M5x30 socket_head x1 at hook.h\n");
    assert_eq!(warned(&wall, "W0730"), 0);
}

/// `tight:` with no screw to pull on is no answer.
#[test]
fn tightened_with_no_screw_is_no_pass() {
    let m = plates("", "check assembly_safety(low, tight: 500 N) >= 2\n");
    let c = check(&m, "assembly_safety");
    assert!(c.pass.is_none() && c.detail.contains("has no screw to pull on"), "{c:?}");
}

#[test]
fn tightened_with_a_screw_and_a_nut_is_solved() {
    let m = plates("nut: lock", "check assembly_safety(low, tight: 500 N) >= 2\n");
    assert_eq!(check(&m, "assembly_safety").pass, Some(true), "{:?}", check(&m, "assembly_safety"));
}

/// Nor is a load on a part that comes off.
#[test]
fn held_by_nothing_is_no_pass() {
    let m = built("part low material \"Steel S235\" { b = box(60, 60, h: 5) }\npart top_ material \"Steel S235\" { b = box(60, 60, h: 5) on low.b.top }\nfixed low.b.bottom\nload 50 N on top_.b.top toward +z\ncheck assembly_safety(low) >= 2\n");
    let c = check(&m, "assembly_safety");
    assert!(c.pass.is_none() && c.detail.contains("`top_` comes off"), "{c:?}");
}

/// A unit goes behind a bracket anywhere, and does not count twice.
#[test]
fn a_unit_behind_a_bracket() {
    let m = built("param leg = 4\nparam wide = 6 mm\nparam room = 40\npart a material \"Steel S355\" { b = box(80, 60, h: (leg + 2) mm) }\npart b material \"Steel S355\" { b = box((wide) mm, 60, h: 40) at {x: 0, y: 0, z: 6} }\nweld a to b fillet (leg) mm\ncheck mass(a) <= (leg * 100) g\ncheck mass(a) <= (leg * 25) g\ncheck mass(b) <= 114 g\n");
    assert_eq!(m.checks.iter().map(|c| c.pass).collect::<Vec<_>>(), [Some(true), Some(false), Some(true)], "{:#?}", m.checks);
    // The words that go on after a bracket are still words.
    built("let a = 5\npart p material PLA {\n  b = box(40, 40, h: (a))\n  h = cut cylinder(d: (a), h: 2) on b.top at {x: (a), y: 0}\n}\n");
    let m = evaluate("param t = 6 mm\npart a material PLA { b = box(20, 20, h: (t) kg) }\n");
    assert!(m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error && d.message.contains("`kg` cannot go behind")), "{:#?}", m.diags);
}

fn latch(steps: &str) -> Model {
    built(&format!(
        "part post material PETG fixed {{\n  b = box(20, 20, h: 40) at {{x: 40, y: 0, z: 0}}\n}}\nparam turn = 128.0892\nfor i in 1..2 {{\n  part arm[i] material PETG {{ b = box(6, 6, h: 30) at {{x: 0, y: 40 * (i - 1), z: 0}} }}\n}}\nassembly {{\n  arm[1] slide +x range [0, 60]\n  arm[2] hinge +z at {{x: 0, y: 40, z: 0}} range [0, turn]\n}}\ncheck sequence({steps})\n"
    ))
}

/// `max` is the end of a range, to the last decimal; `arm[2]` is `arm2`; and every step that meets
/// something is told, not the first alone.
#[test]
fn steps_to_the_end_of_a_range() {
    for s in ["\"arm2=max\"", "\"arm[2]=max\", \"arm[2]=min\"", "\"arm2=128.089\""] {
        let m = latch(s);
        assert_eq!(check(&m, "sequence").pass, Some(true), "{s}: {}", check(&m, "sequence").detail);
    }
    let m = latch("\"arm2=90\", \"arm1=max\"");
    assert_eq!(check(&m, "sequence").pass, Some(false));
    assert!(check(&m, "sequence").detail.starts_with("in step 2"), "{}", check(&m, "sequence").detail);
}

/// Out of time is not "cannot be put together".
#[test]
fn an_order_not_found_in_time() {
    let m = built("part case material PETG {\n  b = box(60, 60, h: 40)\n  room = cut box(50, 50, h: 35) on b.top\n  slot = cut box(20, 8, h: 20) on b.side(+x)\n}\npart core material PETG { b = box(30, 30, h: 20) at {x: 0, y: 0, z: 6} }\npart lid material PETG { b = box(60, 60, h: 4) at {x: 0, y: 0, z: 40.2} }\ncheck assembly_order(budget: 0.0001 s)\n");
    let c = check(&m, "assembly_order");
    assert!(c.pass != Some(false), "{c:?}");
    assert!(c.pass == Some(true) || c.detail.starts_with("not finished"), "{c:?}");
}

/// A bought hinge in two leaves, each on its own board, and the board turned about the drawn pin.
#[test]
fn a_bought_hinge_turns() {
    let m = built("let r = 5\npart shelf material \"Birch plywood\" made: cut fixed { board = box(200, 200, h: 15) at {x: -100.5, y: 0, z: 0} }\npart flap material \"Birch plywood\" made: cut { board = box(200, 200, h: 15) at {x: 100.5, y: 0, z: 0} }\npart pin_leaf bought { h = std.hinge_pin_leaf(\"50x50\") on shelf.board.bottom at {x: 0, y: 0} spin 180 }\npart leaf bought { h = std.hinge_leaf(\"50x50\") on flap.board.bottom at {x: 0, y: 0} }\nhardware 5x12 wood screw x4 at pin_leaf.h.holes, leaf.h.holes\nassembly {\n  flap hinge pin_leaf.h.pin range [0, 170]\n  leaf with flap\n}\n");
    assert_eq!((warned(&m, "W0570"), warned(&m, "W0520")), (0, 0), "{:#?}", m.diags);
    assert!(m.notes.iter().any(|n| n.code == "N0300" && n.text.contains("moves freely")), "{:#?}", m.notes);
}

/// What a rod presses into a seat it sticks out of does not hang on how the seat's rim is broken: square, by a chamfer of 0.5, or by
/// a lead of 20 degrees that leaves 23.5 of its 40 mm. (By the last two it was told by what is endless at the edge: 140 and 185 MPa.)
#[test]
#[ignore = "nightly: three seats solved with their rods"]
fn a_seats_rim_does_not_decide_what_it_holds() {
    let peak = |rim: &str| {
        let m = evaluate(&format!("part rod material steel {{ r = cylinder(d: 25, h: 80) at {{x: 0, y: -40, z: 30}} along +y }}\npart block material al6082 made: machined {{\n  b = box(62, 40, h: 30)\n  seat = cut cylinder(d: 25, h: 42) at {{x: 0, y: -21, z: 30}} along +y\n{rim}}}\nfixed block.b.bottom\nload 12000 N on rod.r.side toward -z\ncheck assembly_safety(block) >= 5\n"));
        let c = check(&m, "assembly_safety(block");
        assert_eq!(c.pass, Some(true), "{rim}: {c:?}");
        c.detail.split("peak ").nth(1).and_then(|t| t.split(' ').next()?.parse::<f64>().ok()).unwrap()
    };
    let square = peak("");
    let chamfer = peak("  lead = chamfer edges(seat.side, b) 0.5\n");
    let cone = peak("  one = cut cone(d1: 31, d2: 25, h: 8.24) at {x: 0, y: -20, z: 30} along +y\n  two = cut cone(d1: 31, d2: 25, h: 8.24) at {x: 0, y: 20, z: 30} along -y\n");
    assert!((chamfer / square - 1.0).abs() < 0.1, "{chamfer} for {square}");
    assert!((cone / (square * 40.0 / 23.5) - 1.0).abs() < 0.15, "{cone} for {square}");
}

/// The gap from a chamfer round a bore to the pin in it was measured square to the chamfer, past its
/// edge: 0.11 mm into the pin, pressed there at 1100 MPa. (It is 2.0 at the thread, so 2 cannot be proven.)
#[test]
#[ignore = "nightly: hours of contact"]
fn a_chamfered_seat_does_not_bite_its_pipe() {
    let m = built(
        "part pipe material steel reference { tube = tube(od: 25, id: 19, h: 160) at {x: 0, y: -80, z: 30} along +y }
part bottom material al6082 made: machined {
  foot = box(108, 40, h: 15)
  block = add box(62, 40, h: 14.5) on foot.top
  seat = cut cylinder(d: 25, h: 42) at {x: 0, y: -21, z: 30} along +y
  taps = cut hole(M8 tap, depth: 25) on block.top at [{x: -22, y: 0}, {x: 22, y: 0}]
  lead = chamfer edges(seat.side, block) 0.5
}
part top material al6082 made: machined {
  block = box(62, 40, h: 25) at {x: 0, y: 0, z: 30.5}
  seat = cut cylinder(d: 25, h: 42) at {x: 0, y: -21, z: 30} along +y
  holes = cut hole(M8 clearance) on block.top at [{x: -22, y: 0}, {x: 22, y: 0}] through
  lead = chamfer edges(seat.side, block) 0.5
}
hardware M8x45 socket head screw x2 at top.holes
fixed bottom.foot.bottom
load 1500 N on pipe.tube.outside toward +z
check assembly_safety(bottom, tight: 6250 N) >= 1.5
check assembly_safety(top, tight: 6250 N) >= 1.5
",
    );
    assert_eq!(check(&m, "assembly_safety(bottom").pass, Some(true), "{:?}", check(&m, "assembly_safety(bottom"));
    // (4.8. By what has no finite value at the rim of its seat it read 0.63, and never settled.)
    assert_eq!(check(&m, "assembly_safety(top").pass, Some(true), "{:?}", check(&m, "assembly_safety(top"));
}
