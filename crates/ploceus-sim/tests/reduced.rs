//! Reduced models against textbook closed forms (Timoshenko & Gere, Roark, Shigley).

use ploceus_geom::{v2, v3, Vec3};
use ploceus_sim::material::lookup;
use ploceus_sim::reduced::*;
use std::f64::consts::PI;
use ploceus_sim_testmods::timing;

fn close(got: f64, want: f64, rel: f64) {
    assert!((got - want).abs() <= rel * want.abs().max(1e-12), "got {got}, want {want} (rel {rel})");
}

const E: f64 = 2000.0;
fn rect() -> Section {
    Section::Rect { w: 10.0, h: 4.0 }
}

#[test]
fn section_properties() {
    close(rect().i(), 10.0 * 64.0 / 12.0, 1e-12);
    close(Section::Circle { d: 10.0 }.i(), PI * 1e4 / 64.0, 1e-12);
    close(Section::Tube { od: 10.0, id: 8.0 }.i(), PI * (1e4 - 4096.0) / 64.0, 1e-12);
    // Box = outer rect minus inner rect; I-beam = two flanges plus web by parallel axes.
    close(Section::RectTube { w: 10.0, h: 20.0, t: 2.0 }.i(), (10.0 * 8000.0 - 6.0 * 4096.0) / 12.0, 1e-12);
    let (w, h, tf, tw): (f64, f64, f64, f64) = (20.0, 30.0, 3.0, 2.0);
    let parallel = 2.0 * (w * tf.powi(3) / 12.0 + w * tf * ((h - tf) / 2.0).powi(2)) + tw * (h - 2.0 * tf).powi(3) / 12.0;
    close(Section::IBeam { w, h, tf, tw }.i(), parallel, 1e-12);
    close(Section::IBeam { w, h, tf, tw }.area(), 2.0 * w * tf + (h - 2.0 * tf) * tw, 1e-12);
}

#[test]
fn cantilever_tip_load() {
    let (l, p) = (50.0, 10.0);
    let r = Beam::new(l, rect(), E, Support::Cantilever).point(l, p).solve().unwrap();
    let ei = E * rect().i();
    close(r.max_deflection, p * l.powi(3) / (3.0 * ei), 1e-9);
    close(r.deflection_at, l, 1e-12);
    close(r.max_stress, p * l * 2.0 / rect().i(), 1e-9);
    assert!(r.stress_at < 1e-9, "peak at the root");
    close(r.max_shear_stress, 1.5 * p / rect().area(), 1e-9);
    // Mid-span deflection: P x²(3L − x)/(6EI).
    close(r.deflection_at(25.0), p * 625.0 * (150.0 - 25.0) / (6.0 * ei), 1e-9);
    // Reactions: force −P and couple −PL at the root.
    let (pos, f, m) = r.reactions[0];
    assert_eq!(pos, 0.0);
    close(f, -p, 1e-9);
    close(m, -p * l, 1e-9);
    assert!(r.facts()[0].contains("cantilever"));
}

#[test]
fn cantilever_uniform_and_end_moment() {
    let (l, w) = (40.0, 0.2);
    let ei = E * rect().i();
    let r = Beam::new(l, rect(), E, Support::Cantilever).uniform(w).solve().unwrap();
    close(r.max_deflection, w * l.powi(4) / (8.0 * ei), 1e-9);
    close(r.max_moment, w * l * l / 2.0, 1e-9);
    let m = 100.0;
    let r = Beam::new(l, rect(), E, Support::Cantilever).load(Load::Moment { at: l, moment: m }).solve().unwrap();
    close(r.max_deflection, m * l * l / (2.0 * ei), 1e-9);
    close(r.max_moment, m, 1e-9);
}

