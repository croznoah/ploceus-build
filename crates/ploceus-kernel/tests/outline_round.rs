//! A fillet round the whole outline of a flat face whose walls stand square to it, where the
//! outline turns sharp corners between curved walls (a gear's flanks, tips and roots): built
//! as one rounded band. Its volume is checked against the round's own law, independent of
//! how the band is built: at depth z the section is the outline with every side moved in by
//! d = r - sqrt(r^2 - (r - z)^2), so the volume taken is the integral over z of the area the
//! moved outline loses.

use ploceus_geom::{Frame, Surface, v2, v3};
use ploceus_kernel::gearing::{self, ToothForm};
use ploceus_kernel::*;
use std::f64::consts::{FRAC_PI_2, PI};

fn gear_outline(z: usize, m: f64) -> Profile {
    gearing::outline(z, &ToothForm { z: z as f64, m, alpha: 20f64.to_radians(), add: m, ded: 1.25 * m, thin: 0.0 }).unwrap()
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
        let mut poly: Vec<ploceus_geom::Vec2> = (0..n).map(|k| {
            let t = 2.0 * PI * k as f64 / n as f64;
            v2((rr - d) * t.cos(), (rr - d) * t.sin())
        }).collect();
        for &(a, b) in &lines {
            let dir = (b - a).normalized();
            let nl = v2(-dir.y, dir.x);
            let a = a + nl * d;
            let inside = |q: ploceus_geom::Vec2| (q - a).dot(nl) >= 0.0;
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

#[test]
fn a_polygon_with_a_spline_run_rounds_by_the_law_in_few_pieces() {
    // Two corners and a spline run with a tight bend: the round's canal face is fitted where
    // it needs it, not in hundreds of pieces everywhere (it took 1.5 s to build and check).
    let p = polygon_smooth(&[(v2(0.0, 0.0), 0.0, false), (v2(10.0, -6.0), 0.0, true), (v2(20.0, 0.0), 0.0, true), (v2(30.0, 6.0), 0.0, true), (v2(40.0, 0.0), 0.0, false), (v2(40.0, 20.0), 0.0, false), (v2(0.0, 20.0), 0.0, false)]).unwrap();
    let out = check_round_any(&p, 10.0, 1.0, "top", "spline run");
    let pieces: usize = (0..out.faces.len()).filter_map(|i| match out.surface_of(FaceId(i as u32)) {
        Surface::Spline(s) => Some(s.nu),
        _ => None,
    }).sum();
    assert!(pieces < 1500, "{pieces} control columns in the canal faces");
}

#[test]
fn a_teardrop_of_one_spline_run_rounds_by_the_law() {
    // One corner and one smooth run back to it: two sides meeting at the corner (it was one
    // side ending where it started, which neither a cut nor a round could follow).
    let p = polygon_smooth(&[(v2(0.0, 0.0), 0.0, false), (v2(20.0, -6.0), 0.0, true), (v2(40.0, 0.0), 0.0, true), (v2(20.0, 12.0), 0.0, true)]).unwrap();
    assert_eq!(p.outer.segs.len(), 2);
    check_round_any(&p, 10.0, 1.0, "top", "teardrop");
    check_round_any(&p, 10.0, 0.6, "bottom", "teardrop bottom");
    // And a cut across it builds.
    let g = extrude(&Frame::WORLD, &p, 10.0, &ExtrudeNames::new("g")).unwrap();
    let k = extrude(&Frame { origin: v3(0.0, 0.0, 9.0), ..Frame::WORLD }, &Profile::rect(200.0, 200.0), 5.0, &ExtrudeNames::new("k")).unwrap();
    let cut = boolean(&g, &k, BoolOp::Subtract).unwrap();
    assert!(validate(&cut).problems.is_empty());
    assert!((mass_props(&cut).volume - 0.9 * mass_props(&g).volume).abs() < 1e-6 * mass_props(&g).volume);
}

/// The fillet of `p`'s prism along the face `role`, valid and taking what the law says.
fn check_round_any(p: &Profile, h: f64, r: f64, role: &str, what: &str) -> Body {
    let g = extrude(&Frame::WORLD, p, h, &ExtrudeNames::new("g")).unwrap();
    let plain = mass_props(&g).volume;
    let out = blend(&g, &face_edges(&g, role), BlendKind::Fillet, r, "f").unwrap_or_else(|e| panic!("{what}: {}", e.message));
    let v = validate(&out);
    assert!(v.problems.is_empty(), "{what}: {:?}", v.problems);
    let want = round_takes_dense(p, r);
    let got = plain - mass_props(&out).volume;
    assert!((got - want).abs() < 1e-4 * want, "{what}: takes {got} mm³, the law says {want}");
    out
}

/// The area of `p` with every side moved in by `d`, from a dense polygon of it: each short
/// chord moved in, neighbours meeting where their lines cross (at the outline's own corners
/// too). Independent of the kernel's offsets (which take a spline only as far as it bends).
fn area_in_dense(p: &Profile, d: f64) -> f64 {
    let p = p.clone().normalized();
    let ring = |l: &ProfileLoop| -> f64 {
        let mut poly: Vec<ploceus_geom::Vec2> = Vec::new();
        for s in &l.segs {
            let q = s.sample(4000);
            poly.extend_from_slice(&q[..4000]);
        }
        let n = poly.len();
        let moved: Vec<(ploceus_geom::Vec2, ploceus_geom::Vec2)> = (0..n)
            .map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % n]);
                let t = (b - a).normalized();
                let nl = v2(-t.y, t.x);
                (a + nl * d, t)
            })
            .collect();
        let pts: Vec<ploceus_geom::Vec2> = (0..n)
            .map(|i| {
                let ((pa, ta), (pb, tb)) = (moved[(i + n - 1) % n], moved[i]);
                let den = ta.cross(tb);
                if den.abs() < 1e-14 {
                    return pb;
                }
                pa + ta * ((pb - pa).cross(tb) / den)
            })
            .collect();
        0.5 * (0..n).map(|k| pts[k].cross(pts[(k + 1) % n])).sum::<f64>()
    };
    ring(&p.outer) + p.holes.iter().map(ring).sum::<f64>()
}

