//! Assemblies: parts meant to touch (`seated`, `clearance`), screwed parts in `check moves`,
//! made parts modelled hovering (W0556), snap hooks (facts, W0586, `latched`, why a contact is
//! not a snap), a rigid plug turning a corner (W0558), and the connector library.

use panda_eval::{Model, evaluate, stdparts};
use panda_geom::Vec3;

fn codes(m: &Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}

fn msgs(m: &Model) -> Vec<String> {
    m.diags.iter().map(|d| format!("{} {}", d.code, d.message)).collect()
}

fn check<'a>(m: &'a Model, starts: &str) -> &'a panda_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(starts)).unwrap_or_else(|| panic!("no check {starts}"))
}

/// The number after `is ` in a check's detail.
fn value(c: &panda_eval::CheckReport) -> f64 {
    let i = c.detail.find(" is ").expect("a value") + 4;
    c.detail[i..].split_whitespace().next().unwrap().parse().unwrap()
}

// ------------------------------------------------------------------ 6.6 seated and clearance

/// A lid sitting on its box's rim with a skirt inside: `gap` is 0 (it touches) and says to use
/// `seated` and `clearance`; `seated` passes over the rim's area; `clearance` is the skirt's play.
const LID: &str = "part box material PETG {\n  body = box(60, 40, h: 20)\n  cavity = cut pocket(inset: 2, depth: 18) on body.top\n}\npart lid material PETG {\n  plate = box(60, 40, h: 2) at {x: 0, y: 0, z: Z}\n  skirt = add box(SX, SY, h: 3) on plate.bottom\n}\ncheck gap(lid, box) >= 0.2\ncheck seated(lid, box)\ncheck clearance(lid, box) >= 0.2\ncheck clearance(lid.skirt, box.cavity) >= 0.2\n";

fn lid(z: f64, play: f64) -> String {
    LID.replace("Z}", &format!("{z}}}")).replace("SX", &format!("{}", 56.0 - 2.0 * play)).replace("SY", &format!("{}", 36.0 - 2.0 * play))
}

#[test]
fn a_lid_on_its_rim_is_seated_with_clearance_round_its_skirt() {
    for play in [0.2, 0.35] {
        let m = evaluate(&lid(20.0, play));
        let g = check(&m, "gap(");
        assert_eq!(g.pass, Some(false));
        assert!(g.detail.contains("they touch") && g.detail.contains("seated(lid, box)") && g.detail.contains("clearance(lid, box)"), "{}", g.detail);
        let s = check(&m, "seated(");
        assert_eq!(s.pass, Some(true), "{}", s.detail);
        // The rim: 60 x 40 less the 56 x 36 cavity.
        let area: f64 = s.detail.split(" over ").nth(1).unwrap().split(" mm²").next().unwrap().parse().unwrap();
        assert!((area - (60.0 * 40.0 - 56.0 * 36.0)).abs() < 12.0, "{area}: {}", s.detail);
        for c in ["clearance(lid, box)", "clearance(lid.skirt"] {
            let c = check(&m, c);
            assert!((value(c) - play).abs() < 0.011, "{play}: {}", c.detail);
            assert_eq!(c.pass, Some(play >= 0.2 - 1e-9), "{}", c.detail);
        }
        assert!(check(&m, "clearance(lid, box)").detail.contains("left out where they touch"), "{}", check(&m, "clearance(lid, box)").detail);
    }
}

#[test]
fn a_lid_off_its_rim_or_into_it_is_not_seated() {
    // 0.5 mm up: not touching, says how far and which way.
    let m = evaluate(&lid(20.5, 0.2));
    let s = check(&m, "seated(");
    assert_eq!(s.pass, Some(false));
    assert!(s.detail.contains("does not touch") && s.detail.contains("0.5 mm above it") && s.detail.contains("down 0.5 mm"), "{}", s.detail);
    // Its skirt too wide: it runs into the walls.
    let m = evaluate(&lid(20.0, -0.3));
    let s = check(&m, "seated(");
    assert_eq!(s.pass, Some(false));
    assert!(s.detail.contains("runs") && s.detail.contains("into `box`"), "{}", s.detail);
    let c = check(&m, "clearance(lid, box)");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
}

