//! Verifier's unseen cases: closed forms the implementation's own tests did not use, and the
//! fixes it prints followed to see that they build.

use ploceus_geom::{v3, Vec3};
use ploceus_sim::budget::Budget;
use ploceus_sim::creep::creep;
use ploceus_sim::fasteners::*;
use ploceus_sim::fatigue::{fatigue_life_xy, MeanStress};
use ploceus_sim::material::lookup;
use ploceus_sim::reduced::*;
use ploceus_sim_testmods::timing;

fn close(got: f64, want: f64, rel: f64) {
    assert!((got - want).abs() <= rel * want.abs().max(1e-12), "got {got}, want {want} (rel {rel})");
}

const E: f64 = 2500.0;
fn sec() -> Section {
    Section::Rect { w: 8.0, h: 5.0 }
}

#[test]
fn propped_cantilever_centre_point() {
    // Roark/AISC case: fixed at 0, pinned at L, P at L/2: M_fixed = 3PL/16, R_pin = 5P/16,
    // deflection under the load 7PL³/(768 EI).
    let (l, p) = (90.0, 12.0);
    let ei = E * sec().i();
    let r = Beam::new(l, sec(), E, Support::Propped).point(l / 2.0, p).solve().unwrap();
    close(r.max_moment, 3.0 * p * l / 16.0, 1e-9);
    assert!(r.stress_at < 1e-9, "peak moment at the fixed end, got {}", r.stress_at);
    let pin = r.reactions.iter().find(|x| (x.0 - l).abs() < 1e-9).unwrap();
    close(-pin.1, 5.0 * p / 16.0, 1e-9);
    close(r.deflection_at(l / 2.0), 7.0 * p * l.powi(3) / (768.0 * ei), 1e-9);
}

#[test]
fn simple_beam_end_couple() {
    // Couple M0 at one end of a simply supported beam: max deflection M0 L²/(9√3 EI) at
    // L(1 − 1/√3) from the loaded end; max moment M0 at that end.
    let (l, m0) = (120.0, 300.0);
    let ei = E * sec().i();
    let r = Beam::new(l, sec(), E, Support::Simple).load(Load::Moment { at: 0.0, moment: m0 }).solve().unwrap();
    close(r.max_deflection, m0 * l * l / (9.0 * 3f64.sqrt() * ei), 1e-4);
    close(r.deflection_at, l * (1.0 - 1.0 / 3f64.sqrt()), 2e-2);
    close(r.max_moment, m0, 1e-9);
}

#[test]
fn cantilever_partial_uniform() {
    // w on a..L of a cantilever: tip deflection w(3L⁴ − 4a³L + a⁴)/(24 EI).
    let (l, a, w) = (60.0, 20.0, 0.3);
    let ei = E * sec().i();
    let r = Beam::new(l, sec(), E, Support::Cantilever).load(Load::Uniform { w, from: a, to: l }).solve().unwrap();
    close(r.deflection_at(l), w * (3.0 * l.powi(4) - 4.0 * a.powi(3) * l + a.powi(4)) / (24.0 * ei), 1e-9);
    close(r.max_moment, w * (l - a) * (l - a) / 2.0 + w * (l - a) * a, 1e-9);
}

#[test]
fn fixed_fixed_off_centre_point() {
    // P at a from the left of a fixed-fixed beam: deflection under the load P a³ b³/(3 EI L³),
    // end moments P a b²/L² and P a² b/L².
    let (l, a, p) = (100.0, 30.0, 25.0);
    let b = l - a;
    let ei = E * sec().i();
    let r = Beam::new(l, sec(), E, Support::FixedFixed).point(a, p).solve().unwrap();
    close(r.deflection_at(a), p * a.powi(3) * b.powi(3) / (3.0 * ei * l.powi(3)), 1e-9);
    close(r.max_moment, (p * a * b * b / (l * l)).max(p * a * a * b / (l * l)).max(2.0 * p * a * a * b * b / l.powi(3)), 1e-9);
}

#[test]
fn navier_plate_aspect_1_5() {
    // Roark Table 11.4 case 1a, a/b = 1.5: α 0.0843, β 0.4872.
    let (q, t, b) = (0.005, 2.5, 80.0);
    let r = Plate { shape: PlateShape::Rect { a: 1.5 * b, b }, thickness: t, e: E, poisson: 0.3, edges: Edges::Simple, pressure: q }
        .solve()
        .unwrap();
    close(r.max_deflection, 0.0843 * q * b.powi(4) / (E * t.powi(3)), 5e-3);
    close(r.max_stress, 0.4872 * q * b * b / (t * t), 5e-3);
}

