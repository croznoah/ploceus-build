//! What rounds 29 and 30 of the agent tests found.

use ploceus_eval::{Model, digest, evaluate};

fn built(src: &str) -> Model {
    let m = evaluate(src);
    assert!(!m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error), "{:#?}", m.diags);
    m
}
fn check<'a>(m: &'a Model, of: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(of)).unwrap_or_else(|| panic!("no `{of}` in {:#?}", m.checks))
}
/// The paths of what is warned of with `code`.
fn at(m: &Model, code: &str) -> Vec<String> {
    m.diags.iter().filter(|d| d.code == code).map(|d| d.path.clone().unwrap_or_default()).collect()
}
fn note(m: &Model, has: &str) -> String {
    m.notes.iter().map(|n| n.to_string()).find(|n| n.contains(has)).unwrap_or_else(|| panic!("no `{has}` in {:#?}", m.notes.iter().map(|n| n.to_string()).collect::<Vec<_>>()))
}
fn said(src: &str, code: &str) -> String {
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("no {code}: {:#?}", m.diags));
    format!("{}; {}", d.message, d.fix.clone().unwrap_or_default())
}

/// A smooth loft goes out past two equal outlines between them; `ruled: true` does not.
#[test]
fn a_loft_that_swells_says_so() {
    let of = |more: &str| {
        let src = format!("part a material PLA {{\n  b = loft(ellipse(47, 38), ellipse(47, 38), ellipse(30, 25), ellipse(30, 25), at: [0, 20, 50, 70]{more})\n}}\n");
        digest(&built(&src), &src, "a")
    };
    assert!(of("").contains("swells past its outlines on each side: 0.6 mm in x, 0.5 mm in y"), "{}", of(""));
    assert!(!of(", ruled: true").contains("swells"), "{}", of(", ruled: true"));
}

/// `side(-z)` of a cut that lies along y is the wall on its -z side: a weight on a shelf in a bay
/// presses down on its floor.
#[test]
fn the_side_of_a_cut_is_the_one_on_that_side() {
    let m = built("part house material pine {\n  b = box(200, 100, h: 200)\n  bay = cut box(160, 90, h: 80) at {x: 0, y: -10, z: 60}\n}\nfixed house.b.bottom\nload 15 N on house.bay.side(-z) toward -z\ncheck safety_factor(house) >= 2\n");
    let src = "";
    assert!(digest(&m, src, "a").contains("toward -z on `house`"), "{}", digest(&m, src, "a"));
}

/// A round wider than the one down the corner it runs round: its faces narrow to a point there, and
/// what comes after still builds, whatever the sizes.
#[test]
fn a_round_over_a_smaller_round_can_be_built_on() {
    for r in [1.55, 1.8, 2.5, 4.0] {
        let m = built(&format!(
            "part p material PLA {{\n  head = polygon([0, 0], [40, 0], spline([44, 10], [40, 20]), [30, 40], [0, 40], h: 15)\n  soft = fillet head.edges(along: z) 1.5\n  brow = fillet edges(head.top, [head, soft]) {r}\n  ball = add sphere(d: 20) at {{x: 15, y: 20, z: 0}}\n  hole = cut hole(d: 5) on head.top at {{x: 25, y: 12}} through\n}}\ncheck single_solid(p)\n"
        ));
        assert_eq!(check(&m, "single_solid").pass, Some(true), "{r}");
    }
}