/// Clearance of a pin in a bore is the radial play, exact on the curved faces.
#[test]
fn clearance_of_a_pin_in_a_bore_is_its_radial_play() {
    let src = "part base {\n  b = box(30, 30, h: 10)\n  bore = cut hole(d: 6.4, depth: 8) on b.top\n}\npart pin {\n  p = cylinder(d: 6, h: 12) at {x: 0, y: 0, z: 2}\n}\ncheck seated(pin, base)\ncheck clearance(pin, base) >= 0.1\n";
    let m = evaluate(src);
    let c = check(&m, "clearance(");
    assert!((value(c) - 0.2).abs() < 0.005, "{}", c.detail);
    assert_eq!(check(&m, "seated(").pass, Some(true), "{}", check(&m, "seated(").detail);
}

// ------------------------------------------------------------------ 6.7 screws in check moves

const TRAY: &str = "part desk fixed {\n  top = box(200, 100, h: 20) at {x: 0, y: 0, z: 100}\n}\npart tray material PLA {\n  plate = box(80, 60, h: 3) at {x: 0, y: 0, z: 97}\n  wall  = add box(80, 3, h: 30) on plate.bottom at {x: 0, y: -28.5}\n  HOLES\n}\ncheck moves(tray) <= 1\ncheck moves(tray, load: 2 kg) <= 1\n";

