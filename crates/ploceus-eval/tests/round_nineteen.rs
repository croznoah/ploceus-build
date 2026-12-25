//! Faults met in round 19 of the agent runs.
use ploceus_eval::{Model, evaluate};

fn said<'a>(m: &'a Model, code: &str) -> Vec<&'a str> {
    m.diags.iter().filter(|d| d.code == code).map(|d| d.message.as_str()).collect()
}

fn note<'a>(m: &'a Model, code: &str) -> Vec<&'a str> {
    m.notes.iter().filter(|n| n.code == code).map(|n| n.text.as_str()).collect()
}

fn figure(detail: &str, before: &str) -> f64 {
    let at = detail.find(before).unwrap_or_else(|| panic!("no `{before}` in {detail}")) + before.len();
    detail[at..].trim_start().split(|c: char| !(c.is_ascii_digit() || c == '.')).next().unwrap().parse().unwrap_or_else(|_| panic!("{detail}"))
}

/// A plate held hot that fell between the cells of the solve held none of them: everything came
/// out at the room's temperature, and every limit passed. Half a millimetre up or down did it.
#[test]
fn a_plate_held_hot_is_hot_wherever_the_grid_falls() {
    let near = |z: f64| {
        let m = evaluate(&format!("design t\npart bed reference material al6061 {{ plate = box(235, 235, h: 3) at {{x: 0, y: 0, z: {z}}} }}\npart rod reference material aisi1045 {{ bar = cylinder(d: 8, h: 350) at {{x: 85, y: -175, z: 9}} along +y }}\npart carrier material al5052 made: cut {{ plate = box(214, 180, h: 5) at {{x: 0, y: 0, z: 16.5}} }}\nambient 40 degC\nheat 110 degC on bed.plate.bottom\ncheck temperature(carrier) <= 41 degC\n"));
        assert_eq!(m.checks[0].pass, Some(false), "bed at {z}: {}", m.checks[0].detail);
        figure(&m.checks[0].detail, "temperature is ")
    };
    let at = [39.5, 40.0, 40.5].map(near);
    assert!(at.iter().all(|t| (t - at[0]).abs() < 0.6), "{at:?}");
}

/// Plywood drawn at a slant was taken as weak across, as if it were wood end on.
#[test]
fn a_board_drawn_at_a_slant_is_as_stiff_as_one_drawn_level() {
    let sag = |body: &str, window: &str, way: &str| {
        let m = evaluate(&format!("design t\npart board material plywood made: cut {{\n  b = polygon({body}, h: 60) along +x\n  w = cut box(36, 40, h: 40) at {window} along {way}\n}}\nfixed board.b.side(4)\nload 20 N on board.b.side(2) toward {way}\ncheck deflection(board, fine: true) <= 50 mm\n"));
        assert!(m.checks[0].pass.is_some(), "{} {:?}", m.checks[0].detail, m.diags);
        figure(&m.checks[0].detail, "fine: true) is ")
    };
    let level = sag("[[-60, -5], [60, -5], [60, 5], [-60, 5]]", "{x: 12, y: 0, z: -20}", "{y: 0, z: 1}");
    let slant = sag("[[-49.4615, -34.3301], [54.4615, 25.6699], [49.4615, 34.3301], [-54.4615, -25.6699]]", "{x: 12, y: 10, z: -17.3205}", "{y: -0.5, z: 0.866025}");
    assert!((level - slant).abs() < 0.08 * level, "{level} level, {slant} at a slant");
}

/// Hooks were taken as stiff: a lid that snaps on could not be put on.
#[test]
fn a_lid_on_snap_hooks_goes_on() {
    let m = evaluate("design t\npart tray material PETG {\n  base = rounded_box(60, 40, h: 20, r: 3)\n  cavity = cut pocket(inset: 2, depth: 18, r: 1) on base.top\n  windows = cut box(x: 60, y: 9, z: 4.6) at {x: 0, y: 0, z: 7.8}\n}\npart lid material PETG {\n  plate = rounded_box(60, 40, h: 2, r: 3) at {x: 0, y: 0, z: 20}\n  right = add snap_hook(w: 8, overlap: 0.8) on plate.bottom at {x: 27.7, y: 0} toward +x\n  left = add snap_hook(w: 8, overlap: 0.8) on plate.bottom at {x: -27.7, y: 0} toward -x\n}\ncheck assembly_order()\n");
    assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{:?}", m.diags);
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    assert!(m.checks[0].detail.contains("snapping on past") && m.checks[0].detail.contains("`lid.right`"), "{}", m.checks[0].detail);
}

/// A drilled hole that others open into was out of every cutter's reach.
#[test]
fn a_drill_goes_down_a_bore_others_cross() {
    let m = evaluate("design t\npart block material al6082 made: machined {\n  b = box(x: 100, y: 22, z: 22) at {x: 0, y: 0, z: 0}\n  gallery = cut hole(d: 9, depth: 90) on b.side(-x)\n  inlet = cut hole(d: 12, depth: 15) on b.side(-x)\n  outlets = cut hole(d: 8.8, depth: 11) on b.top at row(3, 25)\n}\npart post material PLA fixed { b = box(5, 5, h: 5) at {x: 200, y: 0, z: 0} }\ncheck makeable(block)\ncheck makeable(post)\n");
    assert!(said(&m, "W0762").is_empty(), "{:?}", m.diags);
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    assert!(!m.checks[1].detail.contains("did not build"), "{}", m.checks[1].detail);
}

