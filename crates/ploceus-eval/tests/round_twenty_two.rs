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

/// What a rod presses into a seat it sticks out of does not hang on how the seat's rim is broken: square, by a chamfer of 0.5, by a
/// round of 0.5, or by a lead of 20 degrees that leaves 23.5 of its 40 mm. (But for the first it was told by what is endless at the edge: 140,
/// 38 and 185 MPa on the meshes they got to. CalculiX has 25.9 for the last.)
#[test]
#[ignore = "nightly: four seats solved with their rods"]
fn a_seats_rim_does_not_decide_what_it_holds() {
    let peak = |rim: &str| {
        let m = evaluate(&format!("part rod material steel {{ r = cylinder(d: 25, h: 80) at {{x: 0, y: -40, z: 30}} along +y }}\npart block material al6082 made: machined {{\n  b = box(62, 40, h: 30)\n  seat = cut cylinder(d: 25, h: 42) at {{x: 0, y: -21, z: 30}} along +y\n{rim}}}\nfixed block.b.bottom\nload 12000 N on rod.r.side toward -z\ncheck assembly_safety(block) >= 5\n"));
        let c = check(&m, "assembly_safety(block");
        assert_eq!(c.pass, Some(true), "{rim}: {c:?}");
        c.detail.split("peak ").nth(1).and_then(|t| t.split(' ').next()?.parse::<f64>().ok()).unwrap()
    };
    let square = peak("");
    let chamfer = peak("  lead = chamfer edges(seat.side, b) 0.5\n");
    let round = peak("  lead = fillet edges(seat.side, b) 0.5\n");
    let cone = peak("  one = cut cone(d1: 31, d2: 25, h: 8.24) at {x: 0, y: -20, z: 30} along +y\n  two = cut cone(d1: 31, d2: 25, h: 8.24) at {x: 0, y: 20, z: 30} along -y\n");
    assert!((chamfer / square - 1.0).abs() < 0.1, "{chamfer} for {square}");
    assert!((round / square - 1.0).abs() < 0.1, "{round} for {square}");
    assert!((cone / (square * 40.0 / 23.5) - 1.0).abs() < 0.15, "{cone} for {square}");
}

/// What a part breaks at beside what presses on it counts, however thick the part is there: past a slit, at the root of a ledge, at a
/// step right behind the pressed strip, and at a small hole under it. (What lay within a quarter of the whole body of a pressed edge was left
/// out as that edge's own: these four passed with 4.3, 1.05, 2.1 and 1.7. Plain loads on the same steps and holes, and a plane solver of our
/// own with finer and finer meshes, have 0.3, 0.25, 0.35 to 0.45 and 0.85 at the most.)
#[test]
#[ignore = "nightly: four pressed parts"]
fn a_pressed_edge_hides_nothing_but_its_own_spike() {
    let holds = |body: &str, ram: &str, rest: &str| {
        let m = evaluate(&format!("part body material steel made: machined {{\n{body}}}\npart ram material alloysteel made: machined {{ {ram} }}\n{rest}\ncheck assembly_safety(body) >= 1\n"));
        let c = check(&m, "assembly_safety(body");
        assert_eq!(c.pass, Some(false), "{body}: {c:?}");
        c.detail.split("is ").nth(1).and_then(|t| t.split(' ').next()?.parse::<f64>().ok()).unwrap_or_else(|| panic!("{c:?}"))
    };
    let arm = holds(
        "  b = box(60, 10, h: 40)\n  arm = add box(2, 10, h: 10) at {x: 29, y: 0, z: 40}\n  slit = cut box(1, 12, h: 6) at {x: 27.5, y: 0, z: 35.5}\n  foot = cut cylinder(d: 1, h: 12) at {x: 27.5, y: -6, z: 35.5} along +y\n  lead = chamfer edges(slit.side(-x), b.top) 0.5\n",
        "r = box(56.8, 10, h: 10) at {x: -1.6, y: 0, z: 40}",
        "fixed body.b.bottom\nload 20000 N on ram.r.top toward -z\nload 220 N on body.arm.top toward +x",
    );
    assert!((0.26..0.34).contains(&arm), "{arm}");
    let ledge = holds(
        "  b = box(200, 10, h: 60)\n  lip = add box(8, 10, h: 4) at {x: 104, y: 0, z: 56}\n  root = fillet edges(b.side(+x), lip.bottom) 1\n  lead = chamfer edges(lip.side(+x), lip.top) 0.5\n",
        "r = box(1.5, 10, h: 2) at {x: 106.75, y: 0, z: 60}",
        "fixed body.b.bottom\nload 2200 N on ram.r.top toward -z",
    );
    assert!((0.22..0.3).contains(&ledge), "{ledge}");
    let hole = holds(
        "  b = box(200, 10, h: 60)\n  lead = chamfer edges(b.side(+x), b.top) 0.5\n  eye = cut cylinder(d: 2, h: 12) at {x: 94, y: -6, z: 54} along +y\n",
        "r = box(210, 10, h: 20) at {x: 0, y: 0, z: 60}",
        "fixed body.b.bottom\nload 199500 N on ram.r.top toward -z",
    );
    assert!((0.5..0.9).contains(&hole), "{hole}");
    let step = holds(
        "  h = box(42, 10, h: 60) at {x: 0, y: 0, z: 40}\n  s = add box(34, 10, h: 40)\n  root = fillet edges([s.side(+x), s.side(-x)], h.bottom) 1\n  lead = chamfer edges([h.side(+x), h.side(-x)], h.bottom) 0.5\n",
        "b = box(20, 10, h: 30) at {x: 28, y: 0, z: 10} }\npart left material alloysteel made: machined { b = box(20, 10, h: 30) at {x: -28, y: 0, z: 10}",
        "fixed ram.b.bottom, left.b.bottom\nload 20000 N on body.s.bottom toward -z",
    );
    assert!((0.3..0.55).contains(&step), "{step}");
}

