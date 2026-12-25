//! The printing side of a design (TODO section 8): print orientation (`print: -y`,
//! `print: auto`), overhangs, bridges and islands at that orientation, fits sized for the
//! printer and material, first-layer problems, mass and filament, and plates.

use ploceus_eval::printing::analyse::Kind;
use ploceus_eval::printing::{How, PartPrint};
use ploceus_eval::{Model, digest, evaluate};
use ploceus_eval_testmods::timing;

fn print<'a>(m: &'a Model, part: &str) -> &'a PartPrint {
    m.prints.iter().find(|p| p.part == part).unwrap_or_else(|| panic!("no print for {part}"))
}

fn codes(m: &Model) -> Vec<&'static str> {
    m.diags.iter().map(|d| d.code).collect()
}

fn summary<'a>(m: &'a Model, part: &str, feat: &str) -> &'a str {
    &m.parts.iter().find(|p| p.name == part).unwrap().features.iter().find(|f| f.name == feat).unwrap().summary
}

const TEE: &str = "part tee material PLA {\n  stem = box(10, 10, h: 30)\n  arm = add box(40, 10, h: 5) on stem.top\n}\n";

// ---------------------------------------------------------------- 8.3 overhangs, bridges, islands

#[test]
fn a_tee_needs_support_under_both_arms_as_modelled() {
    let m = evaluate(TEE);
    let pp = print(&m, "tee");
    assert_eq!(pp.how, How::Modelled);
    assert_eq!(pp.side, "-z");
    // Two ledges 15 x 10 mm each side of the stem, one face: 300 mm², 15 mm out.
    assert!((pp.analysis.support - 300.0).abs() < 1e-6, "{}", pp.analysis.support);
    assert_eq!(pp.analysis.issues.len(), 1);
    let i = &pp.analysis.issues[0];
    assert_eq!(i.face, "arm.bottom");
    assert_eq!(i.kind, Kind::Ledge { reach: 15.0 });
    assert!((pp.analysis.contact - 100.0).abs() < 1e-6);
    assert_eq!(pp.analysis.size, [40.0, 10.0, 35.0]);
    // Not a printing design yet (no printer, no `print:`): a note, no warning, and the note
    // says which side needs none.
    assert!(!codes(&m).contains(&"W0751"), "{:?}", codes(&m));
    let d = digest(&m, TEE, "t.weave");
    assert!(d.contains("note[N0604] print: `tee` lies on its -z side as modelled: 40 x 10 x 35 mm, 100 mm² on the bed; needs support under 1 face (300 mm²): `arm.bottom` a flat underside sticking out 15 mm over nothing"), "{d}");
    assert!(d.contains("lying on its -y side it needs 0 mm² (`print: -y`, or `print: auto` to pick)"), "{d}");
}

#[test]
fn with_a_printer_the_overhang_is_a_warning_whose_fix_builds_clean() {
    let src = format!("printer {{ material: PLA }}\n{TEE}check printable(tee)\n");
    let m = evaluate(&src);
    let w = m.diags.iter().find(|d| d.code == "W0751").expect("W0751");
    assert!(w.message.contains("`arm.bottom`") && w.message.contains("300 mm²"), "{}", w.message);
    let fix = w.fix.clone().unwrap();
    assert!(fix.contains("`part tee print: -y {`"), "{fix}");
    assert_eq!(m.checks[0].pass, Some(false), "{}", m.checks[0].detail);
    assert!(m.checks[0].detail.contains("`print: -y`"), "{}", m.checks[0].detail);
    // The fix as written: turned on its side it needs nothing, and the check passes.
    let fixed = src.replace("part tee material PLA {", "part tee material PLA print: -y {");
    let m = evaluate(&fixed);
    assert!(!codes(&m).iter().any(|c| c.starts_with("W075")), "{:?}", m.diags);
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    assert_eq!(print(&m, "tee").how, How::Written);
    assert_eq!(print(&m, "tee").analysis.support, 0.0);
}