/// Screws through a low ear were drawn level with the taller rail beside it.
#[test]
fn a_screw_sits_on_what_is_round_its_hole() {
    let m = evaluate("design t\npart block material al6082 {\n  rail = box(x: 60, y: 16, z: 24) at {x: 0, y: 0, z: 0}\n  ear = add box(x: 14, y: 22, z: 8) at {x: 0, y: 12, z: 0}\n  hole = cut hole(M6 clearance) at {x: 0, y: 15.5, z: 8} along -z through\n}\npart plate reference { b = box(150, 70, h: 8) at {x: 0, y: 0, z: -8}\n  tap = cut hole(M6 tap) at {x: 0, y: 15.5, z: 0} along -z through }\nhardware M6x14 socket x1 at block.hole\n");
    assert!((m.hardware[0].placed[0].1.origin.z - 8.0).abs() < 0.02, "{:?}", m.hardware[0].placed);
}

/// The bolt's own line puts a nut behind the gap.
#[test]
fn a_nut_on_the_line_holds_across_a_gap() {
    let of = |nut: &str| {
        let m = evaluate(&format!("design t\npart lever material PETG {{ b = box(20, 20, h: 6) at {{x: 0, y: 0, z: 6}}\n  head = cut hole(M6 clearance) on b.top through }}\npart frame material PETG {{ b = box(40, 40, h: 6)\n  pivot = cut hole(M6 clearance) on b.top through }}\npart wheel material PETG {{ b = box(40, 40, h: 6) at {{x: 0, y: 0, z: -18}} }}\nhardware M6x25 button head screw x1 at lever.head {nut}\n"));
        said(&m, "W0521").iter().any(|t| t.contains("frame.pivot"))
    };
    assert!(!of("nut: lock") && of(""));
}

/// A channel right across a disc has a wall down both sides: its roof is a bridge.
#[test]
fn a_channel_through_a_disc_is_bridged() {
    let m = evaluate("design t\npart bob material PLA print: -y {\n  body = cylinder(d: 50, h: 18) at {x: 0, y: 0, z: 0} along +y\n  channel = cut box(x: 8.6, y: 6, z: 80) at {x: 0, y: 6, z: -40}\n}\n");
    assert!(said(&m, "W0751").is_empty(), "{:?}", m.diags);
    assert!(note(&m, "N0604").iter().any(|t| t.contains("bridges `channel.side(+y)` 8.6 mm")), "{:?}", m.notes);
    // One side open: it is a ledge.
    let m = evaluate("design t\npart bob material PLA print: -y {\n  body = cylinder(d: 50, h: 18) at {x: 0, y: 0, z: 0} along +y\n  channel = cut box(x: 30, y: 6, z: 80) at {x: 19, y: 6, z: -40}\n}\n");
    assert_eq!(said(&m, "W0751").len(), 1, "{:?}", m.notes);
}

/// Bought wheels are reference parts, and it stands on them all the same.
#[test]
fn bought_wheels_reach_the_floor() {
    let m = evaluate("design t\npart frame material PETG {\n  b = box(x: 100, y: 60, z: 10) at {x: 0, y: 0, z: 60}\n  lugs = add box(x: 12, y: 8, z: 30) at [{x: 0, y: -26, z: 35}, {x: 0, y: 26, z: 35}]\n  axle = add cylinder(d: 8, h: 100) at {x: 0, y: -50, z: 42} along +y\n}\nfor i in 1..2 { part wheel[i] reference { b = tube(od: 84, id: 8.4, h: 10) at {x: 0, y: if i == 1 then -45 else 35, z: 42} along +y } }\nassembly { for i in 1..2 { wheel[i] hinge +y at {x: 0, z: 42} continuous } }\n");
    let t = note(&m, "N0306");
    assert!(t.iter().any(|t| t.contains("z = 0")) && !t.iter().any(|t| t.contains("slides")), "{t:?} {:?}", m.diags);
}

/// A load line with a wrong name left "nothing loads it, add a load".
#[test]
fn a_load_that_was_not_read_is_what_is_wrong() {
    let m = evaluate("design t\npart arm material PETG { b = box(x: 80, y: 20, z: 6) }\nfixed arm.b.side(-x)\nload 20 N on arm.b.sidee toward -z\ncheck safety_factor(arm) >= 2\n");
    assert!(m.checks[0].detail.contains("could not be read") && !m.checks[0].detail.contains("add what pushes"), "{}", m.checks[0].detail);
}

/// "read as" is what a reader does with a number too.
#[test]
fn a_comment_on_how_a_number_is_read_asks_for_no_look() {
    let look = |t: &str| !said(&evaluate(&format!("design t\n// {t}\npart a material PLA {{ b = box(20, 20, h: 5) }}\n")), "W0599").is_empty();
    assert!(!look("requirements: the slant would be read as across the plies"));
}

/// A rivet too long for its sheets does not draw up; the right one is named.
#[test]
fn a_rivet_takes_what_it_goes_through() {
    let of = |size: &str| evaluate(&format!("design t\npart a material dx51d made: cut {{ b = box(40, 40, h: 1.5)\n  h = cut hole(d: 3.2) on b.top through }}\npart b material dx51d made: cut {{ b = box(40, 40, h: 1.5) at {{x: 0, y: 0, z: 1.5}}\n  h = cut hole(d: 3.2) on b.top through }}\nhardware {size} blind rivet x1 at b.h\n"));
    let long = of("3x8");
    assert!(said(&long, "W0588").iter().any(|t| t.contains("goes through 3 mm (`b` and `a`)")), "{:?}", long.diags);
    assert!(long.diags.iter().any(|d| d.fix.as_deref().is_some_and(|f| f.contains("3x6"))));
    let right = of("3x6");
    assert!(said(&right, "W0588").is_empty() && note(&right, "N0201").iter().any(|t| t.contains("holds `b` and `a` together, 3 mm")), "{:?}", right.notes);
}