/// What is glued on hides no more than its own edge's spike, as what presses does. (A bar on the outermost 3 mm of a block 60 deep, 300 MPa
/// under it in steel that yields at 235, passed with 1.35: all within 24 mm of its edge was left out. And beside a chamfer that edge's spike
/// counted in full: 0.085 for a hole that holds 0.62.)
#[test]
#[ignore = "nightly: two glued blocks"]
fn a_glued_edge_hides_nothing_but_its_own_spike() {
    let m = evaluate("part block material steel made: machined { b = box(60, 10, h: 60) }\npart bar material alloysteel made: machined { r = box(3, 10, h: 3) at {x: 28.5, y: 0, z: 60} }\nglue bar to block 600 MPa\nfixed block.b.bottom\nload 9000 N on bar.r.top toward -z\ncheck assembly_safety(block) >= 1\n");
    let c = check(&m, "assembly_safety(block");
    assert_eq!(c.pass, Some(false), "{c:?}");
    let m = evaluate("part block material steel made: machined {\n  b = box(200, 10, h: 60)\n  lead = chamfer edges(b.side(+x), b.top) 0.5\n  eye = cut cylinder(d: 2, h: 12) at {x: 94, y: -6, z: 54} along +y\n}\npart ram material alloysteel made: machined { r = box(210, 10, h: 20) at {x: 0, y: 0, z: 60} }\nglue ram to block 600 MPa\nfixed block.b.bottom\nload 95000 N on ram.r.top toward -z\ncheck assembly_safety(block) >= 1\n");
    let c = check(&m, "assembly_safety(block");
    assert_eq!(c.pass, Some(true), "{c:?}");
}

/// A pin that leans in its hole is held by it however the hole's rim is broken. (With a round of 0.5 it was held on the first mesh, flew on the
/// second, which began from the few places that matched, and was said to come off.)
#[test]
#[ignore = "nightly: a pin leaning in a rounded hole"]
fn a_pin_leaning_in_a_rounded_hole_stays_in_it() {
    let m = evaluate("part pin material steel { p = cylinder(d: 10, h: 40) }\npart block material al6082 made: machined {\n  b = box(30, 30, h: 20)\n  eye = cut cylinder(d: 10.05, h: 22) at {x: 0, y: 0, z: -1}\n  lead = fillet edges(eye.side, b) 0.5\n}\nfixed block.b.side(-x)\nload 600 N on pin.p.top toward +x\ncheck assembly_safety(block) >= 2\n");
    let c = check(&m, "assembly_safety(block");
    assert_eq!(c.pass, Some(true), "{c:?}");
}

