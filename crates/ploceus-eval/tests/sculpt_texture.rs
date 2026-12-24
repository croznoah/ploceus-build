//! Sculpting a whole part (`bend`, `twist`, `bulge`, `pinch`), shapes wrapped onto curved
//! faces (text round a cylinder, a badge on a dome) and textures over a face (`knurl`,
//! `dimples`, `bumps`), end to end against closed forms.

use ploceus_eval::{Model, Status, evaluate};
use ploceus_kernel::text::{Align, TextStyle, bundled, outline};
use std::f64::consts::PI;
use ploceus_eval_testmods::timing;

fn part<'a>(m: &'a Model, name: &str) -> &'a ploceus_eval::PartModel {
    m.parts.iter().find(|p| p.name == name).expect("part")
}
fn body<'a>(m: &'a Model, name: &str) -> &'a ploceus_kernel::Body {
    part(m, name).body.as_ref().expect("body")
}
fn volume(m: &Model, name: &str) -> f64 {
    ploceus_kernel::mass_props(body(m, name)).volume
}
fn codes(m: &Model) -> Vec<&'static str> {
    m.diags.iter().map(|d| d.code).collect()
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1.0), "{a} != {b} (rel {:.2e})", (a - b).abs() / b.abs().max(1.0));
}
fn summary<'a>(m: &'a Model, p: &str, f: &str) -> &'a str {
    &part(m, p).features.iter().find(|x| x.name == f).expect("feature").summary
}
/// A clean build: no errors and no warnings, and every solid valid.
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error && d.severity != ploceus_lang::Severity::Warning), "{}", rendered(&m, src));
    for p in &m.parts {
        if let Some(b) = &p.body {
            let r = ploceus_kernel::validate(b);
            assert!(r.is_valid(), "{}: {:?}", p.name, r.problems);
        }
    }
    m
}
/// The number before `word` in a summary (`: 32 dimples, one cut`).
fn count(s: &str, word: &str) -> usize {
    let i = s.find(&format!(" {word}")).unwrap_or_else(|| panic!("no `{word}` in {s}"));
    s[..i].rsplit(' ').next().unwrap().parse().unwrap()
}

// ---------------------------------------------------------------------------------------
// Bend, twist, bulge, pinch

#[test]
fn a_bent_strap_keeps_its_volume_and_lands_where_the_bend_puts_it() {
    let src = "part strap material PLA {\n  body = box(80, 20, h: 4)\n  holes = cut hole(d: 5) on body.top at {x: -25}, {x: -10} through\n  curl = bend(90 deg, toward: +z, r: 6, at: 10)\n}\n";
    let m = clean(src);
    // The middle layer keeps its length, so a bend keeps the volume exactly.
    close(volume(&m, "strap"), 80.0 * 20.0 * 4.0 - 2.0 * PI * 2.5 * 2.5 * 4.0, 1e-9);
    // Bend from x = 10 round an inside radius 6 above the top (z = 4): the centre is at
    // (10, 10), the outside (bottom face) radius 10 reaches x = 20, and the 30 - 4 pi long
    // straight after it stands from z = 10 up to 10 + 30 - 4 pi.
    let (lo, hi) = body(&m, "strap").bounds().unwrap();
    close(hi.x, 20.0, 1e-9);
    close(lo.x, -40.0, 1e-9);
    close(hi.z, 10.0 + 30.0 - 4.0 * PI, 1e-9);
    let s = summary(&m, "strap", "curl");
    assert!(s.contains("all 16 faces exact"), "{s}");
    // The holes went with the strap: still where they were, in the flat part before the bend.
    assert!(part(&m, "strap").features[1].status == Status::Ok);
}

#[test]
fn a_twist_keeps_the_volume_and_a_bulge_matches_its_closed_form() {
    // A twist turns each slice rigidly: the volume does not change.
    let src = "part bar material PLA {\n  body = box(20, 10, h: 60)\n  turn = twist(90 deg, along: +z)\n}\n";
    let m = clean(src);
    close(volume(&m, "bar"), 20.0 * 10.0 * 60.0, 1e-7);
    // The top is turned a quarter turn: its 20 x 10 now lies along y.
    let (lo, hi) = body(&m, "bar").bounds().unwrap();
    assert!(hi.z > 59.999 && lo.z < 1e-9);
    assert!(summary(&m, "bar", "turn").contains("fitted within"), "{}", summary(&m, "bar", "turn"));
    // Radius r scaled by 1 + a sin^2(pi z / H) with a = 2 / 10: V = pi r^2 H (1 + a + 3 a^2 / 8).
    let src = "part pot material PLA {\n  body = cylinder(d: 20, h: 40)\n  belly = bulge(2, along: +z)\n}\n";
    let m = clean(src);
    let a: f64 = 0.2;
    close(volume(&m, "pot"), PI * 100.0 * 40.0 * (1.0 + a + 3.0 * a * a / 8.0), 1e-6);
    let src = "part pot material PLA {\n  body = cylinder(d: 20, h: 40)\n  waist = pinch(2, along: +z)\n}\n";
    let m = clean(src);
    let a: f64 = -0.2;
    close(volume(&m, "pot"), PI * 100.0 * 40.0 * (1.0 + a + 3.0 * a * a / 8.0), 1e-6);
}