#[test]
fn screwed_parts_are_held_by_their_screws_in_check_moves() {
    // Screwed up under the desk: the build leaves it there, and `moves` agrees.
    let m = evaluate(&TRAY.replace("HOLES", "holes = cut hole(M3 clearance) on plate.bottom at corners(60, 40) through"));
    for c in &m.checks {
        assert_eq!(c.pass, Some(true), "{}", c.detail);
        assert!(c.detail.contains("stays put") && c.detail.contains("M3 through `tray.holes`"), "{}", c.detail);
    }
    assert!(!codes(&m).contains(&"W0541"), "{:?}", msgs(&m));
    // With no screws modelled, the same tray falls (and both say so).
    let m = evaluate(&TRAY.replace("HOLES", ""));
    assert!(m.checks.iter().all(|c| c.pass == Some(false)), "{:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
    assert!(codes(&m).contains(&"W0541"), "{:?}", msgs(&m));
}

/// A screw from a bracket into a part's tapped hole holds that part too (its shaft in the hole).
#[test]
fn a_part_a_screw_bites_into_is_held_by_it() {
    let src = "part bracket fixed {\n  b = box(30, 4, h: 30) at {x: 0, y: 2, z: 40}\n  holes = cut hole(M3 clearance) on b.side(-y) at {x: 0, z: 55} through\n}\npart hook material PLA {\n  h = box(20, 10, h: 10) at {x: 0, y: 9, z: 50}\n  tap = cut hole(M3 tap, depth: 8) on h.side(-y) at {x: 0, z: 55}\n}\ncheck moves(hook) <= 1\n";
    let m = evaluate(src);
    let c = check(&m, "moves(hook)");
    assert!(c.detail.contains("M3 through `bracket.holes`") && c.pass == Some(true), "{}", c.detail);
    // Without the screw it slides off.
    let m = evaluate(&src.replace("  holes = cut hole(M3 clearance) on b.side(-y) at {x: 0, z: 55} through\n", ""));
    assert_eq!(check(&m, "moves(hook)").pass, Some(false), "{}", check(&m, "moves(hook)").detail);
}

// ------------------------------------------------------------------ 6.8 made parts hovering

#[test]
fn a_made_part_modelled_above_where_it_rests_is_a_warning() {
    let m = evaluate(&lid(22.0, 0.2));
    let w = m.diags.iter().find(|d| d.code == "W0556").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    assert!(w.message.contains("`lid` is made, but modelled 2 mm above") && w.message.contains("`box"), "{}", w.message);
    assert!(w.fix.as_deref().is_some_and(|f| f.contains("move `lid` down 2 mm")), "{:?}", w.fix);
    // Resting on it: no warning. Far above (an exploded view): none either.
    for z in [20.0, 40.0] {
        let m = evaluate(&lid(z, 0.2));
        assert!(!codes(&m).contains(&"W0556"), "{z}: {:?}", msgs(&m));
    }
    // Held up there by a hinge: it stays.
    let hinged = format!("{}assembly {{\n  lid hinge -x at {{y: 20, z: 23}} range [0, 90]\n}}\n", lid(22.0, 0.2));
    assert!(!codes(&evaluate(&hinged)).contains(&"W0556"));
}

// ------------------------------------------------------------------ 6.9 snap hooks

/// The kit's snap lid, with the hooks in their windows.
const SNAP: &str = "param w = 40\nparam d = 30\nparam h = 20\nparam wall = 2\nparam c = 0.3\nlet hook = snap_hook(w: 8, overlap: 0.8, l: L, release: 50)\npart box material MAT {\n  body   = box(w, d, h)\n  cavity = cut pocket(inset: wall, depth: h - wall) on body.top\n  window = cut box(9, wall + 2, h: 3) at {x: 0, y: d / 2 - wall / 2, z: WZ} mirror y\n}\npart lid material MAT {\n  plate = box(w, d, h: 2) at {x: 0, y: 0, z: h}\n  hooks = add hook on plate.bottom at {x: 0, y: d / 2 - wall - c} toward +y mirror y\n}\ncheck latched(lid.hooks, box)\n";

fn snap(l: f64, wz: f64, mat: &str) -> String {
    SNAP.replace("l: L", &format!("l: {l}")).replace("WZ", &format!("{wz}")).replace("MAT", mat)
}

#[test]
fn a_snap_hook_says_where_it_is_and_how_hard_it_is_to_put_on() {
    let m = evaluate(&snap(14.0, 4.0, "PETG"));
    assert!(!codes(&m).contains(&"W0586"), "{:?}", msgs(&m));
    let n = m.notes.iter().find(|n| n.starts_with("snap hooks:")).expect("a snap hooks note");
    // Each copy's root and holding face: the arm's front at y = ±12.7, the face 14 below the lid.
    assert!(n.contains("[1] root at (0, 11.9, 20), holding face from (0, 12.7, 6.7) to (0, 13.5, 6)"), "{n}");
    assert!(n.contains("[2] root at (0, -11.9, 20), holding face from (0, -12.7, 6.7) to (0, -13.5, 6)"), "{n}");
    // Bayer: ε = 1.5 t y / l² = 1.5 * 1.6 * 0.8 / 196.
    let strain: f64 = 1.5 * 1.6 * 0.8 / 196.0 * 100.0;
    assert!(n.contains(&format!("{}% strain at the root", (strain * 100.0).round() / 100.0)), "{n}");
    // P = (b t² / 6) E ε / l with PETG across the layers (panda-sim's modulus), then the push.
    let pf = panda_sim::material::lookup("PETG").unwrap().printed(Vec3::Z);
    let p = 8.0 * 1.6 * 1.6 / 6.0 * pf.modulus_along(Vec3::Z) * strain / 100.0 / 14.0;
    assert!(n.contains(&format!("{} N to bend it clear", (p * 10.0).round() / 10.0)), "{n}");
    assert!(n.contains("across the layers") && n.contains("N to pull off"), "{n}");
    assert!(m.checks[0].pass == Some(true), "{}", m.checks[0].detail);
}

#[test]
fn a_snap_hook_that_cracks_going_on_is_a_warning_with_a_fix_that_holds() {
    // A 10 mm PLA arm across the layers strains 1.9%: PLA takes 0.75% that way.
    let m = evaluate(&snap(10.0, 8.0, "PLA"));
    let w = m.diags.iter().find(|d| d.code == "W0586").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    let fix = w.fix.clone().unwrap();
    assert!(fix.contains("`l: ") && fix.contains("print:"), "{fix}");
    // The length it gives builds without the warning.
    let l: f64 = fix.split("`l: ").nth(1).unwrap().split('`').next().unwrap().parse().unwrap();
    let m = evaluate(&snap(l, 8.0 + 10.0 - l, "PLA"));
    assert!(!codes(&m).contains(&"W0586"), "{l}: {:?}", msgs(&m));
}

#[test]
fn latched_needs_the_catch_behind_the_ledge() {
    // The window too high: the hook's catch is inside the wall, not behind it.
    let m = evaluate(&snap(14.0, 7.0, "PETG"));
    assert_eq!(m.checks[0].pass, Some(false));
    assert!(m.checks[0].detail.contains("sinks") && m.checks[0].detail.contains("into `box`"), "{}", m.checks[0].detail);
    // The window reaching far above the catch: nothing within 1 mm toward the root.
    let m = evaluate(&snap(14.0, 4.0, "PETG").replace("h: 3) at", "h: 6) at"));
    assert_eq!(m.checks[0].pass, Some(false), "{}", m.checks[0].detail);
    assert!(m.checks[0].detail.contains("not engaged") || m.checks[0].detail.contains("in the air"), "{}", m.checks[0].detail);
    // Not a hook: says how to write it.
    let m = evaluate(&format!("{}check latched(lid.plate, box)\n", snap(14.0, 4.0, "PETG")));
    assert!(m.checks[1].pass.is_none() && m.checks[1].detail.contains("not a snap hook"), "{}", m.checks[1].detail);
}

#[test]
fn a_collision_says_why_it_is_not_a_snap() {
    // A door that runs into a post over the rest of its swing: in contact at the end of its range.
    let src = "part frame {\n  f = box(120, 20, h: 4)\n  post = add box(4, 4, h: 30) on f.top at {x: -45, y: 5}\n}\npart door {\n  d = box(4, 40, h: 20) at {x: -20, y: 25, z: 6}\n}\nassembly {\n  door hinge +z at {x: -20, y: 5} range [0, 90]\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0570").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    assert!(w.message.contains("not a snap: they are still in contact at the end of its range (90"), "{}", w.message);
}