#[test]
fn a_tunnel_ceiling_bridges_its_width() {
    let src = |w: f64| format!("printer {{ material: PETG }}\npart arch {{\n  body = box(40, 30, h: 20)\n  tunnel = cut box(x: 40, y: {w}, z: 10) on body.side(-x) through\n}}\n");
    let m = evaluate(&src(8.0));
    let pp = print(&m, "arch");
    assert!(pp.analysis.issues.is_empty(), "{:?}", pp.analysis.issues);
    assert_eq!(pp.analysis.bridges.len(), 1);
    assert_eq!(pp.analysis.bridges[0].kind, Kind::Bridge { span: 8.0 });
    // PETG spans 15 mm: a 20 mm tunnel is a warning, its fix narrows it or turns the part.
    let m = evaluate(&src(20.0));
    let pp = print(&m, "arch");
    assert_eq!(pp.analysis.issues[0].kind, Kind::Bridge { span: 20.0 });
    let w = m.diags.iter().find(|d| d.code == "W0752").expect("W0752");
    assert!(w.message.contains("bridging 20 mm, more than the 15 mm"), "{}", w.message);
    // Standing on its end the tunnel is a straight shaft up: nothing to bridge.
    // Turned so the tunnel's 10 mm height is the span, or standing on end: no long bridge.
    let fix = w.fix.as_deref().unwrap();
    assert!(fix.contains("(0 mm² of support there)"), "{fix}");
    let side = fix.split("print: ").nth(1).unwrap().split(' ').next().unwrap();
    let m = evaluate(&src(20.0).replace("part arch {", &format!("part arch print: {side} {{")));
    assert!(!codes(&m).contains(&"W0752"), "{:?}", m.diags);
}

#[test]
fn a_post_hanging_from_a_ceiling_is_an_island() {
    let src = "printer { material: PLA }\npart arch {\n  body = box(40, 20, h: 20)\n  tunnel = cut box(x: 40, y: 10, z: 10) on body.side(-x) through\n  drip = add cylinder(d: 4, h: 3) on tunnel.side(+z)\n}\n";
    let m = evaluate(src);
    let pp = print(&m, "arch");
    assert_eq!(pp.analysis.islands, 1);
    let island = pp.analysis.issues.iter().find(|i| i.kind == Kind::Island).unwrap();
    assert_eq!(island.face, "drip.top");
    // Its height: the tunnel's ceiling (z 15) less the 3 mm drip.
    assert!((island.height - 12.0).abs() < 1e-6, "{}", island.height);
    let w = m.diags.iter().find(|d| d.code == "W0750").expect("W0750");
    assert!(w.message.contains("an island that starts in mid-air"), "{}", w.message);
}

#[test]
fn a_ball_bottom_held_up_is_an_island_and_a_ball_on_the_bed_a_small_foot() {
    // A ball on a stalk from a wall: its lowest point hangs in air.
    let src = "printer { material: PLA }\npart lolly {\n  wall = box(5, 20, h: 40)\n  stalk = add cylinder(d: 3, h: 10) on wall.side(+x) at {z: 20}\n  ball = add sphere(d: 10) on stalk.top\n}\n";
    let m = evaluate(src);
    let pp = print(&m, "lolly");
    assert!(pp.analysis.islands >= 1, "{:?}", pp.analysis.issues);
    let src = "printer { material: PLA }\npart ball {\n  b = sphere(d: 20) at {x: 0, y: 0, z: 10}\n}\n";
    let m = evaluate(src);
    assert!(codes(&m).contains(&"W0754"), "{:?}", m.diags);
    assert!(print(&m, "ball").analysis.contact < 1.0);
}

#[test]
fn a_45_degree_flare_prints_and_a_steeper_one_does_not() {
    // The underside of a revolve cone: half angle sets the slope.
    let cone = |d1: f64| format!("printer {{ material: PLA }}\npart cup {{\n  base = cylinder(d: 10, h: 2)\n  flare = add cone(d1: 10, d2: {d1}, h: 10) on base.top\n}}\n");
    // 10 -> 30 over 10 mm: the side leans out 45 degrees.
    let m = evaluate(&cone(30.0));
    assert!(print(&m, "cup").analysis.issues.is_empty(), "{:?}", print(&m, "cup").analysis.issues);
    // 10 -> 40 over 10 mm: 56 degrees from upright, it needs support.
    let m = evaluate(&cone(40.0));
    let i = &print(&m, "cup").analysis.issues;
    assert_eq!(i.len(), 1, "{i:?}");
    assert_eq!(i[0].face, "flare.side");
    assert_eq!(i[0].kind, Kind::Overhang { deg: 56.0 });
}

#[test]
fn a_big_level_hole_needs_turning_and_a_small_one_bridges() {
    let src = |d: f64| format!("printer {{ material: PLA }}\npart block {{\n  body = box(30, 30, h: 30)\n  bore = cut hole(d: {d}) on body.side(-y) through\n}}\n");
    let m = evaluate(&src(6.0));
    assert!(print(&m, "block").analysis.issues.is_empty());
    let m = evaluate(&src(16.0));
    let i = &print(&m, "block").analysis.issues;
    assert_eq!(i[0].kind, Kind::Hole { d: 16.0 });
    let w = m.diags.iter().find(|d| d.code == "W0753").expect("W0753");
    assert!(w.fix.as_deref().unwrap().contains("print: -y {") || w.fix.as_deref().unwrap().contains("print: +y {"), "{:?}", w.fix);
}