fn round_takes_dense(p: &Profile, r: f64) -> f64 {
    let a0 = area_in_dense(p, 0.0);
    let n = 200;
    let mut s = 0.0;
    for k in 0..n {
        let psi = (k as f64 + 0.5) / n as f64 * FRAC_PI_2;
        s += (a0 - area_in_dense(p, r * (1.0 - psi.sin()))) * r * psi.sin() * FRAC_PI_2 / n as f64;
    }
    s
}

#[test]
fn a_gear_with_a_hub_on_its_top_rounds_its_teeth_and_the_hub_foot() {
    // The hub stands on the face being rounded: the teeth's outline is rounded under it, and
    // the hub's foot (picked with it, an inside edge) is filled by the same radius. With a
    // bore through hub and gear, the bore stays as it was.
    let (r, rh) = (0.5, 8.0);
    let p = gear_outline(18, 2.0);
    let g = extrude(&Frame::WORLD, &p, 8.0, &ExtrudeNames::new("g")).unwrap();
    let hub = extrude(&Frame { origin: v3(0.0, 0.0, 8.0), ..Frame::WORLD }, &Profile { outer: circle_loop(v2(0.0, 0.0), rh, "hub"), holes: vec![] }, 6.0, &ExtrudeNames::new("hub")).unwrap();
    let gh = boolean(&g, &hub, BoolOp::Union).unwrap();
    let bore = extrude(&Frame { origin: v3(0.0, 0.0, -1.0), ..Frame::WORLD }, &Profile { outer: circle_loop(v2(0.0, 0.0), 2.5, "bore"), holes: vec![] }, 20.0, &ExtrudeNames::new("bore")).unwrap();
    let ghb = boolean(&gh, &bore, BoolOp::Subtract).unwrap();
    // The hub's foot: (1 - pi/4) r^2 of section, its centroid 0.2234 r out from the hub
    // (Pappus).
    let xbar = r * (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI);
    let foot = (1.0 - PI / 4.0) * r * r * 2.0 * PI * (rh + xbar);
    let want = round_takes(&p, r) - foot;
    for (body, what) in [(&gh, "hub"), (&ghb, "hub and bore")] {
        let top: Vec<EdgeId> = (0..body.faces.len()).filter(|&i| body.faces[i].tag.feature == "g" && body.faces[i].tag.role == "top").flat_map(|i| body.faces[i].loops.iter().flat_map(|&l| body.loops[l.ix()].coedges.iter().map(|&c| body.coedges[c.ix()].edge)).collect::<Vec<_>>()).collect();
        let out = blend(body, &top, BlendKind::Fillet, r, "f").unwrap_or_else(|e| panic!("{what}: {}", e.message));
        assert!(validate(&out).problems.is_empty(), "{what}: {:?}", validate(&out).problems);
        let got = mass_props(body).volume - mass_props(&out).volume;
        assert!((got - want).abs() < 1e-4 * want, "{what}: takes {got} mm³, the law says {want}");
    }
}

