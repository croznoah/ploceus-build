//! Parts hung on a wall stay on, or say why not: a bin on a wall plate is let go even where it
//! reaches lower than the plate (W0541), with the `load` lines on it, and sloped snap hooks hold
//! it only up to their pull-off force; a loaded part nothing reports on is said (W0740);
//! `latched` takes one copy or a list of parts, and says when the hook did not build; the
//! digest names its problems in its first lines and ends with the counts and the first fix.

use ploceus_eval::{DigestOpts, Model, digest, digest_with, evaluate};

fn msgs(m: &Model) -> Vec<String> {
    m.diags.iter().map(|d| format!("{} {}", d.code, d.message)).collect()
}

fn warning<'a>(m: &'a Model, code: &str) -> Option<&'a ploceus_lang::Diag> {
    m.diags.iter().find(|d| d.code == code)
}

/// A wall plate held on its back face, a bin on two short straight pegs in loose holes; the
/// bin's bottom (z -5) is below the plate's (z 0), as a bin's dovetail or foot can be. Before,
/// the bin "stood" on its own bottom, so it was never let go and nothing was said.
const LOW_BIN: &str = r#"
part wall material PETG {
  b = box(x: 80, y: 5, z: 80) at {x: 0, y: 2.5, z: 0}
  pegs = add cylinder(d: 8, h: 3.3) at [{x: -15, y: 0, z: 50}, {x: 15, y: 0, z: 50}] along -y
}
part bin material PETG {
  s = box(x: 60, y: 60, z: 60) at {x: 0, y: -30.3, z: -5}
  cav = cut box(x: 56, y: 58, z: 56) at {x: 0, y: -33.3, z: -3}
  holes = cut hole(d: 8.5) at [{x: -15, y: -0.3, z: 50}, {x: 15, y: -0.3, z: 50}] along -y through
}
"#;

#[test]
fn a_bin_reaching_below_its_wall_plate_is_let_go() {
    // Held by a `fixed` face that faces the wall.
    let m = evaluate(&format!("{LOW_BIN}fixed wall.b.side(+y)\n"));
    let w = warning(&m, "W0541").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    assert!(w.message.contains("`bin` comes loose from `wall`"), "{}", w.message);
    // Held by level screws into nothing (a wall), no `fixed` line.
    let screwed = LOW_BIN.replace("along -y\n}\npart bin", "along -y\n  screws = cut hole(M4 countersunk) at [{x: -30, y: 0, z: 10}, {x: 30, y: 0, z: 10}] along +y through\n}\npart bin");
    let m = evaluate(&screwed);
    assert!(warning(&m, "W0541").is_some(), "{:?}", msgs(&m));
    // On a wall plate standing on the floor beside it, with nothing holding the plate to a
    // wall, a part standing on its own bottom is not let go.
    let m = evaluate(LOW_BIN);
    assert!(warning(&m, "W0541").is_none(), "{:?}", msgs(&m));
}

/// The same wall with a 45 degree snap hook out of its face, caught on a block inside the bin,
/// the bin on its pegs (its bottom above the wall's).
const HOOKED: &str = r#"
part wall material PETG {
  b = box(x: 80, y: 5, z: 80) at {x: 0, y: 2.5, z: 0}
  pegs = add cylinder(d: 8, h: 3.3) at [{x: -15, y: 0, z: 50}, {x: 15, y: 0, z: 50}] along -y
  hooks = add snap_hook(w: 10, t: 1.2, overlap: 0.8, l: 14, release: 45) on b.side(-y) at {x: 0, z: 15} toward +z
}
part bin material PETG {
  s = box(x: 60, y: 60, z: 60) at {x: 0, y: -30.3, z: 5}
  cav = cut box(x: 56, y: 58, z: 56) at {x: 0, y: -33.3, z: 7}
  holes = cut hole(d: 8.5) at [{x: -15, y: -0.3, z: 50}, {x: 15, y: -0.3, z: 50}] along -y through
  win = cut box(x: 11, y: 5, z: 1.5) at {x: 0, y: -2.3, z: 13.6}
  catch = add box(x: 20, y: 10.9, z: 6) at {x: 0, y: -7.75, z: 15.1}
}
fixed wall.b.side(+y)
check latched(wall.hooks, bin)
"#;

