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

// ---------------------------------------------------------------------------------------------
// Joints beyond hinge and slide.

fn joint<'a>(m: &'a Model, part: &str) -> &'a panda_eval::motion::Joint {
    m.joints.iter().find(|j| j.part == part).unwrap_or_else(|| panic!("no joint for {part}: {:#?}", m.diags))
}

const GEARS: &str = "part pinion {\n  g = gear(teeth: 20, module: 1.5, h: 5)\n}\npart wheel {\n  g = gear(teeth: 40, module: 1.5, h: 5) at {x: WX, y: 0, z: 0} SPIN\n}\nassembly {\n  pinion hinge +z at {x: 0, y: 0, z: 0} range [0, 90]\n  wheel gear pinion\n}\n";

#[test]
fn a_gear_takes_its_axis_and_ratio_from_its_teeth() {
    let m = build(&GEARS.replace("WX", "45").replace("SPIN", "spin 4.5"));
    no_errors(&m);
    let w = joint(&m, "wheel");
    let (leader, ratio) = w.follows.clone().unwrap();
    assert_eq!(leader, "pinion");
    assert!((ratio + 0.5).abs() < 1e-12, "{ratio}");
    assert!((w.point.x - 45.0).abs() < 1e-9 && w.axis.z > 0.999, "{w:?}");
    // Meshed tooth in gap: they turn together without touching.
    assert!(!m.diags.iter().any(|d| d.code == "W0710" || d.code == "W0570" || d.code == "W0520"), "{:#?}", m.diags);
    let n = note(&m, "mechanism:");
    assert!(n.contains("driven by `pinion` from 0° to 90°") && n.contains("`wheel` meshes with it at -0.5 times its motion (the other way round)"), "{n}");
    // Traced by the mechanism solver: the wheel turns half as far, the other way.
    assert!(n.contains("`wheel` ranges -45° to 0°") || n.contains("`wheel` ranges -45"), "{n}");
}

#[test]
fn gears_built_tooth_on_tooth_are_told_how_far_to_turn() {
    let m = build(&GEARS.replace("WX", "45").replace("SPIN", ""));
    let w = m.diags.iter().find(|d| d.code == "W0710").unwrap_or_else(|| panic!("{:#?}", m.diags));
    assert!(w.message.contains("their teeth run into each other"), "{}", w.message);
    // Half a tooth of 40 (9 degrees) puts tooth in gap.
    assert!(w.fix.as_deref().unwrap().contains("spin 4.5") || w.fix.as_deref().unwrap().contains("spin -4.5"), "{:?}", w.fix);
}

#[test]
fn gears_too_far_apart_are_told_where_the_axis_goes() {
    let m = build(&GEARS.replace("WX", "47").replace("SPIN", "spin 4.5"));
    let w = m.diags.iter().find(|d| d.code == "W0710").unwrap_or_else(|| panic!("{:#?}", m.diags));
    assert!(w.message.contains("their axes are 47 mm apart, but module 1.5 gears mesh at 45 mm"), "{}", w.message);
    assert!(w.message.contains("too far apart"), "{}", w.message);
    assert!(w.fix.as_deref().unwrap().contains("(45, 0, 0)"), "{:?}", w.fix);
}

#[test]
fn a_belt_turns_the_driven_pulley_by_the_ratio_of_their_radii() {
    let src = "part drive {\n  p = cylinder(d: 20, h: 8)\n}\npart big {\n  p = cylinder(d: 40, h: 8) at {x: 60, y: 0, z: 0}\n}\nassembly {\n  drive hinge +z at {x: 0, y: 0, z: 0} range [0, 360]\n  big belt drive\n}\n";
    let m = build(src);
    no_errors(&m);
    let (_, ratio) = joint(&m, "big").follows.clone().unwrap();
    assert!((ratio - 0.5).abs() < 1e-9, "{ratio}");
    assert!(note(&m, "mechanism:").contains("`big` is belted to it at 0.5 times its motion (the same way round)"), "{}", note(&m, "mechanism:"));
}