/// A box cut into a floor that slopes gently away from a flat middle, as a tray's does: the point
/// of the slope's cone is far below, or above, or on the level the part starts at.
#[test]
fn a_box_cuts_a_shallow_slope() {
    // (With the rim 3 + 40 / 31 up, the cone is 1 mm less than nothing across at z 0.)
    for rim in [3.05, 3.5, 5.0, 3.0 + 120.0 / 31.0, 7.0, 9.0, 20.0] {
        for (x, w) in [(28.8, 6.0), (40.0, 6.0), (28.8, 20.0)] {
            let m = built(&format!("part t material PETG {{\n  d = revolve(polygon([0, 0], [70, 0], [70, {rim}], [30, 3], [0, 3]))\n  w = cut box({w}, 3, h: 90) at {{x: {x}, y: 0, z: 2.9}}\n}}\ncheck single_solid(t)\n"));
            // What is above z 2.9 in it.
            let (n, mut gone) = (400, 0.0);
            for i in 0..n {
                for j in 0..n {
                    let (px, py) = (x - w / 2.0 + w * (i as f64 + 0.5) / n as f64, -1.5 + 3.0 * (j as f64 + 0.5) / n as f64);
                    gone += (px.hypot(py) - 30.0).max(0.0) * (rim - 3.0) / 40.0 + 0.1;
                }
            }
            gone *= 3.0 * w / (n * n) as f64;
            // (The disc and the ring on it.)
            let (r, q) = (30.0f64, 70.0f64);
            let all = std::f64::consts::PI * (q * q * 3.0 + (rim - 3.0) / (q - r) * (2.0 / 3.0 * (q.powi(3) - r.powi(3)) - r * (q * q - r * r)));
            let has = ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume;
            assert!((all - gone - has).abs() < 0.01 && check(&m, "single_solid").pass == Some(true), "rim {rim} x {x} w {w}: {} and not {gone}", all - has);
        }
    }
}

/// A sheet part that cannot be laid flat cannot be made of one sheet.
#[test]
fn a_ring_of_sheet_is_not_makeable() {
    let m = built("part band material steel made: sheet {\n  o = rounded_box(60, 40, h: 20, r: 5)\n  i = cut rounded_box(58, 38, h: 20, r: 4) at {x: 0, y: 0, z: 0}\n}\ncheck makeable(band)\n");
    let c = check(&m, "makeable");
    assert!(c.pass == Some(false) && c.detail.contains("closes on itself"), "{c:?}");
}

const POST: &str = "part base material steel { b = box(80, 80, h: 12) }\npart post material steel { p = box(16, 6, h: 150) at {x: 0, y: 0, z: 12} }\nweld post to base fillet 3\nloadcase push {\n  fixed base.b.bottom\n  load 180 N on post.p.top toward +y\n}\ncheck assembly_safety(base, case: push) >= 2\n";

/// The other part of a joined solve past its limit, and nothing asks of it: a warning.
#[test]
fn a_part_past_its_limit_beside_the_one_asked_of() {
    assert_eq!(at(&built(POST), "W0740"), ["post"]);
    assert!(at(&built(&POST.replace("180 N", "60 N")), "W0740").is_empty());
    assert!(at(&built(&format!("{POST}check assembly_safety(post, case: push) >= 2\n")), "W0740").is_empty());
}

/// What a variant gets wrong is in the last line too.
#[test]
fn the_last_line_counts_the_variants() {
    let src = "param w = 20 in 5..40\npart a material PLA { b = box(w, 20, h: 5) }\ncheck width(a) >= 15\nvariant small { w: 10 }\nvariant big { w: 30 }\n";
    let d = digest(&built(src), src, "a");
    let end = d.lines().last().unwrap();
    assert!(end.contains("variant `small` 1 failed check") && !end.contains("`big`"), "{end}");
}

#[test]
fn a_thumb_screw_turns_in_its_insert() {
    let m = built("part stand material pla {\n  b = box(30, 30, h: 20)\n  lock = cut hole(d: 5.6, depth: 9) on b.side(+x)\n}\nhardware M4x8.1 heat set insert x1 at stand.lock\nhardware M4x16 thumb screw x1 at stand.lock\n");
    assert!(note(&m, "thumb screw").contains("it turns in the insert there"));
}