#[test]
fn features_after_a_sculpt_go_on_the_changed_part() {
    // The bar's top end, turned a quarter turn by the twist: a slot placed on it after the
    // twist runs along y (the face's own x turned with it), not along x.
    let src = "part bar material PLA {\n  body = box(20, 10, h: 60)\n  turn = twist(90 deg, along: +z)\n  slot = cut slot(8, 3, depth: 2) on body.top\n}\n";
    let m = clean(src);
    close(volume(&m, "bar"), 20.0 * 10.0 * 60.0 - (5.0 * 3.0 + PI * 2.25) * 2.0, 1e-7);
    let (lo, hi) = part(&m, "bar").features[2].extent.expect("where the slot landed");
    close(hi.y - lo.y, 8.0, 1e-6);
    close(hi.x - lo.x, 3.0, 1e-6);
    // The strap's bottom, bent into flat, curved and flat pieces: placed on it, a feature
    // goes on its largest flat piece.
    let src = "part strap material PLA {\n  body = box(80, 20, h: 4)\n  curl = bend(90 deg, toward: +z, r: 6, at: 10)\n  mark = cut hole(d: 5, depth: 1) on body.bottom\n}\n";
    let m = clean(src);
    close(volume(&m, "strap"), 80.0 * 20.0 * 4.0 - PI * 6.25, 1e-6);
}

#[test]
fn sculpt_mistakes_are_explained() {
    let cases = [
        ("curl = add bend(90 deg, toward: +z)", "E0660"),
        ("curl = bend(90 deg, toward: +z) on body.top", "E0660"),
        ("curl = bend(400 deg, toward: +z)", "E0660"),
        ("curl = bend(90 deg, toward: +z, r: 0)", "E0660"),
        ("curl = twist(0 deg)", "E0660"),
        ("waist = pinch(9)", "E0661"),
    ];
    for (line, code) in cases {
        let src = format!("part p material PLA {{\n  body = box(80, 20, h: 4)\n  {line}\n}}\n");
        let m = evaluate(&src);
        assert!(codes(&m).contains(&code), "{line}: {}", rendered(&m, &src));
        // Every refusal says what to write instead.
        assert!(m.diags.iter().filter(|d| d.code == code).all(|d| d.fix.is_some()), "{line}: {}", rendered(&m, &src));
    }
}

// ---------------------------------------------------------------------------------------
// Wrapped text and outlines

fn ink_area(words: &str, size: f64) -> f64 {
    let o = outline(bundled(false), words, &TextStyle { size, spacing: 0.0, align: Align::Center }).unwrap();
    o.profiles.iter().map(|p| p.area()).sum()
}

#[test]
fn text_engraved_round_a_mug_removes_area_times_depth_narrowed_by_the_curve() {
    let src = "part mug material PLA {\n  body = cylinder(d: 80, h: 95)\n  inside = cut cylinder(d: 72, depth: 90) on body.top\n  name = cut text(\"PLOCEUS\", size: 12, depth: 0.8) on body.side at {angle: 0, z: 50}\n}\ncheck volume(mug.inside) >= 350 ml\n";
    let m = clean(src);
    // Each letter keeps its size at the face, and narrows by (r - z) / r going in.
    // (Hollow, as a mug is: a solid one is flagged as weight no wall needs, W0670.)
    let removed = PI * 40.0 * 40.0 * 95.0 - PI * 36.0 * 36.0 * 90.0 - volume(&m, "mug");
    close(removed, ink_area("PLOCEUS", 12.0) * 0.8 * (1.0 - 0.4 / 40.0), 1e-4);
    assert!(summary(&m, "mug", "name").contains("wrapped round the cylinder"), "{}", summary(&m, "mug", "name"));
    // The floors are an exact cylinder 0.8 mm in.
    let b = body(&m, "mug");
    let floors = b.faces.iter().filter(|f| f.tag.feature == "name" && f.tag.role == "floor").count();
    assert!(floors > 0);
    for f in b.faces.iter().filter(|f| f.tag.feature == "name" && f.tag.role == "floor") {
        match &b.surfaces[f.surface.ix()] {
            ploceus_geom::Surface::Cylinder { radius, .. } => close(*radius, 39.2, 1e-12),
            s => panic!("floor is a {}", s.kind()),
        }
    }
}