// ---------------------------------------------------------------- 8.2 orientation

#[test]
fn print_auto_picks_the_side_with_least_support() {
    let src = TEE.replace("part tee material PLA {", "part tee material PLA print: auto {");
    let m = evaluate(&src);
    let pp = print(&m, "tee");
    assert_eq!(pp.how, How::Auto);
    assert!(pp.side == "-y" || pp.side == "+y", "{}", pp.side);
    assert_eq!(pp.analysis.support, 0.0);
    let d = digest(&m, &src, "t.weave");
    assert!(d.contains(&format!("print: `tee` lies on its {} side (picked by `print: auto`; as modelled it would need 300 mm² of support)", pp.side)), "{d}");
    // fits_bed reads the picked side: 35 mm tall standing, 10 lying.
    let tall = format!("printer {{ bed: size(100, 100, 20) }}\n{src}check fits_bed(tee)\n");
    let m = evaluate(&tall);
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    assert!(!codes(&m).contains(&"W0620"));
}

#[test]
fn a_plain_block_stays_as_modelled_under_auto() {
    let m = evaluate("part b material PLA print: auto {\n  body = box(30, 20, h: 10)\n}\n");
    assert_eq!(print(&m, "b").side, "-z");
}

#[test]
fn a_loaded_post_lies_down_so_its_layers_run_along_the_load() {
    let post = "part post material PLA print: auto {\n  flange = box(60, 60, h: 5)\n  stem = add box(10, 10, h: 80) on flange.top\n}\n";
    // Without a load it stands on its flange: no support, a big foot.
    let m = evaluate(post);
    assert_eq!(print(&m, "post").side, "-z");
    assert!(print(&m, "post").strength.is_none());
    // Fixed at the flange and pushed sideways at the top, standing would put the bending
    // across the layers: it lies down, and says why.
    let loaded = format!("{post}fixed post.flange.bottom\nload 50 N at post.stem.top toward +x\ncheck printable(post)\n");
    let m = evaluate(&loaded);
    let pp = print(&m, "post");
    assert!(pp.side != "-z" && pp.side != "+z", "{}", pp.side);
    assert!(pp.strength.as_deref().unwrap().contains("runs along the layers"), "{:?}", pp.strength);
    assert!(!pp.along.contains(&"-z".to_string()));
    // The check was run again with the loads read: it judges the same side as the note.
    assert!(m.checks[0].detail.contains(&format!("on its {} side", pp.side)), "{}", m.checks[0].detail);
    // Written to stand anyway, the note says the load path crosses the layers.
    let standing = loaded.replace("print: auto", "print: -z");
    let m = evaluate(&standing);
    let st = print(&m, "post").strength.clone().unwrap();
    assert!(st.contains("crosses the layers") && st.contains("`print: "), "{st}");
}

#[test]
fn print_side_words_parse() {
    let m = evaluate("part p material PLA print: sideways {\n  b = box(10, 10, h: 10)\n}\n");
    let e = m.diags.iter().find(|d| d.code == "E0108").unwrap();
    assert!(e.fix.as_deref().unwrap().contains("`auto`"), "{:?}", e.fix);
    let m = evaluate("part p material PLA print: flipped {\n  b = box(10, 10, h: 10)\n}\n");
    assert_eq!(print(&m, "p").side, "+z");
}

// ---------------------------------------------------------------- 8.4 fits

#[test]
fn fit_holes_are_cut_for_the_way_they_lie() {
    let src = "printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PLA }\npart block {\n  body = box(30, 30, h: 20)\n  bore = cut hole(d: 8, fit: slide) on body.top through\n  cross = cut hole(d: 8, fit: slide) on body.side(-x) through\n}\n";
    let m = evaluate(src);
    // Upright: 8 + 2 x 0.15 + 0.1 + 0.3% of 8 = 8.424; level: + half a layer more.
    assert!(summary(&m, "block", "bore").contains("cut d8.42 for a slide fit on a d8 shaft (+0.3 clearance, +0.1 for a hole printed upright on the bed"), "{}", summary(&m, "block", "bore"));
    assert!(summary(&m, "block", "cross").contains("cut d8.52 for a slide fit"), "{}", summary(&m, "block", "cross"));
    let ext = m.parts[0].features.iter().find(|f| f.name == "bore").unwrap().extent.unwrap();
    assert!(((ext.1.x - ext.0.x) - 8.42).abs() < 1e-6, "{ext:?}");
    // Printed on its -x side the cross hole stands upright and the bore lies level.
    let turned = src.replace("part block {", "part block print: -x {");
    let m = evaluate(&turned);
    assert!(summary(&m, "block", "cross").contains("cut d8.42"), "{}", summary(&m, "block", "cross"));
    assert!(summary(&m, "block", "bore").contains("cut d8.52"), "{}", summary(&m, "block", "bore"));
    // A bigger nozzle and a material that shrinks more open it up.
    let m = evaluate(&src.replace("nozzle: 0.4 mm", "nozzle: 0.6 mm").replace("PLA", "PA12"));
    assert!(summary(&m, "block", "bore").contains("cut d8.7 "), "{}", summary(&m, "block", "bore"));
    // Press fits come out smaller than slide fits.
    let m = evaluate(&src.replace("slide", "press"));
    assert!(summary(&m, "block", "bore").contains("cut d8.02 for a press fit"), "{}", summary(&m, "block", "bore"));
}