#[test]
fn simply_supported() {
    let (l, p, w) = (100.0, 20.0, 0.1);
    let ei = E * rect().i();
    let r = Beam::new(l, rect(), E, Support::Simple).point(l / 2.0, p).solve().unwrap();
    close(r.max_deflection, p * l.powi(3) / (48.0 * ei), 1e-9);
    close(r.max_moment, p * l / 4.0, 1e-9);
    close(r.stress_at, 50.0, 1e-9);
    let r = Beam::new(l, rect(), E, Support::Simple).uniform(w).solve().unwrap();
    close(r.max_deflection, 5.0 * w * l.powi(4) / (384.0 * ei), 1e-9);
    close(r.max_moment, w * l * l / 8.0, 1e-9);
    // Off-centre load: deflection under the load P a² b² / (3 E I L).
    let (a, b) = (30.0, 70.0);
    let r = Beam::new(l, rect(), E, Support::Simple).point(a, p).solve().unwrap();
    close(r.deflection_at(a), p * a * a * b * b / (3.0 * ei * l), 1e-9);
    // Max deflection at x = sqrt((L² − b²)/3) from the far side: P b (L² − b²)^1.5 / (9√3 E I L).
    close(r.max_deflection, p * a * (l * l - a * a).powf(1.5) / (9.0 * 3f64.sqrt() * ei * l), 2e-4);
    let total: f64 = r.reactions.iter().map(|x| x.1).sum();
    close(total, -p, 1e-9);
}

#[test]
fn fixed_fixed_and_propped() {
    let (l, w, p) = (80.0, 0.1, 10.0);
    let ei = E * rect().i();
    let r = Beam::new(l, rect(), E, Support::FixedFixed).uniform(w).solve().unwrap();
    close(r.max_deflection, w * l.powi(4) / (384.0 * ei), 1e-9);
    close(r.max_moment, w * l * l / 12.0, 1e-9);
    assert!(r.stress_at < 1e-6 || (r.stress_at - l).abs() < 1e-6, "peak at a clamped end");
    let r = Beam::new(l, rect(), E, Support::FixedFixed).point(l / 2.0, p).solve().unwrap();
    close(r.max_deflection, p * l.powi(3) / (192.0 * ei), 1e-9);
    close(r.max_moment, p * l / 8.0, 1e-9);
    // Propped cantilever, uniform: max deflection wL⁴/(185 EI) at 0.5785 L from the fixed end,
    // reactions 5wL/8 (fixed) and 3wL/8 (pinned), fixed-end moment wL²/8.
    let r = Beam::new(l, rect(), E, Support::Propped).uniform(w).solve().unwrap();
    close(r.max_deflection, w * l.powi(4) / (184.6 * ei), 2e-3);
    close(r.deflection_at / l, 0.5785, 2e-2);
    close(r.max_moment, w * l * l / 8.0, 1e-9);
    let fixed = r.reactions.iter().find(|x| x.0 == 0.0).unwrap();
    close(-fixed.1, 5.0 * w * l / 8.0, 1e-9);
}

#[test]
fn timoshenko_shear_deflection() {
    let (l, p) = (20.0, 50.0);
    let s = Section::Rect { w: 5.0, h: 8.0 };
    let gm = E / (2.0 * 1.35);
    let r = Beam::new(l, s.clone(), E, Support::Cantilever).with_shear(gm).point(l, p).solve().unwrap();
    let want = p * l.powi(3) / (3.0 * E * s.i()) + p * l / (5.0 / 6.0 * gm * s.area());
    close(r.max_deflection, want, 1e-9);
    let r = Beam::new(60.0, s, E, Support::Cantilever).point(60.0, p).solve().unwrap();
    assert!(r.warnings.iter().any(|w| w.contains("shear")));
}

#[test]
fn tapered_cantilever_matches_unit_load_integral() {
    let (l, p) = (30.0, 2.0);
    let root = Section::Rect { w: 6.0, h: 3.0 };
    let tip = Section::Rect { w: 6.0, h: 1.5 };
    let r = Beam::new(l, root.clone(), E, Support::Cantilever).tapered_to(tip).point(l, p).solve().unwrap();
    // δ = ∫ P (L − x)² / (E I(x)) dx with h linear, by fine Simpson.
    let n = 20000;
    let mut s = 0.0;
    for i in 0..=n {
        let x = l * i as f64 / n as f64;
        let h = 3.0 - 1.5 * x / l;
        let f = p * (l - x).powi(2) / (E * 6.0 * h.powi(3) / 12.0);
        let wgt = if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 };
        s += wgt * f;
    }
    let want = s * l / n as f64 / 3.0;
    close(r.max_deflection, want, 2e-4);
    assert!(Beam::new(l, root, E, Support::Cantilever).tapered_to(Section::Circle { d: 2.0 }).point(l, p).solve().is_err());
}