#[test]
fn polygons_with_spline_runs_round_by_the_law() {
    // Outlines an agent writes: corners and smooth runs (`polygon([x, y], spline([x, y], …), …)`),
    // concave and convex, rounded at the top or bottom. All were refused before (E0904).
    let c = |x: f64, y: f64| (v2(x, y), 0.0, false);
    let s = |x: f64, y: f64| (v2(x, y), 0.0, true);
    let cases: [(Vec<(ploceus_geom::Vec2, f64, bool)>, f64, &str); 4] = [
        (vec![s(20.59, 3.73), c(17.69, 20.82), c(-8.39, 22.21), c(-17.98, -2.97), s(-13.53, -16.42), c(9.48, -21.24)], 1.0, "top"),
        (vec![c(25.09, 4.48), s(17.28, 23.46), s(2.25, 23.28), s(-22.65, 15.77), c(-16.65, 2.43), s(-11.64, -11.11), s(-1.67, -16.01), c(20.16, -17.6)], 1.0, "top"),
        (vec![s(22.67, -1.9), c(13.96, 17.0), c(-2.04, 28.33), s(-25.0, 15.99), s(-12.39, -8.91), s(-6.51, -26.51), c(16.48, -14.18)], 1.0, "bottom"),
        (vec![s(29.26, -2.97), s(12.69, 14.95), c(4.27, 22.06), c(-16.08, 13.97), s(-24.89, 2.42), s(-10.62, -15.03), s(-3.72, -19.72), c(17.27, -18.4)], 1.5, "top"),
    ];
    for (k, (pts, r, role)) in cases.iter().enumerate() {
        let p = polygon_smooth(pts).unwrap();
        check_round_any(&p, 12.0, *r, role, &format!("case {k}"));
    }
}

/// What the round of radius `r` takes off the rim of a prism of the star-shaped outline `p`
/// about `o`, by the law, where the outline may bend tighter than `r`: at move d the section is
/// every point at least d from the outline (found along rays from `o`).
fn round_takes_star(p: &Profile, o: ploceus_geom::Vec2, r: f64) -> f64 {
    let p = p.clone().normalized();
    let poly: Vec<ploceus_geom::Vec2> = p.outer.segs.iter().flat_map(|s| {
        let mut q = s.sample(1500);
        q.pop();
        q
    }).collect();
    let n = poly.len();
    let dist = |q: ploceus_geom::Vec2| (0..n).map(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let t = ((q - a).dot(b - a) / (b - a).dot(b - a)).clamp(0.0, 1.0);
        (a + (b - a) * t).distance(q)
    }).fold(f64::INFINITY, f64::min);
    const RAYS: usize = 720;
    const DEEP: usize = 24;
    let mut s = 0.0;
    for k in 0..RAYS {
        let th = k as f64 / RAYS as f64 * 2.0 * PI;
        let dir = v2(th.cos(), th.sin());
        // Out from `o` to the outline.
        let edge = (0..n).filter_map(|i| {
            let (a, b) = (poly[i] - o, poly[(i + 1) % n] - o);
            let (x, y) = (dir.cross(a), dir.cross(b));
            (x * y <= 0.0 && x != y).then(|| (a + (b - a) * (x / (x - y))).dot(dir)).filter(|&t| t > 0.0)
        }).fold(0.0, f64::max);
        for j in 0..DEEP {
            let psi = (j as f64 + 0.5) / DEEP as f64 * FRAC_PI_2;
            let d = r * (1.0 - psi.sin());
            let (mut lo, mut hi) = (0.0, edge);
            for _ in 0..22 {
                let m = 0.5 * (lo + hi);
                if dist(o + dir * m) > d { lo = m } else { hi = m }
            }
            s += 0.5 * (edge * edge - lo * lo) * (2.0 * PI / RAYS as f64) * r * psi.sin() * FRAC_PI_2 / DEEP as f64;
        }
    }
    s
}

