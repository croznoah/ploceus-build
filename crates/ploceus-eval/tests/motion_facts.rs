//! What every build says by itself about parts let go as modelled (dropped reference parts,
//! held parts with what rests on them), and about added shapes joined only by a sliver.

use ploceus_eval::{Model, digest, evaluate};

fn build(src: &str) -> (Model, String) {
    let m = evaluate(src);
    assert!(m.errors() == 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let d = digest(&m, src, "t.weave");
    (m, d)
}
fn warnings<'a>(m: &'a Model, code: &str) -> Vec<&'a str> {
    m.diags.iter().filter(|d| d.code == code).map(|d| d.message.as_str()).collect()
}
fn part_line<'a>(d: &'a str, part: &str) -> &'a str {
    d.lines().find(|l| l.starts_with(&format!("part {part} "))).unwrap_or_else(|| panic!("no part line for {part} in {d}"))
}

#[test]
fn a_die_let_go_in_a_tower_with_a_flat_floor_stops_inside_it() {
    let src = "part tower material PLA {\n  body = box(40, 40, h: 120)\n  bore = cut pocket(inset: 3, depth: 117) on body.top\n  exit = cut box(34, 4, h: 20) at {x: 0, y: -18.5, z: 3}\n}\npart die reference {\n  d = box(16, 16, h: 16) at {x: 0, y: 0, z: 100}\n}\n";
    let (m, _) = build(src);
    let w = warnings(&m, "W0540");
    assert_eq!(w.len(), 1, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert!(w[0].contains("`die`") && w[0].contains("stops inside `tower`") && w[0].contains("(0, 0, 11)"), "{}", w[0]);
}

#[test]
fn the_example_tower_delivers_a_die_and_keeps_one_too_big() {
    let src = include_str!("../../../examples/dice_tower.weave");
    let (m, _) = build(src);
    let drop = m.notes.iter().find(|n| n.starts_with("drops: `die`")).expect("a note for the die");
    assert!(drop.contains("comes to rest on") && drop.contains("`tray.well`") && drop.contains("`tower.baffle2`"), "{drop}");
    let w = warnings(&m, "W0540");
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("`big_die`") && w[0].contains("`tower.baffle1`"), "{}", w[0]);
}

#[test]
fn a_coin_dropped_into_a_bank_from_above_is_a_note() {
    // It ends up inside, as a bank should keep it: dropped from outside, so no warning.
    let src = "part bank material PLA {\n  body = box(60, 40, h: 50)\n  cavity = cut box(54, 34, h: 44) at {x: 0, y: 0, z: 3}\n  slot = cut box(30, 4, h: 5) at {x: 0, y: 0, z: 46}\n}\npart coin reference {\n  c = cylinder(d: 24, h: 2) at {x: 0, y: -1, z: 60} along +y\n}\n";
    let (m, _) = build(src);
    assert!(warnings(&m, "W0540").is_empty());
    let drop = m.notes.iter().find(|n| n.starts_with("drops: `coin`")).expect("a note for the coin");
    assert!(drop.contains("`bank.cavity`") && drop.contains("(0, 0, 15)"), "{drop}");
}

#[test]
fn a_hook_with_a_catch_stays_and_one_on_stubs_comes_loose() {
    let src = include_str!("../../../examples/pegboard_hook.weave");
    let (m, d) = build(src);
    assert!(part_line(&d, "hook").contains("stays on `board` as modelled"), "{}", part_line(&d, "hook"));
    let w = warnings(&m, "W0541");
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].starts_with("`stub_hook` comes loose from `board`") && w[0].contains("turns") && w[0].contains("`board.panel`"), "{}", w[0]);
}

#[test]
fn a_screwed_hook_is_left_where_it_is() {
    let src = include_str!("../../../examples/pegboard_hook.weave").replace(
        "  tip     = add cylinder(d: 7, h: 12) at {x: 25.4, y: -58.5, z: z_low} along +z\n",
        "  tip     = add cylinder(d: 7, h: 12) at {x: 25.4, y: -58.5, z: z_low} along +z\n  screw   = cut hole(M3 clearance) on plate.side(-y) at {x: 25.4, z: z_up + 10} through\n",
    );
    let (m, _) = build(&src);
    assert!(m.notes.iter().any(|n| n.starts_with("screws: M3 through `stub_hook.screw`")));
    assert!(warnings(&m, "W0541").is_empty());
}

