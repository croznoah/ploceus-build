//! `text(…)` lettering and `import(…)` of STEP files, end to end.

use ploceus_eval::{Model, Status, evaluate, evaluate_in};
use ploceus_kernel::text::{Align, TextStyle, bundled, outline};
use std::path::{Path, PathBuf};
use ploceus_eval_testmods::timing;

fn part<'a>(m: &'a Model, name: &str) -> &'a ploceus_eval::PartModel {
    m.parts.iter().find(|p| p.name == name).expect("part")
}
fn volume(m: &Model, name: &str) -> f64 {
    ploceus_kernel::mass_props(part(m, name).body.as_ref().expect("body")).volume
}
fn codes(m: &Model) -> Vec<&'static str> {
    m.diags.iter().map(|d| d.code).collect()
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn ink_area(words: &str, size: f64, bold: bool) -> f64 {
    let o = outline(bundled(bold), words, &TextStyle { size, spacing: 0.0, align: Align::Center }).unwrap();
    o.profiles.iter().map(|p| p.area()).sum()
}
fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1.0), "{a} != {b}");
}

#[test]
fn embossed_and_engraved_volumes_are_exact() {
    let src = r#"
part tag material PLA {
  plate = box(80, 24, 4)
  name = add text("Ploceus 8", size: 8, h: 1) on plate.top
  back = cut text("Hello", size: 7, depth: 0.6, bold: true) on plate.bottom
}
"#;
    let m = evaluate(src);
    assert!(m.errors() == 0, "{}", rendered(&m, src));
    let want = 80.0 * 24.0 * 4.0 + ink_area("Ploceus 8", 8.0, false) * 1.0 - ink_area("Hello", 7.0, true) * 0.6;
    close(volume(&m, "tag"), want, 1e-9);
    let b = part(&m, "tag").body.as_ref().unwrap();
    assert!(ploceus_kernel::check(b).is_valid());
    // Faces carry the feature's name: sides, the embossed top, the engraved floor.
    for (f, r) in [("name", "side"), ("name", "top"), ("back", "floor"), ("back", "side")] {
        assert!(b.faces.iter().any(|x| x.tag.feature == f && x.tag.role == r), "{f}.{r}");
    }
}

/// An engraving reads the same way round as an embossing on the same face (its cutter is
/// turned over for the cut and must not come out mirrored), on a top and on a side face.
#[test]
fn engraving_is_not_mirrored() {
    for (face, n) in [("top", ploceus_geom::v3(0.0, 0.0, 1.0)), ("side(-y)", ploceus_geom::v3(0.0, -1.0, 0.0)), ("side(+x)", ploceus_geom::v3(1.0, 0.0, 0.0))] {
        // The letter's own centroid, from the part's less the box's.
        let ink = |op: &str| {
            let src = format!("part a material PLA {{\n  b = box(40, 30, 20)\n  t = {op} on b.{face}\n}}\n");
            let m = evaluate(&src);
            assert!(m.errors() == 0, "{}", rendered(&m, &src));
            let p = ploceus_kernel::mass_props(part(&m, "a").body.as_ref().unwrap());
            let v0 = 40.0 * 30.0 * 20.0;
            (p.centroid * p.volume - ploceus_geom::v3(0.0, 0.0, 10.0) * v0) * (1.0 / (p.volume - v0))
        };
        let (ma, mc) = (ink("add text(\"L\", size: 10, h: 1)"), ink("cut text(\"L\", size: 10, depth: 1)"));
        // Across the face the two are in the same place.
        let across = |p: ploceus_geom::Vec3| p - n * p.dot(n);
        assert!(across(ma).distance(across(mc)) < 1e-6, "{face}: {ma:?} vs {mc:?}");
        // And the L's foot is off to the reader's right of its stem: not at the middle.
        assert!(across(ma).distance(across(ploceus_geom::v3(0.0, 0.0, 10.0))) > 0.5, "{face}: {ma:?}");
    }
}

#[test]
fn thin_text_warns_once() {
    let src = r#"
part tag material PLA {
  plate = box(40, 12, 3)
  small = cut text("tiny print", size: 2.5, depth: 0.6) on plate.top
}
"#;
    let m = evaluate(src);
    let c = codes(&m);
    assert!(c.contains(&"W0600"), "{}", rendered(&m, src));
    assert!(!c.contains(&"W0530"), "W0530 repeats W0600: {}", rendered(&m, src));
    // Large bold text is fine.
    let src = "part tag material PLA {\n  plate = box(80, 20, 3)\n  big = add text(\"OK 42\", size: 10, h: 1, bold: true) on plate.top\n}\n";
    let m = evaluate(src);
    assert!(!codes(&m).contains(&"W0600"), "{}", rendered(&m, src));
}

