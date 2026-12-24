//! Unseen cases for sculpting, wrapping and textures, each a design an agent could plausibly
//! write: grooves that must stop at something standing on the knurled face, a part bent twice,
//! lettering wrapped off and on a cylinder's seam.

use ploceus_eval::{Model, evaluate};
use ploceus_geom::{Vec3, v3};
use std::f64::consts::PI;

fn part<'a>(m: &'a Model, name: &str) -> &'a ploceus_eval::PartModel {
    m.parts.iter().find(|p| p.name == name).expect("part")
}
fn body<'a>(m: &'a Model, name: &str) -> &'a ploceus_kernel::Body {
    part(m, name).body.as_ref().expect("body")
}
fn volume(m: &Model, name: &str) -> f64 {
    ploceus_kernel::mass_props(body(m, name)).volume
}
fn summary<'a>(m: &'a Model, p: &str, f: &str) -> &'a str {
    &part(m, p).features.iter().find(|x| x.name == f).expect("feature").summary
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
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
fn inside(b: &ploceus_kernel::Body, q: Vec3) -> bool {
    let odd = |d: Vec3| ploceus_kernel::ray_hits(b, q, d.normalized()).into_iter().filter(|(t, _)| *t > 1e-6).count() % 2 == 1;
    odd(v3(0.31, 0.57, 0.76)) && odd(v3(-0.62, 0.23, -0.75))
}
fn count(s: &str, word: &str) -> usize {
    let i = s.find(&format!(" {word}")).unwrap_or_else(|| panic!("no `{word}` in {s}"));
    s[..i].rsplit(' ').next().unwrap().parse().unwrap()
}

#[test]
fn a_knurl_stops_short_of_a_boss_standing_on_the_face() {
    // Grooves used to run on through the boss's foot (cutting it and tunnelling under it).
    let src = "part plate material PLA {\n  body = box(40, 30, h: 5)\n  boss = add cylinder(d: 10, h: 8) on body.top\n  grip = cut knurl(pitch: 2, depth: 0.5) on body.top\n}\n";
    let m = clean(src);
    let s = summary(&m, "plate", "grip");
    assert!(s.contains("stopped short of features standing on the face"), "{s}");
    let b = body(&m, "plate");
    for k in 0..36 {
        let a = k as f64 * PI / 18.0;
        // In the boss just above the face, and in the plate under the boss's foot.
        assert!(inside(b, v3(4.9 * a.cos(), 4.9 * a.sin(), 5.15)), "boss cut at {a}");
        assert!(inside(b, v3(4.6 * a.cos(), 4.6 * a.sin(), 4.7)), "tunnel under the boss at {a}");
    }
    // Away from the boss the grooves still run out over the plate's edges.
    assert!(!inside(b, v3(-19.95, 0.0, 4.9)) || !inside(b, v3(-19.95, 1.0, 4.9)) || !inside(b, v3(-19.95, -1.0, 4.9)));
}

#[test]
fn a_knurl_round_a_knob_stops_at_its_flange() {
    let src = "part knob material PLA {\n  body = cylinder(d: 30, h: 15)\n  flange = add cylinder(d: 40, h: 3) on body.top\n  grip = cut knurl(pitch: 2, depth: 0.5) on body.side\n}\n";
    let m = clean(src);
    let s = summary(&m, "knob", "grip");
    assert_eq!(count(s, "grooves"), 47, "{s}");
    assert!(s.contains("47 groove ends stopped short"), "{s}");
    let b = body(&m, "knob");
    for k in 0..94 {
        let a = k as f64 * PI / 47.0 + 0.01;
        assert!(inside(b, v3(15.2 * a.cos(), 15.2 * a.sin(), 15.05)), "flange cut at {a}");
    }
    // Each groove runs from below the bottom (run out) to 0.05 short of the flange:
    // 47 V grooves 0.5 deep (0.25 mm² across) about 14.95 long.
    let removed = PI * 225.0 * 15.0 + PI * 400.0 * 3.0 - volume(&m, "knob");
    let expect = 47.0 * 0.25 * 14.95;
    assert!((removed - expect).abs() < 0.03 * expect, "{removed} {expect}");
}

