//! Parts pressed, glued and screwed together against closed forms.

use ploceus_sim::assembly::*;
use ploceus_sim::fea::{Elastic, FeaOptions, FeaProblem, Load, Support, SupportKind};
use ploceus_sim::tetmesh::{P3, box_surface};

const E: f64 = 2300.0;

fn at(p: &FeaProblem, f: impl Fn(P3) -> bool) -> Vec<u32> {
    p.triangles.iter().enumerate().filter(|(_, t)| t.iter().all(|&i| f(p.vertices[i as usize]))).map(|(i, _)| i as u32).collect()
}

fn body(lo: P3, hi: P3, nu: f64, h: f64) -> FeaProblem {
    let (v, t) = box_surface(lo, hi);
    FeaProblem { vertices: v, triangles: t, material: Elastic::isotropic(E, nu, 1240.0), supports: Vec::new(), loads: Vec::new(), options: FeaOptions { size: Some(h), adaptive: false, ..Default::default() } }
}

fn opts() -> AssemblyOptions {
    AssemblyOptions::default()
}

fn touching(friction: f64) -> Joint {
    Joint { parts: (0, 1), glued: false, welded: false, friction, seam: None }
}

#[test]
fn a_stack_is_squeezed_as_one() {
    let mut a = body([0.0; 3], [10.0, 10.0, 10.0], 0.0, 3.0);
    let mut b = body([0.0, 0.0, 10.0], [10.0, 10.0, 20.0], 0.0, 4.0);
    a.supports.push(Support::fixed("floor", at(&a, |q| q[2] == 0.0)));
    b.loads.push(Load::force("top", at(&b, |q| q[2] == 20.0), [0.0, 0.0, -230.0]));
    let r = solve(&[a, b], &[touching(0.3)], &[], &opts()).unwrap();
    // 2.3 MPa: 0.1% of 20 mm, and what the faces give.
    let e = 0.02 + 2.3 / (5.0 * E);
    assert!((r.bodies[1].max_displacement.value / e - 1.0).abs() < 0.02, "{} vs {e}", r.bodies[1].max_displacement.value);
    let j = &r.joints[0];
    assert!((j.press - 230.0).abs() < 0.5 && (j.area.1 - 100.0).abs() < 1.0 && j.opened < 1e-3, "{:?} {:?} {}", j.press, j.area, j.opened);
    assert!((j.hardest.0 - 2.3).abs() < 0.14, "{}", j.hardest.0);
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

/// A soft block pressed on a hard one spreads: nearly as far as with none where there is little friction,
/// and with more its rim still slides. It creeps there round by round, ever less each time, and was left
/// two thirds of the way.
#[test]
fn a_block_that_is_squeezed_slides_outward() {
    let spread = |friction: f64| {
        let mut low = body([-15.0, -15.0, 0.0], [15.0, 15.0, 10.0], 0.3, 4.0);
        low.material = Elastic::isotropic(200.0 * E, 0.3, 7800.0);
        low.supports.push(Support::fixed("floor", at(&low, |q| q[2] == 0.0)));
        let mut top = body([-10.0, -10.0, 10.0], [10.0, 10.0, 20.0], 0.4, 2.5);
        top.loads.push(Load::force("top", at(&top, |q| q[2] == 20.0), [0.0, 0.0, -2.0 * 400.0]));
        let r = solve(&[low, top], &[touching(friction)], &[], &AssemblyOptions { max_refinements: 1, ..opts() }).unwrap();
        let b = &r.bodies[1];
        let edge = |x: f64| {
            let e: Vec<f64> = b.mesh.nodes.iter().zip(&b.displacement).filter(|(p, _)| p[0] == x && p[2] == 10.0 && p[1].abs() < 5.0).map(|(_, u)| u[0]).collect();
            e.iter().sum::<f64>().abs() / e.len() as f64
        };
        // Of nu p / E of half its width, which is how far it would go with nothing under it.
        (edge(10.0) + edge(-10.0)) / 2.0 / (0.4 * 2.0 / E * 10.0)
    };
    // (Friction of a twentieth of 2 MPa keeps back up to an eighth.)
    let little = spread(0.05);
    assert!((0.85..1.0).contains(&little), "{little}");
    // (0.226 with every round it takes; that such joints are right is `scripts/against-calculix`.)
    let more = spread(0.3);
    assert!((more / 0.226 - 1.0).abs() < 0.04, "{more}");
}

/// A plate held at one end that rests on a floor, pulled up at the other by a block glued on it: each finer mesh goes on from where
/// it still lay on the floor. Begun with all of it held down again, it came up a row of elements a round.
#[test]
#[ignore = "nightly: 4 minutes of solving"]
fn what_has_come_up_from_the_floor_stays_up_on_a_finer_mesh() {
    let mut plate = body([0.0; 3], [60.0, 12.0, 4.0], 0.3, 3.0);
    let mut block = body([48.0, 0.0, 4.0], [60.0, 12.0, 12.0], 0.3, 3.0);
    plate.supports.push(Support::fixed("end", at(&plate, |q| q[0] == 0.0)));
    plate.supports.push(Support { kind: SupportKind::Pushes, ..Support::fixed("floor", at(&plate, |q| q[2] == 0.0)) });
    block.loads.push(Load::force("up", at(&block, |q| q[2] == 12.0), [0.0, 0.0, 20.0]));
    for p in [&mut plate, &mut block] {
        p.options.adaptive = true;
    }
    let r = solve(&[plate, block], &[Joint { glued: true, ..touching(0.0) }], &[], &opts()).unwrap();
    eprintln!("{} rounds on the last of {} meshes", r.rounds, r.refinements + 1);
    assert!(r.refinements > 0 && r.rounds <= 4, "{} rounds, {}", r.rounds, r.refinements);
}

/// A plate screwed onto a block, pulled off: shut until the pull is more than the screw's.
fn pulled(pull: f64, screw: f64) -> AssemblyResult {
    let mut block = body([0.0; 3], [20.0, 20.0, 15.0], 0.35, 4.0);
    let mut plate = body([0.0, 0.0, 15.0], [20.0, 20.0, 20.0], 0.35, 3.0);
    block.supports.push(Support::fixed("floor", at(&block, |q| q[2] == 0.0)));
    plate.loads.push(Load::force("up", at(&plate, |q| q[2] == 20.0), [0.0, 0.0, pull]));
    let bolt = Bolt { name: "m4".into(), parts: (1, 0), through: Vec::new(), head: [10.0, 10.0, 20.0], way: [0.0, 0.0, -1.0], d: 4.0, seats: [7.0; 2], free: 5.0, thread: 8.0, bore: 0.0, nut: false, preload: screw, e: 200_000.0, rubs: 0.3, by_hold: false };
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

/// The same with the hole its shank goes through: the head is then a piece of its own that presses on the
/// ring round it, and the shank a beam. Nothing is lost between them.
#[test]
fn a_head_of_its_own_passes_on_all_that_pulls_and_pushes() {
    let mut block = body([0.0; 3], [20.0, 20.0, 15.0], 0.35, 4.0);
    block.supports.push(Support::fixed("floor", at(&block, |q| q[2] == 0.0)));
    const N: u32 = 24;
    let mut plate = body([0.0; 3], [1.0; 3], 0.35, 3.0);
    (plate.vertices, plate.triangles) = (Vec::new(), Vec::new());
    for k in 0..N {
        let a = std::f64::consts::TAU * k as f64 / N as f64;
        let (c, s) = (a.cos(), a.sin());
        let out = 10.0 / c.abs().max(s.abs());
        let snap = |x: f64| if (x.abs() - 10.0).abs() < 1e-9 { 10.0 * x.signum() } else { x };
        for (r, z) in [(2.2, 15.0), (out, 15.0), (2.2, 20.0), (out, 20.0)] {
            plate.vertices.push([10.0 + snap(r * c), 10.0 + snap(r * s), z]);
        }
        let (i, n) = (4 * k, 4 * ((k + 1) % N));
        for [a, b, c, d] in [[i, n, n + 1, i + 1], [i + 2, i + 3, n + 3, n + 2], [i, i + 2, n + 2, n], [i + 1, n + 1, n + 3, i + 3]] {
            plate.triangles.extend([[a, b, c], [a, c, d]]);
        }
    }
    let bolt = Bolt { name: "m4".into(), parts: (1, 0), through: Vec::new(), head: [10.0, 10.0, 20.0], way: [0.0, 0.0, -1.0], d: 4.0, seats: [7.0; 2], free: 5.0, thread: 8.0, bore: 0.0, nut: false, preload: 400.0, e: 200_000.0, rubs: 0.3, by_hold: false };
    let with = |force: P3, friction: f64| {
        let mut plate = plate.clone();
        plate.loads.push(Load::force("top", at(&plate, |q| q[2] == 20.0), force));
        solve(&[block.clone(), plate], &[touching(friction)], &[bolt.clone()], &AssemblyOptions { enough: Some(20.0), max_refinements: 0, ..opts() }).unwrap()
    };
    // Turned about its one screw: the block holds it by friction, and so does the head, as far as that does not
    // turn in its thread.
    let turned = |by: f64| {
        let mut plate = plate.clone();
        plate.loads.push(Load::force("one side", at(&plate, |q| q[0] == 20.0), [0.0, by / 20.0, 0.0]));
        plate.loads.push(Load::force("the other", at(&plate, |q| q[0] == 0.0), [0.0, -by / 20.0, 0.0]));
        solve(&[block.clone(), plate], &[touching(0.3)], &[bolt.clone()], &AssemblyOptions { enough: Some(20.0), max_refinements: 0, ..opts() }).unwrap().bodies[1].max_displacement.value
    };
    // (By hand 540 N mm by the block and 205 by the head. A head free to go round let go at under 600, one that
    // never turns in its thread would hold 900.)
    let (holds, goes) = (turned(650.0), turned(800.0));
    assert!(holds < 0.08 && goes > 1.0, "{holds} {goes}");
    let r = with([0.0, 0.0, 100.0], 0.3);
    let (t, j) = (r.bolts[0].tension, &r.joints[0]);
    assert!((j.press - (t - 100.0)).abs() < 3.0 && (400.0..460.0).contains(&t), "{t} {}", j.press);
    // (Only what was asked about comes back.)
    assert!(r.bodies.len() == 2 && r.joints.len() == 1 && r.loose.is_empty());
    assert_eq!(r.buckles.unwrap().unwrap().goes.len(), 2);
    // Pushed sideways by more than friction holds: it slips by the play, 0.2 mm, and there the hole meets the
    // shank, which takes all but what still rubs on the block.
    let r = with([100.0, 0.0, 0.0], 0.05);
    let (b, j) = (&r.bolts[0], &r.joints[0]);
    assert!((b.shear + 0.05 * j.press - 100.0).abs() < 2.0 && r.loose.is_empty(), "{} {} {:?}", b.shear, j.press, r.loose);
    let far = r.bodies[1].max_displacement.value;
    assert!((0.19..0.3).contains(&far), "{far}");
    // Held by friction it goes nowhere near that far.
    let far = with([40.0, 0.0, 0.0], 0.3).bodies[1].max_displacement.value;
    assert!(far < 0.03, "{far}");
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
    let e = E * 0.1 / 20.1;
    assert!((r.joints[0].press / 100.0 / e - 1.0).abs() < 0.03, "{} vs {e}", r.joints[0].press / 100.0);
    // (All over, not one spot with the next one's share.)
    for b in &r.bodies {
        assert!((b.max_von_mises.value / e - 1.0).abs() < 0.05, "{} vs {e}", b.max_von_mises.value);
    }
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
    assert!(r.rounds < 40, "{}", r.rounds);
}

/// A column in two halves, one on the other: glued, it buckles as one; loose, but pressed together
/// over the whole face, it does too, as long as nothing takes them apart.
#[test]
fn a_column_in_two_halves_buckles_as_one() {
    let (b, l, p) = (8.0f64, 160.0, 20.0);
    let euler = std::f64::consts::PI.powi(2) * E * b.powi(4) / 12.0 / (4.0 * l * l) / p;
    for joint in [Joint { glued: true, ..touching(0.0) }, touching(0.4)] {
        let mut low = body([0.0; 3], [b, b, 0.5 * l], 0.3, 3.0);
        let mut top = body([0.0, 0.0, 0.5 * l], [b, b, l], 0.3, 3.5);
        low.supports.push(Support::fixed("floor", at(&low, |q| q[2] == 0.0)));
        top.loads.push(Load::force("top", at(&top, |q| q[2] == l), [0.0, 0.0, -p]));
        let r = solve(&[low, top], &[joint.clone()], &[], &AssemblyOptions { enough: Some(20.0), ..opts() }).unwrap();
        let f = r.buckles.unwrap().unwrap();
        assert!((f.factor / euler - 1.0).abs() < 0.04 && !f.at_least, "{} vs {euler}, glued: {}", f.factor, joint.glued);
        assert!(f.goes[1] > 0.99 && f.goes[0] < 0.5, "{:?}", f.goes);
        assert!(f.change.is_some_and(|c| c < 0.05), "{:?}", f.change);
    }
}

/// A slim post under a stiff beam: what is over it buckles the post, and a stub in its place does not.
#[test]
fn a_post_between_parts_is_found() {
    let made = |w: f64, l: f64| {
        let mut post = body([-w / 2.0, -w / 2.0, 0.0], [w / 2.0, w / 2.0, l], 0.3, 0.8 * w);
        let mut beam = body([-30.0, -10.0, l], [30.0, 10.0, l + 20.0], 0.3, 7.0);
        post.supports.push(Support::fixed("floor", at(&post, |q| q[2] == 0.0)));
        // (Kept over it, free to come down.)
        beam.supports.push(Support { kind: SupportKind::Directions(vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]), ..Support::fixed("guide", at(&beam, |q| q[1] == 10.0)) });
        beam.loads.push(Load::force("top", at(&beam, |q| q[2] == l + 20.0), [0.0, 0.0, -100.0]));
        solve(&[post, beam], &[touching(0.4)], &[], &AssemblyOptions { enough: Some(20.0), ..opts() }).unwrap().buckles.unwrap().unwrap()
    };
    // Clamped below, and square under the beam above: 4 times the pinned column's.
    let slim = made(5.0, 120.0);
    let euler = 4.0 * std::f64::consts::PI.powi(2) * E * 5.0f64.powi(4) / 12.0 / (120.0 * 120.0) / 100.0;
    assert!(slim.factor < 1.03 * euler && slim.factor > 0.85 * euler, "{} vs {euler}", slim.factor);
    assert!(slim.goes[0] > 0.99 && slim.goes[1] < 0.1, "{:?}", slim.goes);
    let stub = made(15.0, 30.0);
    assert!(stub.factor >= 20.0, "{stub:?}");
}

/// A slender steel rod with a block on its end is held up by its foot alone.
#[test]
fn a_slender_rod_is_held_by_nothing_else() {
    let (d, l, p) = (4.0f64, 260.0, 40.0);
    let steel = |b: FeaProblem| FeaProblem { material: Elastic::isotropic(210_000.0, 0.3, 7850.0), ..b };
    let mut rod = steel(body([-d / 2.0, -d / 2.0, 0.0], [d / 2.0, d / 2.0, l], 0.3, 3.0));
    let mut block = steel(body([-20.0, -20.0, l], [20.0, 20.0, l + 10.0], 0.3, 8.0));
    rod.supports.push(Support::fixed("floor", at(&rod, |q| q[2] == 0.0)));
    block.loads.push(Load::force("top", at(&block, |q| q[2] == l + 10.0), [0.2, 0.0, -p]));
    let r = solve(&[rod, block], &[Joint { glued: true, ..touching(0.0) }], &[], &AssemblyOptions { enough: Some(20.0), ..opts() }).unwrap();
    let i = d.powi(4) / 12.0;
    // (The load is on the block, 10 mm over the end of what bends, and goes with it.)
    let k = |f: f64| (f * p / (210_000.0 * i)).sqrt();
    let euler = { let (mut lo, mut hi) = (0.01, 10.0); for _ in 0..60 { let m = 0.5 * (lo + hi); if (k(m) * l).tan() * k(m) * 10.0 < 1.0 && k(m) * l < std::f64::consts::FRAC_PI_2 { lo = m } else { hi = m } } lo };
    let f = r.buckles.unwrap().unwrap();
    assert!((f.factor / euler - 1.0).abs() < 0.04, "{} vs {euler}", f.factor);
    let bends = 0.2 * ((l + 10.0).powi(3) - 10.0f64.powi(3)) / (3.0 * 210_000.0 * i);
    assert!((r.bodies[1].max_displacement.value / bends - 1.0).abs() < 0.05, "{} vs {bends}", r.bodies[1].max_displacement.value);
}

/// A part no one asks about need not settle, and one that is asked about still has to.
#[test]
fn a_part_put_aside_holds_nothing_up() {
    let mut low = body([-15.0, -15.0, 0.0], [15.0, 15.0, 10.0], 0.3, 5.0);
    low.supports.push(Support::fixed("floor", at(&low, |q| q[2] == 0.0)));
    let mut top = body([-5.0, -5.0, 10.0], [5.0, 5.0, 20.0], 0.3, 4.0);
    top.loads.push(Load::force("top", at(&top, |q| q[2] == 20.0), [0.0, 0.0, -200.0]));
    let of = |aside: Vec<usize>| solve(&[low.clone(), top.clone()], &[touching(0.2)], &[], &AssemblyOptions { aside, max_refinements: 3, ..opts() }).unwrap();
    let (all, one) = (of(vec![]), of(vec![0]));
    assert!(one.refinements <= all.refinements && one.settled, "{} {}", one.refinements, all.refinements);
    assert!(one.change.unwrap() <= all.change.unwrap().max(0.05));
}

/// What the second part pushes the first with is that, whichever of the two has the finer mesh. Told
/// the other way round on every other mesh, what goes through a weld never settled.
#[test]
fn a_joint_says_which_way_it_is_pushed_on_any_mesh() {
    for (fine, coarse) in [(3.0, 4.0), (4.0, 3.0)] {
        let mut a = body([0.0; 3], [10.0, 10.0, 10.0], 0.0, fine);
        let mut b = body([0.0, 0.0, 10.0], [10.0, 10.0, 20.0], 0.0, coarse);
        a.supports.push(Support::fixed("floor", at(&a, |q| q[2] == 0.0)));
        b.loads.push(Load::force("top", at(&b, |q| q[2] == 20.0), [40.0, 0.0, -230.0]));
        let r = solve(&[a, b], &[Joint { glued: true, ..touching(0.0) }], &[], &AssemblyOptions { forces: true, ..opts() }).unwrap();
        let push = r.joints[0].spots.iter().fold([0.0; 3], |p, s| std::array::from_fn(|k| p[k] + s.push[k]));
        assert!((push[0] - 40.0).abs() < 0.5 && (push[2] + 230.0).abs() < 0.5, "{fine} {coarse}: {push:?}");
        assert!(r.settled && r.refinements < 4, "{fine} {coarse}: {:?} after {}", r.change, r.refinements);
    }
}
