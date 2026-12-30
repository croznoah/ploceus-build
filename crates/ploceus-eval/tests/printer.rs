//! `printer { nozzle, layer, bed, material }`: stored on the model, read by the checks that
//! depend on the machine, with stated defaults when absent (TODO 8.1).

use ploceus_eval::{Model, digest, evaluate};

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

/// A plate with a 1 mm fin: a wall for a 0.6 mm nozzle, fine for a 0.4 mm one.
const FIN: &str = "part p material PLA {\n  plate = box(30, 20, h: 4)\n  fin = add box(1, 20, h: 10) on plate.top\n}\n";

#[test]
fn the_thinnest_wall_follows_the_nozzle() {
    let m = evaluate(FIN);
    assert!(!m.diags.iter().any(|d| d.code == "W0530"), "{}", rendered(&m, FIN));
    assert_eq!(m.printer.nozzle, 0.4);
    assert!(!m.printer.written);
    let src = format!("printer {{ nozzle: 0.6 mm }}\n{FIN}");
    let m = evaluate(&src);
    let r = rendered(&m, &src);
    assert!(r.contains("W0530") && r.contains("thinner than two lines of a 0.6 mm nozzle") && r.contains("under 1.2 mm"), "{r}");
    assert!(r.contains("make it 1.8 mm or more"), "{r}");
    assert_eq!(m.printer.min_wall(), 1.2);
    // The `checked:` note says the same limit.
    let d = digest(&m, &src, "t.weave");
    assert!(d.contains("walls at least 1.2 mm thick"), "{d}");
}

#[test]
fn defaults_are_stated_in_the_digest() {
    let m = evaluate(FIN);
    let d = digest(&m, FIN, "t.weave");
    assert!(d.contains("note[N0103] printer: none given, so assumed nozzle 0.4 mm, layer 0.2 mm, bed 220 x 220 x 250 mm, material PLA (as the parts say)"), "{d}");
    let src = format!("printer {{ nozzle: 0.4 mm, layer: 0.2 mm }}\n{FIN}");
    let m = evaluate(&src);
    let d = digest(&m, &src, "t.weave");
    assert!(d.contains("note[N0103] printer: nozzle 0.4 mm, layer 0.2 mm, bed 220 x 220 x 250 mm, material PLA (as the parts say) (bed assumed)"), "{d}");
    // A block over several lines reads the same.
    let src = format!("printer {{\n  nozzle: 0.4 mm\n  layer: 0.12 mm\n  bed: size(256, 256, 256)\n  material: PETG\n}}\n{FIN}");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    assert_eq!((m.printer.layer, m.printer.bed, m.printer.material.as_deref()), (0.12, [256.0, 256.0, 256.0], Some("PETG")));
}

#[test]
fn the_bed_is_checked_and_used_by_fits_bed() {
    let big = "part long material PLA {\n  b = box(340, 30, h: 10)\n}\n";
    // No printer: the default bed is a guess, so no warning; `fits_bed` uses it and says so.
    let src = format!("{big}check fits_bed(long)\n");
    let m = evaluate(&src);
    assert!(!m.diags.iter().any(|d| d.code == "W0620"));
    assert_eq!(m.checks[0].pass, Some(false), "{:?}", m.checks);
    assert!(m.checks[0].detail.contains("on the 220 x 220 x 250 mm assumed"), "{:?}", m.checks);
    // A printer's bed: the warning, and `fits_bed` without `bed:`.
    let src = format!("printer {{ bed: size(350, 350, 256) }}\n{big}check fits_bed(long)\n");
    let m = evaluate(&src);
    assert_eq!(m.checks[0].pass, Some(true), "{:?}", m.checks);
    let src = format!("printer {{ bed: size(200, 200, 200) }}\n{big}check fits_bed(long)\n");
    let m = evaluate(&src);
    let r = rendered(&m, &src);
    assert!(r.contains("W0620") && r.contains("`long` is 340 x 30 x 10 mm") && r.contains("200 x 200 x 200 mm bed"), "{r}");
    assert_eq!(m.checks[0].pass, Some(false));
    // Longer than the bed, it still fits corner to corner; a square that long does not.
    for (y, ok) in [(30, true), (100, false)] {
        let m = evaluate(&format!("printer {{ bed: size(200, 200, 200) }}\npart p material PLA {{\n  b = box(240, {y}, h: 10)\n}}\ncheck fits_bed(p)\n"));
        assert_eq!((m.checks[0].pass, m.diags.iter().any(|d| d.code == "W0620")), (Some(ok), !ok), "{y}");
    }
    // Turned a quarter turn it fits: 210 long on a 220 x 150 bed, along y.
    let src = "printer { bed: size(150, 220, 100) }\npart p material PLA {\n  b = box(210, 30, h: 10)\n}\ncheck fits_bed(p)\n";
    let m = evaluate(src);
    assert!(!m.diags.iter().any(|d| d.code == "W0620"), "{}", rendered(&m, src));
    assert_eq!(m.checks[0].pass, Some(true));
    // Printed on its side, its height is its depth.
    let src = "printer { bed: size(200, 200, 50) }\npart p material PLA print: -y {\n  b = box(40, 80, h: 30)\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("W0620") && r.contains("printed with its -y side down: 40 x 30 x 80 mm on the bed"), "{r}");
}