#[test]
fn a_part_bent_twice_keeps_its_volume() {
    // The second bend's thickness is the plate's (4), not the height of the end the first
    // bend stood up (which made it bend round the wrong radius and grow by 10%).
    let src = "part tray material PLA {\n  body = box(40, 20, h: 4)\n  b1 = bend(90 deg, toward: +z, r: 3, at: 10)\n  b2 = bend(90 deg, toward: +z, r: 3, at: -10)\n}\n";
    let m = clean(src);
    let v = volume(&m, "tray");
    assert!((v - 3200.0).abs() < 1e-6, "{v}");
    let s = summary(&m, "tray", "b2");
    assert!(s.contains("round inside r 3 (7.85 long"), "{s}");
    // The second bend's upright: inside radius 3 from x = -10, its outside at x = -10 + 7.
    let (lo, hi) = body(&m, "tray").bounds().unwrap();
    assert!((hi.x - (-3.0)).abs() < 1e-6 && (lo.x + 20.0).abs() < 1e-9, "{lo:?} {hi:?}");
}

#[test]
fn text_wrapped_on_and_off_the_seam_gives_the_same_engraving() {
    // At angle 180 the lettering joins the face directly; at angle 0 it straddles the
    // cylinder's seam, which is turned out of its way first. Both remove area * depth
    // narrowed by the curve, exactly, and both floors are the exact cylinder 0.8 in.
    let mut removed = Vec::new();
    for angle in [0, 180] {
        let src = format!("part mug material PLA {{\n  body = cylinder(d: 80, h: 95)\n  inside = cut cylinder(d: 72, depth: 90) on body.top\n  name = cut text(\"PLOCEUS\", size: 12, depth: 0.8) on body.side at {{angle: {angle}, z: 50}}\n}}\ncheck volume(mug.inside) >= 350 ml\n");
        let m = clean(&src);
        removed.push(PI * 1600.0 * 95.0 - PI * 1296.0 * 90.0 - volume(&m, "mug"));
        let b = body(&m, "mug");
        let floors: Vec<_> = b.faces.iter().filter(|f| f.tag.feature == "name" && f.tag.role == "floor").collect();
        assert!(!floors.is_empty());
        for f in floors {
            assert!(matches!(&b.surfaces[f.surface.ix()], ploceus_geom::Surface::Cylinder { radius, .. } if (radius - 39.2).abs() < 1e-12));
        }
    }
    // Area * depth * (1 - depth / 2r), the ink area from the font's outline.
    let o = ploceus_kernel::text::outline(ploceus_kernel::text::bundled(false), "PLOCEUS", &ploceus_kernel::text::TextStyle { size: 12.0, spacing: 0.0, align: ploceus_kernel::text::Align::Center }).unwrap();
    let exact = o.profiles.iter().map(|p| p.area()).sum::<f64>() * 0.8 * (1.0 - 0.4 / 40.0);
    // (Through the general boolean it is off by about 1e-6, in its fitted intersections.)
    for r in &removed {
        assert!((r - exact).abs() < 1e-8 * exact, "{removed:?} {exact}");
    }
    // Raised text and a wrapped badge on a ball, the same way.
    let src = "part cup material PLA {\n  body = cylinder(d: 60, h: 80)\n  name = add text(\"HELLO\", size: 8, h: 0.8) on body.side at {angle: 180, z: 40}\n}\n";
    let m = clean(src);
    assert!(volume(&m, "cup") > PI * 900.0 * 80.0 + 10.0);
}

#[test]
fn text_too_long_for_the_way_round_gets_a_size_that_fits() {
    let src = "part ring material PLA {\n  body = cylinder(d: 20, h: 8)\n  name = cut text(\"A VERY LONG NAME HERE OK\", size: 6, depth: 0.5) on body.side at {z: 4}\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0663").expect("refused");
    let fix = d.fix.clone().expect("a fix");
    // The fix names a size, and that size builds.
    let size: f64 = fix.split("size: ").nth(1).and_then(|t| t.split(|c: char| !(c.is_ascii_digit() || c == '.')).next()).and_then(|t| t.parse().ok()).unwrap_or_else(|| panic!("no size in {fix}"));
    let fixed = src.replace("size: 6", &format!("size: {size}"));
    let m = evaluate(&fixed);
    assert!(!m.diags.iter().any(|d| d.code == "E0663"), "{}", rendered(&m, &fixed));
}