/// Messages that say what to write.
#[test]
fn messages_name_the_way_to_write_it() {
    let pair = said("part p material PLA {\n  b = box(10, 10, h: 5)\n  c = cut hole(d: 2) on b.top at (1, 2)\n}\n", "E0101");
    assert!(pair.contains("at {x: 12, y: 5}"), "{pair}");
    let two = said("part p material PLA { b = box(30, 10, h: 5) }\nfixed p.b.bottom within x -10..0, p.b.top within x 0..10\n", "E0101");
    assert!(two.contains("another `fixed` line"), "{two}");
}

/// `ratio` takes a number that was worked out, and says what is wrong with a length.
#[test]
fn a_ratio_may_be_worked_out() {
    let src = |tn: &str| format!("let tn = {tn}\npart base material PLA {{ b = box(80, 20, h: 5) }}\npart w material PLA {{ b = box(8, 8, h: 8) at {{x: 0, y: 0, z: 10}} }}\npart j material PLA {{ b = box(8, 8, h: 8) at {{x: 20, y: 0, z: 10}} }}\nassembly {{\n  w slide +z range [0, 5]\n  j slide +x follows w ratio tn\n}}\n");
    built(&src("tan(15 deg)"));
    assert!(said(&src("3 mm"), "E0575").contains("without a unit"));
}

/// Parts that lie against each other all over are locked where they stand, told without cutting
/// one from the other all along every way out.
#[test]
fn locked_parts_stop_at_the_first_step() {
    let m = built("part core material PLA {\n  a = cylinder(d: 12, h: 30)\n  b = add sphere(d: 24) at {x: 0, y: 0, z: 15}\n}\npart coat material PLA {\n  a = box(40, 40, h: 30)\n  b = cut fit(core, 0)\n}\n");
    let w = m.diags.iter().find(|d| d.code == "W0577").unwrap_or_else(|| panic!("{:#?}", m.diags));
    assert!(w.message.contains("locked together"), "{}", w.message);
}

/// A check of a part some of which did not build does not pass; nor one of a load or a heat that
/// could not be read.
#[test]
fn half_a_part_passes_no_check() {
    let m = evaluate("part belt material PETG {\n  a = box(60, 20, h: 3)\n  b = add cylinder(d: -5, h: 10) at {x: 0, y: 0, z: 3}\n}\nfixed belt.a.side(-x)\nload 1 N on belt.a.side(+x) toward -z\ncheck single_solid(belt)\ncheck mass(belt) <= 100 g\ncheck safety_factor(belt) >= 2\n");
    assert!(m.checks.iter().all(|c| c.pass != Some(true)), "{:#?}", m.checks);
    let m = evaluate("part bar material PETG { p = box(60, 20, h: 3) }\nlet l = 60 mm\nfixed bar.p.side(-x)\nload 1 N at bar.p.top toward -z\nload (200*l) N at bar.p.top toward -z\ncheck safety_factor(bar) >= 2\n");
    assert!(m.checks.iter().all(|c| c.pass != Some(true)), "{:#?}", m.checks);
    let m = evaluate("part bar material c110 { p = box(60, 20, h: 3) }\nlet l = 60 mm\nheat 1 W in bar\nheat (200*l) W in bar\nambient 40 degC\ncheck temperature(bar) <= 75 degC\n");
    assert!(m.checks.iter().all(|c| c.pass != Some(true)), "{:#?}", m.checks);
}

/// `M12x1.5 tap` is drilled to 10.5.
#[test]
fn a_fine_thread_is_tapped() {
    let m = built("part b material al6082 {\n  a = box(30, 30, h: 20)\n  t = cut hole(M12x1.5 tap) on a.top through\n}\nhardware M12 cable gland x1 at b.t\ncheck volume(b) <= 18000 - 1728\ncheck volume(b) >= 18000 - 1736\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:#?}", m.checks);
    assert!(at(&m, "W0588").is_empty() && note(&m, "gland").contains("tapped M12x1.5"), "{:#?}", m.diags);
}

