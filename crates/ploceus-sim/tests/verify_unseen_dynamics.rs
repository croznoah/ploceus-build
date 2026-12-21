//! Cases the implementation was not written against: closed forms for sliding to rolling,
//! sliding to a stop, head-on collisions, motor-lowered loads, sleeping on a moving support;
//! and mechanisms driven from other joints, drag links, compound gear trains, bigger linkages.

use ploceus_geom::{Vec3, v3};
use ploceus_sim::dynamics::*;
use ploceus_sim::kinematics::{self as kin, FourBar, Grashof, Link, Load, Mechanism, SweepSettings};
use std::f64::consts::{PI, TAU};
use std::time::{Duration, Instant};
use ploceus_sim_testmods::timing;

fn long(duration: f64) -> Settings {
    Settings { duration, budget: Duration::from_secs(30), ..Settings::default() }
}

#[test]
fn sliding_ball_ends_rolling_at_five_sevenths() {
    // A solid sphere launched sliding (no spin) on a rough floor rolls at 5/7 of v0.
    let mut w = World::new().with_floor(0.0);
    w.floor_friction = 0.3;
    let r = 10.0;
    let v0 = 500.0;
    w.add(BodySpec::new("ball", TriMesh::icosphere(r, v3(0.0, 0.0, r), 4)).friction(0.3).restitution(0.0).velocity(v3(v0, 0.0, 0.0)));
    // It slides until v = 5/7 v0, at t = 2 v0 / (7 μ g); run just past that.
    let t_roll = 2.0 * v0 / (7.0 * 0.3 * G);
    let mut s = long(t_roll + 0.01);
    s.sleep = false;
    let rep = simulate(&w, &s);
    let b = rep.body("ball").unwrap();
    let want = 5.0 / 7.0 * v0;
    assert!((b.velocity.x - want).abs() / want < 0.03, "rolls at {} mm/s, want {want}", b.velocity.x);
    // Rolling: spin about y equals v / r.
    assert!((b.spin.y - b.velocity.x / r).abs() / (want / r) < 0.03, "spin {} vs v/r {}", b.spin.y, b.velocity.x / r);
}

#[test]
fn box_slides_to_a_stop_after_v_squared_over_two_mu_g() {
    let mut w = World::new().with_floor(0.0);
    w.floor_friction = 0.4;
    let v0 = 300.0;
    w.add(BodySpec::new("puck", TriMesh::cuboid(v3(30.0, 30.0, 6.0), v3(0.0, 0.0, 3.0))).friction(0.4).restitution(0.0).velocity(v3(v0, 0.0, 0.0)));
    let rep = simulate(&w, &long(2.0));
    let b = rep.body("puck").unwrap();
    let want = v0 * v0 / (2.0 * 0.4 * G);
    assert!((b.moved - want).abs() / want < 0.04, "stopped after {} mm, want {want}", b.moved);
    assert!(b.rest_at.is_some() && !b.tipped);
}

#[test]
fn head_on_elastic_collision_swaps_velocities() {
    let mut w = World::new();
    w.gravity = Vec3::ZERO;
    let v0 = 400.0;
    w.add(BodySpec::new("a", TriMesh::cuboid(v3(10.0, 10.0, 10.0), v3(-20.0, 0.0, 0.0))).velocity(v3(v0, 0.0, 0.0)).restitution(1.0).friction(0.0));
    w.add(BodySpec::new("b", TriMesh::cuboid(v3(10.0, 10.0, 10.0), v3(20.0, 0.0, 0.0))).restitution(1.0).friction(0.0));
    let mut s = long(0.2);
    s.sleep = false;
    let rep = simulate(&w, &s);
    let (a, b) = (rep.body("a").unwrap(), rep.body("b").unwrap());
    // Momentum is kept exactly; with e = 1 they swap.
    assert!((a.velocity.x + b.velocity.x - v0).abs() < 1e-6 * v0, "{} + {}", a.velocity.x, b.velocity.x);
    assert!(a.velocity.x.abs() < 0.03 * v0 && (b.velocity.x - v0).abs() < 0.03 * v0, "a {} b {}", a.velocity.x, b.velocity.x);
    // One collision is one impact, not one per side.
    assert_eq!(rep.impacts.len(), 1, "{:?}", rep.impacts);
    assert!((rep.impacts[0].speed - v0).abs() < 0.03 * v0, "{:?}", rep.impacts);
}