// ------------------------------------------------------------------ 6.10 a rigid plug turning

/// A phone's port with a pocket for the plug and an L-shaped tunnel `w` across out of the side.
fn tunnel(w: f64) -> String {
    format!(
        "part stand material PLA {{\n  body = box(100, 60, h: 55)\n  slot = cut box(80, 12, depth: 15) on body.top\n  plug = cut box(16, 12, depth: 32) on slot.floor\n  run1 = cut box(x: 34, y: {w}, z: {w}) at {{x: 17, y: 0, z: 6}}\n  run2 = cut box(x: {w}, y: 32, z: {w}) at {{x: 34, y: 16, z: 6}}\n}}\npart phone reference {{\n  ph  = box(76, 9, h: 150) on stand.slot.floor\n  usb = cut port(9, 3.2) on ph.bottom\n}}\ncheck width(stand.run1) >= 1\ncheck width(stand.run2) >= 1\n"
    )
}

#[test]
fn a_rigid_plug_must_turn_the_corners_of_a_closed_passage() {
    // 8 mm: not even a plug's cross-section passes (W0554, as before).
    let m = evaluate(&tunnel(8.0));
    assert!(codes(&m).contains(&"W0554") && !codes(&m).contains(&"W0558"), "{:?}", msgs(&m));
    // 14 mm: a plug-sized ball passes, a 25 mm plug cannot turn the corner.
    let m = evaluate(&tunnel(14.0));
    let w = m.diags.iter().find(|d| d.code == "W0558").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    assert!(w.message.contains("25 mm long cannot turn its corner near"), "{}", w.message);
    assert!(!codes(&m).contains(&"W0554"), "{:?}", msgs(&m));
    // Closed form: a thin rod turns a square corner between legs w' wide when it is at most
    // 2√2 w' long. The plug's centre has w' = w − 9 (its 9 mm cross-section), so a 25 mm plug
    // needs w ≥ 9 + 25 / 2√2 = 17.8; the search on its 1 mm lattice and 26 directions finds
    // the corner within 2.5 mm of that.
    let lim = 9.0 + 25.0 / (2.0 * 2f64.sqrt());
    assert!(codes(&evaluate(&tunnel(lim - 1.0))).contains(&"W0558"));
    for w in [lim + 2.5, 26.0] {
        let m = evaluate(&tunnel(w));
        assert!(!codes(&m).contains(&"W0558") && !codes(&m).contains(&"W0554"), "{w}: {:?}", msgs(&m));
    }
}

// ------------------------------------------------------------------ 6.11 connector library

fn part(call: &str) -> Model {
    let src = format!("part x reference {{\n  body = std.{call}\n}}\n");
    let m = evaluate(&src);
    assert!(m.diags.is_empty(), "std.{call}: {:?}", msgs(&m));
    m
}

fn ext(m: &Model, feat: &str) -> (Vec3, Vec3) {
    m.parts[0].features.iter().find(|f| f.name == feat).unwrap_or_else(|| panic!("no {feat}")).extent.unwrap()
}