#[test]
fn self_weight_and_errors() {
    let s = Section::Rect { w: 10.0, h: 10.0 };
    match Load::self_weight(&s, 1.24, 100.0) {
        Load::Uniform { w, .. } => close(w, 100.0 * 1.24e-6 * 9.81, 1e-12),
        _ => panic!(),
    }
    assert!(Beam::new(10.0, rect(), E, Support::Cantilever).point(12.0, 1.0).solve().is_err());
    assert!(Beam::new(10.0, Section::Rect { w: 0.0, h: 1.0 }, E, Support::Cantilever).solve().is_err());
    let big = Beam::new(100.0, Section::Rect { w: 2.0, h: 1.0 }, E, Support::Cantilever).point(100.0, 5.0).solve().unwrap();
    assert!(big.warnings.iter().any(|w| w.contains("large deflection")), "{:?}", big.warnings);
}

#[test]
fn beam_safety_reads_print_orientation() {
    let pla = lookup("PLA").unwrap();
    let r = Beam::new(50.0, rect(), pla.e_xy, Support::Cantilever).point(50.0, 10.0).solve().unwrap();
    let flat = r.safety(&pla.printed(Vec3::Z), Vec3::X);
    let standing = r.safety(&pla.printed(Vec3::Z), Vec3::Z);
    assert!(standing.factor < flat.factor);
    assert!(standing.text.contains("across the layers"));
    close(flat.factor, pla.yield_xy / r.max_stress, 1e-9);
}

#[test]
fn beam_is_fast() {
    let slow = timing::starved();
    let t = std::time::Instant::now();
    for i in 0..200 {
        let b = Beam::new(50.0 + i as f64, rect(), E, Support::Propped).uniform(0.1).point(20.0, 3.0);
        b.solve().unwrap();
    }
    let per = t.elapsed().as_secs_f64() / 200.0;
    assert!(per < timing::scale(2e-3, slow), "beam solve took {per} s");
}

#[test]
fn plates_against_roark() {
    // Roark Table 11.4 case 1a (simply supported, ν = 0.3): a/b = 1: α 0.0444, β 0.2874;
    // a/b = 2: α 0.1110, β 0.6102. y = α q b⁴/(E t³), σ = β q b²/t².
    let (q, t, b) = (0.01, 2.0, 100.0);
    for (ratio, alpha, beta) in [(1.0, 0.0444, 0.2874), (2.0, 0.1110, 0.6102)] {
        let r = Plate { shape: PlateShape::Rect { a: b * ratio, b }, thickness: t, e: E, poisson: 0.3, edges: Edges::Simple, pressure: q }
            .solve()
            .unwrap();
        close(r.max_deflection, alpha * q * b.powi(4) / (E * t.powi(3)), 5e-3);
        close(r.max_stress, beta * q * b * b / (t * t), 5e-3);
    }
    // Clamped square: Timoshenko w = 0.00126 q a⁴ / D; edge stress β1 = 0.3078.
    let p = Plate { shape: PlateShape::Rect { a: b, b }, thickness: t, e: E, poisson: 0.3, edges: Edges::Clamped, pressure: q };
    let r = p.solve().unwrap();
    let d = E * t.powi(3) / (12.0 * 0.91);
    close(r.max_deflection, 0.00126 * q * b.powi(4) / d, 1e-2);
    close(r.max_stress, 0.3078 * q * b * b / (t * t), 1e-9);
    assert_eq!(r.stress_where, "middle of the long edges");
    // Very long clamped plate tends to the clamped strip: wb⁴/(384D), σ = q b²/(2t²).
    let r = Plate { shape: PlateShape::Rect { a: 1e6, b }, ..p.clone() }.solve().unwrap();
    close(r.max_deflection, q * b.powi(4) / (384.0 * d), 2e-3);
    // Swapped sides give the same answer.
    let r1 = Plate { shape: PlateShape::Rect { a: 50.0, b: 120.0 }, ..p.clone() }.solve().unwrap();
    let r2 = Plate { shape: PlateShape::Rect { a: 120.0, b: 50.0 }, ..p.clone() }.solve().unwrap();
    close(r1.max_deflection, r2.max_deflection, 1e-12);
    // Large deflection warning (deflection beyond t/2).
    assert!(r.warnings.iter().any(|w| w.contains("membrane")));
}

