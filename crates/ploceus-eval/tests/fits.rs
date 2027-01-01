//! Snap fits, parts printed in place, balls let go, and screws into threaded holes: what the
//! build says of them.

use ploceus_eval::evaluate;

fn notes(m: &ploceus_eval::Model) -> String {
    m.notes.join("\n")
}
fn codes(m: &ploceus_eval::Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}

/// A box with a ridge round the outside near its top, and a cover whose skirt reaches past it
/// with a matching bead inside: pushed off upward, only the 0.4 mm bead passes the ridge.
const SNAP_COVER: &str = r#"
part case material PLA {
  body   = box(40, 30, h: 12)
  cavity = cut pocket(inset: 2, depth: 10) on body.top
  ridge  = add box(41, 31, h: 1) at {x: 0, y: 0, z: 9}
  bore   = cut box(40, 30, h: 1) at {x: 0, y: 0, z: 9}
}
part cover material PLA {
  top   = box(44, 34, h: 2) at {x: 0, y: 0, z: 12}
  skirt = add box(44, 34, h: 5) at {x: 0, y: 0, z: 7}
  hollow = cut box(41.2, 31.2, h: 5) at {x: 0, y: 0, z: 7}
  bead  = add box(41.2, 31.2, h: 0.8) at {x: 0, y: 0, z: 7.5}
  gap   = cut box(40.4, 30.4, h: 0.8) at {x: 0, y: 0, z: 7.5}
}
"#;

#[test]
fn a_cover_that_snaps_on_is_a_snap_not_locked() {
    let m = evaluate(SNAP_COVER);
    assert!(!codes(&m).contains(&"W0577"), "{:?}\n{}", codes(&m), notes(&m));
    assert!(notes(&m).contains("snaps: `cover` comes off `case` up past a catch"), "{}", notes(&m));
    // Its skirt of 1.4 mm (1.8 at the bead alone) bends 0.3 mm over 4 mm: 1.5 x 1.4 x 0.3 / 16, about 4%.
    assert!(notes(&m).contains("`cover`, is about 1.4 mm thick from there on and runs 4 mm along the push") && notes(&m).contains("strains it about 4%"), "{}", notes(&m));
    assert!(!codes(&m).contains(&"W0585"), "{:?}", codes(&m));
    // The same catch on a skirt 4.4 mm thick: too stiff to bend past it.
    let stiff = SNAP_COVER.replace("top   = box(44, 34, h: 2)", "top   = box(50, 40, h: 2)").replace("skirt = add box(44, 34, h: 5)", "skirt = add box(50, 40, h: 5)");
    let m = evaluate(&stiff);
    let w = m.diags.iter().find(|d| d.code == "W0585").expect("too stiff");
    assert!(w.message.contains("`cover` is too stiff") && w.message.contains("4.4 mm thick"), "{}", w.message);
}

#[test]
fn a_spinner_floating_over_flat_gaps_fails_printed_in_place() {
    let src = r#"
part hub material PLA {
  bottom = cylinder(d: 26, h: 2)
  core   = add cylinder(d: 20, h: 7) on bottom.top
  top    = add cylinder(d: 26, h: 2) on core.top
}
part ring material PLA {
  body = cylinder(d: 50, h: 6) at {x: 0, y: 0, z: 2.5}
  bore = cut cylinder(d: 20.8, h: 6) on body.top through
}
"#;
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0577").expect("locked");
    assert!(w.message.contains("lies flat over `ring`") && w.message.contains("fuses"), "{}", w.message);
    assert!(w.message.contains("`ring` starts 2.5 mm above the bed"), "{}", w.message);
}