#[test]
fn text_mistakes_are_explained() {
    let cases = [
        ("add text(\"A中B\", size: 5, h: 1) on rod.top", "W0601"),
        ("add text(\"AB\", size: 5) on rod.top", "E0600"),
        ("add text(\"AB\", size: 5, h: 1, align: up) on rod.top", "E0600"),
        ("add text(\"AB\", size: 5, h: 1, font: \"nope.ttf\") on rod.top", "E0600"),
        ("add txt(\"AB\", size: 5, h: 1) on rod.top", "E0316"),
    ];
    for (line, code) in cases {
        let src = format!("part p material PLA {{\n  rod = cylinder(d: 30, h: 20)\n  t = {line}\n}}\n");
        let m = evaluate(&src);
        assert!(codes(&m).contains(&code), "{line}: {}", rendered(&m, &src));
    }
    let src = "part p material PLA {\n  rod = cylinder(d: 30, h: 20)\n  t = add text(\"AB\", size: 5, h: 1) on rod.side\n}\n";
    // Text on a round face is wrapped round it (it used to be refused with E0920): built,
    // its letters standing 1 mm off the cylinder.
    let m = evaluate(src);
    assert!(matches!(part(&m, "p").features[1].status, Status::Ok), "{}", rendered(&m, src));
    let added = volume(&m, "p") - std::f64::consts::PI * 15.0 * 15.0 * 20.0;
    // Area times height, the letters widening by (r + z)/r on average over their height.
    close(added, ink_area("AB", 5.0, false) * 1.0 * (1.0 + 0.5 / 15.0), 2e-3);
}

/// A 20-character label is built and joined to its face quickly (the lettering goes on the
/// face directly, not through a general boolean).
#[test]
fn twenty_character_label_is_quick() {
    let src = "part label material PLA {\n  plate = box(140, 20, 3)\n  name = cut text(\"Ploceus Label 20\", size: 8, depth: 0.8) on plate.top\n}\n";
    let slow = timing::starved();
    let t = std::time::Instant::now();
    let m = evaluate(src);
    let ms = t.elapsed().as_secs_f64() * 1e3;
    assert!(m.errors() == 0, "{}", rendered(&m, src));
    close(volume(&m, "label"), 140.0 * 20.0 * 3.0 - ink_area("Ploceus Label 20", 8.0, false) * 0.8, 1e-9);
    let f = &part(&m, "label").features[1];
    eprintln!("20-character label: feature {:.0} ms, whole build {ms:.0} ms", f.ms);
    assert!(f.ms < timing::scale(1500.0, slow), "{} ms", f.ms);
}

/// Text that overhangs its face's edge falls back to the general boolean and is still exact.
#[test]
fn text_over_an_edge_still_builds() {
    let src = "part p material PLA {\n  b = box(20, 20, 5)\n  t = add text(\"WIDE\", size: 8, h: 1) on b.top\n}\n";
    let m = evaluate(src);
    assert!(m.errors() == 0, "{}", rendered(&m, src));
    let b = part(&m, "p").body.as_ref().unwrap();
    assert!(ploceus_kernel::check(b).is_valid());
}

fn occ() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../ploceus-kernel/tests/occ")
}
fn occ_volume(name: &str) -> f64 {
    std::fs::read_to_string(occ().join(format!("{name}.vol"))).unwrap().trim().parse().unwrap()
}

#[test]
fn imported_reference_parts() {
    let src = r#"
part board reference {
  body = import("rounded_box.step")
}
part moved reference {
  body = import("assembly.step") at {x: 0, y: 50, z: 0}
}
part case material PLA {
  outer = box(40, 30, 14) at {x: 15, y: 10, z: -2}
  pocket = cut import("plate_hole.step") at {x: -5, y: -5, z: 6}
}
"#;
    let m = evaluate_in(src, Some(&occ()));
    assert!(m.errors() == 0, "{}", rendered(&m, src));
    close(volume(&m, "board"), occ_volume("rounded_box"), 1e-6);
    close(volume(&m, "moved"), occ_volume("assembly"), 1e-6);
    // Moved 50 mm along y from the file's place.
    let (lo, hi) = part(&m, "moved").body.as_ref().unwrap().bounds().unwrap();
    assert!((lo.y - 48.5).abs() < 1e-6 && (hi.y - 65.0).abs() < 1e-6, "{lo:?} {hi:?}");
    // The cut takes away the part of the plate inside the case, not a mirror image of it.
    let b = part(&m, "case").body.as_ref().unwrap();
    assert!(ploceus_kernel::check(b).is_valid());
    let (lo, hi) = b.bounds().unwrap();
    assert!((lo.x + 5.0).abs() < 1e-6 && (hi.z - 12.0).abs() < 1e-6, "{lo:?} {hi:?}");
    // Faces are named after the feature.
    let fb = part(&m, "board").body.as_ref().unwrap();
    assert!(fb.faces.iter().all(|f| f.tag.feature == "body" && f.tag.role.starts_with("face(")));
}