#[test]
fn a_cam_lifts_its_follower_by_its_outline() {
    // An eccentric disc: 30 mm across, its centre 5 mm off the shaft. A flat follower above it
    // rises by 5 sin(angle): +5 mm at 90 degrees, -5 mm at 270.
    let src = "part shaft {\n  disc = cylinder(d: 30, h: 6) at {x: 5, y: 0, z: 0}\n}\npart lifter {\n  rod = box(8, 10, h: 6) at {x: 0, y: 20, z: 0}\n}\nassembly {\n  shaft hinge +z at {x: 0, y: 0, z: 0} range [0, 360]\n  lifter cam shaft\n}\n";
    let m = build(src);
    no_errors(&m);
    let f = joint(&m, "lifter");
    assert!(f.axis.y > 0.999, "slides away from the shaft: {:?}", f.axis);
    for deg in [0.0f64, 30.0, 90.0, 180.0, 270.0, 333.0] {
        let want = 5.0 * deg.to_radians().sin();
        assert!((f.follower_value(deg) - want).abs() < 0.02, "{deg}: {} vs {want}", f.follower_value(deg));
    }
    let n = note(&m, "mechanism:");
    assert!(n.contains("cam `shaft` lifts `lifter` from -5 mm (at 270°) to 5 mm (at 90°)"), "{n}");
    // It rests on the cam as built: no gap warning, and it rides on it without running into it.
    assert!(!m.diags.iter().any(|d| d.code == "W0710" || d.code == "W0570"), "{:#?}", m.diags);
}

#[test]
fn a_cam_follower_clear_of_the_cam_says_how_far() {
    let src = "part shaft {\n  disc = cylinder(d: 30, h: 6) at {x: 5, y: 0, z: 0}\n}\npart lifter {\n  rod = box(8, 10, h: 6) at {x: 0, y: 22, z: 0}\n}\nassembly {\n  shaft hinge +z at {x: 0, y: 0, z: 0}\n  lifter cam shaft\n}\n";
    let m = build(src);
    let w = m.diags.iter().find(|d| d.code == "W0710").unwrap_or_else(|| panic!("{:#?}", m.diags));
    assert!(w.message.contains("2 mm clear of it"), "{}", w.message);
}

#[test]
fn a_screw_advances_by_its_lead_as_it_turns() {
    let src = "part bolt {\n  shank = cylinder(d: 6, h: 30)\n}\npart nut {\n  n = hex(af: 10, h: 5) at {x: 0, y: 0, z: 2}\n  bore = cut hole(d: 7) on n.top through\n}\nassembly {\n  nut screw +z at {x: 0, y: 0, z: 0} lead 1.5 range [0, 720]\n}\n";
    let m = build(src);
    no_errors(&m);
    let j = joint(&m, "nut");
    let f = j.pose(360.0);
    assert!((f.origin.z - 1.5).abs() < 1e-9 && (f.x.x - 1.0).abs() < 1e-9, "{f:?}");
    let n = note(&m, "mechanism:");
    assert!(n.contains("`nut` advances 3 mm along +z over that (1.5 mm a turn)"), "{n}");
    assert!(note(&m, "motion: `nut` screw about +z").contains("moves freely"), "{:#?}", m.notes);
    // A screw with no lead says what to add.
    let m = build(&src.replace(" lead 1.5", ""));
    assert!(m.diags.iter().any(|d| d.code == "E0713" && d.fix.as_deref().unwrap_or("").contains("lead 1.5")), "{:#?}", m.diags);
}

#[test]
fn a_ball_joint_is_checked_tilting_every_way() {
    // An arm on a ball at z 20, with a post beside it toward +x: tilting toward +x it hits the post.
    let src = "part base {\n  b = box(60, 60, h: 5) at {x: 0, y: 0, z: -5}\n  post = add box(4, 4, h: 40) on b.top at {x: 14, y: 0}\n}\npart arm {\n  a = cylinder(d: 6, h: 30) at {x: 0, y: 0, z: 20}\n}\nassembly {\n  arm ball at {x: 0, y: 0, z: 20} range [0, 40]\n}\n";
    let m = build(src);
    no_errors(&m);
    let tilts: Vec<&String> = m.notes.iter().filter(|n| n.starts_with("motion: `arm` ball at (0, 0, 20), tilting up to 40° from +z every way")).collect();
    assert_eq!(tilts.len(), 4, "{:#?}", m.notes);
    assert!(m.diags.iter().any(|d| d.code == "W0570" && d.message.contains("`arm` runs into `base`")), "{:#?}", m.diags);
}

// ---------------------------------------------------------------------------------------------
// Insertion paths: `check assembles(a, b)`.

fn check<'a>(m: &'a Model, start: &str) -> &'a panda_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check `{start}`: {:#?}", m.checks))
}

#[test]
fn a_lid_resting_on_a_box_goes_on_from_above_in_one_move() {
    let src = format!("{BASE}part lid {{\n  plate = box(40, 30, h: 3)\n}}\nassembly {{\n  mate lid.plate to base.rim\n}}\ncheck assembles(lid, base)\n");
    let m = build(&src);
    let c = check(&m, "assembles(lid, base)");
    assert_eq!(c.pass, Some(true), "{c:?}");
    assert!(c.detail.contains("in 1 move: in from +z"), "{c:?}");
}