#[test]
fn a_hinged_lid_hook_that_passes_a_ridge_snaps() {
    // The hook hangs 0.6 mm under the front ridge; the lid's front is 60 mm from the hinge, so
    // a few degrees of the sweep carry it past.
    let src = r#"
part box material PLA {
  body   = box(60, 60, h: 30)
  cavity = cut pocket(inset: 2, depth: 28) on body.top
  ridge  = add box(30, 1, h: 1.5) at {x: 0, y: -30.5, z: 26}
}
part lid material PLA {
  plate = box(60, 60, h: 2) at {x: 0, y: 0, z: 30}
  arm   = add box(30, 1.2, h: 6) at {x: 0, y: -31.6, z: 25}
  hook  = add box(30, 0.6, h: 1) at {x: 0, y: -30.7, z: 25}
}
assembly {
  lid hinge -x at {y: 30, z: 31} range [0, 100]
}
"#;
    let m = evaluate(src);
    assert!(notes(&m).contains("snaps past `box`"), "{}\n{:?}", notes(&m), codes(&m));
    assert!(!codes(&m).contains(&"W0570"), "{:?}", codes(&m));
}

#[test]
fn a_marble_on_a_ramp_rolls_down_it() {
    let src = r#"
part ramp material PLA {
  base  = box(120, 30, h: 4)
  slope = add polygon([-60, 4], [60, 4], [-60, 24], h: 30) at {x: 0, y: -15, z: 0} along +y
  stop  = add box(4, 30, h: 20) on base.top at {x: 58}
}
part marble reference {
  m = sphere(d: 16) at {x: -40, y: 0, z: 29}
}
"#;
    let m = evaluate(src);
    let n = notes(&m);
    assert!(n.contains("drops: `marble`, let go where it is modelled, does not stay"), "{n}");
    assert!(n.contains("`ramp.stop`") || n.contains("`ramp.base`"), "{n}");
}

#[test]
fn screws_bite_in_a_threaded_hole_of_their_size() {
    let src = r#"
part plate material PLA {
  body  = box(40, 40, h: 4) at {x: 0, y: 0, z: 10}
  holes = cut hole(M3 clearance) on body.top at corners(30, 30) through
}
part motor reference {
  body  = box(40, 40, h: 10)
  taps  = cut hole(d: 3, depth: 4.5) on body.top at corners(30, 30)
}
"#;
    let m = evaluate(src);
    assert!(!codes(&m).contains(&"W0521"), "{:?}", codes(&m));
    assert!(notes(&m).contains("first bite into `motor` 4 mm below"), "{}", notes(&m));
}

/// Every complete design in the agent's skill docs (a fenced block with a `part`) builds with no
/// errors (designs in several files, which `use` others, are left to their own tests), and the
/// print-in-place hinged box builds with no warnings at all.
#[test]
#[ignore = "nightly: every example of the skills, with all its checks"]
fn skill_examples_build() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../agent-eval/kit/skills");
    let mut seen = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path().join("SKILL.md");
        let Ok(doc) = std::fs::read_to_string(&p) else { continue };
        // (Every second piece between fences is code: ``` or ```weave.)
        for code in doc.split("\n```").skip(1).step_by(2) {
            let Some((lang, code)) = code.split_once('\n') else { continue };
            if !matches!(lang.trim(), "" | "weave") {
                continue;
            }
            // Whole designs only: fragments refer to parts and values they leave out.
            if !code.lines().any(|l| l.starts_with("part ")) || code.contains("built in ") || code.contains("use \"") || code.contains("import(") || code.contains("…") || code.contains("...") {
                continue;
            }
            let m = evaluate(code);
            if code.contains("print-in-place hinge") || code.contains("half a turn lays the lid") {
                assert!(m.diags.is_empty(), "{}: {:?}", p.display(), m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
                assert!(notes(&m).contains("print in place: `lid` and `box`"), "{}", notes(&m));
            }
            let errs: Vec<String> = m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error || !code.contains("warns")).map(|d| format!("{} {}", d.code, d.message)).collect();
            assert!(errs.is_empty(), "{}: {errs:?}\n{code}", p.display());
            seen += 1;
        }
    }
    assert!(seen > 0);
}