/// The floor of a pocket cut from below is its closed end.
#[test]
fn the_floor_is_the_closed_end() {
    let m = built("part a material pla {\n  b = box(60, 60, h: 30)\n  down = cut box(10, 10, h: 20) at {x: -20, y: -20, z: -5}\n  dent = cut cylinder(d: 3, h: 2) on down.floor\n}\ncheck volume(a) <= 108000 - 1500 - 14\ncheck volume(a) >= 108000 - 1500 - 15\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:#?}", m.checks);
}

const CAP: &str = "part wood material oak { b = box(40, 40, h: 20) at {x: 0, y: 0, z: -20} }\npart cap material pla {\n  a = box(40, 40, h: 6)\n  c = cut hole(d: 4) on a.top through\n  k = cut cone(d1: 4, d2: 7, h: 1.5) at {x: 0, y: 0, z: 4.5}\n}\n";

/// A flat head sits in a countersink cut by hand, and one that goes into thin air says so.
#[test]
fn wood_screws_stand_where_they_go() {
    let m = built(&format!("{CAP}hardware 3.5x16 wood screw x1 at cap.c\n"));
    assert!(m.diags.iter().all(|d| !matches!(d.code, "W0730" | "W0584" | "W0589")), "{:#?}", m.diags);
    let m = built("part house material pine {\n  b = box(200, 100, h: 200)\n  bay = cut box(160, 90, h: 180) at {x: 0, y: -10, z: 10}\n  back = cut hole(d: 5) on b.side(+y) at {x: 0, z: 170} through wall\n}\npart fence material pine { a = box(300, 18, h: 300) at {x: 0, y: 59, z: 0} }\nhardware 5x40 wood screw x1 at house.back\n");
    let w = m.diags.iter().find(|d| d.code == "W0730").unwrap_or_else(|| panic!("{:#?}", m.diags));
    assert!(w.message.contains("points away from `fence`"), "{}", w.message);
}

/// A cover over the heads of screws that go into a wall is no fault, whether the note says so or
/// the hole is held.
#[test]
fn screws_into_a_wall_may_be_covered() {
    let src = |more: &str| format!("part plate material steel {{\n  b = box(200, 8, h: 30) at {{x: 0, y: -4, z: 0}}\n  s = cut hole(d: 6.6) on b.side(-y) at {{x: 0, z: 15}} through\n}}\npart shelf material oak {{ b = box(200, 100, h: 30) at {{x: 0, y: -58, z: 0}} }}\nhardware 6x80 wood screw x1 at plate.s{more}\n");
    assert_eq!(at(&built(&src("")), "W0730").len(), 1);
    for more in [" \"into wall plugs\"", "\nfixed plate.s"] {
        let m = built(&src(more));
        assert!(at(&m, "W0730").is_empty(), "{more}: {:#?}", m.diags);
    }
}

/// A screw down a long bore, cut round its hole after it, has its head at the bottom.
#[test]
fn a_head_at_the_bottom_of_a_long_bore() {
    let m = built("part block material petg {\n  b = box(40, 40, h: 56)\n  s = cut hole(M3 clearance) at {x: 0, y: 0, z: 6} along -z through\n  reach = cut cylinder(d: 6.5, h: 50) at {x: 0, y: 0, z: 6}\n}\npart motor material al6061 {\n  b = box(40, 40, h: 20) at {x: 0, y: 0, z: -20}\n  t = cut hole(M3 tap, depth: 8) on b.top\n}\npart lid material petg { b = box(40, 40, h: 5) at {x: 0, y: 0, z: 56} }\nhardware M3x10 socket x1 at block.s\n");
    assert!(at(&m, "W0584").is_empty(), "{:#?}", m.diags);
    assert!(note(&m, "M3x10").contains("4 mm"), "{}", note(&m, "M3x10"));
}