/// Where what presses is a strip, it is as wide as that that counts, however narrow: a land of 0.4 mm pressed with 350 MPa had 30 MPa under it
/// in the block it stands on, as 7.5 mm of that were left out for its 30 mm of height, and that passed with 7.8.
#[test]
#[ignore = "nightly: a narrow land pressed into a block"]
fn a_narrow_land_presses_on_what_is_right_under_it() {
    let m = evaluate("part base material steel { b = box(60, 30, h: 30) at {x: 0, y: 0, z: -30} }\npart knife material steel { k = box(20, 20, h: 30)\n  lead = chamfer edges([k.side(+x), k.side(-x)], k.bottom) 9.8 }\nfixed base.b.bottom\nload 2800 N on knife.k.top toward -z\ncheck assembly_safety(base) >= 2\n");
    let c = check(&m, "assembly_safety(base");
    assert_eq!(c.pass, Some(false), "{c:?}");
}

/// No more is left out beside an edge than what presses or holds there is wide. Each of these passed, at 1.2 to 10, and gives way by hand: a foot
/// that lies in the middle of an edge, one with three corners, a block held by its lowest 6 mm and pushed at its top, and a wide ram that is
/// pressed 1 mm from its end.
#[test]
#[ignore = "nightly: six small feet and holds"]
fn what_is_narrow_hides_no_more_than_its_width() {
    let block = "part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\nfixed block.b.bottom\ncheck assembly_safety(block) >= 1\n";
    for (of, src) in [
        ("assembly_safety", format!("{block}part pad material alloysteel made: machined {{ r = box(3, 3, h: 5) at {{x: 28.5, y: 0, z: 60}} }}\nload 3150 N on pad.r.top toward -z\n")),
        ("assembly_safety", format!("{block}part pad material alloysteel made: machined {{ r = polygon([27, 30], [30, 27], [30, 30], h: 3) at {{x: 0, y: 0, z: 60}} }}\nload 1575 N on pad.r.top toward -z\n")),
        ("safety_factor", "part block material steel made: machined { b = box(60, 40, h: 60) at {x: 0, y: 0, z: 0} }\nfixed block.b.side(-x) within z 0..6\nfixed block.b.side(+x) within z 0..6\nload 48000 N on block.b.top toward +x\ncheck safety_factor(block) >= 1\n".into()),
        ("assembly_safety", "part block material steel made: machined { b = box(60, 10, h: 60) at {x: 0, y: 0, z: 0} }\npart ram material alloysteel made: machined { r = box(60, 10, h: 30) at {x: 0, y: 0, z: 60} }\nfixed block.b.bottom\nload 9000 N on ram.r.top toward -z within x 28..30\ncheck assembly_safety(block) >= 1\n".into()),
        // (The same with the ram in two halves, one on the other, which passed at 1.88, and a low bar glued on and pressed at its end, at 1.23.)
        ("assembly_safety", "part block material steel made: machined { b = box(60, 10, h: 60) at {x: 0, y: 0, z: 0} }\npart low material alloysteel made: machined { r = box(60, 10, h: 15) at {x: 0, y: 0, z: 60} }\npart ram material alloysteel made: machined { r = box(60, 10, h: 15) at {x: 0, y: 0, z: 75} }\nfixed block.b.bottom\nload 9000 N on ram.r.top toward -z within x 28..30\ncheck assembly_safety(block) >= 1\n".into()),
        ("assembly_safety", "part block material steel made: machined { b = box(60, 60, h: 40) at {x: 0, y: 0, z: 0}\n  lead = chamfer edges(b.side(+x), b.top) 0.5 }\npart bar material alloysteel made: machined { r = box(2.5, 60, h: 3) at {x: 28.25, y: 0, z: 40} }\nglue bar to block 600 MPa\nfixed block.b.bottom\nload 9500 N on bar.r.top toward -z within y 22..30\ncheck assembly_safety(block) >= 1\n".into()),
    ] {
        let m = evaluate(&src);
        let c = check(&m, of);
        assert_eq!(c.pass, Some(false), "{src}\n{c:?}");
    }
}