/// A closed spline outline whose tip bends tighter than the fillet (radius about 2.6 mm at the
/// tip): its rounds meet in a crease there. (It came out with its edge folded over itself: a
/// part that built and could not be printed.)
#[test]
fn a_round_wider_than_a_spline_tip_meets_in_a_crease() {
    let p = Profile { outer: ploceus_kernel::profile::spline_loop(&[v2(20.0, 0.0), v2(14.0, 6.0), v2(0.0, 9.0), v2(-16.0, 7.0), v2(-20.0, 0.0), v2(-16.0, -7.0), v2(0.0, -8.0), v2(14.0, -5.0)], "side").unwrap(), holes: vec![] };
    let g = extrude(&Frame::WORLD, &p, 14.0, &ExtrudeNames::new("g")).unwrap();
    let plain = mass_props(&g).volume;
    for r in [2.0, 3.0, 4.0, 5.0] {
        let want = round_takes_star(&p, v2(0.0, 0.0), r);
        for role in ["top", "bottom"] {
            let out = blend(&g, &face_edges(&g, role), BlendKind::Fillet, r, "f").unwrap_or_else(|e| panic!("{role} {r}: {}", e.message));
            let v = validate(&out);
            assert!(v.problems.is_empty(), "{role} {r}: {:?}", v.problems);
            let m = tessellate(&out, &MeshParams { chord_tol: 0.02, max_angle: 0.2 });
            assert!(validate_mesh(&m, Some(&out)).problems.is_empty(), "{role} {r}: {:?}", validate_mesh(&m, Some(&out)).problems);
            let got = plain - mass_props(&out).volume;
            eprintln!("{role} {r}: takes {got:.4}, the law {want:.4}, {} faces", out.faces.len());
            assert!((got - want).abs() < 2e-3 * want, "{role} {r}: takes {got} mm³, the law says {want}");
        }
    }
    // Both rims at once.
    let both: Vec<EdgeId> = face_edges(&g, "top").into_iter().chain(face_edges(&g, "bottom")).collect();
    let out = blend(&g, &both, BlendKind::Fillet, 4.0, "f").unwrap();
    let got = plain - mass_props(&out).volume;
    let want = 2.0 * round_takes_star(&p, v2(0.0, 0.0), 4.0);
    assert!((got - want).abs() < 2e-3 * want, "both: takes {got}, the law says {want}");
}

/// A box with a pocket, its 2 mm rim rounded along both outlines: 0.9 mm leaves a flat strip and
/// builds; 1.2 mm takes the two rounds past each other, and must be refused, not built with the
/// strip inside out.
#[test]
fn rounds_that_pass_each_other_on_a_narrow_rim_are_refused() {
    let outer = polygon(&[(v2(-20.0, -15.0), 0.0), (v2(20.0, -15.0), 0.0), (v2(20.0, 15.0), 0.0), (v2(-20.0, 15.0), 0.0)]).unwrap();
    let hole = polygon(&[(v2(-18.0, -13.0), 0.0), (v2(18.0, -13.0), 0.0), (v2(18.0, 13.0), 0.0), (v2(-18.0, 13.0), 0.0)]).unwrap();
    let b = extrude(&Frame::WORLD, &Profile { outer: outer.outer, holes: vec![hole.outer.reversed()] }, 20.0, &ExtrudeNames::new("box")).unwrap();
    let rim: Vec<EdgeId> = (0..b.edges.len() as u32)
        .map(EdgeId)
        .filter(|&e| {
            let ed = &b.edges[e.ix()];
            ed.curve.eval(ed.t0).z > 19.99 && ed.curve.eval(ed.t1).z > 19.99
        })
        .collect();
    assert_eq!(rim.len(), 8);
    let ok = blend(&b, &rim, BlendKind::Fillet, 0.9, "r").unwrap();
    assert!(check(&ok).is_valid());
    assert!(tessellate(&ok, &MeshParams { chord_tol: 0.01, max_angle: 0.2 }).is_watertight());
    assert!(blend(&b, &rim, BlendKind::Fillet, 1.2, "r").is_err());
}