#[test]
fn parts_without_a_material_are_made_of_the_printers() {
    let src = "printer { material: PETG }\npart a {\n  b = box(10, 10, h: 10)\n}\npart c material ABS {\n  b = box(10, 10, h: 10) at {x: 20, y: 0, z: 0}\n}\npart r reference {\n  b = box(5, 5, h: 5) at {x: 50, y: 0, z: 0}\n}\n";
    let m = evaluate(src);
    let mats: Vec<Option<&str>> = m.parts.iter().map(|p| p.material.as_deref()).collect();
    assert_eq!(mats, [Some("PETG"), Some("ABS"), None]);
    let (g, name) = ploceus_eval::material::mass_of(&m.parts[0]).unwrap();
    assert!((g - 1.27).abs() < 1e-9 && name == "PETG", "{g} {name}");
}

#[test]
fn lettering_follows_the_nozzle_and_the_layer() {
    let text = "part p material PLA {\n  plate = box(60, 20, h: 3)\n  t = add text(\"PLOCEUS\", size: 6, h: 0.3) on plate.top\n}\n";
    let m = evaluate(text);
    assert!(!m.diags.iter().any(|d| d.code == "W0602"), "{}", rendered(&m, text));
    let src = format!("printer {{ nozzle: 0.4 mm, layer: 0.32 mm }}\n{text}");
    let m = evaluate(&src);
    let r = rendered(&m, &src);
    assert!(r.contains("W0602") && r.contains("less than one 0.32 mm layer") && r.contains("make it 0.64 mm or more"), "{r}");
    // A bigger nozzle makes thin strokes; the rebuild cache must not keep the old answer.
    let msg = |m: &Model| m.diags.iter().filter(|d| d.code == "W0600").map(|d| d.message.clone()).collect::<Vec<_>>().join("; ");
    let before = msg(&evaluate(text));
    let src = format!("printer {{ nozzle: 0.8 mm }}\n{text}");
    let after = msg(&evaluate(&src));
    assert!(before.contains("under 0.8 mm") && after.contains("under 1.6 mm"), "W0600 {before} -> {after}");
}

#[test]
fn bad_printer_lines_say_what_to_write() {
    let src = "printer { nozle: 0.4 mm, layer: 0.5 mm, material: PETGG, bed: 300 }\npart p {\n  b = box(10, 10, h: 10)\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("a printer has no `nozle`") && r.contains("did you mean `nozzle:`?"), "{r}");
    assert!(r.contains("`PETGG` is not a material Ploceus knows") && r.contains("did you mean `PETG`?"), "{r}");
    assert!(r.contains("`bed` is the build volume") && r.contains("size(256, 256, 256)"), "{r}");
    assert!(r.contains("W0621") && r.contains("0.5 mm layer is more than 80% of the 0.4 mm nozzle"), "{r}");
    let src = "printer { nozzle: 4 mm }\nprinter { layer: 0.2 mm }\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("a nozzle of 4 mm is not one a printer has"), "{r}");
    assert!(r.contains("E0621") && r.contains("one `printer` block"), "{r}");
}

/// The number after " is " in what a check says.
fn figure(detail: &str) -> f64 {
    detail.split(" is ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse().ok()).unwrap_or_else(|| panic!("no figure in {detail}"))
}

/// One part printed solid beside a sparse one: each is as strong, as heavy and as stiff as if the design had it alone.
#[test]
fn a_part_has_an_infill_and_walls_of_its_own() {
    let part = |n: &str, own: &str, y: u32| format!("part {n}{own} {{\n  bar = box(60, 10, h: 10) at {{x: 0, y: {y}, z: 0}}\n}}\nfixed {n}.bar.side(-x)\nload 10 N on {n}.bar.side(+x) toward -z\ncheck printed_mass({n}) >= 1 g\ncheck deflection({n}) <= 5 mm\n");
    let of = |printer: &str, parts: &str| {
        let src = format!("printer {{ material: PLA, {printer} }}\n{parts}");
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        m.checks.iter().map(|c| figure(&c.detail)).collect::<Vec<_>>()
    };
    let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 0.02, "{a} is not {b}");
    let both = of("infill: 20", &format!("{}{}", part("solid", " infill: 100", 0), part("sparse", "", 30)));
    let (solid, sparse) = (of("infill: 100", &part("solid", "", 0)), of("infill: 20", &part("sparse", "", 30)));
    assert!(solid[0] > 1.5 * sparse[0] && sparse[1] > 1.5 * solid[1], "{solid:?} {sparse:?}");
    both.iter().zip(solid.iter().chain(&sparse)).for_each(|(a, b)| near(*a, *b));
    let walls = of("infill: 20", &part("thick", " walls: 4 infill: 35", 0));
    walls.iter().zip(&of("infill: 35, walls: 4", &part("thick", "", 0))).for_each(|(a, b)| near(*a, *b));
}

#[test]
fn an_infill_that_is_none_is_refused() {
    let first = |line: &str| {
        let src = format!("part a {line} {{\n  b = box(10, 10, h: 5)\n}}\n");
        let m = evaluate(&src);
        m.diags.iter().find(|d| d.code == "E0108").map(|d| d.render(&src, "t.weave")).unwrap_or_else(|| panic!("{line}: {}", rendered(&m, &src)))
    };
    assert!(first("material al6061 infill: 40").contains("is not printed"));
    assert!(first("infill: 140").contains("from 0 to 100"));
    assert!(first("walls: 2.5").contains("whole number"));
    assert!(first("bought infill: 40").contains("is not made here"));
}