#[test]
fn fast_ball_does_not_tunnel_through_a_thin_wall() {
    // 20 m/s at a 2 mm wall: 10 mm per step.
    let mut w = World::new();
    w.gravity = Vec3::ZERO;
    w.add(BodySpec::new("wall", TriMesh::cuboid(v3(2.0, 100.0, 100.0), v3(50.0, 0.0, 0.0))).fixed());
    w.add(BodySpec::new("ball", TriMesh::icosphere(5.0, Vec3::ZERO, 2)).velocity(v3(20000.0, 0.0, 0.0)).restitution(0.5));
    let mut s = long(0.02);
    s.sleep = false;
    let rep = simulate(&w, &s);
    let b = rep.body("ball").unwrap();
    assert!(b.center.x < 49.0 && b.velocity.x < 0.0, "ball at {:?} v {:?}", b.center, b.velocity);
}

#[test]
fn motor_lowers_a_load_at_its_speed() {
    // A platform on a vertical slide, a gear motor lowering it at 5 mm/s. The motor must hold
    // the weight back (a motor's curve brakes above its free speed), not let it fall.
    let mut w = World::new().with_floor(-200.0);
    let p = w.add(BodySpec::new("platform", TriMesh::cuboid(v3(60.0, 60.0, 5.0), v3(0.0, 0.0, -2.5))));
    let mut j = JointSpec::new("lift", p, None, Vec3::ZERO, JointKind::Slide { axis: Vec3::Z });
    j.motor = Some(Motor { stall: 50.0, free_speed: -5.0 });
    w.joints.push(j);
    w.add(BodySpec::new("box", TriMesh::cuboid(v3(20.0, 20.0, 20.0), v3(0.0, 0.0, 10.0))).restitution(0.0));
    let rep = simulate(&w, &long(1.0));
    let pl = rep.body("platform").unwrap();
    // Weight ≈ 0.2 N against a 50 N stall: it runs just above its free speed.
    assert!(pl.center.z < -2.5 - 4.0 && pl.center.z > -2.5 - 6.0, "platform at {}", pl.center.z);
    assert!(pl.max_speed < 10.0, "platform reached {} mm/s", pl.max_speed);
}

#[test]
fn a_part_on_a_slowly_lowered_support_does_not_sleep_in_mid_air() {
    // Lowered at 2 mm/s (slower than the sleep speed) for 2 s: the box must stay on it.
    let mut w = World::new();
    let p = w.add(BodySpec::new("platform", TriMesh::cuboid(v3(60.0, 60.0, 5.0), v3(0.0, 0.0, -2.5))));
    let mut j = JointSpec::new("lift", p, None, Vec3::ZERO, JointKind::Slide { axis: Vec3::Z });
    j.motor = Some(Motor { stall: 1000.0, free_speed: -2.0 });
    w.joints.push(j);
    w.add(BodySpec::new("box", TriMesh::cuboid(v3(20.0, 20.0, 20.0), v3(0.0, 0.0, 10.0))).restitution(0.0));
    let rep = simulate(&w, &long(2.0));
    let (pl, bx) = (rep.body("platform").unwrap(), rep.body("box").unwrap());
    let gap = (bx.center.z - 10.0) - (pl.center.z + 2.5);
    assert!(pl.center.z < -2.5 - 3.0, "platform at {}", pl.center.z);
    assert!(gap.abs() < 0.2, "box floats {gap} mm above the platform");
    assert!(bx.rests_on.contains(&"`platform`".to_string()), "{bx:?}");
}

#[test]
fn ball_off_a_ledge_is_reported_leaving_it() {
    let mut w = World::new().with_floor(0.0);
    w.add(BodySpec::new("ledge", TriMesh::cuboid(v3(50.0, 50.0, 40.0), v3(0.0, 0.0, 20.0))).fixed());
    w.add(BodySpec::new("ball", TriMesh::icosphere(5.0, v3(10.0, 0.0, 45.0), 3)).velocity(v3(200.0, 0.0, 0.0)).restitution(0.1));
    let rep = simulate(&w, &long(3.0));
    let b = rep.body("ball").unwrap();
    assert!(b.left.contains(&"`ledge`".to_string()) && b.rests_on.contains(&"the floor".to_string()), "{b:?}");
    assert!(rep.lines()[0].contains("leaves `ledge`"), "{:?}", rep.lines());
}