#[test]
fn fit_mistakes_are_refused_with_a_fix() {
    let m = evaluate("part b material PLA {\n  body = box(30, 30, h: 20)\n  h = cut hole(d: 8, fit: sliding) on body.top through\n}\n");
    let e = m.diags.iter().find(|d| d.code == "E0750").expect("E0750");
    assert_eq!(e.fix.as_deref(), Some("did you mean `fit: slide`?"));
    let m = evaluate("part b material PLA {\n  body = box(30, 30, h: 20)\n  h = cut hole(M3 clearance, fit: slide) on body.top through\n}\n");
    let e = m.diags.iter().find(|d| d.code == "E0750").expect("E0750");
    assert!(e.fix.as_deref().unwrap().contains("hole(d: 3.4, fit: slide)"), "{:?}", e.fix);
}

#[test]
fn clearance_gives_the_gap_a_side_for_this_printer() {
    let src = |noz: &str| format!("printer {{ nozzle: {noz} }}\nparam c = clearance(slide)\nparam p = clearance(press)\n");
    let m = evaluate(&src("0.4 mm"));
    assert_eq!(m.params[0].value, "0.2 mm", "{:?}", m.params[0].value);
    assert_eq!(m.params[1].value, "0 mm");
    let m = evaluate(&src("0.6 mm"));
    assert_eq!(m.params[0].value, "0.3 mm");
    let m = evaluate("param c = clearance(wobbly)\n");
    assert!(m.diags.iter().any(|d| d.code == "E0750"), "{:?}", m.diags);
}

// ---------------------------------------------------------------- 8.5 first layer

#[test]
fn a_fit_hole_on_the_bed_is_flagged_and_its_chamfer_fix_clears_it() {
    let src = "part block material PLA {\n  body = box(30, 30, h: 20)\n  bore = cut hole(d: 8, fit: slide) on body.top through\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0756").expect("W0756");
    let fix = w.fix.clone().unwrap();
    assert!(fix.contains("`bore_mouth = chamfer edges(body.bottom, bore) 0.4`"), "{fix}");
    let line = fix.split('`').nth(1).unwrap();
    let fixed = src.replace("through\n}", &format!("through\n  {line}\n}}"));
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
    assert!(!codes(&m).contains(&"W0756"), "{:?}", m.diags);
}

#[test]
fn a_lid_in_a_box_flares_into_it_and_a_chamfer_clears_it() {
    let src = "part box material PLA {\n  body = box(40, 40, h: 20)\n  cavity = cut pocket(inset: 2, depth: 18) on body.top\n}\npart lid material PLA {\n  plate = box(35.6, 35.6, h: 3) at {x: 0, y: 0, z: 18}\n}\n";
    // Drawn in its assembled place with no word on how it prints: not judged.
    assert!(!codes(&evaluate(src)).contains(&"W0755"));
    let src = format!("printer {{ material: PLA }}\n{src}");
    let src = src.as_str();
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0755").expect("W0755");
    assert!(w.message.contains("`box` is 0.2 mm beside it"), "{}", w.message);
    let fix = w.fix.clone().unwrap();
    let line = fix.split('`').nth(1).unwrap();
    assert_eq!(line, "foot = chamfer edges(plate.bottom, plate) 0.4");
    let fixed = src.replace("z: 18}\n}", &format!("z: 18}}\n  {line}\n}}"));
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
    assert!(!codes(&m).contains(&"W0755"), "{:?}", m.diags);
}

#[test]
fn a_tall_thin_part_on_a_small_foot_is_told_to_lie_down() {
    let src = "printer { material: PLA }\npart pin {\n  p = box(3, 3, h: 40)\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0754").expect("W0754");
    assert!(w.message.contains("40 mm tall on 9 mm² of bed"), "{}", w.message);
    assert!(w.fix.as_deref().unwrap().contains("120 mm² on the bed"), "{:?}", w.fix);
}

