//! Assemblies: parts placed by mates (`mate`, `on`, `align`), the joints beyond hinge and
//! slide, insertion paths (`assembles`), assembly order and tolerance stack-ups.

use panda_eval::{Model, evaluate};

fn build(src: &str) -> Model {
    evaluate(src)
}

fn bounds(m: &Model, part: &str) -> ([f64; 3], [f64; 3]) {
    let p = m.parts.iter().find(|p| p.name == part).unwrap_or_else(|| panic!("no part {part}"));
    let (lo, hi) = p.body.as_ref().unwrap().bounds().unwrap();
    ([lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z])
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

fn note<'a>(m: &'a Model, start: &str) -> &'a str {
    m.notes.iter().find(|n| n.starts_with(start)).unwrap_or_else(|| panic!("no `{start}` note in {:#?}\n{:#?}", m.notes, m.diags))
}

fn no_errors(m: &Model) {
    let errs: Vec<_> = m.diags.iter().filter(|d| d.code.starts_with('E')).collect();
    assert!(errs.is_empty(), "{errs:#?}");
}

const BASE: &str = "part base {\n  body = box(40, 30, h: 20)\n  rim = add box(40, 30, h: 2) on body.top\n}\n";

#[test]
fn a_lid_mated_to_a_rim_sits_on_it_and_stays_free_in_its_plane() {
    let src = format!("{BASE}part lid {{\n  plate = box(40, 30, h: 3)\n}}\nassembly {{\n  mate lid.plate to base.rim\n}}\n");
    let m = build(&src);
    no_errors(&m);
    let (lo, hi) = bounds(&m, "lid");
    assert!(near(lo[2], 22.0) && near(hi[2], 25.0), "{lo:?} {hi:?}");
    assert!(near(lo[0], -20.0) && near(lo[1], -15.0), "{lo:?}");
    let n = note(&m, "mate: `lid`");
    assert!(n.contains("`lid.plate.bottom` (facing -z) against `base.rim.top` (facing +z)"), "{n}");
    assert!(n.contains("moved (0, 0, 22) mm"), "{n}");
    assert!(n.contains("still free: slides along x and y, turns about +z"), "{n}");
    // The mated lid touches the rim: no overlap, and the gaps note says they touch.
    assert!(!m.diags.iter().any(|d| d.code == "W0520"), "{:#?}", m.diags);
}

#[test]
fn a_lid_built_off_to_one_side_is_centred_on_the_face_it_is_mated_to() {
    let src = format!("{BASE}part lid {{\n  plate = box(40, 30, h: 3) at {{x: 70, y: -20, z: 5}}\n}}\nassembly {{\n  mate lid.plate to base.rim\n}}\n");
    let m = build(&src);
    no_errors(&m);
    let (lo, hi) = bounds(&m, "lid");
    assert!(near(lo[0], -20.0) && near(hi[0], 20.0) && near(lo[1], -15.0) && near(lo[2], 22.0), "{lo:?} {hi:?}");
    assert!(note(&m, "mate: `lid`").contains("centred on `base.rim.top`"), "{}", note(&m, "mate: `lid`"));
}

#[test]
fn faces_named_that_face_the_same_way_turn_the_part_over() {
    // The lid's top is to lie on the rim: it is turned over (a half turn), top down at z 22.
    let src = format!("{BASE}part lid {{\n  plate = box(40, 30, h: 3)\n  knob = add cylinder(d: 6, h: 4) on plate.top\n}}\nassembly {{\n  mate lid.knob.top to base.rim.top\n}}\n");
    let m = build(&src);
    no_errors(&m);
    let (lo, hi) = bounds(&m, "lid");
    // Knob top (was z 7) now on the rim at z 22, the plate above it, z 26..29.
    assert!(near(lo[2], 22.0) && near(hi[2], 29.0), "{lo:?} {hi:?}");
    assert!(note(&m, "mate: `lid`").contains("turned 180 degrees"), "{}", note(&m, "mate: `lid`"));
}

const BOX: &str = "part box {\n  body = box(80, 60, h: 30)\n  cavity = cut pocket(inset: 3, depth: 27) on body.top\n  posts = add cylinder(d: 7, h: 6) on cavity.floor at corners(60, 40)\n  pilots = cut hole(d: 2.5, depth: 6) on posts.top\n}\n";