fn size(m: &Model, feat: &str) -> Vec3 {
    let (a, b) = ext(m, feat);
    b - a
}

#[track_caller]
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}

#[test]
fn connectors_have_their_drawings_sizes() {
    for n in ["usb_c_receptacle", "micro_usb_receptacle", "barrel_jack", "jst_xh_header", "jst_ph_header", "pin_header_254", "stepper_28byj48", "pcb"] {
        assert!(stdparts::part_names().iter().any(|p| p == n), "{n}");
    }
    // GCT USB4105: 8.94 x 7.35 x 3.31, opening 8.34 x 2.56 centred 1.73 up, a port.
    let m = part("usb_c_receptacle()");
    let s = size(&m, "body");
    (close(s.x, 8.94), close(s.y, 7.35), close(s.z, 3.31));
    let (a, b) = ext(&m, "socket");
    (close(b.x - a.x, 8.34), close((a.z + b.z) / 2.0, 1.73), close(b.z - a.z, 2.56));
    assert!(m.parts[0].features.iter().any(|f| f.name == "socket" && f.summary.starts_with("port ")));
    // GCT USB3076.
    let m = part("micro_usb_receptacle()");
    let s = size(&m, "body");
    (close(s.x, 7.4), close(s.y, 5.55), close(s.z, 2.35));
    let (a, b) = ext(&m, "socket");
    (close(b.x - a.x, 6.9), close(b.z - a.z, 1.85));
    // CUI PJ-102AH: 9 x 14.4 x 11, opening 6.5 centred 6.5 up.
    let m = part("barrel_jack()");
    let s = size(&m, "body");
    (close(s.x, 9.0), close(s.y, 14.4), close(s.z, 11.0));
    let (a, b) = ext(&m, "socket");
    (close(b.x - a.x, 6.5), close((a.z + b.z) / 2.0, 6.5));
    // JST XH and PH: body length A + 4.9 and A + 3.9 with A the pin span; heights 7 and 6.
    for n in [2.0, 5.0] {
        let m = part(&format!("jst_xh_header(n: {n})"));
        let s = size(&m, "body");
        (close(s.x, 2.5 * (n - 1.0) + 4.9), close(s.y, 5.75), close(s.z, 7.0));
        close(size(&m, "pins").x, 2.5 * (n - 1.0) + 0.64);
        let m = part(&format!("jst_ph_header(n: {n})"));
        let s = size(&m, "body");
        (close(s.x, 2.0 * (n - 1.0) + 3.9), close(s.y, 4.5), close(s.z, 6.0));
    }
    // Würth WR-PHD: 2.54 insulator, posts 6 above it, 2.54 pitch.
    let m = part("pin_header_254(n: 4)");
    let s = size(&m, "body");
    (close(s.x, 4.0 * 2.54), close(s.z, 2.54));
    close(size(&m, "pins").x, 3.0 * 2.54 + 0.64);
    close(ext(&m, "pins").1.z, 2.54 + 6.0);
    // Boards: 1.6 by default.
    close(size(&part("pcb(w: 40, d: 20)"), "body").z, 1.6);
    close(size(&part("pcb(w: 40, d: 20, t: 0.8)"), "body").z, 0.8);
}

#[test]
fn stepper_28byj48_has_its_drawings_sizes() {
    // Fulling 28BYJ48: dia 28 x 19; holes 4.2 on 35; shaft 5 dia, 10 out, 8 off centre.
    let m = part("stepper_28byj48()");
    let s = size(&m, "body");
    (close(s.x, 28.0), close(s.z, 19.0));
    let (a, b) = ext(&m, "holes");
    close(b.x - a.x - 4.2, 35.0);
    let (a, b) = ext(&m, "shaft");
    (close(b.x - a.x, 5.0), close(a.z, -10.0), close((a.y + b.y) / 2.0, 8.0));
    // Flats 3 apart over the last 6 mm.
    let (fa, _) = ext(&m, "flat_a");
    let (_, fb) = ext(&m, "flat_b");
    close(fa.y - fb.y, 3.0);
    let (a, b) = ext(&m, "tabs");
    (close(b.x - a.x, 42.0), close(b.y - a.y, 7.0));
    close(ext(&m, "cover").0.y, -17.5);
}