/// A block that hangs from a strip of its top along either side, 300 MPa by hand over what holds it where its steel takes 235: 0.78. How wide
/// the strip is was measured by a walk across it that lost its way at the block's edge and found no end: 1.05 from strips of 3 mm, 0.95 from 12.
#[test]
#[ignore = "nightly: a block hung from two strips"]
fn a_block_hung_from_strips_holds_what_they_do() {
    for (wide, load) in [(3, 72000), (12, 288000)] {
        let m = evaluate(&format!("part block material steel made: machined {{ b = box(60, 40, h: 60) at {{x: 0, y: 0, z: 0}} }}\nfixed block.b.top within x {}..30\nfixed block.b.top within x -30..-{}\nload {load} N on block.b.bottom toward -z\ncheck safety_factor(block) >= 1\n", 30 - wide, 30 - wide));
        let c = check(&m, "safety_factor");
        let got: f64 = c.detail.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or_else(|| panic!("{c:?}"));
        assert!(c.pass == Some(false) && (0.7..0.86).contains(&got), "{wide} mm: {c:?}");
    }
}

/// Nor is a foot judged by the tip of its sharp corner, where the stress has no end: one with three corners and 219 MPa under it, on the edge of a block
/// that takes 235, read 600 there.
#[test]
#[ignore = "nightly: a foot with three corners"]
fn a_foot_with_sharp_corners_is_not_judged_at_their_tips() {
    let m = evaluate("part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\npart pad material alloysteel made: machined { r = polygon([30, -4], [30, 4], [22, 0], h: 4) at {x: 0, y: 0, z: 60} }\nfixed block.b.bottom\nload 7000 N on pad.r.top toward -z\ncheck assembly_safety(block) >= 1\n");
    let c = check(&m, "assembly_safety");
    assert_eq!(c.pass, Some(true), "{c:?}");
}

/// A hub pressed on its shaft with the rims of its bore rounded holds as well as one with them chamfered, 235 / 203: the mesh beside the
/// rounds was so fine that its worst stress was another every time, and nothing was proven.
#[test]
#[ignore = "nightly: a press fit with rounded rims"]
fn a_press_fit_with_rounded_rims_settles() {
    let m = evaluate("part shaft material steel { s = cylinder(d: 20.02, h: 50) at {x: 0, y: 0, z: 0} }\npart hub material steel {\n  h = cylinder(d: 32, h: 20) at {x: 0, y: 0, z: 15}\n  bore = cut cylinder(d: 20, h: 22) at {x: 0, y: 0, z: 14}\n  lead = fillet edges(bore.side, h) 0.5\n}\nfixed shaft.s.bottom\nload 100 N on hub.h.top toward -z\ncheck assembly_safety(hub) >= 1\n");
    let c = check(&m, "assembly_safety");
    assert_eq!(c.pass, Some(true), "{c:?}");
}

/// An M8 tightened as is usual, to 15 kN, into steel for building holds both what its head presses and what its thread is cut in: both were said to take
/// half of it, 442 MPa at the edge of the hole and 343 at the thread's first turn. What is wrong beside them still counts: a hole 1 mm under the head,
/// and a wall of 1 mm round the thread.
#[test]
#[ignore = "nightly: four screwed straps"]
fn a_screw_tightened_as_usual_does_not_break_what_it_holds() {
    let of = |wide: f64, more: &str, part: &str| {
        let src = format!("part block material steel made: machined {{ b = box(60, {wide}, h: 30) at {{x: 0, y: 0, z: 0}}\n  tap = cut hole(M8 tap) on b.top at {{x: 0, y: 0}} through }}\npart strap material steel made: machined {{ s = box(60, 30, h: 8) at {{x: 0, y: 0, z: 30}}\n  eye = cut hole(M8 clearance) on s.top at {{x: 0, y: 0}} through{more} }}\nhardware M8x25 hex bolt x1 at strap.eye\nfixed block.b.bottom\nload 100 N on strap.s.side(+x) toward +x\ncheck assembly_safety({part}, tight: 15000 N) >= 1\n");
        check(&evaluate(&src), "assembly_safety").pass
    };
    assert_eq!(of(40.0, "", "strap"), Some(true));
    assert_eq!(of(40.0, "", "block"), Some(true));
    assert_eq!(of(10.5, "", "block"), Some(false));
    assert_eq!(of(40.0, "\n  bore = cut cylinder(d: 4, h: 32) at {x: 7, y: -16, z: 35} along +y", "strap"), Some(false));
}

