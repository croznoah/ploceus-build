//! A fillet round the whole outline of a flat face whose walls stand square to it, where the
//! outline turns sharp corners between curved walls (a gear's flanks, tips and roots): built
//! as one rounded band. Its volume is checked against the round's own law, independent of
//! how the band is built: at depth z the section is the outline with every side moved in by
//! d = r - sqrt(r^2 - (r - z)^2), so the volume taken is the integral over z of the area the
//! moved outline loses.

use panda_geom::{Frame, Surface, v2, v3};
use panda_kernel::gearing::{self, ToothForm};
use panda_kernel::*;
use std::f64::consts::{FRAC_PI_2, PI};

fn gear_outline(z: usize, m: f64) -> Profile {
    gearing::outline(z, &ToothForm { z: z as f64, m, alpha: 20f64.to_radians(), add: m, ded: 1.25 * m }).unwrap()
}

/// Every edge of the faces tagged `role`.
fn face_edges(b: &Body, role: &str) -> Vec<EdgeId> {
    let mut out = Vec::new();
    for (i, f) in b.faces.iter().enumerate() {
        if f.tag.role != role {
            continue;
        }
        for &l in &b.faces[i].loops {
            for &c in &b.loops[l.ix()].coedges {
                out.push(b.coedges[c.ix()].edge);
            }
        }
    }
    out
}

/// The area of a profile with every side moved in by `d` (corners run on to where the moved
/// sides meet).
fn area_in(p: &Profile, d: f64) -> f64 {
    let p = p.clone().normalized();
    let a = |l: &ProfileLoop| draft::offset_loop(l, d).unwrap().signed_area();
    a(&p.outer) + p.holes.iter().map(a).sum::<f64>()
}

/// The volume a round of radius `r` takes off the rim of a prism of `p`, by the law.
fn round_takes(p: &Profile, r: f64) -> f64 {
    // psi from the face (d = r, z = 0) to the wall (d = 0, z = r): dz = r sin psi dpsi.
    let a0 = area_in(p, 0.0);
    let n = 400;
    let h = FRAC_PI_2 / n as f64;
    let f = |psi: f64| (a0 - area_in(p, r * (1.0 - psi.sin()))) * r * psi.sin();
    // Simpson.
    let mut s = f(0.0) + f(FRAC_PI_2);
    for k in 1..n {
        s += f(k as f64 * h) * if k % 2 == 1 { 4.0 } else { 2.0 };
    }
    s * h / 3.0
}

fn check_round(p: &Profile, h: f64, r: f64, role: &str, what: &str) -> Body {
    let g = extrude(&Frame::WORLD, p, h, &ExtrudeNames::new("g")).unwrap();
    let plain = mass_props(&g).volume;
    let t = std::time::Instant::now();
    let out = blend(&g, &face_edges(&g, role), BlendKind::Fillet, r, "f").unwrap_or_else(|e| panic!("{what}: {}", e.message));
    let took = t.elapsed();
    let v = validate(&out);
    assert!(v.problems.is_empty(), "{what}: {:?}", v.problems);
    let want = round_takes(p, r);
    let got = plain - mass_props(&out).volume;
    assert!((got - want).abs() < 2e-5 * want, "{what}: takes {got} mm³, the law says {want}");
    // The rounds' own faces: tori round the arcs of the outline.
    let tori = (0..out.faces.len()).filter(|&i| out.faces[i].tag.feature == "f" && matches!(out.surface_of(FaceId(i as u32)), Surface::Torus { .. })).count();
    assert!(tori > 0, "{what}: no exact torus among the rounds");
    eprintln!("{what}: {took:?}, takes {got:.5} mm³");
    out
}

#[test]
fn a_spur_gear_rounds_along_its_top_outline() {
    check_round(&gear_outline(16, 1.5), 8.0, 0.3, "top", "16 teeth m1.5 r0.3");
}

#[test]
fn a_spur_gear_rounds_along_its_bottom_outline() {
    check_round(&gear_outline(30, 2.0), 8.0, 0.5, "bottom", "30 teeth m2 r0.5");
}

#[test]
fn a_small_gear_with_narrow_tips_rounds() {
    check_round(&gear_outline(12, 1.0), 5.0, 0.3, "top", "12 teeth m1 r0.3");
}