// ---------------------------------------------------------------------------------------------

fn slider_crank(r: f64, l: f64) -> (Mechanism, f64) {
    let x0 = r + l;
    let mut m = Mechanism::new();
    let crank = m.add_link(Link::new("crank"));
    let rod = m.add_link(Link::new("rod"));
    let slider = m.add_link(Link::new("slider"));
    // Assembled away from top dead centre: crank at 90°.
    let a = v3(0.0, r, 0.0);
    let xs = (l * l - r * r).sqrt();
    let _ = x0;
    m.add_joint(kin::JointSpec::revolute("crankshaft", None, crank, Vec3::ZERO, Vec3::Z));
    m.add_joint(kin::JointSpec::revolute("crankpin", Some(crank), rod, a, Vec3::Z));
    m.add_joint(kin::JointSpec::revolute("wristpin", Some(rod), slider, v3(xs, 0.0, 0.0), Vec3::Z));
    m.add_joint(kin::JointSpec::prismatic("guide", None, slider, v3(xs, 0.0, 0.0), Vec3::X));
    (m, xs)
}

#[test]
fn driving_the_slider_locks_at_dead_centre() {
    // Pushing the piston: it can go out to r + l (crank and rod in line) and no further.
    let (r, l) = (20.0, 60.0);
    let (m, xs) = slider_crank(r, l);
    let sw = m.sweep(3, 0.0, 40.0, &SweepSettings { steps: 40, ..Default::default() });
    let lock = sw.lock.as_ref().expect("the piston stops at top dead centre");
    let want = r + l - xs;
    assert!((lock.at - want).abs() < 1e-3, "stops at {} want {want}", lock.at);
    let (a, b, j) = lock.aligned.clone().expect("names the links in line");
    assert_eq!((a.as_str(), b.as_str(), j.as_str()), ("crank", "rod", "crankpin"));
}

#[test]
fn drag_link_both_cranks_turn_and_ratio_varies() {
    let fb = FourBar { ground: 30.0, crank: 90.0, coupler: 70.0, rocker: 100.0 };
    assert_eq!(fb.classify(), Grashof::DoubleCrank);
    let t0 = 0.7;
    let r0 = fb.rocker_angle(t0, true).unwrap();
    let a0 = v3(fb.crank * t0.cos(), fb.crank * t0.sin(), 0.0);
    let o4 = v3(fb.ground, 0.0, 0.0);
    let b0 = o4 + v3(fb.rocker * r0.cos(), fb.rocker * r0.sin(), 0.0);
    let mut m = Mechanism::new();
    let c = m.add_link(Link::new("crank"));
    let k = m.add_link(Link::new("coupler"));
    let o = m.add_link(Link::new("follower"));
    m.add_joint(kin::JointSpec::revolute("j0", None, c, Vec3::ZERO, Vec3::Z));
    m.add_joint(kin::JointSpec::revolute("j1", Some(c), k, a0, Vec3::Z));
    m.add_joint(kin::JointSpec::revolute("j2", Some(k), o, b0, Vec3::Z));
    m.add_joint(kin::JointSpec::revolute("j3", None, o, o4, Vec3::Z));
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 120, ..Default::default() });
    assert!(sw.full_turn && sw.closes, "{:?}", sw.lines());
    // The follower also makes one full turn.
    let (lo, hi) = sw.ranges[3].unwrap();
    assert!((hi - lo) > TAU - 0.2, "follower range {}", hi - lo);
    assert!((sw.samples.last().unwrap().values[3].unwrap() - TAU).abs() < 1e-6, "{:?}", sw.samples.last().unwrap().values[3]);
    for s in &sw.samples {
        let want = fb.rocker_angle(t0 + s.values[0].unwrap(), true).unwrap();
        let d = ((r0 + s.values[3].unwrap() - want + PI).rem_euclid(TAU) - PI).abs();
        assert!(d < 1e-6);
    }
}