/// But what is gripped from two sides bends as it does by hand, 267 MPa: it presses further in as its edges give.
#[test]
#[ignore = "nightly: a bar in a slot"]
fn a_bar_in_a_slot_is_judged_by_how_it_bends() {
    let m = evaluate("part holder material alloysteel made: machined { u = polygon([-30, -15], [0, -15], [0, -3], [-20, -3], [-20, 3], [0, 3], [0, 15], [-30, 15], h: 10) at {x: 0, y: 0, z: 0} }\npart bar material steel made: machined { b = box(60, 6, h: 10) at {x: 10, y: 0, z: 0} }\nfixed holder.u.bottom\nload 300 N on bar.b.side(+x) toward +y\ncheck assembly_safety(bar) >= 1\n");
    let c = check(&m, "assembly_safety");
    assert_eq!(c.pass, Some(true), "{c:?}");
}

/// Screws that break hold nothing shut, also where the metal under their heads gives before them: four of M5 pulled with 15 kN each, that take 11.
#[test]
#[ignore = "nightly: two plates and four screws"]
fn a_gap_is_not_kept_shut_by_screws_that_break() {
    let m = evaluate("part base material s355 { b = box(60, 60, h: 20)\n  h = cut hole(M5 tap, depth: 15) on b.top at corners(40, 40) }\npart lid material s355 { p = box(60, 60, h: 8) at {x: 0, y: 0, z: 20}\n  h = cut hole(M5 clearance) on p.top at corners(40, 40) through }\nhardware M5x20 socket x4 at lid.h\nfixed base.b.bottom\nload 60000 N on lid.p.top toward +z\ncheck joint_gap(lid, base, tight: 2000 N) <= 0.3 mm\n");
    let c = check(&m, "joint_gap(lid");
    assert!(c.pass == Some(false) && c.detail.contains("it gives"), "{c:?}");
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

/// The strength a design's only part with a check has, whatever it says of it.
fn strength_of(of: &str, design: &str) -> f64 {
    let m = evaluate(design);
    let c = check(&m, of);
    c.detail.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or_else(|| panic!("{c:?}"))
}

/// What goes sideways through a small spot that holds a part, or twists it there, counts over all of that spot: held on 10 by 10 mm of its top and bottom a block that is
/// pushed with 40 kN is sheared at 200 MPa all over them, where its steel takes 136, and passed at 1.14; twisted at twice what it holds it passed at 1.44.
#[test]
#[ignore = "nightly: small spots pushed sideways and twisted"]
fn a_small_spot_holds_what_it_shears() {
    for (of, design, by_hand) in [
        ("safety_factor", "part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\nfixed block.b.top within x -5..5, y -5..5\nfixed block.b.bottom within x -5..5, y -5..5\nload 20000 N on block.b.side(+x) toward +y within z 20..40\nload 20000 N on block.b.side(-x) toward +y within z 20..40\ncheck safety_factor(block) >= 1", 0.678),
        ("safety_factor", "part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\nfixed block.b.top within x -5..5, y -5..5\nload 1800 N on block.b.side(+x) toward +y within z 20..40\nload 1800 N on block.b.side(-x) toward -y within z 20..40\ncheck safety_factor(block) >= 1", 0.48),
        ("safety_factor", "part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\nfixed block.b.top within x -2..2, y -28..28\nload 10500 N on block.b.side(+y) toward +x within z 20..40\nload 10500 N on block.b.side(-y) toward -x within z 20..40\ncheck safety_factor(block) >= 1", 0.68),
        ("assembly_safety", "part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\npart stub material alloysteel made: machined { r = box(10, 10, h: 6) at {x: 0, y: 0, z: 60}\n  head = add box(60, 20, h: 20) on r.top }\nglue stub to block 600 MPa\nfixed block.b.bottom\nload 1250 N on stub.head.side(+x) toward +y\nload 1250 N on stub.head.side(-x) toward -y\ncheck assembly_safety(block) >= 1", 0.69),
    ] {
        let got = strength_of(of, design);
        assert!((got / by_hand - 1.0).abs() < 0.05, "{got} for {by_hand}: {design}");
    }
}

/// A foot runs out to nothing at the tip of each sharp corner, and is no narrow strip there: while that was made so for the strips below, half a hexagon
/// on a block's edge held 0.05 for 0.52, and a three-cornered pad on its corner 0.44 for 0.53.
#[test]
#[ignore = "nightly: feet with sharp corners"]
fn a_sharp_corner_of_a_foot_is_no_narrow_strip() {
    for (design, least, most) in [
        ("part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\npart post material alloysteel made: machined { r = polygon([30, -5], [30, 5], [25.67, 2.5], [25.67, -2.5], h: 5) at {x: 0, y: 0, z: 60} }\nfixed block.b.bottom\nload 11366 N on post.r.top toward -z\ncheck assembly_safety(block) >= 1", 0.47, 0.6),
        ("part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\npart pad material alloysteel made: machined { r = polygon([27, 30], [30, 27], [30, 30], h: 3) at {x: 0, y: 0, z: 60} }\nfixed block.b.bottom\nload 1575 N on pad.r.top toward -z\ncheck assembly_safety(block) >= 1", 0.48, 0.6),
    ] {
        let got = strength_of("assembly_safety", design);
        assert!((least..most).contains(&got), "{got} for {least} to {most}: {design}");
    }
}

/// A narrow foot is as narrow where it ends in a wide one, or lies on one line with it: a T's flange 3 mm wide along the edge of a block was as wide as its web is
/// long, and the block passed at 1.11 for 0.85, and a tongue of 3 mm beside a wide pad at 1.68 for 0.49.
#[test]
#[ignore = "nightly: narrow feet beside wide ones"]
fn a_narrow_foot_beside_a_wide_one_is_as_narrow() {
    for (design, least, most) in [
        ("part block material steel made: machined { b = box(120, 60, h: 60) at {x: 0, y: 0, z: 0} }\npart right material alloysteel made: machined { r = polygon([60, -20], [60, 20], [57, 20], [57, 1.5], [20, 1.5], [20, -1.5], [57, -1.5], [57, -20], h: 20) at {x: 0, y: 0, z: -20} }\npart left material alloysteel made: machined { r = polygon([-60, -20], [-60, 20], [-57, 20], [-57, 1.5], [-20, 1.5], [-20, -1.5], [-57, -1.5], [-57, -20], h: 20) at {x: 0, y: 0, z: -20} }\nfixed right.r.bottom, left.r.bottom\nload 64000 N on block.b.side(+x) toward -z\nload 64000 N on block.b.side(-x) toward -z\ncheck assembly_safety(block) >= 1", 0.7, 0.95),
        ("part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\npart pad material alloysteel made: machined { r = polygon([-30, -30], [30, -30], [30, 30], [27, 30], [27, 10], [-30, 10], h: 4) at {x: 0, y: 0, z: 60} }\nfixed block.b.bottom\nload 24000 N on pad.r.top toward -z within x 27..30, y 10..30\nload 144000 N on pad.r.top toward -z within x -30..30, y -30..10\ncheck assembly_safety(block) >= 1", 0.4, 0.6),
        ("part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\npart table material alloysteel made: machined { r = box(40, 40, h: 10) at {x: 10, y: -10, z: 60}\n  leg = add box(3, 12, h: 10) at {x: 28.5, y: 24, z: 60}\n  top = add box(40, 60, h: 1) at {x: 10, y: 0, z: 70} }\nfixed block.b.bottom\nload 14400 N on table.top.top toward -z within x 27..30, y 18..30\nload 120000 N on table.top.top toward -z within x -10..30, y -30..10\ncheck assembly_safety(block) >= 1", 0.45, 0.7),
        ("part block material steel made: machined { b = box(60, 60, h: 60) at {x: 0, y: 0, z: 0} }\npart pad material alloysteel made: machined { r = polygon([-30, -30], [30, -30], [30, 30], [27, 30], [27, 10], [-30, 10], h: 4) at {x: 0, y: 0, z: 60} }\nglue pad to block 600 MPa\nfixed block.b.bottom\nload 24000 N on pad.r.top toward -z within x 27..30, y 10..30\nload 144000 N on pad.r.top toward -z within x -30..30, y -30..10\ncheck assembly_safety(block) >= 1", 0.45, 0.7),
    ] {
        let got = strength_of("assembly_safety", design);
        assert!((least..most).contains(&got), "{got} for {least} to {most}: {design}");
    }
}