// ---------------------------------------------------------------- 8.7 mass and filament

#[test]
fn a_cube_weighs_what_the_walls_and_infill_say() {
    let src = "printer { material: PLA, infill: 20, walls: 3 }\npart cube {\n  b = box(20, 20, h: 20)\n}\ncheck printed_mass(cube) <= 10 g\ncheck filament(cube) <= 3000\n";
    let m = evaluate(src);
    let e = print(&m, "cube").estimate.unwrap();
    // Sides 1600 mm² x 3 walls x 0.45 mm, tops and bottoms 800 mm² x 4 layers x 0.2 mm, then
    // 20% of what is left.
    let skin = 1600.0 * 3.0 * 0.45 + 800.0 * 4.0 * 0.2;
    let v = skin + 0.2 * (8000.0 - skin);
    assert!((e.volume - v).abs() < 1e-6, "{} vs {v}", e.volume);
    assert!((e.solid - 9.92).abs() < 1e-9);
    assert!((e.length - v / (std::f64::consts::PI * 0.875f64.powi(2)) / 1000.0).abs() < 1e-9);
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    assert!(m.checks[0].detail.contains("(PLA, 3 walls, 20% infill)"), "{}", m.checks[0].detail);
    assert_eq!(m.checks[1].pass, Some(true), "{}", m.checks[1].detail);
    let d = digest(&m, src, "t.weave");
    assert!(d.contains("note[N0602] material: `cube` PLA 9.9 g solid, about"), "{d}");
    assert!(d.contains("3 walls, 4 top and bottom layers and 20% infill, 1.75 mm filament"), "{d}");
    // Codes: the checks have their own.
    assert!(d.contains("[C0215]") && d.contains("[C0216]"), "{d}");
}

#[test]
fn printer_recipe_values_are_checked() {
    let m = evaluate("printer { infill: 150 }\n");
    assert!(m.diags.iter().any(|d| d.code == "E0620" && d.message.contains("infill")), "{:?}", m.diags);
    let m = evaluate("printer { walls: 2.5 }\n");
    assert!(m.diags.iter().any(|d| d.code == "E0620"), "{:?}", m.diags);
    let m = evaluate("printer { filament: 2.85 mm, infill: 0.3 }\n");
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
    assert_eq!(m.printer.filament, 2.85);
    assert!((m.printer.infill - 0.3).abs() < 1e-12);
}

// ---------------------------------------------------------------- 8.6 plates

#[test]
fn parts_too_many_for_one_plate_take_more() {
    let src = "printer { bed: size(220, 220, 250) }\npart a material PLA {\n  b = box(200, 150, h: 5)\n}\npart c material PLA {\n  b = box(200, 150, h: 5) at {x: 0, y: 0, z: 10}\n}\n";
    let m = evaluate(src);
    let d = digest(&m, src, "t.weave");
    assert!(d.contains("note[N0603] plates: the parts take 2 plates of the 220 x 220 x 250 mm bed"), "{d}");
    // One part alone: no plates note.
    let m = evaluate(TEE);
    assert!(!digest(&m, TEE, "t.weave").contains("plates:"));
}

// ---------------------------------------------------------------- speed

#[test]
fn the_print_analysis_is_quick_on_a_real_design() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("examples/pcb_enclosure.weave");
    let src = std::fs::read_to_string(&path).unwrap();
    let m = ploceus_eval::evaluate_in(&src, path.parent());
    assert!(!m.prints.is_empty());
    // Every side again from scratch, from the parts' meshes.
    let slow = timing::starved();
    let t = std::time::Instant::now();
    for p in m.parts.iter().filter(|p| !p.reference && p.body.is_some()) {
        let mesh = ploceus_kernel::tessellate(p.body.as_ref().unwrap(), &ploceus_eval::printing::MESH);
        let prep = ploceus_eval::printing::analyse::Prepared::new(p.body.as_ref().unwrap(), mesh);
        for s in ploceus_eval::printing::pose::SIDES {
            let _ = ploceus_eval::printing::analyse::analyse(&prep, s, &ploceus_eval::printing::settings(&m.printer, "PLA"));
        }
    }
    let ms = t.elapsed().as_secs_f64() * 1e3;
    assert!(ms < timing::scale(400.0, slow), "{ms} ms");
}