/// The wall shelf example's wall, pins, shelf and ledge, with a book on the shelf and a
/// steel pot on the ledge, `pot_y` out from the wall.
fn shelves(pot_y: f64) -> String {
    let src = include_str!("../../../examples/wall_shelf.weave");
    let body: String = src.lines().filter(|l| !l.starts_with("check")).map(|l| format!("{l}\n")).collect();
    format!("{body}part book reference {{\n  b = box(150, 100, h: 30) at {{x: 0, y: -50, z: 207}}\n}}\npart pot reference material steel {{\n  p = cylinder(d: 50, h: 60) at {{x: 0, y: {pot_y}, z: 93}}\n}}\n")
}

#[test]
fn a_shelf_carries_a_book_and_a_ledge_tips_under_a_pot_past_its_pins() {
    // The book (558 g of solid PLA, as modelled) leans on the wall but rests on the shelf.
    let (m, d) = build(&shelves(-30.0));
    let shelf = part_line(&d, "shelf");
    assert!(shelf.contains("stays on `wall`, `pins` with `book` (558 g) on it"), "{shelf}");
    assert!(part_line(&d, "ledge").contains("with `pot` (925 g) on it"));
    assert!(warnings(&m, "W0541").is_empty());
    // The pot's centre 5 mm past the ends of the 35 mm pins: it tips the ledge off them.
    let (m, d) = build(&shelves(-40.0));
    let w = warnings(&m, "W0541");
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].starts_with("`ledge` comes loose") && w[0].contains("`pot` (925 g)") && w[0].contains("about `pins.lower`"), "{}", w[0]);
    assert!(!part_line(&d, "ledge").contains("stays on"));
}

#[test]
fn a_caddy_straddling_a_rim_hangs_on_it() {
    // Its legs reach below the rim as modelled, so it stands on nothing: held by the rim.
    let src = "part rim reference {\n  r = box(20, 120, h: 30) at {x: 10.5, y: 0, z: -30}\n}\npart caddy material PETG {\n  bridge = box(29, 80, h: 4) at {x: 10.5, y: 0, z: 0}\n  outer = add box(4, 80, h: 44) at {x: -2, y: 0, z: -40}\n  inner = add box(4, 80, h: 44) at {x: 23, y: 0, z: -40}\n  tray = add box(120, 120, h: 4) at {x: 85, y: 0, z: 0}\n}\npart book reference {\n  b = box(110, 100, h: 30) at {x: 85, y: 0, z: 4}\n}\n";
    let (m, d) = build(src);
    let line = part_line(&d, "caddy");
    assert!(line.contains("stays on `rim` with `book`"), "{line} {:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

#[test]
fn a_plate_poked_into_a_wall_by_its_corner_is_barely_joined() {
    let wall = "part tower material PLA {\n  body = box(40, 40, h: 100)\n  bore = cut pocket(inset: 3, depth: 97) on body.top\n";
    // Its corner 0.3 mm into the wall: a strip 0.45 mm wide holds a 3 mm plate.
    let (m, _) = build(&format!("{wall}  baffle = add polygon([-17.3, 60], [3, 48], [3, 45], [-15.5, 56.2], h: 30) at {{x: -15, y: 0, z: 0}} along +x\n}}\n"));
    let w = warnings(&m, "W0516");
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("`baffle` joins the rest of `tower` only over a sliver: about 0.45 mm wide"), "{}", w[0]);
    // Its end set flat against the wall, or sunk 3 mm into it: sound.
    for b in [
        "polygon([-17, 60], [3, 48], [3, 45], [-17, 57], h: 30)",
        "polygon([-20, 60], [3, 48], [3, 45], [-20, 57], h: 30)",
    ] {
        let (m, _) = build(&format!("{wall}  baffle = add {b} at {{x: -15, y: 0, z: 0}} along +x\n}}\n"));
        assert!(warnings(&m, "W0516").is_empty(), "{b}");
    }
    // A rib on the floor, a thin post, a tab flush with the bottom: sound.
    let (m, _) = build(&format!("{wall}  rib = add box(2, 30, h: 10) on bore.floor\n  post = add cylinder(d: 2, h: 40) on bore.floor at {{x: 10, y: 10}}\n  tab = add box(10, 20, h: 2) at {{x: 0, y: -29, z: 1}}\n}}\n"));
    assert!(warnings(&m, "W0516").is_empty());
}