const HOUSING: &str = "part housing {\n  body = box(60, 30, h: 30)\n  inner = cut box(50, 20, h: 20) at {x: 0, y: 0, z: 5} along +z\n  HATCH\n}\npart block reference {\n  b = box(10, 16, h: 8) at {x: -15, y: 0, z: 5}\n}\ncheck assembles(block, housing)\n";

#[test]
fn a_block_under_a_roof_slides_to_the_hatch_and_lifts_out() {
    let src = HOUSING.replace("HATCH", "hatch = cut box(14, 20, h: 10) at {x: 18, y: 0, z: 22} along +z");
    let m = build(&src);
    let c = check(&m, "assembles(block, housing)");
    assert_eq!(c.pass, Some(true), "{c:?}");
    // In: down through the hatch, then along -x under the roof.
    assert!(c.detail.contains("in 2 moves: in from +z") && c.detail.contains("mm toward -x"), "{c:?}");
}

#[test]
fn a_block_sealed_in_has_no_way_in_and_says_what_stops_it() {
    let src = HOUSING.replace("HATCH", "");
    let m = build(&src);
    let c = check(&m, "assembles(block, housing)");
    assert_eq!(c.pass, Some(false), "{c:?}");
    assert!(c.detail.contains("`block` is sealed inside `housing`"), "{c:?}");
    // Not sealed, but closed in by a ring it cannot pass: the search finds no way and says what stops it.
    let src = "part ring {\n  body = cylinder(d: 40, h: 10)\n  bore = cut hole(d: 20) on body.top through\n}\npart cap {\n  top = cylinder(d: 30, h: 3) at {x: 0, y: 0, z: 10}\n  stem = add cylinder(d: 16, h: 10) on top.bottom\n  foot = add cylinder(d: 26, h: 3) on stem.top\n}\ncheck assembles(cap, ring)\n";
    let m = build(src);
    let c = check(&m, "assembles(cap, ring)");
    assert_eq!(c.pass, Some(false), "{c:?}");
    assert!(c.detail.contains("cannot be put in place past `ring`") && c.detail.contains("by `ring."), "{c:?}");
}

#[test]
fn a_bar_turns_to_pass_a_slot() {
    // A bar across a slot in the roof of a cage: it has to be turned to get through.
    let src = "part cage {\n  body = box(60, 60, h: 20)\n  inner = cut box(40, 40, h: 12) at {x: 0, y: 0, z: 3} along +z\n  slot = cut box(30, 6, h: 10) at {x: 0, y: 0, z: 12} along +z\n}\npart bar reference {\n  b = box(4, 20, h: 4) at {x: 0, y: 0, z: 5}\n}\ncheck assembles(bar, cage)\n";
    let m = build(src);
    let c = check(&m, "assembles(bar, cage)");
    assert_eq!(c.pass, Some(true), "{c:?}");
    assert!(c.detail.contains("turn ") && c.detail.contains("in from +z"), "{c:?}");
}

// ---------------------------------------------------------------------------------------------
// Tolerance stack-ups.

/// The number a check printed after "is ".
fn shown_value(c: &panda_eval::CheckReport) -> f64 {
    c.detail.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("no value in {c:?}"))
}

const STACK: &str = "part pcb reference {\n  board = plate(70, 50, t: 1.6) at {x: 0, y: 0, z: 40}\n  mount = cut hole(d: 3.2) on board.top at corners(60, 40) through\n}\npart lid {\n  plate = box(80, 60, h: 3) at {x: 0, y: 0, z: 60}\n}\nassembly {\n  pcb on box.posts.top\n  align pcb.mount to box.pilots\n  mate lid.plate to box.body\n}\n";

#[test]
fn a_stack_up_adds_each_length_s_tolerance_worst_case_and_statistically() {
    let src = format!("{BOX}{STACK}check stackup(pcb, lid) >= 19\ncheck stackup_rss(pcb, lid) >= 19.1\n");
    let m = build(&src);
    no_errors(&m);
    let (w, s) = (check(&m, "stackup(pcb, lid)"), check(&m, "stackup_rss(pcb, lid)"));
    // Gap 30 - 10.6 = 19.4 along +z, through pcb (1.6 bought, ±0.1), box (posts' tops at 9 to
    // its rim at 30: 21 printed along the layers, ±(0.1 + 0.3% of 21)), lid (0 long, ±0.1).
    let worst = 0.1 + (0.1 + 0.003 * 21.0) + 0.1;
    let rss = (0.01f64 + (0.1 + 0.003 * 21.0f64).powi(2) + 0.01).sqrt();
    assert!((shown_value(w) - (19.4 - worst)).abs() < 2e-3, "{w:?}");
    assert!((shown_value(s) - (19.4 - rss)).abs() < 2e-3, "{s:?}");
    assert_eq!(w.pass, Some(true), "{w:?}");
    assert_eq!(s.pass, Some(true), "{s:?}");
    assert!(w.detail.contains("nominal 19.4 mm along +z") && w.detail.contains("`pcb` -1.6 mm") && w.detail.contains("`box` 21 mm") && w.detail.contains("±0.1 bought"), "{w:?}");
    assert!(w.detail.contains("half a layer") && w.detail.contains("0.3% PLA shrink"), "{w:?}");
    // The same chain named in order gives the same answer.
    let m2 = build(&format!("{BOX}{STACK}check stackup(pcb, box, lid) >= 19\n"));
    assert!((shown_value(&m2.checks[0]) - shown_value(w)).abs() < 1e-9, "{:?}", m2.checks);
}

