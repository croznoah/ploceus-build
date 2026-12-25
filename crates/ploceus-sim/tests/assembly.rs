//! Parts pressed, glued and screwed together against closed forms.

use ploceus_sim::assembly::*;
use ploceus_sim::fea::{Elastic, FeaOptions, FeaProblem, Load, Support, SupportKind};
use ploceus_sim::tetmesh::{P3, box_surface};
use std::time::Duration;

const E: f64 = 2300.0;

fn at(p: &FeaProblem, f: impl Fn(P3) -> bool) -> Vec<u32> {
    p.triangles.iter().enumerate().filter(|(_, t)| t.iter().all(|&i| f(p.vertices[i as usize]))).map(|(i, _)| i as u32).collect()
}

fn body(lo: P3, hi: P3, nu: f64, h: f64) -> FeaProblem {
    let (v, t) = box_surface(lo, hi);
    FeaProblem { vertices: v, triangles: t, material: Elastic::isotropic(E, nu, 1240.0), supports: Vec::new(), loads: Vec::new(), options: FeaOptions { size: Some(h), adaptive: false, ..Default::default() } }
}

fn opts() -> AssemblyOptions {
    AssemblyOptions { budget: Duration::from_secs(30), ..Default::default() }
}

fn touching(friction: f64) -> Joint {
    Joint { parts: (0, 1), glued: false, friction }
}

#[test]
fn a_stack_is_squeezed_as_one() {
    let mut a = body([0.0; 3], [10.0, 10.0, 10.0], 0.0, 3.0);
    let mut b = body([0.0, 0.0, 10.0], [10.0, 10.0, 20.0], 0.0, 4.0);
    a.supports.push(Support::fixed("floor", at(&a, |q| q[2] == 0.0)));
    b.loads.push(Load::force("top", at(&b, |q| q[2] == 20.0), [0.0, 0.0, -230.0]));
    let r = solve(&[a, b], &[touching(0.3)], &[], &opts()).unwrap();
    // 2.3 MPa: 0.1% of 20 mm, and what the faces give.
    let e = 0.02 + 2.3 / (0.1 * E);
    assert!((r.bodies[1].max_displacement.value / e - 1.0).abs() < 0.02, "{} vs {e}", r.bodies[1].max_displacement.value);
    let j = &r.joints[0];
    assert!((j.press - 230.0).abs() < 0.5 && (j.area.1 - 100.0).abs() < 1.0 && j.opened < 1e-3, "{:?} {:?} {}", j.press, j.area, j.opened);
    assert!((j.hardest.0 - 2.3).abs() < 0.1, "{}", j.hardest.0);
    assert!((r.bodies[0].reactions[0].force[2] - 230.0).abs() < 0.5);
    assert!(r.loose.is_empty());
}

/// Two strips on each other, one end held: glued they are one of twice the height, loose each bends
/// alone, four times as far.
fn strips(joint: Joint) -> (AssemblyResult, f64) {
    let (l, b, h, f) = (80.0, 10.0, 6.0, 4.0);
    let mut low = body([0.0; 3], [l, b, h / 2.0], 0.0, 3.0);
    let mut top = body([0.0, 0.0, h / 2.0], [l, b, h], 0.0, 3.0);
    for p in [&mut low, &mut top] {
        let held = at(p, |q| q[0] == 0.0);
        p.supports.push(Support::fixed("wall", held));
    }
    top.loads.push(Load::force("tip", at(&top, |q| q[0] == l), [0.0, 0.0, -f]));
    let r = solve(&[low, top], &[joint], &[], &opts()).unwrap();
    (r, f * l.powi(3) / (3.0 * E * b * h.powi(3) / 12.0))
}

#[test]
fn glued_strips_bend_as_one() {
    let (r, e) = strips(Joint { glued: true, ..touching(0.0) });
    let (a, b) = (r.bodies[0].max_displacement.value, r.bodies[1].max_displacement.value);
    assert!((a / e - 1.0).abs() < 0.04 && (b / e - 1.0).abs() < 0.04, "{a} {b} vs {e}");
}

#[test]
fn loose_strips_slide_on_each_other() {
    let (r, e) = strips(touching(0.0));
    let b = r.bodies[1].max_displacement.value;
    assert!((b / (4.0 * e) - 1.0).abs() < 0.05, "{b} vs {}", 4.0 * e);
    // Pressed at the tip, both carry the same.
    let (p, q) = (r.bodies[0].max_displacement.value, b);
    assert!((p / q - 1.0).abs() < 0.05);
}