/// A cavity fitted round a part from another CAD program: its rounded corners are pieces
/// of spheres with a pole at a corner, which are turned so the pole is off the face.
#[test]
fn fit_round_an_imported_part() {
    let src = "part board reference {\n  body = import(\"rounded_box.step\")\n}\npart case material PLA {\n  base = box(40, 30, 6) at {x: 15, y: 10, z: -3}\n  gap = cut fit(board, 0.5)\n}\n";
    let m = evaluate_in(src, Some(&occ()));
    assert!(m.errors() == 0, "{}", rendered(&m, src));
    let b = part(&m, "case").body.as_ref().unwrap();
    assert!(ploceus_kernel::check(b).is_valid());
    assert!(volume(&m, "case") < 40.0 * 30.0 * 6.0 - 30.0 * 20.0 * 3.0);
}

#[test]
fn import_failures_are_plain() {
    for (call, code, word) in [
        ("import(\"missing.step\")", "E0610", "no such file"),
        ("import(\"rounded_box.vol\")", "E0610", "STEP"),
        ("import(\"../dialects/unsupported_surface.step\")", "E0611", "CURVE_BOUNDED_SURFACE"),
        ("import(\"../dialects/fusion_open_surface.step\")", "E0612", "only surfaces"),
    ] {
        let src = format!("part p reference {{\n  body = {call}\n}}\n");
        let m = evaluate_in(&src, Some(&occ()));
        let d = m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("{call}: {}", rendered(&m, &src)));
        assert!(d.message.contains(word), "{call}: {}", d.message);
    }
}

/// Files that used to be refused: a hemisphere (its face covers a pole) and a degree-14 loft
/// read with their closed-form volumes, and the digest says what was mended (W0614).
#[test]
fn imports_say_what_was_mended() {
    let src = "part dome reference {\n  body = import(\"dome.step\")\n}\npart loft reference {\n  body = import(\"loft.step\") at {x: 40}\n}\npart sloppy reference {\n  body = import(\"../dialects/heal_box.step\") at {y: 40}\n}\npart plate reference {\n  body = import(\"../dialects/solidworks_block_inch.step\") at {y: -40}\n}\n";
    let m = evaluate_in(src, Some(&occ()));
    assert!(m.errors() == 0, "{}", rendered(&m, src));
    close(volume(&m, "dome"), occ_volume("dome"), 1e-6);
    close(volume(&m, "loft"), occ_volume("loft"), 1e-6);
    close(volume(&m, "sloppy"), 1000.0, 1e-6);
    let w: Vec<&ploceus_lang::Diag> = m.diags.iter().filter(|d| d.code == "W0614").collect();
    let find = |what: &str| w.iter().find(|d| d.message.contains(what)).unwrap_or_else(|| panic!("no W0614 saying {what}: {}", rendered(&m, src)));
    assert!(find("dome.step").message.contains("split into 4 pieces"));
    assert!(find("loft.step").message.contains("refitted at degree 5"));
    let sloppy = find("heal_box.step");
    assert!(sloppy.message.contains("joined") && sloppy.message.contains("turned over"), "{}", sloppy.message);
    assert!(sloppy.fix.is_some() && sloppy.path.as_deref() == Some("sloppy.body"), "{sloppy:?}");
    // A clean file says nothing; its colour is in the feature's summary.
    assert!(!w.iter().any(|d| d.message.contains("solidworks_block_inch")));
    let f = part(&m, "plate").features.iter().find(|f| f.name == "body").unwrap();
    assert!(f.summary.contains("colour #cad1ee"), "{}", f.summary);
}

/// A plate whose hole has no seam edge (as Parasolid writes round faces) imports with its
/// exact volume and the digest says a seam was added; a corner written 2 mm off its edges
/// is refused (E0613), not mended into a wrong solid.
#[test]
fn seamless_faces_mend_and_big_gaps_refuse() {
    let src = "part plate reference {\n  body = import(\"../dialects/plate_hole_noseam.step\")\n}\n";
    let m = evaluate_in(src, Some(&occ()));
    assert!(m.errors() == 0, "{}", rendered(&m, src));
    close(volume(&m, "plate"), 20.0 * 20.0 * 5.0 - std::f64::consts::PI * 9.0 * 5.0, 1e-6);
    let w = m.diags.iter().find(|d| d.code == "W0614").unwrap_or_else(|| panic!("no W0614: {}", rendered(&m, src)));
    assert!(w.message.contains("written without a seam edge") && w.fix.is_some(), "{w:?}");
    let src = "part p reference {\n  body = import(\"../dialects/box_gap_2mm.step\")\n}\n";
    let m = evaluate_in(src, Some(&occ()));
    let d = m.diags.iter().find(|d| d.code == "E0613").unwrap_or_else(|| panic!("no E0613: {}", rendered(&m, src)));
    assert!(d.message.contains("2.000 mm") && d.message.contains("gap the reader mends"), "{}", d.message);
}