/// Two loops of a lip's end face rounded 1.5: as one band they once took a slice 40 mm wide off
/// the part, closed and valid. A round takes off the corner along its edges, no more.
#[test]
fn an_outline_round_takes_off_no_more_than_a_round() {
    use ploceus_kernel::snapshot::Replay;
    let (_, fx) = ploceus_kernel::lab::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/lip_outline.case"))).unwrap();
    let before = ploceus_kernel::mass_props(&fx.operands[0]).volume;
    if let Replay::Built(out, _) = fx.replay() {
        let off = before - ploceus_kernel::mass_props(&out).volume;
        assert!(off > 20.0 && off < 150.0, "{off}");
    }
}

/// A plate with a small pointed bump on one edge, and a half disc on another (its corners sharp,
/// beside a round wall): the bump's sides vanish 0.24 of the way in to a bevel of 0.8. What is
/// left of the bump is known exactly.
#[test]
fn sides_that_vanish_on_the_way_in_are_bevelled() {
    let plate = |bump: bool| {
        let mut pts = vec![(15.0, 20.0), (0.0, 20.0), (0.0, 0.0), (18.0, 0.0), (18.15, -0.3), (18.3, 0.0), (40.0, 0.0), (40.0, 20.0), (25.0, 20.0)];
        if !bump {
            pts.drain(3..6);
        }
        let mut segs: Vec<Seg> = pts.windows(2).enumerate().map(|(k, w)| Seg::Line { a: v2(w[0].0, w[0].1), b: v2(w[1].0, w[1].1), role: format!("s{k}") }).collect();
        segs.push(Seg::Arc { c: v2(20.0, 20.0), r: 5.0, a0: 0.0, sweep: PI, role: "arc".into() });
        let b = extrude(&Frame::WORLD, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, 5.0, &ExtrudeNames::new("p")).unwrap();
        let top: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| b.edge_faces(e).iter().any(|f| b.faces[f.ix()].tag.to_string() == "p.top")).collect();
        let out = blend(&b, &top, BlendKind::Chamfer, 0.8, "soft").unwrap();
        assert!(check(&out).is_valid() && tessellate(&out, &MeshParams::default()).is_watertight());
        assert!(ploceus_kernel::validate::validate(&out).problems.is_empty());
        ploceus_kernel::mass_props(&out).volume
    };
    // Moved in d, the bump stands 0.3 - (sqrt 5 - 1) d proud, and is as wide as that.
    let rate = 5f64.sqrt() - 1.0;
    let want = 0.045 * 4.2 + 0.3f64.powi(3) / (6.0 * rate);
    let got = plate(true) - plate(false);
    assert!((got - want).abs() < 1e-6, "{got} for {want}");
}

/// A coin with two finger grooves, blended by exactly its own thickness: nothing is left of its
/// wall, and the part is the band alone. It runs on evenly from a coin a little thicker.
#[test]
fn a_blend_as_high_as_the_wall_leaves_the_band() {
    let vol = |kind: BlendKind, h: f64| {
        let mut b = extrude(&Frame::WORLD, &Profile::circle(17.5, "side"), h, &ExtrudeNames::new("body")).unwrap();
        for x in [18.0, -18.0] {
            let g = extrude(&Frame::WORLD.offset(v3(x, 0.0, -1.0)), &Profile::circle(1.0, "side"), 5.0, &ExtrudeNames::new("grip")).unwrap();
            b = boolean(&b, &g, BoolOp::Subtract).unwrap();
        }
        let foot: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| b.edge_faces(e).iter().any(|f| b.faces[f.ix()].tag.to_string() == "body.bottom")).collect();
        let out = blend(&b, &foot, kind, 1.0, "t").unwrap();
        assert!(check(&out).is_valid() && tessellate(&out, &MeshParams::default()).is_watertight());
        for name in ["body.bottom", "body.top"] {
            assert_eq!(out.faces.iter().filter(|f| f.tag.to_string() == name).count(), 1, "{name}");
        }
        (ploceus_kernel::mass_props(&out).volume, ploceus_kernel::mass_props(&b).volume)
    };
    for kind in [BlendKind::Chamfer, BlendKind::Fillet] {
        let ((thin, thin0), (thick, thick0)) = (vol(kind, 1.0), vol(kind, 1.5));
        assert!(((thin0 - thin) - (thick0 - thick)).abs() < 1e-5, "{kind:?}: {} and {}", thin0 - thin, thick0 - thick);
    }
}