/// A plate screwed onto a block, pulled off: shut until the pull is more than the screw's.
fn pulled(pull: f64, screw: f64) -> AssemblyResult {
    let mut block = body([0.0; 3], [20.0, 20.0, 15.0], 0.35, 4.0);
    let mut plate = body([0.0, 0.0, 15.0], [20.0, 20.0, 20.0], 0.35, 3.0);
    block.supports.push(Support::fixed("floor", at(&block, |q| q[2] == 0.0)));
    plate.loads.push(Load::force("up", at(&plate, |q| q[2] == 20.0), [0.0, 0.0, pull]));
    let bolt = Bolt { name: "m4".into(), parts: (1, 0), head: [10.0, 10.0, 20.0], way: [0.0, 0.0, -1.0], d: 4.0, free: 5.0, thread: 8.0, bore: 0.0, nut: false, preload: screw, e: 200_000.0, by_hold: false };
    solve(&[block, plate], &[touching(0.3)], &[bolt], &opts()).unwrap()
}

#[test]
fn a_screw_keeps_a_joint_shut_until_it_is_pulled_harder() {
    let r = pulled(100.0, 400.0);
    let (t, j) = (r.bolts[0].tension, &r.joints[0]);
    assert!((j.press - (t - 100.0)).abs() < 3.0, "{t} {}", j.press);
    assert!((400.0..460.0).contains(&t), "{t}");
    let r = pulled(600.0, 400.0);
    let (t, j) = (r.bolts[0].tension, &r.joints[0]);
    // Off: the screw carries all of it.
    assert!((t - j.press - 600.0).abs() < 5.0, "{t} {}", j.press);
    assert!(j.opened > 0.005, "{}", j.opened);
}

#[test]
fn a_tight_fit_presses_and_a_loose_part_is_told() {
    // 0.1 mm too long between two held ends.
    let mut a = body([0.0; 3], [10.0, 10.0, 10.1], 0.0, 3.5);
    let mut b = body([0.0, 0.0, 10.0], [10.0, 10.0, 20.0], 0.0, 3.0);
    a.supports.push(Support::fixed("floor", at(&a, |q| q[2] == 0.0)));
    b.supports.push(Support { name: "lid".into(), triangles: at(&b, |q| q[2] == 20.0), kind: SupportKind::Slide });
    b.supports.push(Support { name: "side".into(), triangles: at(&b, |q| q[0] == 0.0), kind: SupportKind::Slide });
    b.supports.push(Support { name: "back".into(), triangles: at(&b, |q| q[1] == 0.0), kind: SupportKind::Slide });
    let r = solve(&[a.clone(), b.clone()], &[touching(0.0)], &[], &opts()).unwrap();
    let e = 0.1 / (20.1 / E + 1.0 / (0.1 * E));
    assert!((r.joints[0].press / 100.0 / e - 1.0).abs() < 0.03, "{} vs {e}", r.joints[0].press / 100.0);
    // Held by nothing and pulled up.
    b.supports.clear();
    let top = at(&b, |q| q[2] == 20.0);
    b.loads.push(Load::force("up", top, [0.0, 0.0, 5.0]));
    let r = solve(&[a, b], &[touching(0.3)], &[], &opts()).unwrap();
    assert_eq!(r.loose, [1]);
}

/// A plank on a block, lifted at its far end: it tips off, and that is told long before the last
/// point lets go.
#[test]
fn a_part_that_tips_off_is_told_soon() {
    let mut a = body([0.0; 3], [40.0, 20.0, 10.0], 0.0, 4.0);
    let mut b = body([0.0, 0.0, 10.0], [90.0, 20.0, 15.0], 0.0, 4.0);
    a.supports.push(Support::fixed("floor", at(&a, |q| q[2] == 0.0)));
    let end = at(&b, |q| q[0] == 90.0);
    b.loads.push(Load::force("up", end, [0.0, 0.0, 12.0]));
    let r = solve(&[a, b], &[touching(0.3)], &[], &opts()).unwrap();
    assert_eq!(r.loose, [1]);
    assert!(r.rounds < 20, "{}", r.rounds);
}