#[test]
fn compound_gear_train_ratio_and_torque() {
    // 12:36 then 10:40 on a shared middle shaft: output turns +1/12 of the input.
    let mut m = Mechanism::new();
    let a = m.add_link(Link::new("input"));
    let b = m.add_link(Link::new("middle"));
    let c = m.add_link(Link::new("output"));
    m.add_joint(kin::JointSpec::revolute("s1", None, a, Vec3::ZERO, Vec3::Z));
    m.add_joint(kin::JointSpec::revolute("s2", None, b, v3(24.0, 0.0, 0.0), Vec3::Z));
    m.add_joint(kin::JointSpec::revolute("s3", None, c, v3(24.0, 25.0, 0.0), Vec3::Z));
    m.add_joint(kin::JointSpec::gear("g1", 0, 1, -12.0 / 36.0));
    m.add_joint(kin::JointSpec::gear("g2", 1, 2, -10.0 / 40.0));
    assert_eq!(m.mobility().0, 1);
    let sw = m.sweep(0, 0.0, 6.0 * TAU, &SweepSettings { steps: 72, ..Default::default() });
    assert!(sw.lock.is_none());
    assert!((sw.samples.last().unwrap().values[2].unwrap() - 0.5 * TAU).abs() < 1e-6);
    // 120 N·mm on the output needs 10 N·mm at the input.
    let st = m.statics(&sw.samples[7], 0, &[Load::Torque { link: c, torque: v3(0.0, 0.0, -120.0) }]);
    assert!((st.drive_effort - 10.0).abs() < 1e-6, "{}", st.drive_effort);
    assert!((st.drive_effort - m.effort_by_virtual_work(&sw.samples[7], &[Load::Torque { link: c, torque: v3(0.0, 0.0, -120.0) }])).abs() < 1e-6);
}

#[test]
fn four_bar_torque_matches_virtual_work_and_closed_form() {
    // Crank-rocker with a torque on the rocker: input torque = T · (dψ/dθ).
    let fb = FourBar { ground: 100.0, crank: 30.0, coupler: 90.0, rocker: 70.0 };
    let t0 = 0.3;
    let r0 = fb.rocker_angle(t0, true).unwrap();
    let a0 = v3(fb.crank * t0.cos(), fb.crank * t0.sin(), 0.0);
    let o4 = v3(fb.ground, 0.0, 0.0);
    let b0 = o4 + v3(fb.rocker * r0.cos(), fb.rocker * r0.sin(), 0.0);
    let mut m = Mechanism::new();
    let c = m.add_link(Link::new("crank"));
    let k = m.add_link(Link::new("coupler"));
    let o = m.add_link(Link::new("rocker"));
    m.add_joint(kin::JointSpec::revolute("j0", None, c, Vec3::ZERO, Vec3::Z));
    m.add_joint(kin::JointSpec::revolute("j1", Some(c), k, a0, Vec3::Z));
    m.add_joint(kin::JointSpec::revolute("j2", Some(k), o, b0, Vec3::Z));
    m.add_joint(kin::JointSpec::revolute("j3", None, o, o4, Vec3::Z));
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 36, ..Default::default() });
    let loads = [Load::Torque { link: o, torque: v3(0.0, 0.0, -40.0) }];
    for smp in sw.samples.iter().step_by(5) {
        let t = t0 + smp.values[0].unwrap();
        let h = 1e-6;
        let d = |x: f64, y: f64| ((x - y + PI).rem_euclid(TAU)) - PI;
        let dpsi = d(fb.rocker_angle(t + h, true).unwrap(), fb.rocker_angle(t - h, true).unwrap()) / (2.0 * h);
        let want = 40.0 * dpsi;
        let st = m.statics(smp, 0, &loads);
        assert!((st.drive_effort - want).abs() < 1e-4 * want.abs().max(1.0), "θ {}: {} want {want}", t.to_degrees(), st.drive_effort);
        assert!(st.unbalanced < 1e-6);
    }
}