/// A head with a part where it goes.
#[test]
fn a_buried_head_is_told() {
    let src = |z: f64| format!("part base material pla {{\n  b = box(60, 60, h: 20)\n  h = cut hole(M5 tap, depth: 15) on b.top\n}}\npart plate material pla {{\n  b = box(60, 60, h: 6) at {{x: 0, y: 0, z: 20}}\n  h = cut hole(M5 clearance) on b.top through\n}}\npart lid material pla {{ b = box(60, 60, h: 10) at {{x: 0, y: 0, z: {z}}} }}\nhardware M5x16 socket head cap screw x1 at plate.h\n");
    let m = built(&src(26.0));
    let w = m.diags.iter().find(|d| d.code == "W0584").unwrap_or_else(|| panic!("{:#?}", m.diags));
    assert!(w.message.contains("no room for the head") && w.message.contains("`lid`"), "{}", w.message);
    assert!(at(&built(&src(40.0)), "W0584").is_empty());
}

/// A pin straight across a tube's bore is no nick in the bore's wall; a fitting stands in the
/// thread it screws into.
#[test]
fn pins_and_fittings_are_no_faults() {
    let m = built("part socket material pla {\n  t = tube(od: 36, id: 28, h: 60)\n  pin = cut hole(d: 5.1) at {x: 0, y: -30, z: 30} along +y through\n}\npart spigot material pla {\n  s = cylinder(d: 27.7, h: 60)\n  pin = cut hole(d: 5.1) at {x: 0, y: -30, z: 30} along +y through\n}\nhardware 5x36 dowel pin x1 at spigot.pin\n");
    assert!(at(&m, "W0731").is_empty(), "{:#?}", m.diags);
    let m = built("part b material al6082 {\n  b = box(30, 30, h: 30)\n  f = cut hole(PC6-01 push fitting) at {x: 0, y: -15, z: 15} along +y\n  g = cut hole(G1/4x13 bsp thread) on b.top\n}\npart fit bought { seat = std.push_fitting(\"PC6-01\") at {x: 0, y: -15, z: 15} along -y }\npart plug bought { b = std.pipe_thread_g(\"G1/4\", l: 13) at {x: 0, y: 0, z: 17} }\n");
    assert!(at(&m, "W0520").is_empty() && at(&m, "W0585").is_empty(), "{:#?}", m.diags);
}

/// Where the things of the `n`th hardware line sit, and the way they point.
fn placed(m: &Model, n: usize) -> Vec<([f64; 3], [f64; 3])> {
    let r = |v: ploceus_geom::Vec3| [v.x, v.y, v.z].map(|x| (x * 100.0).round() / 100.0 + 0.0);
    m.hardware[n].placed.iter().map(|(_, f)| (r(f.origin), r(f.z))).collect()
}

/// A washer under the head lifts the screw by its own thickness.
#[test]
fn a_washer_lifts_the_head() {
    let of = |washer: &str| {
        let m = built(&format!("part bar material steel_s235 {{ p = box(60, 20, h: 3)\n  h = cut hole(d: 9) on p.top through }}\npart base material steel_s235 {{ b = box(60, 20, h: 20) at {{x: 0, y: 0, z: -20}}\n  t = cut hole(M8 tap, depth: 15) on b.top }}\nhardware M8x16 hex head screw x1 at bar.h{washer}\n"));
        placed(&m, 0)[0].0[2]
    };
    let up = of(" washer: head") - of("");
    assert!((1.5..=1.7).contains(&up), "{up}");
}

/// A pin in a hole drilled from outside the part sits in the material, in the middle of it.
#[test]
fn a_pin_sits_in_the_part_and_not_where_the_drill_began() {
    let m = built("part grip material PETG { b = cylinder(d: 34, h: 40)\n  p = cut hole(d: 5.1) at {x: -30, y: 0, z: 20} along +x through }\nhardware 5x34 dowel pin x1 at grip.p\n");
    let (o, z) = placed(&m, 0)[0];
    assert!((o[1], o[2]) == (0.0, 20.0) && z[0].abs() == 1.0, "{o:?} {z:?}");
    assert!((o[0].abs() - 17.0).abs() < 0.02 || o[0].abs() < 0.02, "{o:?}");
}