#[test]
fn a_fit_hole_turned_by_auto_says_to_write_the_side() {
    let src = "part tee material PLA print: auto {\n  stem = box(10, 10, h: 30)\n  arm = add box(40, 10, h: 5) on stem.top\n  pin = cut hole(d: 3, fit: snug) on arm.side(-y) at {x: 15} through\n}\n";
    let m = evaluate(src);
    let side = print(&m, "tee").side.clone();
    assert!(side == "-y" || side == "+y", "{side}");
    let w = m.diags.iter().find(|d| d.code == "W0757").expect("W0757");
    assert!(w.message.contains("was sized lying level (as modelled)") && w.message.contains("where it prints upright"), "{}", w.message);
    let fix = w.fix.clone().unwrap();
    assert!(fix.contains(&format!("`part tee material PLA print: {side} {{`")), "{fix}");
    let m = evaluate(&src.replace("print: auto", &format!("print: {side}")));
    assert!(!codes(&m).contains(&"W0757"), "{:?}", m.diags);
    assert!(summary(&m, "tee", "pin").contains("printed upright on the bed"), "{}", summary(&m, "tee", "pin"));
}

#[test]
fn the_shaft_bracket_example_prints_clean() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("examples/shaft_bracket.weave");
    let src = std::fs::read_to_string(&path).unwrap();
    let m = ploceus_eval::evaluate_in(&src, path.parent());
    assert!(m.diags.is_empty(), "{:?}", m.diags);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
    let pp = print(&m, "bracket");
    assert_eq!(pp.side, "-x");
    assert!(pp.strength.as_deref().unwrap().contains("along the layers"));
    for f in ploceus_eval::finding::findings(&m, &src, "x.weave") {
        assert!(ploceus_eval::codes::meaning(f.code).is_some() && !f.code.ends_with("999"), "{}: {}", f.code, f.message);
    }
}

/// Random blocks with a block added on a random face: whatever the shape, on every side the
/// numbers hold together (support and contact within the surface, a block on the bed with
/// nothing over air needs none, and a flipped plain block is as good as an upright one).
#[test]
fn random_blocks_give_consistent_numbers_on_every_side() {
    let mut seed = 7u64;
    let mut rnd = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as f64) / ((1u64 << 31) as f64)
    };
    let faces = ["top", "side(+x)", "side(-x)", "side(+y)", "side(-y)"];
    let mut built = 0;
    for round in 0..40 {
        let (w, d, h) = (10.0 + (rnd() * 30.0).round(), 10.0 + (rnd() * 30.0).round(), 5.0 + (rnd() * 30.0).round());
        let face = faces[(rnd() * 5.0) as usize % 5];
        let (a, b, c) = (2.0 + (rnd() * 8.0).round(), 2.0 + (rnd() * 8.0).round(), 2.0 + (rnd() * 15.0).round());
        let src = format!("part p material PLA {{\n  body = box({w}, {d}, h: {h})\n  bump = add box({a}, {b}, h: {c}) on body.{face}\n}}\n");
        let m = evaluate(&src);
        if m.errors() > 0 {
            continue;
        }
        built += 1;
        let pp = print(&m, "p");
        assert_eq!(pp.sides.len(), 6, "{src}");
        for (side, support, islands, _) in &pp.sides {
            assert!(*support >= 0.0 && support.is_finite(), "round {round} {side}: {src}");
            assert_eq!(*islands, 0, "round {round} {side}: a bump on a block has no island\n{src}");
        }
        let an = &pp.analysis;
        assert!(an.contact > 0.0 && an.contact <= an.area + 1e-6 && an.support <= an.area + 1e-6, "{src}");
        // Lying on the face opposite the bump's, the bump points up: nothing to support,
        // except a bump wider than the block's face, which overhangs.
        let opposite = match face {
            "top" => "-z",
            "side(+x)" => "-x",
            "side(-x)" => "+x",
            "side(+y)" => "-y",
            _ => "+y",
        };
        let (fw, fd) = match face {
            "top" => (w, d),
            "side(+x)" | "side(-x)" => (d, h),
            _ => (w, h),
        };
        let s = pp.sides.iter().find(|x| x.0 == opposite).unwrap();
        if a <= fw && b <= fd {
            assert!(s.1 < 1e-6, "round {round}: lying on {opposite} needs {} mm²\n{src}", s.1);
        }
    }
    assert!(built >= 30, "{built}");
}

// ---------------------------------------------------------------- verifier cases (unseen designs)