#[test]
fn a_slot_wrapped_round_a_tube_and_a_badge_on_a_dome() {
    // A 20 x 6 slot (round ends) cut 1 deep, wrapped: area (14 x 6 + pi 9) times the depth,
    // narrowed by (r - z) / r on average.
    let src = "part tube material PLA {\n  body = cylinder(d: 40, h: 50)\n  window = cut slot(20, 6, depth: 1) on body.side at {angle: 0, z: 25} wrap\n}\n";
    let m = clean(src);
    let removed = PI * 400.0 * 50.0 - volume(&m, "tube");
    close(removed, (14.0 * 6.0 + PI * 9.0) * 1.0 * (1.0 - 0.5 / 20.0), 1e-4);
    // Without `wrap` the slot is cut straight (flat-bottomed): a different volume.
    let flat = evaluate(&src.replace(" wrap", ""));
    assert!((PI * 400.0 * 50.0 - volume(&flat, "tube") - removed).abs() > 1.0);
    // A 16 x 10 badge 1 high on a ball 50 across: on the sphere the area grows by
    // ((R + z) / R)^2 going out, less the azimuthal map's shrink round the badge's middle
    // (about 1 - rho^2 / (6 R^2), under 1%).
    let src = "part dome material PLA {\n  body = sphere(d: 50)\n  badge = add rect(16, 10, h: 1) on body.side wrap\n}\n";
    let m = clean(src);
    let added = volume(&m, "dome") - 4.0 / 3.0 * PI * 25f64.powi(3);
    let r: f64 = 25.0;
    close(added, 160.0 * (1.0 + 1.0 / r + 1.0 / (3.0 * r * r)), 1e-2);
    assert!(summary(&m, "dome", "badge").contains("wrapped over the ball"), "{}", summary(&m, "dome", "badge"));
}

#[test]
fn wrapping_mistakes_are_explained() {
    // Longer than the way round: it would lap over itself.
    let src = "part p material PLA {\n  rod = cylinder(d: 10, h: 20)\n  t = cut text(\"PLOCEUS BUILD\", size: 8, depth: 0.4) on rod.side at {angle: 0, z: 10}\n}\n";
    let m = evaluate(src);
    assert!(codes(&m).contains(&"E0663"), "{}", rendered(&m, src));
    // A solid that is not an outline does not wrap.
    let src = "part p material PLA {\n  rod = cylinder(d: 30, h: 20)\n  t = add sphere(d: 4) on rod.side at {angle: 0, z: 10} wrap\n}\n";
    let m = evaluate(src);
    assert!(codes(&m).contains(&"E0663"), "{}", rendered(&m, src));
}

// ---------------------------------------------------------------------------------------
// Textures

/// A spherical cap `h` high on a base `d` across.
fn cap(d: f64, h: f64) -> f64 {
    PI * h * (3.0 * (d / 2.0).powi(2) + h * h) / 6.0
}

#[test]
fn dimples_and_bumps_on_a_flat_face_are_whole_caps() {
    let src = "part pad material PLA {\n  body = box(40, 30, h: 5)\n  dots = cut dimples(d: 3, depth: 0.6) on body.top\n}\n";
    let m = clean(src);
    let s = summary(&m, "pad", "dots");
    let n = count(s, "dimples");
    assert!(n > 40, "{s}");
    close(6000.0 - volume(&m, "pad"), n as f64 * cap(3.0, 0.6), 1e-9);
    let src = "part pad material PLA {\n  body = box(40, 30, h: 5)\n  nubs = add bumps(d: 2.5, h: 0.8) on body.top\n}\n";
    let m = clean(src);
    let s = summary(&m, "pad", "nubs");
    let n = count(s, "bumps");
    close(volume(&m, "pad") - 6000.0, n as f64 * cap(2.5, 0.8), 1e-9);
    // Kept clear of a hole: copies go only where all of one is on the face.
    let src = "part pad material PLA {\n  body = box(40, 30, h: 5)\n  hole = cut hole(d: 12) on body.top through\n  dots = cut dimples(d: 3, depth: 0.6) on body.top\n}\n";
    let m = clean(src);
    let k = count(summary(&m, "pad", "dots"), "dimples");
    assert!(k < count(summary(&evaluate(&src.replace("  hole = cut hole(d: 12) on body.top through\n", "")), "pad", "dots"), "dimples"));
    close(6000.0 - PI * 36.0 * 5.0 - volume(&m, "pad"), k as f64 * cap(3.0, 0.6), 1e-9);
}