#[test]
fn sloped_snap_hooks_hold_a_hung_part_only_up_to_their_pull_off_force() {
    // Its own weight: the hook holds it, and the part line says by how much.
    let m = evaluate(HOOKED);
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    assert!(warning(&m, "W0541").is_none(), "{:?}", msgs(&m));
    let d = digest(&m, HOOKED, "h.weave");
    assert!(d.contains("held by its snap hooks `wall.hooks`"), "{d}");
    // Half a kilo in it: the bin turns about the wall's foot and pulls the hook off; the
    // warning gives the hook's force against what it takes, and the load it does hold.
    let loaded = format!("{HOOKED}load 0.5 kg on bin.s.bottom\n");
    let m = evaluate(&loaded);
    let w = warning(&m, "W0541").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    assert!(w.message.contains("the loads of case `main` (4.9 N down on `bin.s.bottom`)"), "{}", w.message);
    assert!(w.message.contains("snap hooks `wall.hooks` (45 deg holding faces) pull off at") && w.message.contains("the load it holds there is about"), "{}", w.message);
    assert!(w.fix.as_deref().is_some_and(|f| f.contains("`release: 90`")), "{:?}", w.fix);
    // Its strength is not solved (nothing `fixed` on it), and that is said.
    assert!(m.notes.iter().any(|n| n.code == "N0641" && n.text.contains("`bin` case main")), "{:?}", m.notes);
    assert!(warning(&m, "W0740").is_none(), "{:?}", msgs(&m));
    // A square holding face holds until the hook is pushed back: it stays on.
    let m = evaluate(&loaded.replace("release: 45", "release: 90"));
    assert!(warning(&m, "W0541").is_none(), "{:?}", msgs(&m));
    let d = digest(&m, &loaded, "h.weave");
    assert!(d.contains("stays on `wall` as modelled and under the loads of case `main`"), "{d}");
}

#[test]
fn a_load_on_a_part_nothing_holds_or_lets_go_is_said() {
    // `bar` touches nothing and has no `fixed`: before, its load was taken without a word.
    let src = "part base material PETG {\n  b = box(40, 40, h: 5)\n}\npart bar material PETG {\n  b = box(40, 10, h: 5) at {x: 0, y: 0, z: 30}\n}\nfixed base.b.bottom\nload 1 kg on bar.b.top\n";
    let m = evaluate(src);
    let w = warning(&m, "W0740").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    assert!(w.message.contains("`bar` is loaded in case `main` (9.81 N)"), "{}", w.message);
    assert!(w.fix.as_deref().is_some_and(|f| f.contains("`fixed bar.<feature>.<face>`")), "{:?}", w.fix);
    // With a `fixed` of its own, it is solved as before.
    let m = evaluate(&format!("{src}fixed bar.b.bottom\n"));
    assert!(warning(&m, "W0740").is_none(), "{:?}", msgs(&m));
}

/// A door with two hooks (`mirror x`): only the +x one has a ledge in `case`, the -x one has
/// its ledge in a separate `clip`.
fn door(clip: bool) -> String {
    let clip = if clip { "part clip material PETG {\n  ledge = add box(x: 2, y: 20, z: 2) at {x: -27, y: 0, z: 12}\n}\n" } else { "" };
    format!("part case material PETG {{\n  body = box(60, 40, h: 25)\n  cavity = cut pocket(inset: 2, depth: 23) on body.top\n  ledge = add box(x: 2, y: 20, z: 2) at {{x: 27, y: 0, z: 12}}\n}}\n{clip}part door material PETG {{\n  plate = box(60, 40, h: 2) at {{x: 0, y: 0, z: 25}}\n  hooks = add snap_hook(w: 10, overlap: 0.8, l: 13, release: 90) on plate.bottom at {{x: 25.7, y: 0}} toward +x mirror x\n}}\n")
}

#[test]
fn latched_takes_one_copy_or_a_list_of_parts() {
    let src = format!("{}check latched(door.hooks, case)\ncheck latched(door.hooks[1], case)\ncheck latched(door.hooks[2], case)\n", door(false));
    let m = evaluate(&src);
    // The whole feature fails on the copy with nothing to hold, and says how to name one.
    assert_eq!(m.checks[0].pass, Some(false), "{}", m.checks[0].detail);
    assert!(m.checks[0].detail.contains("`latched(door.hooks[1], case)`"), "{}", m.checks[0].detail);
    assert_eq!(m.checks[1].pass, Some(true), "{}", m.checks[1].detail);
    assert!(m.checks[1].detail.starts_with("`door.hooks[1]` latched on `case`"), "{}", m.checks[1].detail);
    assert_eq!(m.checks[2].pass, Some(false), "{}", m.checks[2].detail);
    // Each copy on one of a list of parts.
    let src = format!("{}check latched(door.hooks, [case, clip])\n", door(true));
    let m = evaluate(&src);
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    assert!(m.checks[0].detail.contains("[1] on `case`, [2] on `clip`"), "{}", m.checks[0].detail);
}