#[test]
fn copies_and_second_lines_wrapped_round_a_cylinder_or_a_ball_match_their_closed_forms() {
    // Eight 10 x 3 slots round a drum, 0.8 deep: each removes its area * depth * (1 - d/2r).
    let src = "part drum material PLA {\n  body = cylinder(d: 50, h: 30)\n  marks = cut slot(10, 3, depth: 0.8) on body.side at around(8) wrap\n}\n";
    let m = clean(src);
    let slot = 7.0 * 3.0 + PI * 2.25;
    let removed = PI * 625.0 * 30.0 - volume(&m, "drum");
    let exact = 8.0 * slot * 0.8 * (1.0 - 0.4 / 25.0);
    assert!((removed - exact).abs() < 1e-8 * exact, "{removed} {exact}");
    assert_eq!(body(&m, "drum").faces.iter().filter(|f| f.tag.feature == "marks" && f.tag.role == "floor").map(|f| f.tag.instance).collect::<std::collections::BTreeSet<_>>().len(), 8);
    // Two lines of raised text, one above the other: the second goes on the face the first
    // left (with the first one's letter islands on the same cylinder).
    let src = "part tag material PLA {\n  body = cylinder(d: 30, h: 20)\n  a = add text(\"ONE\", size: 5, h: 0.6) on body.side at {angle: 0, z: 6}\n  b = add text(\"TWO\", size: 5, h: 0.6) on body.side at {angle: 0, z: 14}\n}\n";
    let m = evaluate(src);
    let o = |w: &str| ploceus_kernel::text::outline(ploceus_kernel::text::bundled(false), w, &ploceus_kernel::text::TextStyle { size: 5.0, spacing: 0.0, align: ploceus_kernel::text::Align::Center }).unwrap().profiles.iter().map(|p| p.area()).sum::<f64>();
    let added = volume(&m, "tag") - PI * 225.0 * 20.0;
    let exact = (o("ONE") + o("TWO")) * 0.6 * (1.0 + 0.3 / 15.0);
    assert!((added - exact).abs() < 1e-8 * exact, "{added} {exact}");
    // Engraved on a ball, off its pole: area * depth * (1 - d/R + d^2/3R^2) less the
    // azimuthal map's shrink, under 1%.
    let src = "part dome material PLA {\n  body = sphere(d: 60)\n  logo = cut text(\"HI\", size: 10, depth: 0.8) on body.side at {angle: 90, z: 40}\n}\n";
    let m = clean(src);
    let removed = 4.0 / 3.0 * PI * 27000.0 - volume(&m, "dome");
    let r: f64 = 30.0;
    let exact = ploceus_kernel::text::outline(ploceus_kernel::text::bundled(false), "HI", &ploceus_kernel::text::TextStyle { size: 10.0, spacing: 0.0, align: ploceus_kernel::text::Align::Center }).unwrap().profiles.iter().map(|p| p.area()).sum::<f64>() * 0.8 * (1.0 - 0.8 / r + 0.64 / (3.0 * r * r));
    assert!((removed - exact).abs() < 1e-2 * exact, "{removed} {exact}");
}

#[test]
fn a_knurl_too_fine_both_ways_says_both_and_the_fix_clears_it() {
    // Too shallow and with ridges too thin: the digest keeps one warning per line and code,
    // so both facts must be in it, and the fix it gives must build clean.
    let src = "part plate material PLA {\n  body = box(30, 20, h: 4)\n  grip = cut knurl(pitch: 1, depth: 0.35, angle: 0) on body.top\n}\n";
    let m = evaluate(src);
    let w: Vec<_> = m.diags.iter().filter(|d| d.code == "W0661").collect();
    assert_eq!(w.len(), 1, "{}", rendered(&m, src));
    assert!(w[0].message.contains("deep") && w[0].message.contains("ridges"), "{}", w[0].message);
    let fix = w[0].fix.clone().unwrap();
    assert!(fix.contains("`depth: 0.4`") && fix.contains("`pitch: 1.6`"), "{fix}");
    let fixed = src.replace("pitch: 1, depth: 0.35", "pitch: 1.6, depth: 0.4");
    let m = evaluate(&fixed);
    assert!(!m.diags.iter().any(|d| d.code == "W0661"), "{}", rendered(&m, &fixed));
}