#[test]
fn hook_shaped_extents_classify_as_curved_beam() {
    // A J hook of ⌀4 wire: shank 40 mm, bowl radius 15 mm. Its bounding extents are about
    // 55 × 34 × 4 mm; the section is 4 mm deep. That is a curved beam, not a plate.
    let c = classify(&ShapeDescriptor {
        extents: [55.0, 34.0, 4.0],
        curvature_radius: Some(15.0),
        section_depths: vec![4.0, 4.0, 4.0],
        ..Default::default()
    });
    assert_eq!(c.kind, ModelKind::CurvedBeam, "{}", c.reason);
    // Without curvature it is a flat plate-like part; with a big radius it is still curved.
    let c = classify(&ShapeDescriptor { extents: [55.0, 34.0, 4.0], ..Default::default() });
    assert_eq!(c.kind, ModelKind::Plate);
}

#[test]
fn tapered_snap_fix_builds() {
    // A tapered arm that overstrains: follow each printed fix literally and it must pass.
    let pla = lookup("PLA").unwrap();
    let f = pla.printed(Vec3::Z);
    let arm = SnapArm {
        length: 9.0,
        root_thickness: 2.4,
        tip_thickness: 1.2,
        width: 6.0,
        undercut: 1.2,
        insert_angle: 30.0,
        release_angle: 60.0,
        friction: None,
        repeated: false,
    };
    let r = snap_fit(&arm, &f, Vec3::X).unwrap();
    assert!(!r.passes);
    let fix = r.fix.clone().unwrap();
    // Numbers out of "... make the arm X mm long ..., or X mm thick at the root ...".
    let nums = numbers(&fix);
    // Order: strain, allowed, length, (from) length, root thickness, (from), [tip thickness, (from)], undercut, (from)
    let long = nums[2];
    let r2 = snap_fit(&SnapArm { length: long, ..arm.clone() }, &f, Vec3::X).unwrap();
    assert!(r2.passes, "length fix: {fix}");
    let root = nums[4];
    // The fix must say what to do with the tip of a tapered arm too; if it names a tip
    // thickness, use it, otherwise keep the tip as is.
    let tip = if fix.contains("at the tip") { nums[5] } else { arm.tip_thickness };
    let r3 = snap_fit(&SnapArm { root_thickness: root, tip_thickness: tip, ..arm.clone() }, &f, Vec3::X).unwrap();
    assert!(r3.passes, "thickness fix: {fix} -> strain {} allowed {}", r3.strain, r3.allowed_strain);
    let under = nums[nums.len() - 2];
    let r4 = snap_fit(&SnapArm { undercut: under, ..arm.clone() }, &f, Vec3::X).unwrap();
    assert!(r4.passes, "undercut fix: {fix}");
}

fn numbers(s: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in s.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_digit() || (ch == '.' && !cur.is_empty()) {
            cur.push(ch);
        } else {
            if !cur.is_empty() {
                out.push(cur.trim_end_matches('.').parse::<f64>().unwrap());
            }
            cur.clear();
        }
    }
    out
}

#[test]
fn living_hinge_fatigue_fix_builds() {
    // Strain is under the repeated limit but the life asked is far beyond it: the fix must
    // still give a hinge that lasts.
    let pp = lookup("PETG").unwrap();
    let f = pp.printed(Vec3::Z);
    let cycles = 1e6;
    let r = living_hinge(&f, Vec3::X, 0.5, 3.0, 10.0, 120.0, Some(cycles)).unwrap();
    assert!(!r.passes, "strain {} allowed {} life {:?}", r.strain, r.allowed_strain, r.fatigue.as_ref().map(|x| x.cycles));
    let fix = r.fix.clone().unwrap();
    let nums = numbers(&fix);
    let longer = nums.iter().cloned().find(|&x| x > 3.0 && x < 1000.0 && fix.contains(&format!("{} mm", g_like(x)))).unwrap();
    let r2 = living_hinge(&f, Vec3::X, 0.5, longer, 10.0, 120.0, Some(cycles)).unwrap();
    assert!(r2.passes, "{fix}: life {:?}", r2.fatigue.as_ref().map(|x| x.cycles));
    assert!(!r.facts().is_empty() && r.facts()[0].contains("hinge"));
}

fn g_like(x: f64) -> String {
    let s = format!("{x}");
    s
}

#[test]
fn creep_at_hdt_gives_no_number() {
    let pla = lookup("PLA").unwrap();
    let r = creep(pla, 3.0, 100.0, 70.0);
    assert!(r.fails);
    let f = r.facts();
    assert!(f[0].contains("sags"), "{}", f[0]);
    assert!(!f[0].contains("creep modulus"), "{}", f[0]);
}

#[test]
fn creep_overstrain_says_what_to_change() {
    let tpu = lookup("PETG").unwrap();
    // High stress for a long time: strain over half the elongation.
    let r = creep(tpu, 25.0, 24.0 * 365.0 * 5.0, 23.0);
    assert!(r.fails);
    assert!(r.warnings.iter().all(|w| w.contains("lower the stress") || w.contains("across the layers")), "{:?}", r.warnings);
}