#[test]
fn a_golf_ball_of_dimples_is_one_cut() {
    let src = "part ball material PLA {\n  body = sphere(d: 42)\n  dimples = cut dimples(d: 3.5, depth: 0.4) on body.side\n}\n";
    let slow = timing::starved();
    let t = std::time::Instant::now();
    let m = clean(src);
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let s = summary(&m, "ball", "dimples");
    let n = count(s, "dimples");
    assert!(n > 150 && s.contains("one cut"), "{s}");
    // Each dimple is a sphere of radius rho = (a^2 + h^2) / 2h meeting the ball: the lens
    // between the two spheres, with a (the rim radius) measured on the ball.
    let removed = 4.0 / 3.0 * PI * 21f64.powi(3) - volume(&m, "ball");
    assert!(removed > 0.8 * n as f64 * cap(3.5, 0.4) && removed < 1.2 * n as f64 * cap(3.5, 0.4), "{removed} for {n}");
    eprintln!("golf ball: {n} dimples in {ms:.0} ms");
    assert!(ms < timing::scale(30_000.0, slow), "{ms} ms");
}

#[test]
fn a_straight_knurl_round_a_knob_is_one_boolean() {
    let src = "part knob material PLA {\n  body = cylinder(d: 30, h: 15)\n  grip = cut knurl(pitch: 2, depth: 0.5) on body.side\n}\n";
    let m = clean(src);
    let s = summary(&m, "knob", "grip");
    // floor(pi 30 / 2) = 47 grooves, each a 90 degree V 0.5 deep: about depth^2 in section.
    assert_eq!(count(s, "grooves"), 47, "{s}");
    assert!(s.contains("1 boolean"), "{s}");
    let removed = PI * 225.0 * 15.0 - volume(&m, "knob");
    close(removed, 47.0 * 0.25 * 15.0, 0.03);
    // No note that the grooves are an empty hollow to fill.
    assert!(!m.notes.iter().any(|n| n.contains("hollows with nothing modelled")), "{:?}", m.notes);
}

#[test]
fn a_diamond_knurl_on_a_flat_face() {
    let src = "part pad material PLA {\n  body = box(40, 30, h: 5)\n  grip = cut knurl(pitch: 2, depth: 0.5) on body.top\n}\n";
    let m = clean(src);
    let s = summary(&m, "pad", "grip");
    assert!(s.contains("diamond at 30 deg"), "{s}");
    // Every groove runs out past the face's edges; the depth is 0.5 everywhere.
    let (lo, hi) = body(&m, "pad").bounds().unwrap();
    close(hi.z, 5.0, 1e-12);
    close(lo.z, 0.0, 1e-12);
    let removed = 6000.0 - volume(&m, "pad");
    // Two sets of grooves 2 apart over 40 x 30, each removing about depth^2 per unit length,
    // less where they cross: between one set's and twice that.
    let one = 40.0 * 30.0 / 2.0 * 0.25;
    assert!(removed > one && removed < 2.0 * one, "{removed}");
}

#[test]
fn texture_mistakes_are_explained() {
    let cases = [
        ("grip = cut knurl(pitch: 40, depth: 0.5, angle: 30 deg) on rod.side", "E0664"),
        ("grip = cut knurl(pitch: 1, depth: 0.5) on rod.side", "E0664"),
        ("grip = add knurl(pitch: 2, depth: 0.5) on rod.side", "E0664"),
        ("grip = cut knurl(pitch: 2, depth: 0.5)", "E0664"),
        ("dots = cut dimples(d: 3, depth: 2) on rod.top", "E0664"),
        ("dots = cut dimples(d: 3, depth: 0.5, pitch: 3) on rod.top", "E0664"),
        ("dots = cut bumps(d: 3, h: 0.5) on rod.top", "E0664"),
        ("grip = cut knurl(pitch: 1.2, depth: 0.3) on rod.side", "W0661"),
        ("dots = cut dimples(d: 3, depth: 0.1) on rod.top", "W0661"),
    ];
    for (line, code) in cases {
        let src = format!("part p material PLA {{\n  rod = cylinder(d: 30, h: 20)\n  {line}\n}}\n");
        let m = evaluate(&src);
        assert!(codes(&m).contains(&code), "{line}: {}", rendered(&m, &src));
        assert!(m.diags.iter().filter(|d| d.code == code).all(|d| d.fix.is_some()), "{line}: {}", rendered(&m, &src));
    }
}