/// A beam held at both ends and loaded in the middle carries its load out to each end, along
/// the beam: flat on the bed its layers run along those paths, so `print: auto` keeps it flat
/// and the note does not tell it to stand on edge.
#[test]
fn a_beam_held_at_both_ends_stays_flat() {
    let src = "printer { material: PLA }\npart beam print: auto {\n  bar = box(120, 30, h: 6)\n}\nfixed beam.bar.side(-x)\nfixed beam.bar.side(+x)\nload 50 N at beam.bar.top toward -z\n";
    let m = evaluate(src);
    let pp = print(&m, "beam");
    assert_eq!(pp.side, "-z", "{:?}", pp.strength);
    assert!(pp.along.contains(&"-z".to_string()) && !pp.along.contains(&"-x".to_string()) && !pp.along.contains(&"+x".to_string()), "{:?}", pp.along);
    let st = pp.strength.as_deref().unwrap();
    assert!(st.contains("run along the layers") && st.contains("`beam.bar.side(-x)`, `beam.bar.side(+x)`"), "{st}");
    // Stood on its end, both paths cross the layers, and the note says so.
    let m = evaluate(&src.replace("print: auto", "print: -x"));
    let st = print(&m, "beam").strength.clone().unwrap();
    assert!(st.contains("crosses the layers"), "{st}");
}

/// The first layer squashes out about half a layer plus 0.1 mm: a loose fit keeps more
/// clearance a side than that and still works at its mouth; a slide fit does not.
#[test]
fn a_loose_fit_on_the_bed_is_not_an_elephant_foot_problem() {
    let src = |class: &str| format!("part plate material PLA {{\n  body = box(30, 30, h: 4)\n  peg = cut hole(d: 5, fit: {class}) on body.top through\n}}\n");
    assert!(!codes(&evaluate(&src("loose"))).contains(&"W0756"));
    for class in ["press", "snug", "slide"] {
        assert!(codes(&evaluate(&src(class))).contains(&"W0756"), "{class}");
    }
}

/// A round cap on a stem sticks out over nothing; the warning's fix includes a brace line (the
/// inside edge chamfered as wide as the ledge reaches) that builds and clears it as modelled.
#[test]
fn a_ledge_fix_offers_a_brace_line_that_builds_and_clears_it() {
    let src = "printer { material: PETG }\npart knob {\n  shaft = cylinder(d: 8, h: 20)\n  cap = add cylinder(d: 30, h: 8) on shaft.top\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0751").expect("W0751");
    let fix = w.fix.clone().unwrap();
    assert!(fix.contains("`cap_brace = chamfer edges(cap.bottom, shaft) 11`"), "{fix}");
    let line = fix.split('`').find(|x| x.starts_with("cap_brace")).unwrap();
    let fixed = src.replace("shaft.top\n}", &format!("shaft.top\n  {line}\n}}"));
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
    assert!(!codes(&m).contains(&"W0751"), "{:?}", m.diags);
    assert_eq!(print(&m, "knob").side, "-z");
    assert!(print(&m, "knob").analysis.support < 1e-6, "{:?}", print(&m, "knob").analysis.issues);
    // Where the chamfer does not fit (a tee's arm, flush with its stem), no brace line is
    // offered: only the turn, and the shape advice.
    let m = evaluate(&format!("printer {{ material: PLA }}\n{TEE}"));
    let fix = m.diags.iter().find(|d| d.code == "W0751").unwrap().fix.clone().unwrap();
    assert!(!fix.contains("_brace"), "{fix}");
    assert!(fix.contains("`part tee print: -y {`"), "{fix}");
}

/// `print: auto` does not pick a side its own small-foot warning (W0754) condemns: a long thin
/// rod stood on its end would come off the bed, so it lies down, and no fix turns it back up.
#[test]
fn auto_does_not_stand_a_rod_on_its_end() {
    let src = "printer { material: PLA }\npart rod print: auto {\n  r = cylinder(d: 8, h: 150) along x\n}\n";
    let m = evaluate(src);
    let pp = print(&m, "rod");
    assert!(pp.side != "-x" && pp.side != "+x", "{}", pp.side);
    assert!(pp.small_feet.contains(&"-x".to_string()) && pp.small_feet.contains(&"+x".to_string()), "{:?}", pp.small_feet);
    assert!(!codes(&m).contains(&"W0754"), "{:?}", m.diags);
    for d in &m.diags {
        assert!(!d.fix.as_deref().unwrap_or("").contains("print: -x") && !d.fix.as_deref().unwrap_or("").contains("print: +x"), "{:?}", d.fix);
    }
    let d = digest(&m, src, "t.weave");
    assert!(!d.contains("`print: -x`") && !d.contains("`print: +x`"), "{d}");
}

// ---------------------------------------------------------------- with the everyday features