/// A rod on a ball at each end goes with both parts when the loop is put in a pose.
#[test]
fn a_rod_on_two_balls_goes_along_in_a_pose() {
    let src = "part base material PLA { b = box(20, 60, h: 5) at {x: -30, y: 0, z: -40} }\npart beam material PLA { b = box(50, 10, h: 4) at {x: 20, y: 0, z: 62} }\npart arm material PLA { b = box(50, 10, h: 4) at {x: 20, y: 0, z: -6} }\npart rod material PLA { r = cylinder(d: 4, h: 58) at {x: 30, y: 0, z: 1} }\nassembly {\n  beam hinge +y at {x: 0, y: 0, z: 60} range [-20, 20]\n  arm hinge +y at {x: 0, y: 0, z: 0}\n  rod ball at {x: 30, y: 0, z: 0} on arm\n  rod ball at {x: 30, y: 0, z: 60} on beam\n}\n";
    // (The rod stays upright: 2 + cos 20 - 2 sin 20 from the beam, one way or the other.)
    for (p, most) in [(20, 2.4), (-20, 2.4)] {
        let m = built(&format!("{src}check gap(rod, beam, pose: \"beam={p}\") <= {most}\ncheck gap(rod, beam, pose: \"beam={p}\") >= 2.1\n"));
        assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:#?}", m.checks);
    }
}

/// A few turns of a screw in a tapped metal hole.
#[test]
fn too_little_thread_in_metal_is_told() {
    let src = |l: u32| format!("part a material al6061 {{ b = box(40, 40, h: 20)\n  h = cut hole(M6 tap, depth: 15) on b.top }}\npart p material al6061 {{ b = box(40, 40, h: 8) at {{x: 0, y: 0, z: 20}}\n  h = cut hole(M6 clearance) on b.top through }}\nhardware M6x{l} socket head cap screw x1 at p.h\n");
    let m = built(&src(10));
    let w = m.diags.iter().find(|d| d.code == "W0582").unwrap_or_else(|| panic!("{:#?}", m.diags));
    assert!(w.message.contains("only 2 mm of thread in `a`") && w.fix.as_deref().unwrap_or("").contains("4 mm longer"), "{w:?}");
    assert!(at(&built(&src(16)), "W0582").is_empty());
}

/// Slips that agents make, and what is said to them.
#[test]
fn slips_are_named_for_what_they_are() {
    let two = "part a material PLA { b = box(40, 40, h: 10) }\npart c material PLA { b = box(40, 40, h: 10) at {x: 60, y: 0, z: 0} }\n";
    let own = said("part a material PLA {\n  b = box(40, 40, h: 10)\n  for h in [5, 10] {\n    h = cut hole(d: 4) on b.top at {x: h, y: 0} through\n  }\n}\n", "E0101");
    assert!(own.contains("`h` is what this `for` counts with"), "{own}");
    assert!(said(&format!("{two}assembly {{\n  let q = 5\n  c slide +z range [0, q]\n}}\n"), "E0102").contains("does not go inside `assembly`"));
    assert!(said(&format!("param n = 4 step 2 in 2..8\n{two}"), "E0102").contains("`step` stands right behind the range"));
    assert!(said("param on = 1\npart a material PLA {\n  b = box(40, 40, h: 10)\n  if on > 0 { h = cut hole(d: 4) on b.top through }\n}\n", "E0101").contains("for i in 1..1 if on > 0"));
}