#[test]
fn a_gear_with_a_bore_rounds_the_bore_too() {
    let mut p = gear_outline(20, 2.0);
    p.holes.push(circle_loop(v2(0.0, 0.0), 4.0, "bore"));
    let out = check_round(&p, 8.0, 0.4, "top", "20 teeth with a bore");
    // The bore's round is one torus about the bore's axis.
    let bore = (0..out.faces.len()).filter(|&i| matches!(out.surface_of(FaceId(i as u32)), Surface::Torus { major, .. } if (major - 4.4).abs() < 1e-9)).count();
    assert_eq!(bore, 1);
}

#[test]
fn a_cylinder_with_a_round_bite_rounds_both_walls() {
    // Two circles meeting at sharp corners: the outline of a disc with a bite taken out.
    let a = extrude(&Frame::WORLD, &Profile { outer: circle_loop(v2(0.0, 0.0), 15.0, "a"), holes: vec![] }, 10.0, &ExtrudeNames::new("a")).unwrap();
    let c = extrude(&Frame { origin: v3(0.0, 0.0, -5.0), ..Frame::WORLD }, &Profile { outer: circle_loop(v2(18.0, 0.0), 10.0, "b"), holes: vec![] }, 30.0, &ExtrudeNames::new("b")).unwrap();
    let g = boolean(&a, &c, BoolOp::Subtract).unwrap();
    let plain = mass_props(&g).volume;
    let out = blend(&g, &face_edges(&g, "top"), BlendKind::Fillet, 2.0, "f").unwrap();
    assert!(validate(&out).problems.is_empty());
    // By the law: the disc of radius 15 - d less the bite of radius 10 + d.
    let lens = |r1: f64, r2: f64, dd: f64| {
        let a = r1 * r1 * ((dd * dd + r1 * r1 - r2 * r2) / (2.0 * dd * r1)).acos();
        let b = r2 * r2 * ((dd * dd + r2 * r2 - r1 * r1) / (2.0 * dd * r2)).acos();
        a + b - 0.5 * ((-dd + r1 + r2) * (dd + r1 - r2) * (dd - r1 + r2) * (dd + r1 + r2)).sqrt()
    };
    let area = |d: f64| PI * (15.0 - d).powi(2) - lens(15.0 - d, 10.0 + d, 18.0);
    let (r, n) = (2.0, 2000);
    let mut want = 0.0;
    for k in 0..n {
        let psi = (k as f64 + 0.5) / n as f64 * FRAC_PI_2;
        want += (area(0.0) - area(r * (1.0 - psi.sin()))) * r * psi.sin() * FRAC_PI_2 / n as f64;
    }
    let got = plain - mass_props(&out).volume;
    assert!((got - want).abs() < 1e-5 * want, "takes {got}, the law says {want}");
}

#[test]
fn a_helical_gear_is_not_rounded_square_to_its_face() {
    // Its flanks lean from square to the face: the band built square would not be the round.
    let p = gear_outline(20, 2.0);
    let g = gearing::helical(&Frame::WORLD, &p, 10.0, 0.2, "g").unwrap();
    let top: Vec<EdgeId> = face_edges(&g, "top");
    assert!(!top.is_empty());
    if let Ok(out) = blend(&g, &top, BlendKind::Fillet, 0.4, "f") {
        // Whatever builds must be a valid solid.
        assert!(validate(&out).problems.is_empty());
    }
}

#[test]
fn a_round_wider_than_a_tooth_tip_rounds_the_tip_away() {
    // The tip land and the flanks' short first arcs round away: their neighbours' rounds meet
    // beyond them. A valid solid, taking less than the chamfer of the same size (the round of
    // a convex edge lies within its chamfer) and more than the round of a smaller size.
    for &(z, m, r, r0) in &[(16usize, 1.5, 0.9, 0.3), (12, 1.0, 0.6, 0.3)] {
        let p = gear_outline(z, m);
        let g = extrude(&Frame::WORLD, &p, 8.0, &ExtrudeNames::new("g")).unwrap();
        let plain = mass_props(&g).volume;
        let top = face_edges(&g, "top");
        let what = format!("{z} teeth m{m} r{r}");
        let t = std::time::Instant::now();
        let out = blend(&g, &top, BlendKind::Fillet, r, "f").unwrap_or_else(|e| panic!("{what}: {}", e.message));
        let took = t.elapsed();
        let v = validate(&out);
        assert!(v.problems.is_empty(), "{what}: {:?}", v.problems);
        let takes = plain - mass_props(&out).volume;
        let chamfer = blend(&g, &top, BlendKind::Chamfer, r, "c").map_or(f64::INFINITY, |c| plain - mass_props(&c).volume);
        let smaller = plain - mass_props(&blend(&g, &top, BlendKind::Fillet, r0, "f").unwrap()).volume;
        assert!(takes < chamfer && takes > smaller, "{what}: takes {takes}, the chamfer {chamfer}, r{r0} {smaller}");
        eprintln!("{what}: {took:?}, takes {takes:.5} mm³ (chamfer {chamfer:.5})");
    }
}