#[test]
fn a_chain_of_linkages_solves_fast() {
    // Six four-bars in series (each rocker drives the next crank by a 1:1 coupling): 18 links.
    let mut m = Mechanism::new();
    let fb = FourBar { ground: 100.0, crank: 30.0, coupler: 90.0, rocker: 70.0 };
    let r0 = fb.rocker_angle(0.0, true).unwrap();
    let a0 = v3(fb.crank, 0.0, 0.0);
    let b0 = v3(fb.ground + fb.rocker * r0.cos(), fb.rocker * r0.sin(), 0.0);
    let mut first_rocker_joint = Vec::new();
    for i in 0..6 {
        let off = v3(0.0, 200.0 * i as f64, 0.0);
        let c = m.add_link(Link::new(&format!("crank{i}")));
        let k = m.add_link(Link::new(&format!("coupler{i}")));
        let o = m.add_link(Link::new(&format!("rocker{i}")));
        let j0 = m.add_joint(kin::JointSpec::revolute(&format!("a{i}"), None, c, off, Vec3::Z));
        m.add_joint(kin::JointSpec::revolute(&format!("b{i}"), Some(c), k, off + a0, Vec3::Z));
        m.add_joint(kin::JointSpec::revolute(&format!("c{i}"), Some(k), o, off + b0, Vec3::Z));
        let j3 = m.add_joint(kin::JointSpec::revolute(&format!("d{i}"), None, o, off + v3(fb.ground, 0.0, 0.0), Vec3::Z));
        first_rocker_joint.push((j0, j3));
    }
    for i in 1..6 {
        let prev = first_rocker_joint[i - 1].1;
        let next = first_rocker_joint[i].0;
        m.add_joint(kin::JointSpec::coupled(&format!("link{i}"), prev, next, 1.0, 0.0));
    }
    let slow = timing::starved();
    let t = Instant::now();
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 90, ..Default::default() });
    let el = t.elapsed();
    assert_eq!(sw.mobility, 1, "{:?}", sw.lines());
    assert!(sw.full_turn && sw.closes, "{:?}", sw.lines());
    eprintln!("18 links, 90 steps: {el:?}");
    assert!(el < timing::limit(Duration::from_millis(1500), slow), "18 links took {el:?}");
}

#[test]
fn spatial_rssr_linkage_closes_and_its_coupler_spin_is_not_a_loose_motion() {
    // Crank about z at the origin; rocker about x at (40, 0, 60); a coupler with ball joints.
    let a0 = v3(20.0, 0.0, 0.0);
    let o4 = v3(40.0, 0.0, 60.0);
    let q0 = 90f64.to_radians();
    let b0 = o4 + v3(0.0, 50.0 * q0.sin(), -50.0 * q0.cos());
    let len = (b0 - a0).length();
    let mut m = Mechanism::new();
    let c = m.add_link(Link::new("crank"));
    let k = m.add_link(Link::new("coupler"));
    let o = m.add_link(Link::new("rocker"));
    m.add_joint(kin::JointSpec::revolute("input", None, c, Vec3::ZERO, Vec3::Z));
    m.add_joint(kin::JointSpec::ball("s1", Some(c), k, a0));
    m.add_joint(kin::JointSpec::ball("s2", Some(k), o, b0));
    m.add_joint(kin::JointSpec::revolute("output", None, o, o4, Vec3::X));
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 72, ..Default::default() });
    assert!(sw.full_turn && sw.closes, "{:?}", sw.lines());
    for s in &sw.samples {
        let t = s.values[0].unwrap();
        let a = v3(20.0 * t.cos(), 20.0 * t.sin(), 0.0);
        let p = q0 + s.values[3].unwrap();
        let b = o4 + v3(0.0, 50.0 * p.sin(), -50.0 * p.cos());
        assert!(((b - a).length() - len).abs() < 1e-6, "coupler length off at {}", t.to_degrees());
    }
    // The coupler spinning about its own ball-to-ball line moves nothing: not a loose motion.
    assert!(!sw.lines().iter().any(|l| l.contains("loose")), "{:?}", sw.lines());
    assert!(sw.lines().iter().any(|l| l.contains("`coupler`") && l.contains("spin")), "{:?}", sw.lines());
    // Forces: holding a torque on the output, statics and virtual work agree; a torque about
    // the coupler's own line cannot be held by two ball joints and shows as unbalanced.
    let loads = [Load::Torque { link: o, torque: v3(-30.0, 0.0, 0.0) }];
    for smp in sw.samples.iter().step_by(9) {
        let st = m.statics(smp, 0, &loads);
        let vw = m.effort_by_virtual_work(smp, &loads);
        assert!((st.drive_effort - vw).abs() < 1e-5 * vw.abs().max(1.0), "{} vs {vw}", st.drive_effort);
        assert!(st.unbalanced < 1e-6, "{}", st.unbalanced);
    }
    let axis = (b0 - a0).normalized();
    let st = m.statics(&sw.samples[0], 0, &[Load::Torque { link: k, torque: axis * 5.0 }]);
    assert!(st.unbalanced > 1e-3, "{}", st.unbalanced);
}