/// What those say to write does build: lines made or not by a param; a hardware line's note before
/// its nut; a choice in the brackets of a name.
#[test]
fn lines_by_a_condition_and_a_note_before_the_nut() {
    for (on, faces) in [(0, 16000.0), (1, 15874.3)] {
        let m = built(&format!("param on = {on} in 0..1\npart a material PLA {{\n  b = box(40, 40, h: 10)\n  for i in 1..1 if on > 0 {{ h = cut hole(d: 4) on b.top through }}\n}}\ncheck volume(a) >= {} mm3\ncheck volume(a) <= {} mm3\n", faces - 1.0, faces + 1.0));
        assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:#?}", m.checks);
    }
    let m = built("part a material PLA { b = box(40, 40, h: 10)\n  h = cut hole(M4 clearance) on b.top through }\nhardware M4x16 socket head cap screw x1 at a.h \"holds it\" nut: hex\n");
    assert!(note(&m, "M4x16").contains("held by a hex nut"));
    let m = built("for i in 1..2 { part s[i] material PLA { b = box(10, 10, h: 10) at {x: i * 30, y: 0, z: 0} } }\nfor i in 1..2 { check gap(s[i], s[if i == 1 then 2 else 1]) >= 19.9 }\n");
    assert!(m.checks.len() == 2 && m.checks.iter().all(|c| c.pass == Some(true)), "{:#?}", m.checks);
}

/// A drafted box's flat sides touch the cones of its corners along one line each: its outlines
/// take rounds and chamfers at whatever size, and lose what they should.
#[test]
fn a_drafted_box_takes_rounds_at_both_ends() {
    for (r, d, h) in [(12.0, 11.0, 25.0), (10.0, 11.0, 25.0), (12.0, 3.0, 25.0), (9.0, 5.0, 40.0), (8.0, 5.0, 30.0)] {
        let box_ = |more: &str| {
            let m = built(&format!("part a material petg {{\n  b = rounded_box(110, 80, h: {h}, r: {r}) draft {d}\n{more}}}\n"));
            assert!(m.diags.iter().all(|d| !d.code.starts_with('E')), "r {r} draft {d} h {h}: {:#?}", m.diags);
            ploceus_kernel::body_volume(m.parts[0].body.as_ref().unwrap())
        };
        let whole = box_("");
        // The corner cut off along the outline: a triangle with sides 1, leaning in by the draft,
        // carried round at its own middle.
        let a = (90.0f64 - d).to_radians();
        let (area, inn) = (0.5 * a.sin(), (1.0 + a.cos()) / 3.0);
        let round = 2.0 * (110.0 - 2.0 * r) + 2.0 * (80.0 - 2.0 * r) + std::f64::consts::TAU * (r - inn);
        let lost = whole - box_("  e = chamfer b.bottom.edges 1\n");
        assert!((lost - area * round).abs() < 0.01 * area * round, "r {r} draft {d} h {h}: {lost} for {}", area * round);
        box_("  e = fillet b.bottom.edges 1\n  t = fillet b.top.edges 1\n");
    }
}

/// A slanted cut through a cone's very point: it was left whole, without a word.
#[test]
fn a_cone_is_cut_through_its_point() {
    for deg in [5.0f64, 15.0, 25.0] {
        let a = deg.to_radians();
        let m = built(&format!("part a material petg {{\n  b = cone(d1: 40, d2: 0, h: 40)\n  c = cut box(200, 200, h: 100) at {{x: 0, y: 0, z: 40}} along [{}, 0, {}]\n}}\n", a.cos(), a.sin()));
        // Each level's disc keeps what is short of a line `c` of its radius out.
        let c = 2.0 * a.tan();
        let kept = 0.5 + (c.asin() + c * (1.0 - c * c).sqrt()) / std::f64::consts::PI;
        let want = std::f64::consts::PI * 400.0 * 40.0 / 3.0 * kept;
        let got = ploceus_kernel::body_volume(m.parts[0].body.as_ref().unwrap());
        assert!((got - want).abs() < 1e-6 * want, "{deg}: {got} for {want}, {:#?}", m.diags);
    }
}