#[test]
fn circular_plates() {
    let (q, t, a, nu): (f64, f64, f64, f64) = (0.02, 3.0, 40.0, 0.3);
    let d = E * t.powi(3) / (12.0 * (1.0 - nu * nu));
    let c = Plate { shape: PlateShape::Circle { d: 2.0 * a }, thickness: t, e: E, poisson: nu, edges: Edges::Clamped, pressure: q }
        .solve()
        .unwrap();
    close(c.max_deflection, q * a.powi(4) / (64.0 * d), 1e-12);
    close(c.max_stress, 3.0 * q * a * a / (4.0 * t * t), 1e-12);
    let s = Plate { shape: PlateShape::Circle { d: 2.0 * a }, thickness: t, e: E, poisson: nu, edges: Edges::Simple, pressure: q }
        .solve()
        .unwrap();
    // Simply supported deflects (5+ν)/(1+ν) ≈ 4.08 times the clamped one.
    close(s.max_deflection / c.max_deflection, (5.0 + nu) / (1.0 + nu), 1e-12);
    close(s.max_stress, 3.0 * (3.0 + nu) * q * a * a / (8.0 * t * t), 1e-12);
}

#[test]
fn pressure_shells() {
    let (p, e, nu) = (1.0, E, 0.35);
    let thin = PressureShell { kind: ShellKind::ClosedCylinder, inner_radius: 49.0, wall: 2.0, e, poisson: nu, pressure: p }.solve().unwrap();
    close(thin.hoop_stress, p * 50.0 / 2.0, 1e-12);
    close(thin.axial_stress, p * 50.0 / 4.0, 1e-12);
    close(thin.radial_growth, p * 2500.0 / (e * 2.0) * (1.0 - nu / 2.0), 1e-12);
    let sph = PressureShell { kind: ShellKind::Sphere, inner_radius: 49.0, wall: 2.0, e, poisson: nu, pressure: p }.solve().unwrap();
    close(sph.hoop_stress, p * 50.0 / 4.0, 1e-12);
    // Lamé: ri 10, ro 20: hoop at the bore p (ro²+ri²)/(ro²−ri²) = 5/3 p.
    let thick = PressureShell { kind: ShellKind::OpenCylinder, inner_radius: 10.0, wall: 10.0, e, poisson: nu, pressure: p }.solve().unwrap();
    close(thick.hoop_stress, 5.0 / 3.0 * p, 1e-12);
    assert_eq!(thick.axial_stress, 0.0);
    let ts = PressureShell { kind: ShellKind::Sphere, inner_radius: 10.0, wall: 10.0, e, poisson: nu, pressure: p }.solve().unwrap();
    close(ts.hoop_stress, p * (8000.0 + 2000.0) / (2.0 * 7000.0), 1e-12);
    // Thick and thin formulas agree near the switch (r/t = 10).
    let a = PressureShell { kind: ShellKind::ClosedCylinder, inner_radius: 19.0, wall: 2.0, e, poisson: nu, pressure: p };
    let thin_r = a.solve().unwrap();
    let thick_r = PressureShell { inner_radius: 18.9, ..a.clone() }.solve().unwrap();
    close(thick_r.hoop_stress, thin_r.hoop_stress, 0.08);
    close(thick_r.radial_growth, thin_r.radial_growth, 0.08);
}