#[test]
fn latched_on_a_hook_that_failed_says_so() {
    let src = "part base material PLA {\n  b = box(x: 40, y: 40, z: 4)\n  hooks = add snap_hook(w: 8, overlap: 1.0, l: 10, release: 50) on b.top at [{x: -10, y: 0}, {x: 10, y: 0}] toward +x\n}\npart cap material PLA { c = box(x: 30, y: 10, z: 3) at {x: 0, y: 0, z: 20} }\ncheck latched(base.hooks, cap)\n";
    let m = evaluate(src);
    assert!(m.diags.iter().any(|d| d.code == "E0577"), "{:?}", msgs(&m));
    assert_eq!(m.checks[0].pass, None);
    assert!(m.checks[0].detail.contains("`base.hooks` failed to build (E0577 under problems)") && !m.checks[0].detail.contains("not a snap hook"), "{}", m.checks[0].detail);
}

#[test]
fn the_digest_names_its_problems_first_and_ends_with_the_first_fix() {
    let src = "part base material PLA {\n  b = box(x: 40, y: 40, z: 4)\n  c = cut hole(d: 3) on b.tp at {x: 0, y: 12}\n}\n";
    let m = evaluate(src);
    let d = digest(&m, src, "e.weave");
    let lines: Vec<&str> = d.lines().collect();
    // `head` shows which problems there are.
    assert!(lines[..4].iter().any(|l| l.starts_with("problems: E0514 base.c")), "{d}");
    // `tail -1` shows the counts and what to do first.
    let last = lines.last().unwrap();
    assert!(last.starts_with("end: 1 error, 0 warnings; first error[E0514] base.c; idea: did you mean `b.top`"), "{last}");
    // Summarised, the end line is still last.
    let short = digest_with(&m, src, "e.weave", &DigestOpts { budget: 300, detail: vec![] });
    assert_eq!(short.lines().last(), Some(*last), "{short}");
    // A clean build ends with its counts.
    let m = evaluate("part p material PLA {\n  b = box(10, 10, h: 5)\n}\ncheck height(p) >= 5\n");
    let d = digest(&m, "", "p.weave");
    assert_eq!(d.lines().last(), Some("end: 0 errors, 0 warnings; 1 check pass"), "{d}");
    assert!(!d.contains("\nproblems:"), "{d}");
}

/// A plate on the wall (`fixed` on its back) reaching down to 10 mm, a tray on the desk below
/// touching its front. The tray stands on its own bottom, the lowest in the design: it is taken
/// as on the table (said on its part line), not let go off the plate; the `fixed` plate is
/// never let go.
#[test]
fn a_tray_on_the_desk_beside_a_wall_plate_stands_and_a_fixed_part_is_not_let_go() {
    let src = "part plate material PETG {\n  b = box(x: 80, y: 5, z: 80) at {x: 0, y: 2.5, z: 10}\n}\npart tray material PETG {\n  s = box(x: 60, y: 40, z: 20) at {x: 0, y: -20, z: 0}\n  cav = cut pocket(inset: 2, depth: 18) on s.top\n}\nfixed plate.b.side(+y)\n";
    let m = evaluate(src);
    assert!(warning(&m, "W0541").is_none(), "{:?}", msgs(&m));
    let d = digest(&m, src, "t.weave");
    assert!(d.contains("taken as standing on a table at z 0") && d.contains("drops straight off `plate`"), "{d}");
}

/// A loaded arm screwed to a fixed base: the screws hold it, but its strength is not solved,
/// and the warning says so (not that nothing holds it).
#[test]
fn a_load_on_a_part_screwed_to_another_says_the_screws_hold_it() {
    let src = "part base material PETG {\n  b = box(x: 80, y: 40, z: 6)\n  taps = cut hole(M3 tap printed, depth: 5) on b.top at [{x: -20, y: 0}, {x: 20, y: 0}]\n}\npart arm material PETG {\n  foot = box(x: 60, y: 20, z: 5) at {x: 0, y: 0, z: 6}\n  up = add box(x: 60, y: 5, z: 40) at {x: 0, y: 7.5, z: 11}\n  screws = cut hole(M3 clearance) on foot.top at [{x: -20, y: 0}, {x: 20, y: 0}] through\n}\nhardware M3x10 socket x2 at arm.screws \"arm to base\"\nfixed base.b.bottom\nload 20 N at arm.up.top toward -y\n";
    let m = evaluate(src);
    let w = warning(&m, "W0740").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    assert!(w.message.contains("and screwed to `base`") && !w.message.contains("nothing holds it"), "{}", w.message);
    assert!(w.fix.as_deref().is_some_and(|f| f.contains("on the face screwed to `base`")), "{:?}", w.fix);
}

/// With no `load` written, a part held by sloped hooks says how much more filling them pulls
/// them off: a bin's contents are the load it was made for.
#[test]
fn a_part_held_by_sloped_hooks_says_what_more_pulls_them_off() {
    let m = evaluate(HOOKED);
    let d = digest(&m, HOOKED, "h.weave");
    let line = d.lines().find(|l| l.starts_with("part bin")).unwrap();
    assert!(line.contains("more in it, at its centre of mass, pulls them off"), "{line}");
}