#[test]
fn a_board_on_posts_and_aligned_to_their_holes_is_fully_located() {
    // The board is built anywhere, turned a quarter (its long side along y): the mates put it
    // on the posts with its holes on the pilots.
    let src = format!(
        "{BOX}part pcb reference {{\n  board = plate(40, 60, t: 1.6) at {{x: 100, y: 20, z: 50}}\n  mount = cut hole(d: 3.2) on board.top at corners(40, 60) through\n}}\nassembly {{\n  pcb on box.posts.top\n  align pcb.mount to box.pilots\n}}\n"
    );
    let m = build(&src);
    no_errors(&m);
    let (lo, hi) = bounds(&m, "pcb");
    // Floor at z 3, posts 6 tall: the board's underside at z 9, 1.6 thick; turned to 60 x 40.
    assert!(near(lo[2], 9.0) && near(hi[2], 10.6), "{lo:?} {hi:?}");
    assert!(near(hi[0] - lo[0], 60.0) && near(hi[1] - lo[1], 40.0), "{lo:?} {hi:?}");
    assert!(near(lo[0], -30.0) && near(lo[1], -20.0), "{lo:?}");
    let n = note(&m, "mate: `pcb`");
    assert!(n.contains("fully located") && n.contains("`pcb.mount` x4 on the axes of `box.pilots` x4"), "{n}");
    assert!(n.contains("turned 90 degrees about"), "{n}");
}

#[test]
fn holes_that_do_not_line_up_are_refused_with_how_far_off_they_are() {
    // The pilots are 60 x 40 apart, the board's holes 60 x 44: they cannot all go on.
    let src = format!(
        "{BOX}part pcb reference {{\n  board = plate(70, 50, t: 1.6) at {{x: 0, y: 0, z: 40}}\n  mount = cut hole(d: 3.2) on board.top at corners(60, 44) through\n}}\nassembly {{\n  pcb on box.posts.top\n  align pcb.mount to box.pilots\n}}\n"
    );
    let m = build(&src);
    let e = m.diags.iter().find(|d| d.code == "E0711").unwrap_or_else(|| panic!("{:#?}", m.diags));
    assert!(e.message.contains("`align pcb.mount to box.pilots` cannot hold together with `pcb on box.posts.top`"), "{}", e.message);
    assert!(e.message.contains("2 mm off"), "{}", e.message);
    // The line that holds is still applied: the board is on the posts.
    let (lo, _) = bounds(&m, "pcb");
    assert!(near(lo[2], 9.0), "{lo:?}");
}

#[test]
fn a_part_mated_to_a_mated_part_follows_it() {
    // The lid is mated to the box, which is mated onto a base: the box is placed first.
    let src = "part base {\n  b = box(100, 100, h: 10)\n}\npart box {\n  body = box(40, 30, h: 20) at {x: 0, y: 0, z: 50}\n}\npart lid {\n  plate = box(40, 30, h: 3)\n}\nassembly {\n  mate lid.plate to box.body\n  box on base.b.top\n}\n";
    let m = build(src);
    no_errors(&m);
    let (blo, _) = bounds(&m, "box");
    assert!(near(blo[2], 10.0), "{blo:?}");
    let (lo, hi) = bounds(&m, "lid");
    assert!(near(lo[2], 30.0) && near(hi[2], 33.0), "{lo:?} {hi:?}");
}

#[test]
fn parts_mated_to_each_other_in_a_ring_are_refused() {
    let src = "part a {\n  b = box(10, 10, h: 10)\n}\npart b {\n  b = box(10, 10, h: 10) at {x: 0, y: 0, z: 30}\n}\nassembly {\n  a on b.b.top\n  b on a.b.top\n}\n";
    let m = build(src);
    assert!(m.diags.iter().any(|d| d.code == "E0712"), "{:#?}", m.diags);
}

#[test]
fn mate_lines_that_cannot_be_read_say_what_to_write() {
    let src = format!("{BASE}part lid {{\n  plate = box(40, 30, h: 3)\n}}\nassembly {{\n  mate lid.plate base.rim\n}}\n");
    let m = build(&src);
    assert!(m.diags.iter().any(|d| d.code == "E0106" && d.message.contains("`mate` needs `to` before `base`")), "{:#?}", m.diags);
    let src = format!("{BASE}part lid {{\n  plate = box(40, 30, h: 3)\n}}\nassembly {{\n  mate lid.plate\n  mate lid.nothing to base.rim\n  align lid.plate to base.rim\n}}\n");
    let m = build(&src);
    assert!(m.diags.iter().any(|d| d.code == "E0710" && d.message.contains("needs what it goes to")), "{:#?}", m.diags);
    assert!(m.diags.iter().any(|d| d.code == "E0309" || d.code == "E0308"), "{:#?}", m.diags);
}

#[test]
fn a_mated_part_drives_parts_placed_from_it_below_the_assembly() {
    // A cover built after the block reads the mated lid where it went.
    let src = format!(
        "{BASE}part lid {{\n  plate = box(40, 30, h: 3)\n}}\nassembly {{\n  mate lid.plate to base.rim\n}}\npart cap reference {{\n  c = cylinder(d: 10, h: 5) on lid.plate.top\n}}\n"
    );
    let m = build(&src);
    no_errors(&m);
    let (lo, _) = bounds(&m, "cap");
    assert!(near(lo[2], 25.0), "{lo:?}");
}