#[test]
fn curved_beam_shigley_example() {
    // Shigley Ex. 3-15: rectangular 0.75 × 4 crane hook section, ri = 2, ro = 6, F = 5000,
    // load line through the centre of curvature: σi = 16.9 kpsi, σo = −5.63 kpsi.
    let sec = CurvedSection::Rect { b: 0.75, h: 4.0 };
    let s = curved_beam_stress(&sec, 4.0, 5000.0, 5000.0 * 4.0).unwrap();
    close(s.neutral_radius, 3.641, 1e-3);
    close(s.inner, 16_900.0, 3e-3);
    close(s.outer, -5_630.0, 3e-3);
    assert!(s.inner > s.straight_inner);
    // A huge radius behaves like a straight beam.
    let s = curved_beam_stress(&sec, 1e5, 0.0, 1000.0).unwrap();
    close(s.inner, s.straight_inner, 1e-3);
    let s = curved_beam_stress(&CurvedSection::Circle { d: 4.0 }, 1e6, 0.0, 1000.0).unwrap();
    close(s.inner, s.straight_inner, 1e-4);
    assert!(curved_beam_stress(&sec, 1.0, 1.0, 1.0).is_err());
}

#[test]
fn neutral_radius_matches_integral() {
    let ri = 5.0;
    let integral = |width: &dyn Fn(f64) -> f64, h: f64, area: f64| {
        let n = 20000;
        let mut s = 0.0;
        for i in 0..=n {
            let r = ri + h * i as f64 / n as f64;
            let wgt = if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 };
            s += wgt * width(r) / r;
        }
        area / (s * h / n as f64 / 3.0)
    };
    let c = CurvedSection::Circle { d: 6.0 };
    let want = integral(&|r: f64| 2.0 * (9.0 - (r - 8.0).powi(2)).max(0.0).sqrt(), 6.0, c.area());
    close(c.neutral_radius(ri), want, 1e-4);
    let t = CurvedSection::Trapezoid { bi: 4.0, bo: 1.0, h: 6.0 };
    let want = integral(&|r: f64| 4.0 - 3.0 * (r - ri) / 6.0, 6.0, t.area());
    close(t.neutral_radius(ri), want, 1e-6);
    // Trapezoid centroid and I by integration too.
    close(t.centroid_from_inner(), 6.0 * (4.0 + 2.0) / (3.0 * 5.0), 1e-12);
    let r = CurvedSection::Rect { b: 2.0, h: 6.0 };
    let tr = CurvedSection::Trapezoid { bi: 2.0, bo: 2.0, h: 6.0 };
    close(tr.neutral_radius(ri), r.neutral_radius(ri), 1e-12);
    close(tr.i(), r.i(), 1e-12);
}

#[test]
fn curved_path_deflection_closed_forms() {
    let (r, p, ei): (f64, f64, f64) = (20.0, 3.0, 1e6);
    // Semicircle fixed at one end, ends pulled apart along the diameter: δ = π P R³ / (2 E I).
    let path = arc_points(v2(0.0, 0.0), r, 0.0, PI, 400);
    let d = planar_path_deflection(&path, ei, v2(-p, 0.0));
    close(-d.x, PI * p * r.powi(3) / (2.0 * ei), 5e-5);
    // Quarter circle from (R,0) to (0,R), load along +y at the tip: M = P R cosθ → πPR³/(4EI);
    // along +x: M = P R (1 − sinθ) → (3π/4 − 2) P R³/(E I).
    let path = arc_points(v2(0.0, 0.0), r, 0.0, PI / 2.0, 400);
    let d = planar_path_deflection(&path, ei, v2(0.0, p));
    close(d.y, PI / 4.0 * p * r.powi(3) / ei, 5e-5);
    let d = planar_path_deflection(&path, ei, v2(p, 0.0));
    close(d.x, (0.75 * PI - 2.0) * p * r.powi(3) / ei, 5e-5);
    // A straight cantilever along x with tip load in y is PL³/3EI, exactly.
    let d = planar_path_deflection(&[v2(0.0, 0.0), v2(50.0, 0.0)], ei, v2(0.0, p));
    close(d.y, p * 125_000.0 / (3.0 * ei), 1e-12);
}