#[test]
fn a_flat_tip_narrower_than_the_round_rounds_away() {
    // A wedge with a round back and a 1 mm flat tip, rounded 1.5 mm: the tip goes, and the
    // sides' rounds meet in a ridge. The outline is convex, so moved in by d it is where every
    // side moved in by d still holds (a side that rounds away is implied by its neighbours):
    // the law's areas come from clipping the moved disc by the moved sides.
    // A slice of a disc of radius 15 from 60 to 120 degrees, its point cut off flat 1 mm wide.
    let rr = 15.0f64;
    let (fr, fl) = (v2(rr * (PI / 3.0).cos(), rr * (PI / 3.0).sin()), v2(-rr * (PI / 3.0).cos(), rr * (PI / 3.0).sin()));
    let (tl, tr) = (v2(-0.5, 1.0), v2(0.5, 1.0));
    let outer = ProfileLoop {
        segs: vec![
            Seg::Line { a: tl, b: tr, role: "tip".into() },
            Seg::Line { a: tr, b: fr, role: "right".into() },
            Seg::Arc { c: v2(0.0, 0.0), r: rr, a0: PI / 3.0, sweep: PI / 3.0, role: "back".into() },
            Seg::Line { a: fl, b: tl, role: "left".into() },
        ],
    };
    let p = Profile { outer, holes: vec![] };
    let r = 1.5;
    let g = extrude(&Frame::WORLD, &p, 10.0, &ExtrudeNames::new("g")).unwrap();
    let plain = mass_props(&g).volume;
    let out = blend(&g, &face_edges(&g, "top"), BlendKind::Fillet, r, "f").unwrap_or_else(|e| panic!("{}", e.message));
    assert!(validate(&out).problems.is_empty(), "{:?}", validate(&out).problems);
    // Area moved in by d: a fine polygon of the disc of radius rr - d, clipped by each side
    // line moved in by d.
    let lines = [(tl, tr), (tr, fr), (fl, tl)];
    let area = |d: f64| {
        let n = 20000;
        let mut poly: Vec<panda_geom::Vec2> = (0..n).map(|k| {
            let t = 2.0 * PI * k as f64 / n as f64;
            v2((rr - d) * t.cos(), (rr - d) * t.sin())
        }).collect();
        for &(a, b) in &lines {
            let dir = (b - a).normalized();
            let nl = v2(-dir.y, dir.x);
            let a = a + nl * d;
            let inside = |q: panda_geom::Vec2| (q - a).dot(nl) >= 0.0;
            let mut next = Vec::new();
            for k in 0..poly.len() {
                let (p0, p1) = (poly[k], poly[(k + 1) % poly.len()]);
                if inside(p0) {
                    next.push(p0);
                }
                if inside(p0) != inside(p1) {
                    let (f0, f1) = ((p0 - a).dot(nl), (p1 - a).dot(nl));
                    next.push(p0 + (p1 - p0) * (f0 / (f0 - f1)));
                }
            }
            poly = next;
        }
        0.5 * (0..poly.len()).map(|k| poly[k].cross(poly[(k + 1) % poly.len()])).sum::<f64>()
    };
    let (a0, n) = (area(0.0), 400);
    let mut want = 0.0;
    for k in 0..n {
        let psi = (k as f64 + 0.5) / n as f64 * FRAC_PI_2;
        want += (a0 - area(r * (1.0 - psi.sin()))) * r * psi.sin() * FRAC_PI_2 / n as f64;
    }
    let got = plain - mass_props(&out).volume;
    assert!((got - want).abs() < 1e-4 * want, "takes {got}, the law says {want}");
}

#[test]
fn a_round_too_big_for_the_teeth_is_refused_for_its_size() {
    // Moved in 1.2 mm the flanks fold back near the base circle (an involute bends tighter
    // there): refused as too big, not as unbuilt.
    let g = extrude(&Frame::WORLD, &gear_outline(16, 1.5), 8.0, &ExtrudeNames::new("g")).unwrap();
    let e = blend(&g, &face_edges(&g, "top"), BlendKind::Fillet, 1.2, "f").err().expect("refused");
    assert!(e.message.contains("does not fit round this outline"), "{}", e.message);
    assert_eq!(e.hint.as_deref(), Some("use a smaller radius"));
}