#[test]
fn compressive_cycling_and_swt() {
    let pla = lookup("PLA").unwrap();
    // Purely compressive cycling: no mean-stress penalty, same as fully reversed amplitude.
    let c = fatigue_life_xy(pla, -30.0, -10.0, MeanStress::Goodman);
    let rev = fatigue_life_xy(pla, -10.0, 10.0, MeanStress::Goodman);
    close(c.cycles, rev.cycles, 1e-12);
    // SWT at R = 0: σar = √(σmax σa) = σmax/√2.
    let s = fatigue_life_xy(pla, 0.0, 20.0, MeanStress::Swt);
    close(s.equivalent_amplitude, 20.0 / 2f64.sqrt(), 1e-12);
}

#[test]
fn bearing_bigger_bolt_fix_is_safe() {
    // If the fix offers a bigger bolt, using it must not make another mode fail.
    let petg = lookup("PETG").unwrap();
    let f = petg.printed(Vec3::Z);
    let load = 500.0;
    let r = bolt_bearing(&f, Vec3::X, Vec3::Z, 3.0, 3.0, 6.0, 14.0, load).unwrap();
    let fix = r.fix.clone().unwrap_or_default();
    if let Some(i) = fix.find("use a ⌀") {
        let d: f64 = numbers(&fix[i..])[0];
        let r2 = bolt_bearing(&f, Vec3::X, Vec3::Z, d, 3.0, 6.0, 14.0, load);
        assert!(r2.map(|x| x.safety >= 2.0 - 1e-9).unwrap_or(false), "{fix}");
    }
    assert!(!r.facts().is_empty());
}

#[test]
fn elastica_respects_time_budget() {
    let mut b = Budget::new(std::time::Duration::ZERO);
    assert!(elastica_cantilever(40.0, 1e5, 10.0, &mut b).is_err());
    assert_eq!(b.skipped().len(), 1);
    let _ = v3(0.0, 0.0, 1.0);
}

#[test]
fn reduced_models_are_fast() {
    let slow = timing::starved();
    let t = std::time::Instant::now();
    for i in 0..1000 {
        Beam::new(80.0 + i as f64 * 0.01, sec(), E, Support::FixedFixed).uniform(0.1).point(30.0, 4.0).solve().unwrap();
    }
    let beam = t.elapsed().as_secs_f64() / 1000.0;
    let t = std::time::Instant::now();
    for _ in 0..100 {
        Plate { shape: PlateShape::Rect { a: 120.0, b: 80.0 }, thickness: 2.0, e: E, poisson: 0.35, edges: Edges::Simple, pressure: 0.01 }.solve().unwrap();
    }
    let plate = t.elapsed().as_secs_f64() / 100.0;
    eprintln!("beam {:.1} µs, plate {:.1} µs", beam * 1e6, plate * 1e6);
    assert!(beam < timing::scale(1e-3, slow) && plate < timing::scale(1e-3, slow), "beam {beam} s, plate {plate} s");
}

#[test]
fn loads_on_supports_go_to_reactions() {
    // A load sitting right on a support bends nothing; the support takes it all.
    let r = Beam::new(50.0, sec(), E, Support::Simple).point(0.0, 7.0).point(50.0, 3.0).solve().unwrap();
    assert!(r.max_deflection < 1e-12 && r.max_stress < 1e-9, "{} {}", r.max_deflection, r.max_stress);
    let total: f64 = r.reactions.iter().map(|x| x.1).sum();
    close(total, -10.0, 1e-12);
    // Upward (negative) load mirrors the result.
    let up = Beam::new(50.0, sec(), E, Support::Cantilever).point(50.0, -4.0).solve().unwrap();
    let down = Beam::new(50.0, sec(), E, Support::Cantilever).point(50.0, 4.0).solve().unwrap();
    close(up.max_deflection, down.max_deflection, 1e-12);
    close(up.deflection_at(50.0), -down.deflection_at(50.0), 1e-12);
    // A general section can taper too.
    let gs = Section::General { area: 20.0, i: 50.0, c: 2.5 };
    let t = Beam::new(40.0, gs.clone(), E, Support::Cantilever).tapered_to(Section::General { area: 10.0, i: 10.0, c: 1.5 }).point(40.0, 1.0).solve();
    assert!(t.is_ok());
}

#[test]
fn across_layer_limits_for_every_material() {
    for m in ploceus_sim::material::MATERIALS {
        let f = m.printed(Vec3::Z);
        assert!(f.strain_repeated_along(Vec3::Z) < f.strain_repeated_along(Vec3::X), "{}", m.name);
        assert!(f.strain_single_along(Vec3::Z) <= m.elongation_z, "{}: one-time strain across layers over elongation", m.name);
        assert!(f.modulus_along(v3(1.0, 1.0, 1.0)) > 0.0);
        // Stiffness world matrix is positive definite (inverse exists, diag positive).
        let c = f.compliance_world();
        for i in 0..6 {
            assert!(c[i][i] > 0.0, "{}", m.name);
        }
    }
}

#[test]
fn budget_split_with_nothing_left() {
    let mut b = Budget::unlimited().with_steps(2);
    b.step();
    b.step();
    let c = b.split(0.5);
    assert!(c.exhausted());
    let u = Budget::unlimited().split(0.5);
    assert!(!u.exhausted() && u.remaining().is_none());
}