#[test]
fn spring_on_a_slide_joint_oscillates_at_its_period() {
    let mut w = World::new();
    w.gravity = Vec3::ZERO;
    let b = w.add(BodySpec::new("carriage", TriMesh::cuboid(v3(20.0, 20.0, 20.0), Vec3::ZERO)).velocity(v3(50.0, 0.0, 0.0)));
    let k = 0.4;
    let mut j = JointSpec::new("rail", b, None, Vec3::ZERO, JointKind::Slide { axis: Vec3::X });
    j.spring = Some(JointSpring { k, rest: 0.0, damping: 0.0 });
    w.joints.push(j);
    let s = Settings { duration: 0.3, budget: Duration::from_secs(30), sleep: false, trace_every: 1, ..Settings::default() };
    let rep = simulate(&w, &s);
    let m = 8000.0 * 1.24e-6;
    let want = TAU * (m / (k * 1000.0)).sqrt();
    let xs: Vec<(f64, f64)> = rep.trace.iter().map(|(t, p)| (*t, p[0].pos.x)).collect();
    let ups: Vec<f64> = (1..xs.len()).filter(|&i| xs[i - 1].1 < 0.0 && xs[i].1 >= 0.0).map(|i| xs[i].0).collect();
    assert!(ups.len() >= 2, "{ups:?}");
    let period = (ups[ups.len() - 1] - ups[0]) / (ups.len() - 1) as f64;
    assert!((period - want).abs() / want < 0.01, "period {period} want {want}");
    // It stays on its rail.
    assert!(rep.trace.iter().all(|(_, p)| p[0].pos.y.abs() < 1e-3 && p[0].pos.z.abs() < 1e-3 && p[0].rot.angle() < 1e-3));
}

#[test]
fn torsion_spring_between_two_free_bodies() {
    // Two discs on a common axle (hinge body-to-body), no gravity, twisted apart: they
    // oscillate against each other at ω = √(k (1/I₁ + 1/I₂)) and keep zero total spin.
    let mut w = World::new();
    w.gravity = Vec3::ZERO;
    let d1 = TriMesh::cylinder(20.0, 4.0, v3(0.0, 0.0, -4.0), 64);
    let d2 = TriMesh::cylinder(20.0, 4.0, v3(0.0, 0.0, 0.5), 64);
    let i1 = d1.mass().inertia.mul_vec(Vec3::Z).z * 1.24e-6;
    let i2 = d2.mass().inertia.mul_vec(Vec3::Z).z * 1.24e-6;
    let a = w.add(BodySpec::new("a", d1).spin(v3(0.0, 0.0, 3.0)));
    let b = w.add(BodySpec::new("b", d2).spin(v3(0.0, 0.0, -3.0)));
    let k = 5.0;
    let mut j = JointSpec::new("axle", b, Some(a), Vec3::ZERO, JointKind::Hinge { axis: Vec3::Z });
    j.spring = Some(JointSpring { k, rest: 0.0, damping: 0.0 });
    w.joints.push(j);
    let s = Settings { duration: 0.5, budget: Duration::from_secs(30), sleep: false, trace_every: 1, ..Settings::default() };
    let rep = simulate(&w, &s);
    let omega = (k * 1000.0 * (1.0 / i1 + 1.0 / i2)).sqrt();
    let want = TAU / omega;
    // Relative angle from the traces.
    let rel: Vec<(f64, f64)> = rep.trace.iter().map(|(t, p)| (*t, p[1].rot.mul(&p[0].rot.conj()).to_rotvec().z)).collect();
    let ups: Vec<f64> = (1..rel.len()).filter(|&i| rel[i - 1].1 < 0.0 && rel[i].1 >= 0.0).map(|i| rel[i].0).collect();
    assert!(ups.len() >= 2, "{ups:?} want period {want}");
    let period = (ups[ups.len() - 1] - ups[0]) / (ups.len() - 1) as f64;
    assert!((period - want).abs() / want < 0.02, "period {period} want {want}");
    let (sa, sb) = (rep.body("a").unwrap().spin.z, rep.body("b").unwrap().spin.z);
    assert!((i1 * sa + i2 * sb).abs() < 1e-3 * i1 * 3.0, "angular momentum {}", i1 * sa + i2 * sb);
}