#[test]
fn a_stack_up_without_touching_parts_says_to_name_the_chain() {
    let src = "part a {\n  b = box(10, 10, h: 10)\n}\npart b {\n  b = box(10, 10, h: 10) at {x: 0, y: 0, z: 15}\n}\ncheck stackup(a, b) >= 1\n";
    let m = build(src);
    let c = check(&m, "stackup(a, b)");
    assert_eq!(c.pass, None, "{c:?}");
    assert!(c.detail.contains("5 mm apart along +z") && c.detail.contains("name it in order"), "{c:?}");
}

// ---------------------------------------------------------------------------------------------
// Assembly order.

const SCREWED: &str = "part pcb reference {\n  board = plate(70, 50, t: 1.6) at {x: 0, y: 0, z: 9}\n  mount = cut hole(M3 clearance) on board.top at corners(60, 40) through\n}\npart lid {\n  plate = box(80, 60, h: 3) at {x: 0, y: 0, z: 30}\n}\n";

#[test]
fn the_order_puts_the_screws_in_before_the_lid_that_covers_them() {
    let src = format!("{BOX}{SCREWED}check assembly_order()\n");
    let m = build(&src);
    let c = check(&m, "assembly_order()");
    assert_eq!(c.pass, Some(true), "{c:?}");
    let d = &c.detail;
    let at = |s: &str| d.find(s).unwrap_or_else(|| panic!("no `{s}` in {d}"));
    assert!(d.starts_with("1. start with `box`"), "{d}");
    // Board, then its screws (the driver comes from +z), then the lid over them.
    assert!(at("`pcb`: in from +z") < at("4 x M3 through `pcb.mount` into `box`") && at("4 x M3 through `pcb.mount`") < at("`lid`: in from +z"), "{d}");
    assert!(d.contains("driver from +z"), "{d}");
}

#[test]
fn a_screw_the_driver_cannot_reach_leaves_the_parts_stuck_and_says_why() {
    // A bridge across the box over two of the board's screws: no driver gets to them.
    let src = format!("{}{SCREWED}check assembly_order()\n", BOX.replace("}\n", "  bridge = add box(80, 10, h: 3) at {x: 0, y: 20, z: 20}\n}\n"));
    let m = build(&src);
    let c = check(&m, "assembly_order()");
    assert_eq!(c.pass, Some(false), "{c:?}");
    assert!(c.detail.contains("`pcb` is held by the M3 screws through `pcb.mount`, and `box` blocks the driver"), "{c:?}");
}

#[test]
fn the_enclosure_example_goes_together_box_first_and_its_board_has_room_over_it() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/pcb_enclosure.panda");
    let src = std::fs::read_to_string(path).unwrap() + "check assembly_order()\ncheck assembles(pcb, box)\ncheck stackup(pcb, lid) >= 1.5\n";
    let m = build(&src);
    let c = check(&m, "assembly_order()");
    assert_eq!(c.pass, Some(true), "{c:?}");
    let d = &c.detail;
    assert!(d.starts_with("1. start with `box`; 2. `pcb`: in from +z"), "{d}");
    // The lid's screws run on through the box to the nuts: one group, after the lid and nuts.
    assert!(!d.contains("`box.screws`") && d.contains("through `lid.screws` into `nuts_front`, `nuts_back`"), "{d}");
    assert!(d.find("`lid`:").unwrap() < d.find("`lid.screws`").unwrap(), "{d}");
    assert_eq!(check(&m, "assembles(pcb, box)").pass, Some(true));
    let s = check(&m, "stackup(pcb, lid)");
    assert_eq!(s.pass, Some(true), "{s:?}");
    assert!(s.detail.contains("nominal 2.6 mm along +z"), "{s:?}");
}