#[test]
fn a_teardrop_hole_in_a_part_whose_side_is_picked_says_when_it_is_turned() {
    // A tall bar is laid down by `print: auto`: its teardrop hole, pointed +z as modelled,
    // then has its point on the side (W0758), and the fix names the side picked.
    let src = "printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart bar print: auto {\n  b = box(10, 10, h: 80)\n  h = cut hole(d: 4, print: teardrop) on b.side(+x) at {y: 0, z: 70} through\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.weave"));
    let pp = print(&m, "bar");
    assert_eq!(pp.how, How::Auto);
    assert_ne!(pp.side, "-z");
    let d = m.diags.iter().find(|d| d.code == "W0758").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    assert!(d.fix.as_deref().unwrap_or("").contains(&format!("print: {}", pp.side)), "{:?}", d.fix);
    // Written as the side it prints on, the hole is pointed for it: no warning.
    let fixed = src.replace("print: auto", &format!("print: {}", pp.side));
    let m = evaluate(&fixed);
    assert!(!codes(&m).contains(&"W0758"), "{}", digest(&m, &fixed, "t.weave"));
    // A fit hole cannot also take a print shape.
    let both = "part p material PLA {\n  b = box(20, 20, h: 10)\n  h = cut hole(d: 5, fit: slide, print: teardrop) on b.side(+x)\n}\n";
    assert!(codes(&evaluate(both)).contains(&"E0750"));
}

#[test]
fn a_pin_in_a_bore_on_the_bed_is_cleared_by_the_chamfer_the_fix_names() {
    // A knuckle stood on its end round a pin: the edge that flares into the pin is the bore's
    // mouth, so the fix chamfers between the bed face and the bore, not the outside.
    let src = "printer { material: PLA }\npart knuckle print: -x {\n  k = cylinder(d: 8, h: 8) at {x: 35, y: 29, z: 34} along +x\n  bore = cut cylinder(d: 3.15, h: 10) at {x: 34, y: 29, z: 34} along +x\n}\npart pin reference material steel {\n  p = cylinder(d: 3, h: 15) at {x: 30, y: 29, z: 34} along +x\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0755").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let fix = w.fix.clone().unwrap();
    let line = fix.split('`').nth(1).unwrap();
    assert_eq!(line, "foot = chamfer edges(k.bottom, bore) 0.4");
    let fixed = src.replace("along +x\n}\npart pin", &format!("along +x\n  {line}\n}}\npart pin"));
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
    assert!(!codes(&m).contains(&"W0755"), "{}", digest(&m, &fixed, "t.weave"));
}

// ---------------------------------------------------------------- laid on the bed

/// Parts drawn as they go together, with nothing said on how they print: a nut stood on its edge
/// lies flat, a bolt stands on its head, a rod stays lying, and what prints well stays.
#[test]
fn a_part_with_no_print_lies_as_it_prints_best() {
    let lay = |body: &str| {
        let m = evaluate(&format!("part p material PLA {{\n{body}}}\n"));
        let pp = print(&m, "p");
        assert_eq!((pp.how, pp.side.as_str()), (How::Modelled, "-z"), "{:?}", m.diags);
        (pp.lay.clone(), m.notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>().join("\n"))
    };
    let (side, said) = lay("  b = box(3, 15, h: 20)\n  h = cut hole(d: 10) on b.side(+x)\n");
    assert!(side.ends_with('x'), "{side}");
    assert!(said.contains(&format!("in a 3MF it is laid on its {side} side")), "{said}");
    let (side, _) = lay("  shank = cylinder(d: 10, h: 33)\n  head = add cylinder(d: 15, h: 4) on shank.top\n");
    assert_eq!(side, "+z");
    // Neither on its end nor turned for nothing.
    for body in ["  b = cylinder(d: 10, h: 200) along x\n", "  b = box(60, 40, h: 20)\n", "  b = box(20, 20, h: 60)\n", "  b = cylinder(d: 40, h: 90)\n"] {
        let (side, said) = lay(body);
        assert!(side == "-z" && !said.contains("it is laid on"), "{body}: {side}\n{said}");
    }
    // As it is said, or as its strength was worked out.
    let m = evaluate("part p print: -z material PLA {\n  b = box(3, 15, h: 20)\n}\n");
    assert_eq!(print(&m, "p").lay, "-z");
    let m = evaluate("part p material PLA {\n  b = box(3, 60, h: 60)\n}\nfixed p.b.bottom\nload 5 N on p.b.top toward -z\n");
    assert_eq!(print(&m, "p").lay, "-z");
}

/// A plate that leans as it is modelled lies flat.
#[test]
fn a_leaning_part_is_laid_on_its_own_face() {
    let m = evaluate("part p material PLA {\n  b = box(60, 40, h: 6) at {x: 0, y: 0, z: 40} tilt 30 toward +x\n}\n");
    let pp = print(&m, "p");
    let r = pp.rot();
    assert!(pp.lay.starts_with("b."), "{} {:?}", pp.lay, m.diags);
    let up = r.up();
    assert!((up.x.abs() - 0.5).abs() < 1e-6 && (up.z.abs() - 0.75f64.sqrt()).abs() < 1e-6, "{up:?}");
}