#[test]
fn snap_hooks_are_sized_and_pointed() {
    let base = "part lid material PLA {\n  plate = box(40, 30, h: 2)\n  hooks = add snap_hook(w: 8, overlap: 0.8) on plate.bottom at {x: 0, y: 12} toward +y\n}\n";
    let m = evaluate(base);
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let f = &m.parts[0].features[1];
    // 1.5 t y / L^2 <= 2%: L >= sqrt(75 * 1.6 * 0.8) = 9.8, rounded up to 10.
    assert!(f.summary.contains("arm 1.6x10 overlap 0.8 (1.9% strain)"), "{}", f.summary);
    // The hook reaches 0.8 toward +y past the arm's front, at y = 12.
    let (lo, hi) = m.parts[0].body.as_ref().unwrap().bounds().unwrap();
    assert!((hi.y - 15.0).abs() < 1e-6 && (lo.z - (-10.0 - 0.4 - 0.8 / 30f64.to_radians().tan())).abs() < 1e-6, "{lo:?} {hi:?}");
    let short = base.replace("overlap: 0.8)", "overlap: 0.8, l: 6)");
    let m = evaluate(&short);
    assert!(m.diags.iter().any(|d| d.code == "E0577" && d.message.contains("strains 5.3%")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let unpointed = base.replace(" toward +y", "");
    let m = evaluate(&unpointed);
    assert!(m.diags.iter().any(|d| d.code == "E0577" && d.message.contains("needs `toward`")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

#[test]
fn wheels_that_do_not_reach_below_the_body_drag() {
    let car = |axle_z: f64| format!(
        "part body material PLA {{\n  b = box(60, 30, h: 20)\n}}\npart w1 material PLA {{\n  w = cylinder(d: 20, h: 4) at {{x: -18, y: 19, z: {axle_z}}} along +y\n}}\npart w2 material PLA {{\n  w = cylinder(d: 20, h: 4) at {{x: 18, y: 19, z: {axle_z}}} along +y\n}}\nassembly {{\n  w1 hinge +y at {{x: -18, z: {axle_z}}} range [0, 360]\n  w2 hinge +y at {{x: 18, z: {axle_z}}} range [0, 360]\n}}\n"
    );
    let m = evaluate(&car(10.0));
    assert!(m.notes.iter().any(|n| n.starts_with("wheels:") && n.contains("but `body` reaches it too")), "{:?}", m.notes);
    let m = evaluate(&car(8.0));
    assert!(m.notes.iter().any(|n| n.starts_with("wheels:") && n.contains("nothing else reaches it")), "{:?}", m.notes);
}

#[test]
fn print_says_which_side_lies_on_the_bed() {
    let m = evaluate("part a material PLA print: flipped {\n  b = box(10, 10, h: 10)\n}\n");
    assert_eq!(m.errors(), 0, "`print: flipped` is upside down");
    let m = evaluate("part a material PLA print: y {\n  b = box(10, 10, h: 10)\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0108" && d.message.contains("is not a side")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    // A ring floating round a pin: printed on two different sides, it cannot print together.
    let src = "part base material PLA print: -y {\n  plate = box(30, 30, h: 3)\n  pin = add cylinder(d: 6, h: 12) on plate.top\n  head = add cylinder(d: 12, h: 2) at {x: 0, y: 0, z: 15}\n}\npart ring material PLA print: -z {\n  r = cylinder(d: 20, h: 4) at {x: 0, y: 0, z: 6}\n  bore = cut cylinder(d: 7, h: 4) at {x: 0, y: 0, z: 6}\n}\n";
    let m = evaluate(src);
    assert!(m.diags.iter().any(|d| d.code == "W0577" && d.message.contains("printed together they lie the same way")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    // Both on -y: turned, the plate's -y edge is the bed and the ring's message says so.
    let m = evaluate(&src.replace("print: -z", "print: -y"));
    assert!(m.diags.iter().any(|d| d.code == "W0577" && d.message.contains("(printed on its -y side)")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

#[test]
fn a_part_with_another_moves_with_it() {
    let src = "part a material PLA {\n  b = box(10, 10, h: 10)\n}\npart c material PLA {\n  b = box(4, 4, h: 4) at {x: 0, y: 0, z: 10}\n}\nassembly {\n  a slide +z range [0, 5]\n}\n";
    let m = evaluate(src);
    assert!(m.diags.iter().any(|d| d.code == "W0570" && d.message.contains("runs into `c`")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let m = evaluate(&src.replace("range [0, 5]\n", "range [0, 5]\n  c with a\n"));
    assert_eq!(m.diags.iter().filter(|d| d.code.starts_with('W') || d.code.starts_with('E')).count(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert!(m.notes.iter().any(|n| n.contains("`a` slide along +z, 0..5 mm: moves freely")), "{:?}", m.notes);
    let m = evaluate(&src.replace("  a slide +z range [0, 5]\n", "  c with a\n"));
    assert!(m.diags.iter().any(|d| d.code == "E0576" && d.message.contains("`a` does not move")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

#[test]
fn a_dropped_part_is_placed_where_it_rests() {
    let src = "part stand material PLA {\n  body = rounded_box(90, 70, h: 30, r: 6)\n  slot = cut box(84, 12, h: 30) at {x: 0, y: 5, z: 14} tilt 20 toward +y\n}\npart phone reference dropped {\n  ph = box(78, 9, h: 160) at {x: 0, y: 9, z: 25} tilt 20 toward +y\n}\ncheck tip_angle(stand, with: phone) >= 10 deg\n";
    let m = evaluate(src);
    // A held phone with no socket modelled (W0549), and its weight a guess (W0732); nothing about the drop.
    assert_eq!(m.diags.iter().map(|d| d.code).collect::<Vec<_>>(), ["W0549", "W0732"], "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert!(m.notes.iter().any(|n| n.starts_with("dropped: `phone` falls") && n.contains("rests on `stand.slot`")), "{:?}", m.notes);
    // It fell into the slot: its foot is below the stand's top.
    let lo = m.parts[1].body.as_ref().unwrap().bounds().unwrap().0;
    assert!(lo.z < 20.0, "{lo:?}");
    // Modelled inside the stand, it is refused.
    let m = evaluate(&src.replace("y: 9, z: 25", "y: 0, z: 10"));
    assert!(m.diags.iter().any(|d| d.code == "E0541"), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

#[test]
fn a_cut_by_coordinates_leans_its_top_the_way_it_says() {
    let src = "part a material PLA {\n  body = box(100, 100, h: 60)\n  c = cut box(10, 10, h: 30) at {x: -20, y: 0, z: 20} tilt 30 toward +y\n}\n";
    let m = evaluate(src);
    let r = &m.parts[0].features[1];
    // Standing at z 20 and reaching up, its top end moves to +y (as an added box's does).
    assert!(r.summary.contains("tilt 30 toward +y"), "{}", r.summary);
    let probe = ploceus_geom::v3(-20.0, 15.0, 45.0);
    let b = m.parts[0].body.as_ref().unwrap();
    assert!(ploceus_kernel::ray_hits(b, probe, ploceus_geom::v3(0.31, 0.52, 0.795).normalized()).len() % 2 == 0, "the cut's top end is at +y");
}

#[test]
fn something_set_deep_in_a_pocket_cannot_be_lifted_out() {
    let src = "part org material PLA {\n  body = box(90, 70, h: 40)\n  pod  = cut box(55, 50, depth: 30) on body.top\n}\npart case reference {\n  c = box(50, 45, h: 22) at {x: 0, y: 0, z: 10}\n}\n";
    let m = evaluate(src);
    assert!(m.diags.iter().any(|d| d.code == "W0544" && d.message.contains("top 8 mm below the rim")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    // Finger notches down past its top on two opposite sides let it out.
    let m = evaluate(&src.replace("on body.top\n}", "on body.top\n  notch = cut box(20, 70, depth: 22) on body.top\n}"));
    assert!(!codes(&m).contains(&"W0544"), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    // Modelled in the air above the pocket it is falling, not stored: not checked.
    let m = evaluate(&src.replace("z: 10}", "z: 14}"));
    assert!(!codes(&m).contains(&"W0544"), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

#[test]
fn a_plug_must_reach_its_port() {
    let src = "part stand material PLA {\n  body = box(100, 60, h: 30)\n  slot = cut box(80, 12, depth: 15) on body.top\n}\npart phone reference {\n  ph  = box(76, 9, h: 150) on stand.slot.floor\n  usb = cut port(9, 3.2) on ph.bottom\n}\n";
    let m = evaluate(src);
    assert!(m.diags.iter().any(|d| d.code == "W0545" && d.message.contains("`stand` is in the way")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    // Straight down through the bottom, the plug meets the table the stand is on.
    let through = src.replace("on body.top\n}", "on body.top\n  plug = cut box(16, 12, depth: 15) on slot.floor\n}");
    let m = evaluate(&through);
    assert!(m.diags.iter().any(|d| d.code == "W0545" && d.message.contains("the table is in the way")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    // Raised: room for the plug under the port and a groove for its cable out to the back.
    let fixed = src.replace("h: 30)", "h: 55)").replace("on body.top\n}", "on body.top\n  plug = cut box(16, 12, depth: 32) on slot.floor\n  lead = cut box(8, 40, h: 10) on body.bottom at {x: 0, y: -15}\n}");
    let m = evaluate(&fixed);
    assert_eq!(m.diags.len(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    // Out through a tunnel in the back wall instead of a groove from below: the plug on the
    // cable's other end cannot be threaded through it.
    let tunnel = fixed.replace("lead = cut box(8, 40, h: 10) on body.bottom at {x: 0, y: -15}", "lead = cut box(8, 8, depth: 40) on body.side(+y) at {z: 12}");
    let m = evaluate(&tunnel);
    assert!(m.diags.iter().any(|d| d.code == "W0554" && d.message.contains("closed all round")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

#[test]
fn a_box_sized_by_axis_is_the_same_however_it_is_placed() {
    let ext = |m: &ploceus_eval::Model, k: usize| m.parts[0].features[k].extent.unwrap();
    // Lying along +y: still 2 wide, 60 deep, 3 tall.
    let m = evaluate("part a material PLA {\n  body = box(100, 100, h: 10)\n  bar = add box(x: 2, y: 60, z: 3) at {x: 0, y: -30, z: 11.5} along +y\n}\n");
    let (lo, hi) = ext(&m, 1);
    assert!(((hi.x - lo.x) - 2.0).abs() < 1e-6 && ((hi.y - lo.y) - 60.0).abs() < 1e-6 && ((hi.z - lo.z) - 3.0).abs() < 1e-6, "{lo:?} {hi:?}");
    // On a side face: a flat tab, 14 wide, sticking 12 out, 3 thick.
    let m = evaluate("part a material PLA {\n  body = box(60, 40, h: 20)\n  tab = add box(x: 14, y: 12, z: 3) on body.side(-y) at {x: 0, z: 1.5}\n}\n");
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let (lo, hi) = ext(&m, 1);
    assert!(((hi.x - lo.x) - 14.0).abs() < 1e-6 && ((hi.y - lo.y) - 12.0).abs() < 1e-6 && ((hi.z - lo.z) - 3.0).abs() < 1e-6 && lo.z.abs() < 1e-6, "{lo:?} {hi:?}");
    // Tilted, its axes are not the world's: refused, with the way out.
    let m = evaluate("part a material PLA {\n  body = box(60, 40, h: 20)\n  t = add box(x: 4, y: 4, z: 10) on body.top tilt 20 toward +x\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0329"), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

#[test]
fn points_go_on_the_faces_they_lie_on() {
    let src = "part a material PLA {\n  body = box(100, 40, h: 10)\n  tabs = add box(16, 12, h: 4) on body.top at [{x: -40}, {x: 40}]\n  holes = cut hole(d: 3) on tabs.top at tabs through\n}\n";
    let m = evaluate(src);
    assert!(!codes(&m).contains(&"W0515"), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert!(m.parts[0].features[2].summary.contains("x2"), "{}", m.parts[0].features[2].summary);
}

#[test]
fn an_empty_holder_is_noted_until_something_or_a_check_fills_it() {
    let empty = |src: &str| evaluate(src).notes.iter().any(|n| n.code == "N0101" && n.contains("`org.pod`"));
    let src = "part org material PLA {\n  body = box(80, 60, h: 40)\n  pod = cut box(50, 40, depth: 30) on body.top\n}\n";
    assert!(empty(src));
    assert!(!empty(&format!("{src}check volume(org.pod) >= 50 ml\n")));
    assert!(!empty(&format!("{src}part thing reference {{\n  t = box(40, 30, h: 35) on org.pod.floor\n}}\n")));
}

#[test]
fn a_build_with_an_error_says_its_digest_is_partial() {
    let m = evaluate("part a material PLA {\n  body = box(20, 20, h: 5)\n  c = cut box(5, 5, depth: 2) on body.sid(+x)\n}\n");
    let d = ploceus_eval::digest(&m, "", "x.weave");
    assert!(d.contains("\npartial: "), "{d}");
}

#[test]
fn plugs_in_checks_a_port() {
    let base = "part stand material PLA {\n  body = box(100, 60, h: 30)\n  slot = cut box(80, 12, depth: 15) on body.top\n}\npart phone reference {\n  ph  = box(76, 9, h: 150) on stand.slot.floor\n  usb = cut port(9, 3.2) on ph.bottom\n}\n";
    let m = evaluate(&format!("{base}check plugs_in(phone.usb)\n"));
    assert_eq!(m.checks[0].pass, Some(false), "{:?}", m.checks[0]);
    assert!(m.checks[0].detail.contains("`stand` is in the way"), "{:?}", m.checks[0]);
    // Not a port: says how to write one.
    let m = evaluate(&format!("{base}check plugs_in(phone.ph)\n"));
    assert_eq!(m.checks[0].pass, None);
    assert!(m.checks[0].detail.contains("is not a `port`"), "{:?}", m.checks[0]);
}

#[test]
fn a_look_is_counted_to_judge_not_passed() {
    let src = "part p material PLA {\n  body = box(10, 10, h: 5)\n}\ncheck single_solid(p)\ncheck looks(\"a soft rounded pebble\")\n";
    let m = evaluate(src);
    assert_eq!(m.checks[1].look.as_deref(), Some("a soft rounded pebble"));
    let d = ploceus_eval::digest(&m, src, "x.weave");
    assert!(d.contains("1 check pass; 1 look to judge in the picture"), "{d}");
    assert!(d.contains("  look  looks("), "{d}");
    assert!(d.contains("then write what you see as `seen:`"), "{d}");
    // Judged: what the views show, written down.
    let m = evaluate(&src.replace("pebble\")", "pebble\", seen: \"front: a plain square block with sharp corners\")"));
    assert!(!m.checks[1].detail.contains("`seen:`"));
}

#[test]
fn visible_measures_what_covers_a_face() {
    let src = "part stand material PLA {\n  body = box(100, 30, h: 40)\n  slot = cut box(80, 12, depth: 15) on body.top\n}\npart phone reference {\n  ph = box(76, 9, h: 150) on stand.slot.floor\n}\ncheck visible(phone.ph.side(-y)) >= 90\n";
    let m = evaluate(src);
    // 15 mm of the 150 mm tall front is down in the slot, behind the stand's front wall.
    assert_eq!(m.checks[0].pass, Some(true), "{:?}", m.checks[0]);
    assert!(m.checks[0].detail.contains("`stand` covers 9%") || m.checks[0].detail.contains("`stand` covers 10%"), "{:?}", m.checks[0]);
}

/// A flap hinged on a block's edge, lying on its top at 0° and opened to 90°: it rests on the
/// block at 0°, but nothing stops it at 90°, where it swings on.
#[test]
fn a_hinge_with_nothing_at_one_end_says_so() {
    let src = r#"
part block material PLA {
  body = box(40, 40, h: 10)
}
part flap material PLA {
  plate = box(40, 40, h: 2) at {x: 0, y: 0, z: 10}
}
assembly {
  flap hinge -x at {y: 20, z: 10} range [0, 90]
}
"#;
    let m = evaluate(src);
    let n = notes(&m);
    assert!(n.contains("moves freely, hits nothing; nothing stops it at 90°: it swings on past it"), "{n}");
}