#[test]
fn hook_reports_curved_stress() {
    let h = Hook { section: CurvedSection::Circle { d: 5.0 }, bowl_radius: 8.0, shank: 20.0, e: 2000.0, load: 50.0 };
    let r = h.solve().unwrap();
    let a = PI * 6.25;
    let s = curved_beam_stress(&h.section, 8.0, 50.0, 400.0).unwrap();
    close(r.inner_stress, s.inner, 1e-12);
    assert!(r.inner_stress > r.straight_inner && r.inner_stress > 50.0 / a);
    assert!(r.sag > 0.0 && r.sway > 0.0, "{} {}", r.sag, r.sway);
    // Sag by hand: shank (constant moment P r) + quarter bowl: ∫ (P r)(r) ds over shank +
    // ∫ P (r − r(1−cos)) ... done by the unit-load path routine; check the shank part dominates
    // and the whole is the sum of the two pieces.
    let ei = 2000.0 * h.section.i();
    let shank = 50.0 * 8.0 * 8.0 * 20.0 / ei; // M = P r, m = r over the shank.
    let bowl = 50.0 * 8.0f64.powi(3) * PI / 4.0 / ei; // M = P r cos φ... ∫ r² sin² = π r³/4
    close(r.sag, shank + bowl, 1e-4);
    assert!(r.facts()[0].contains("inside the bowl"));
}

#[test]
fn classifier() {
    let c = classify(&ShapeDescriptor { extents: [3.0, 60.0, 8.0], ..Default::default() });
    assert_eq!(c.kind, ModelKind::Beam);
    assert!(c.reason.contains("slender"));
    let c = classify(&ShapeDescriptor { extents: [100.0, 80.0, 2.0], ..Default::default() });
    assert_eq!(c.kind, ModelKind::Plate);
    let c = classify(&ShapeDescriptor { extents: [20.0, 18.0, 15.0], ..Default::default() });
    assert_eq!(c.kind, ModelKind::Solid);
    assert!(c.reason.contains("FEA"));
    let c = classify(&ShapeDescriptor { extents: [80.0, 80.0, 120.0], wall: Some(2.0), ..Default::default() });
    assert_eq!(c.kind, ModelKind::Shell);
    let c = classify(&ShapeDescriptor { extents: [40.0, 6.0, 5.0], curvature_radius: Some(10.0), ..Default::default() });
    assert_eq!(c.kind, ModelKind::CurvedBeam);
    assert!(c.reason.contains("curved-beam"));
    let c = classify(&ShapeDescriptor { extents: [40.0, 6.0, 5.0], section_depths: vec![3.0, 2.5, 2.0, 1.5], ..Default::default() });
    assert!(c.tapered && c.reason.contains("tapers"));
}

#[test]
fn principal_extents_of_rotated_box() {
    let (a, b, c) = (v3(1.0, 1.0, 0.0).normalized(), v3(-1.0, 1.0, 0.0).normalized(), Vec3::Z);
    let mut pts = Vec::new();
    for i in 0..=10 {
        for j in 0..=4 {
            for k in 0..=2 {
                pts.push(a * (60.0 * i as f64 / 10.0) + b * (8.0 * j as f64 / 4.0) + c * (3.0 * k as f64 / 2.0) + v3(5.0, -2.0, 1.0));
            }
        }
    }
    let (axes, ext) = principal_extents(&pts);
    close(ext[0], 60.0, 1e-9);
    close(ext[1], 8.0, 1e-9);
    close(ext[2], 3.0, 1e-9);
    close(axes[0].dot(a).abs(), 1.0, 1e-9);
    assert_eq!(classify(&ShapeDescriptor { extents: ext, ..Default::default() }).kind, ModelKind::Beam);
}
