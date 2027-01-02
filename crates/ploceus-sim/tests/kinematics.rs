//! Mechanism kinematics and forces against closed forms: four-bar Grashof classes, ranges,
//! toggle and dead points; slider-crank position and input torque; gear, belt, rack and screw
//! ratios; cams; collisions, closest approach and rubbing over a cycle.

use ploceus_geom::{Vec3, v2, v3};
use ploceus_sim::dynamics::TriMesh;
use ploceus_sim::kinematics::*;
use std::f64::consts::{PI, TAU};

fn deg(x: f64) -> f64 {
    x.to_radians()
}

fn ang_diff(a: f64, b: f64) -> f64 {
    ((a - b + PI).rem_euclid(TAU) - PI).abs()
}

/// A planar four-bar assembled with the crank at `t0` on the open branch.
/// Links: crank 0, coupler 1, rocker 2. Joints: 0 ground-crank, 1 crank-coupler,
/// 2 coupler-rocker, 3 ground-rocker.
fn four_bar(fb: &FourBar, t0: f64) -> (Mechanism, f64) {
    let r0 = fb.rocker_angle(t0, true).expect("assembles");
    let a0 = v3(fb.crank * t0.cos(), fb.crank * t0.sin(), 0.0);
    let o4 = v3(fb.ground, 0.0, 0.0);
    let b0 = o4 + v3(fb.rocker * r0.cos(), fb.rocker * r0.sin(), 0.0);
    let mut m = Mechanism::new();
    let crank = m.add_link(Link::new("crank"));
    let coupler = m.add_link(Link::new("coupler"));
    let rocker = m.add_link(Link::new("rocker"));
    m.add_joint(JointSpec::revolute("j0", None, crank, Vec3::ZERO, Vec3::Z));
    m.add_joint(JointSpec::revolute("j1", Some(crank), coupler, a0, Vec3::Z));
    m.add_joint(JointSpec::revolute("j2", Some(coupler), rocker, b0, Vec3::Z));
    m.add_joint(JointSpec::revolute("j3", None, rocker, o4, Vec3::Z));
    (m, r0)
}

#[test]
fn grashof_classification() {
    let c = |g, a, b, r| FourBar { ground: g, crank: a, coupler: b, rocker: r }.classify();
    assert_eq!(c(100.0, 30.0, 90.0, 70.0), Grashof::CrankRocker);
    assert_eq!(c(30.0, 90.0, 70.0, 100.0), Grashof::DoubleCrank);
    assert_eq!(c(100.0, 70.0, 90.0, 30.0), Grashof::RockerCrank);
    assert_eq!(c(90.0, 70.0, 30.0, 100.0), Grashof::DoubleRocker);
    assert_eq!(c(100.0, 60.0, 50.0, 70.0), Grashof::TripleRocker);
    assert_eq!(c(100.0, 40.0, 100.0, 40.0), Grashof::ChangePoint);
}

#[test]
fn crank_rocker_traces_closed_form_and_finds_toggle_positions() {
    let fb = FourBar { ground: 100.0, crank: 30.0, coupler: 90.0, rocker: 70.0 };
    let t0 = deg(20.0);
    let (m, r0) = four_bar(&fb, t0);
    assert_eq!(m.mobility().0, 1);
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings::default());
    assert!(sw.full_turn && sw.closes && sw.lock.is_none(), "{:?}", sw.lines());
    assert_eq!(sw.samples.len(), 361);
    for s in &sw.samples {
        let t = t0 + s.values[0].unwrap();
        let want = fb.rocker_angle(t, true).unwrap();
        let got = r0 + s.values[3].unwrap();
        assert!(ang_diff(got, want) < 1e-7, "crank {}: rocker {got} want {want}", t.to_degrees());
    }
    // Rocker extremes are the toggle positions (crank and coupler in line).
    let toggles = fb.toggle_cranks(true);
    assert_eq!(toggles.len(), 2, "{toggles:?}");
    let ex: Vec<&Extreme> = sw.extremes.iter().filter(|e| e.joint == 3).collect();
    assert_eq!(ex.len(), 2, "{ex:?}");
    for (tc, rc) in toggles {
        let e = ex.iter().find(|e| ang_diff(t0 + e.drive_at, tc) < deg(0.2)).unwrap_or_else(|| panic!("no extreme near crank {}: {ex:?}", tc.to_degrees()));
        assert!(ang_diff(r0 + e.value, rc) < deg(0.01), "rocker extreme {} want {}", (r0 + e.value).to_degrees(), rc.to_degrees());
    }
    // Range of the rocker equals its two extremes.
    let (lo, hi) = sw.ranges[3].unwrap();
    let swing = toggles_swing(&fb);
    assert!(((hi - lo) - swing).abs() < deg(0.01), "swing {} want {}", (hi - lo).to_degrees(), swing.to_degrees());
    let lines = sw.lines();
    assert!(lines.iter().any(|l| l.contains("turns all the way round")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("`j3` ranges") && l.contains("toggle positions")), "{lines:?}");
    let fl = fb.lines();
    assert!(fl[0].contains("crank-rocker"), "{fl:?}");
}

fn toggles_swing(fb: &FourBar) -> f64 {
    let t = fb.toggle_cranks(true);
    ang_diff(t[0].1, t[1].1)
}

#[test]
fn non_grashof_crank_stops_at_dead_point() {
    let fb = FourBar { ground: 100.0, crank: 60.0, coupler: 50.0, rocker: 70.0 };
    assert_eq!(fb.classify(), Grashof::TripleRocker);
    let t0 = deg(60.0);
    let (m, _) = four_bar(&fb, t0);
    let sw = m.sweep(0, 0.0, deg(120.0), &SweepSettings { steps: 120, ..Default::default() });
    let lim = fb.crank_limits();
    let want = lim.iter().cloned().find(|&x| x > t0).unwrap() - t0;
    let lock = sw.lock.as_ref().expect("locks");
    assert!((lock.at - want).abs() < deg(0.01), "stops at {} want {}", lock.at.to_degrees(), want.to_degrees());
    let (a, b, j) = lock.aligned.clone().expect("names the links in line");
    assert_eq!((a.as_str(), b.as_str(), j.as_str()), ("coupler", "rocker", "j2"));
    let lines = sw.lines();
    assert!(lines.iter().any(|l| l.contains("can only go") && l.contains("`coupler` and `rocker` line up at `j2`")), "{lines:?}");
    assert!(fb.lines().iter().any(|l| l.contains("crank stops at")));
}

/// Slider-crank: crank r about the origin, rod l, slider on y = e. Joints: 0 crank, 1 crank-rod,
/// 2 rod-slider, 3 slider on the ground.
fn slider_crank(r: f64, l: f64, e: f64) -> (Mechanism, f64) {
    let x0 = r + (l * l - e * e).sqrt();
    let mut m = Mechanism::new();
    let crank = m.add_link(Link::new("crank"));
    let rod = m.add_link(Link::new("rod"));
    let slider = m.add_link(Link::new("slider"));
    m.add_joint(JointSpec::revolute("crankshaft", None, crank, Vec3::ZERO, Vec3::Z));
    m.add_joint(JointSpec::revolute("crankpin", Some(crank), rod, v3(r, 0.0, 0.0), Vec3::Z));
    m.add_joint(JointSpec::revolute("wristpin", Some(rod), slider, v3(x0, e, 0.0), Vec3::Z));
    m.add_joint(JointSpec::prismatic("guide", None, slider, v3(x0, e, 0.0), Vec3::X));
    (m, x0)
}

#[test]
fn slider_crank_closed_form_dead_centres_and_torque() {
    let (r, l, e) = (20.0, 60.0, 5.0);
    let (m, x0) = slider_crank(r, l, e);
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings::default());
    assert!(sw.full_turn && sw.closes, "{:?}", sw.lines());
    let x = |t: f64| r * t.cos() + (l * l - (r * t.sin() - e).powi(2)).sqrt();
    for s in &sw.samples {
        let t = s.values[0].unwrap();
        assert!((x0 + s.values[3].unwrap() - x(t)).abs() < 1e-7, "θ {}", t.to_degrees());
    }
    // Dead centres: crank and rod in line.
    let tdc = (e / (l + r)).asin();
    let bdc = PI + (e / (l - r)).asin();
    let ex: Vec<&Extreme> = sw.extremes.iter().filter(|e| e.joint == 3).collect();
    assert_eq!(ex.len(), 2, "{ex:?}");
    let top = ex.iter().find(|e| e.max).unwrap();
    let bottom = ex.iter().find(|e| !e.max).unwrap();
    assert!(ang_diff(top.drive_at, tdc) < deg(0.05), "{} vs {}", top.drive_at.to_degrees(), tdc.to_degrees());
    assert!(ang_diff(bottom.drive_at, bdc) < deg(0.05), "{} vs {}", bottom.drive_at.to_degrees(), bdc.to_degrees());
    assert!((x0 + top.value - (l + r) * tdc.cos()).abs() < 1e-3);
    assert!((x0 + bottom.value - (l - r) * (bdc - PI).cos()).abs() < 1e-3);
    // Stroke.
    let (lo, hi) = sw.ranges[3].unwrap();
    assert!(((hi - lo) - ((l + r) * tdc.cos() - (l - r) * (bdc - PI).cos())).abs() < 1e-3);

    // Torque to hold 100 N pushing the slider back (−x), at several crank angles.
    let loads = [Load::Force { link: 2, point: v3(x0, e, 0.0), force: v3(-100.0, 0.0, 0.0) }];
    for k in [30usize, 60, 100, 150, 250, 300] {
        let s = &sw.samples[k];
        let t = s.values[0].unwrap();
        let h = 1e-6;
        let dxdt = (x(t + h) - x(t - h)) / (2.0 * h);
        let want = 100.0 * dxdt;
        let st = m.statics(s, 0, &loads);
        assert!((st.drive_effort - want).abs() < 1e-4 * want.abs().max(1.0), "θ {k}: torque {} want {want}", st.drive_effort);
        let vw = m.effort_by_virtual_work(s, &loads);
        assert!((vw - want).abs() < 1e-4 * want.abs().max(1.0), "virtual work {vw} want {want}");
        assert!(st.unbalanced < 1e-6, "{}", st.unbalanced);
        // The rod is a two-force member: the crank pin carries 100 / cos β along the rod.
        let beta = ((r * t.sin() - e) / l).asin();
        let pin = st.reactions.iter().find(|x| x.joint == 1).unwrap();
        assert!((pin.force.length() - 100.0 / beta.cos()).abs() < 1e-3, "pin {} want {}", pin.force.length(), 100.0 / beta.cos());
        assert!(pin.moment < 1e-3, "pin moment {}", pin.moment);
    }
}

#[test]
fn joint_friction_adds_its_loss() {
    let (r, l, e) = (20.0, 60.0, 0.0);
    let (mut m, x0) = slider_crank(r, l, e);
    for j in 0..3 {
        m.joints[j] = m.joints[j].clone().with_friction(0.2, 2.5);
    }
    m.joints[3] = m.joints[3].clone().with_friction(0.3, 1.0);
    let sw = m.sweep(0, 0.0, deg(90.0), &SweepSettings { steps: 90, ..Default::default() });
    let s = &sw.samples[60];
    let loads = [Load::Force { link: 2, point: v3(x0, e, 0.0), force: v3(-100.0, 0.0, 0.0) }];
    let st = m.statics(s, 0, &loads);
    let mut want = 0.0;
    for rc in &st.reactions {
        let (mu, rad) = m.joints[rc.joint].friction.unwrap();
        let arm = if rc.joint == 3 { 1.0 } else { rad };
        want += mu * arm * rc.force.length() * s.rates[rc.joint].unwrap().abs();
    }
    assert!(st.friction_effort > 0.0 && (st.friction_effort - want).abs() < 1e-9 * want, "{} vs {want}", st.friction_effort);
}

#[test]
fn gear_pair_belt_and_rack_ratios_and_torques() {
    // Gear pair 20:40 teeth: the driven gear turns −0.5 per turn of the driver.
    let mut m = Mechanism::new();
    let g1 = m.add_link(Link::new("pinion"));
    let g2 = m.add_link(Link::new("gear"));
    m.add_joint(JointSpec::revolute("a1", None, g1, Vec3::ZERO, Vec3::Z));
    m.add_joint(JointSpec::revolute("a2", None, g2, v3(30.0, 0.0, 0.0), Vec3::Z));
    m.add_joint(JointSpec::gear("mesh", 0, 1, -0.5));
    assert_eq!(m.mobility().0, 1);
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 36, ..Default::default() });
    // One turn of the pinion is half a turn of the gear: not back to the start yet.
    assert!(sw.full_turn && !sw.closes);
    assert!(sw.lines().iter().any(|l| l.contains("does not come back")), "{:?}", sw.lines());
    let last = sw.samples.last().unwrap();
    assert!((last.values[1].unwrap() + PI).abs() < 1e-7, "{:?}", last.values);
    assert!((last.rates[1].unwrap() + 0.5).abs() < 1e-6);
    // 10 N·mm resisting on the gear needs 5 N·mm at the pinion.
    let loads = [Load::Torque { link: g2, torque: v3(0.0, 0.0, 10.0) }];
    let st = m.statics(&sw.samples[5], 0, &loads);
    assert!((st.drive_effort - 5.0).abs() < 1e-6, "{}", st.drive_effort);
    let mesh = st.reactions.iter().find(|r| r.joint == 2).unwrap();
    assert!((mesh.moment - 10.0).abs() < 1e-6, "mesh passes {} N·mm", mesh.moment);

    // What the teeth push them with lands on both pins: 10 N mm at the gear's pitch radius, and as much more as they lean.
    let of = |through: ploceus_sim::kinematics::Through, ratio: f64, at: f64, torque: f64| {
        let mut m = Mechanism::new();
        let (a, b) = (m.add_link(Link::new("a")), m.add_link(Link::new("b")));
        m.add_joint(JointSpec::revolute("a1", None, a, Vec3::ZERO, Vec3::Z));
        m.add_joint(JointSpec::revolute("a2", None, b, v3(at, 0.0, 0.0), Vec3::Z));
        m.add_joint(JointSpec::coupled("mesh", 0, 1, ratio, 0.0).with_through(through));
        let sw = m.sweep(0, 0.0, deg(90.0), &SweepSettings { steps: 9, ..Default::default() });
        let st = m.statics(&sw.samples[3], 0, &[Load::Torque { link: b, torque: v3(0.0, 0.0, torque) }]);
        [0, 1].map(|j| st.reactions.iter().find(|r| r.joint == j).unwrap().force)
    };
    use ploceus_sim::kinematics::Through;
    // A wheel of 40 at 60 from its pinion of 20, pushed round by 3 N m: 75 N sideways, and off its pinion. Its pin holds it against both.
    let [pin, wheel] = of(Through::Teeth, -0.5, 60.0, 3000.0);
    assert!((wheel - v3(-0.364 * 75.0, -75.0, 0.0)).length() < 1e-6 || (wheel - v3(-0.364 * 75.0, 75.0, 0.0)).length() < 1e-6, "{wheel:?}");
    assert!((pin + wheel).length() < 1e-6);
    // Its teeth stop it from turning on with that: what they push at 40 mm this side of its middle turns it back.
    assert!((v3(-40.0, 0.0, 0.0).cross(wheel * -1.0).z + 3000.0).abs() < 1e-6, "{wheel:?}");
    // A ring of 60 round a pinion of 20, 40 from it: 50 N, and the ring is pushed away past the pinion.
    let [_, ring] = of(Through::Teeth, 1.0 / 3.0, 40.0, 3000.0);
    assert!((ring.length() - 50.0 * 1.0f64.hypot(0.364)).abs() < 1e-6 && ring.x > 0.0, "{ring:?}");
    assert!((v3(-60.0, 0.0, 0.0).cross(ring * -1.0).z + 3000.0).abs() < 1e-6, "{ring:?}");
    // And a belt pulls the two together.
    let [_, large] = of(Through::Belt { r: 40.0 }, 0.5, 120.0, 3000.0);
    assert!((large - v3(112.5, 0.0, 0.0)).length() < 1e-6, "{large:?}");

    // Belt 1:3 (same direction).
    let mut m = Mechanism::new();
    let p1 = m.add_link(Link::new("small"));
    let p2 = m.add_link(Link::new("large"));
    m.add_joint(JointSpec::revolute("a1", None, p1, Vec3::ZERO, Vec3::Z));
    m.add_joint(JointSpec::revolute("a2", None, p2, v3(80.0, 0.0, 0.0), Vec3::Z));
    m.add_joint(JointSpec::belt("belt", 0, 1, 1.0 / 3.0));
    let sw = m.sweep(0, 0.0, deg(90.0), &SweepSettings { steps: 9, ..Default::default() });
    assert!((sw.samples.last().unwrap().values[1].unwrap() - deg(30.0)).abs() < 1e-7);
    let st = m.statics(&sw.samples[3], 0, &[Load::Torque { link: p2, torque: v3(0.0, 0.0, -30.0) }]);
    assert!((st.drive_effort - 10.0).abs() < 1e-6, "{}", st.drive_effort);

    // Rack and pinion, pitch radius 10 mm: 50 N on the rack needs 500 N·mm.
    let mut m = Mechanism::new();
    let pin = m.add_link(Link::new("pinion"));
    let rack = m.add_link(Link::new("rack"));
    m.add_joint(JointSpec::revolute("axle", None, pin, Vec3::ZERO, Vec3::Z));
    m.add_joint(JointSpec::prismatic("ways", None, rack, v3(0.0, -10.0, 0.0), Vec3::X));
    m.add_joint(JointSpec::coupled("teeth", 0, 1, -10.0, 0.0));
    let sw = m.sweep(0, 0.0, deg(180.0), &SweepSettings { steps: 18, ..Default::default() });
    assert!((sw.samples.last().unwrap().values[1].unwrap() + 10.0 * PI).abs() < 1e-6);
    let st = m.statics(&sw.samples[4], 0, &[Load::Force { link: rack, point: v3(0.0, -10.0, 0.0), force: v3(50.0, 0.0, 0.0) }]);
    assert!((st.drive_effort - 500.0).abs() < 1e-4, "{}", st.drive_effort);
}

#[test]
fn lead_screw_advances_and_needs_torque() {
    // A screw turned in the frame drives a nut that slides without turning: lead 2 mm.
    let mut m = Mechanism::new();
    let screw = m.add_link(Link::new("screw"));
    let nut = m.add_link(Link::new("nut"));
    m.add_joint(JointSpec::revolute("bearing", None, screw, Vec3::ZERO, Vec3::Z));
    m.add_joint(JointSpec::screw("thread", Some(screw), nut, v3(0.0, 0.0, 20.0), Vec3::Z, 2.0));
    m.add_joint(JointSpec::prismatic("rail", None, nut, v3(0.0, 0.0, 20.0), Vec3::Z));
    let sw = m.sweep(0, 0.0, 3.0 * TAU, &SweepSettings { steps: 90, ..Default::default() });
    assert!(sw.lock.is_none(), "{:?}", sw.lines());
    let last = sw.samples.last().unwrap();
    // The nut turns −3 turns relative to the screw, so it advances −3 leads (right-hand thread).
    assert!((last.values[1].unwrap() + 3.0 * TAU).abs() < 1e-6, "{:?}", last.values);
    assert!((last.values[2].unwrap() + 6.0).abs() < 1e-6, "{:?}", last.values);
    let st = m.statics(&sw.samples[10], 0, &[Load::Force { link: nut, point: v3(0.0, 0.0, 20.0), force: v3(0.0, 0.0, -100.0) }]);
    // The load pushes the nut the way it goes (−z): holding it takes −F·lead/2π.
    let want = -100.0 * 2.0 / TAU;
    assert!((st.drive_effort - want).abs() < 1e-4, "{} want {want}", st.drive_effort);
}

fn eccentric(r: f64, e: f64) -> Vec<ploceus_geom::Vec2> {
    (0..720).map(|k| {
        let a = TAU * k as f64 / 720.0;
        v2(e + r * a.cos(), r * a.sin())
    }).collect()
}

#[test]
fn cam_lift_profiles() {
    let (r, e) = (20.0, 5.0);
    let flat = CamProfile::Outline { points: eccentric(r, e), follower: Follower::Flat, direction: 0.0 };
    let roller = CamProfile::Outline { points: eccentric(r, e), follower: Follower::Roller(5.0), direction: 0.0 };
    let knife = CamProfile::Outline { points: eccentric(r, e), follower: Follower::Knife, direction: 0.0 };
    for k in 0..36 {
        let t = TAU * k as f64 / 36.0;
        assert!((flat.lift(t) - (r + e * t.cos())).abs() < 1e-3, "flat at {k}");
        let want = e * t.cos() + ((r + 5.0).powi(2) - (e * t.sin()).powi(2)).sqrt();
        assert!((roller.lift(t) - want).abs() < 1e-3, "roller at {k}: {} vs {want}", roller.lift(t));
        let want = e * t.cos() + (r * r - (e * t.sin()).powi(2)).sqrt();
        assert!((knife.lift(t) - want).abs() < 1e-3, "knife at {k}");
    }
    let table = CamProfile::Table(vec![(0.0, 0.0), (PI, 10.0)]);
    assert!((table.lift(PI / 2.0) - 5.0).abs() < 1e-12);
    assert!((table.lift(1.5 * PI) - 5.0).abs() < 1e-12);
}

#[test]
fn cam_and_follower_mechanism() {
    let (r, e) = (20.0, 5.0);
    let mut m = Mechanism::new();
    let cam = m.add_link(Link::new("cam"));
    let fol = m.add_link(Link::new("follower"));
    m.add_joint(JointSpec::revolute("camshaft", None, cam, Vec3::ZERO, Vec3::Z));
    m.add_joint(JointSpec::prismatic("guide", None, fol, v3(r + e, 0.0, 0.0), Vec3::X));
    m.add_joint(JointSpec::cam("cam", 0, 1, CamProfile::Outline { points: eccentric(r, e), follower: Follower::Flat, direction: 0.0 }));
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 72, ..Default::default() });
    assert!(sw.full_turn && sw.closes, "{:?}", sw.lines());
    let (lo, hi) = sw.ranges[1].unwrap();
    assert!((lo + 2.0 * e).abs() < 1e-3 && hi.abs() < 1e-3, "{lo} {hi}");
    let low = sw.extremes.iter().find(|x| x.joint == 1 && !x.max).unwrap();
    assert!((low.drive_at - PI).abs() < deg(0.5), "{}", low.drive_at.to_degrees());
    // Holding a 20 N follower load at 90°: torque = F · dlift/dθ = 20 · e.
    let st = m.statics(&sw.samples[18], 0, &[Load::Force { link: fol, point: v3(r + e, 0.0, 0.0), force: v3(-20.0, 0.0, 0.0) }]);
    assert!((st.drive_effort.abs() - 20.0 * e).abs() < 0.05, "{}", st.drive_effort);
}

#[test]
fn weight_of_an_arm_needs_holding_torque() {
    let mut m = Mechanism::new();
    let arm = m.add_link(Link::with_mesh("arm", TriMesh::cuboid(v3(100.0, 4.0, 4.0), v3(50.0, 0.0, 0.0)), 1.24));
    m.add_joint(JointSpec::revolute("shoulder", None, arm, Vec3::ZERO, Vec3::Y));
    let sw = m.sweep(0, 0.0, deg(-60.0), &SweepSettings { steps: 6, ..Default::default() });
    let w = 1600.0 * 1.24e-6 * 9.80665; // N
    let g = v3(0.0, 0.0, -9806.65);
    let st = m.statics(&sw.samples[0], 0, &[Load::Weight { g }]);
    assert!((st.drive_effort.abs() - 50.0 * w).abs() < 1e-6, "{} want {}", st.drive_effort, 50.0 * w);
    // Lifted 60°: the lever is halved.
    let st = m.statics(sw.samples.last().unwrap(), 0, &[Load::Weight { g }]);
    assert!((st.drive_effort.abs() - 25.0 * w).abs() < 1e-6, "{}", st.drive_effort);
    // The shoulder carries the weight.
    assert!((st.reactions[0].force.length() - w).abs() < 1e-6);
}

#[test]
fn five_bar_warns_of_a_loose_motion() {
    let mut m = Mechanism::new();
    let l: Vec<usize> = (0..4).map(|k| m.add_link(Link::new(&format!("l{k}")))).collect();
    let p = [v3(0.0, 0.0, 0.0), v3(0.0, 30.0, 0.0), v3(40.0, 50.0, 0.0), v3(80.0, 30.0, 0.0), v3(80.0, 0.0, 0.0)];
    m.add_joint(JointSpec::revolute("a", None, l[0], p[0], Vec3::Z));
    m.add_joint(JointSpec::revolute("b", Some(l[0]), l[1], p[1], Vec3::Z));
    m.add_joint(JointSpec::revolute("c", Some(l[1]), l[2], p[2], Vec3::Z));
    m.add_joint(JointSpec::revolute("d", Some(l[2]), l[3], p[3], Vec3::Z));
    m.add_joint(JointSpec::revolute("e", None, l[3], p[4], Vec3::Z));
    assert_eq!(m.mobility().0, 2);
    let sw = m.sweep(0, 0.0, deg(10.0), &SweepSettings { steps: 10, ..Default::default() });
    assert!(sw.lines().iter().any(|l| l.contains("2 free motions") && l.contains("leaves 1 loose")), "{:?}", sw.lines());
}

fn arm_with_frame(frame: TriMesh) -> Mechanism {
    let mut m = Mechanism::new();
    let arm = m.add_link(Link::with_mesh("arm", TriMesh::cuboid(v3(30.0, 4.0, 4.0), v3(15.0, 0.0, 0.0)), 1.24));
    m.add_joint(JointSpec::revolute("hub", None, arm, Vec3::ZERO, Vec3::Z));
    m.ground_mesh = Some(frame);
    m.ground_name = "frame".into();
    m
}

#[test]
fn collisions_and_closest_approach_over_the_cycle() {
    // A block in the arm's way.
    let m = arm_with_frame(TriMesh::cuboid(v3(10.0, 10.0, 10.0), v3(15.0, 20.0, 0.0)));
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 360, ..Default::default() });
    let c = sw.collisions.first().expect("arm hits the block");
    assert_eq!((c.a.as_str(), c.b.as_str()), ("frame", "arm"));
    let (first, last) = (c.first.to_degrees(), c.last.to_degrees());
    assert!(first > 25.0 && first < 38.0 && last > 62.0 && last < 80.0, "{first}..{last}");
    assert!(c.depth > 3.0, "{c:?}");
    assert!(sw.lines().iter().any(|l| l.starts_with("collision: `frame` hits `arm` from `hub` = ")), "{:?}", sw.lines());
    // A block just past the arm's reach, behind it: missed by 1.5 mm.
    let m = arm_with_frame(TriMesh::cuboid(v3(3.5, 10.0, 10.0), v3(-33.25, 0.0, 0.0)));
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 360, ..Default::default() });
    assert!(sw.collisions.is_empty(), "{:?}", sw.collisions);
    let near = sw.clearances.first().expect("passes the far block");
    // The arm's outer corners reach √(30² + 2²) from the hub.
    let want = 31.5 - (30f64 * 30.0 + 4.0).sqrt();
    assert!((near.gap - want).abs() < 0.01 && ang_diff(near.drive_at, PI) < deg(5.0), "{near:?}");
    assert!(sw.lines().iter().any(|l| l.starts_with("closest approach: `frame` passes `arm` at 1.43 mm")), "{:?}", sw.lines());
    // The hub itself (the arm turning in the frame's bearing) is the joint's fit, not a collision.
    let hub = TriMesh::cylinder(4.0, 10.0, v3(0.0, 0.0, -5.0), 32);
    let m = arm_with_frame(hub);
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 36, ..Default::default() });
    assert!(sw.collisions.is_empty(), "{:?}", sw.collisions);
}

#[test]
fn rubbing_distance_over_a_turn() {
    let r = 10.0;
    let mut m = Mechanism::new();
    let wheel = m.add_link(Link::with_mesh("wheel", TriMesh::cylinder(r, 10.0, v3(0.0, 0.0, -5.0), 256), 1.24));
    m.add_joint(JointSpec::revolute("axle", None, wheel, Vec3::ZERO, Vec3::Z));
    // A block whose edge rests on the rim.
    m.ground_mesh = Some(TriMesh::cuboid(v3(10.0, 10.0, 10.0), v3(r + 5.0, 5.0, 0.0)));
    m.ground_name = "brake".into();
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings::default());
    assert!(sw.collisions.is_empty(), "{:?}", sw.collisions);
    let rub = sw.rubbing.iter().find(|x| x.a == "brake").expect("the brake rubs");
    assert!((rub.sliding - TAU * r).abs() / (TAU * r) < 0.02, "slid {} want {}", rub.sliding, TAU * r);
    assert!((rub.at.x - r).abs() < 1e-9 && rub.at.y.abs() < 1e-9, "{:?}", rub.at);
    assert!(sw.lines().iter().any(|l| l.starts_with("rubbing: `brake` slides 62.8 mm against `wheel`")), "{:?}", sw.lines());
}

#[test]
fn effort_over_the_cycle_peaks_where_the_closed_form_does() {
    let (r, l, e) = (20.0, 60.0, 0.0);
    let (m, x0) = slider_crank(r, l, e);
    let sw = m.sweep(0, 0.0, TAU, &SweepSettings::default());
    let loads = [Load::Force { link: 2, point: v3(x0, e, 0.0), force: v3(-100.0, 0.0, 0.0) }];
    let x = |t: f64| r * t.cos() + (l * l - (r * t.sin()).powi(2)).sqrt();
    let peak = (0..3600).map(|k| {
        let t = TAU * k as f64 / 3600.0;
        (100.0 * (x(t + 1e-6) - x(t - 1e-6)) / 2e-6).abs()
    }).fold(0.0, f64::max);
    let curve = m.effort_curve(&sw, &loads);
    let got = curve.iter().map(|c| c.1.abs()).fold(0.0, f64::max);
    assert!((got - peak).abs() / peak < 1e-3, "{got} vs {peak}");
    let lines = m.effort_lines(&sw, &loads);
    assert!(lines[0].starts_with("`crankshaft` needs up to ") && lines[0].contains("N·mm to hold the load"), "{lines:?}");
}

/// Small deterministic generator (xorshift).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn fuzz_four_bars_against_closed_form() {
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let mut checked = 0;
    let mut full = 0;
    let mut locked = 0;
    for _ in 0..60 {
        let fb = FourBar { ground: 40.0 + 80.0 * rng.next(), crank: 10.0 + 60.0 * rng.next(), coupler: 20.0 + 80.0 * rng.next(), rocker: 20.0 + 80.0 * rng.next() };
        let t0 = TAU * rng.next();
        if fb.rocker_angle(t0, true).is_none() || fb.classify() == Grashof::ChangePoint {
            continue;
        }
        // Keep away from assembling right at a dead point.
        if fb.transmission_angle(t0).is_some_and(|m| m.min(PI - m) < deg(5.0)) {
            continue;
        }
        let (m, r0) = four_bar(&fb, t0);
        let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 180, ..Default::default() });
        for s in &sw.samples {
            let t = t0 + s.values[0].unwrap();
            let Some(want) = fb.rocker_angle(t, true) else {
                // Only right at a dead point may the closed form round the other way.
                assert!(fb.crank_limits().iter().any(|&a| ang_diff(t, a) < 1e-6 || ang_diff(t, -a) < 1e-6), "{fb:?} at {}", t.to_degrees());
                continue;
            };
            assert!(ang_diff(r0 + s.values[3].unwrap(), want) < 1e-6, "{fb:?} crank {}", t.to_degrees());
        }
        let crank_turns = matches!(fb.classify(), Grashof::CrankRocker | Grashof::DoubleCrank);
        assert_eq!(sw.full_turn, crank_turns, "{fb:?} {:?}", sw.lines());
        if crank_turns {
            assert!(sw.closes);
            full += 1;
        } else {
            let lock = sw.lock.as_ref().unwrap();
            let t = t0 + lock.at;
            let lim = fb.crank_limits();
            assert!(lim.iter().any(|&a| ang_diff(t, a) < deg(0.01) || ang_diff(t, -a) < deg(0.01)), "{fb:?} locks at {} not {:?}", t.to_degrees(), lim);
            locked += 1;
        }
        checked += 1;
    }
    assert!(checked >= 30 && full >= 5 && locked >= 5, "{checked} {full} {locked}");
}

/// A range that begins far from where the parts are drawn is swept all the same, on the side the linkage is folded.
#[test]
fn a_sweep_begins_anywhere() {
    let fb = FourBar { ground: 100.0, crank: 30.0, coupler: 90.0, rocker: 70.0 };
    let (m, _) = four_bar(&fb, 1.0);
    let near = m.sweep(0, 0.0, TAU, &SweepSettings { steps: 72, ..SweepSettings::default() });
    for from in [-TAU, -2.0 * TAU, 2.0 * TAU] {
        let sw = m.sweep(0, from, from + TAU, &SweepSettings { steps: 72, ..SweepSettings::default() });
        assert_eq!(sw.samples.len(), near.samples.len(), "{:?}", sw.warnings);
        for (a, b) in near.samples.iter().zip(&sw.samples) {
            let p = v3(40.0, 0.0, 0.0);
            let far = a.poses.iter().zip(&b.poses).map(|(x, y)| (x.to_world(p) - y.to_world(p)).length()).fold(0.0, f64::max);
            assert!(far < 1e-6, "{far} mm at {}", b.drive);
        }
    }
}

/// A parallelogram stays one past where all of it is in line, whatever steps land there.
#[test]
fn a_parallelogram_goes_on_through_the_line() {
    let fb = FourBar { ground: 90.0, crank: 30.0, coupler: 90.0, rocker: 30.0 };
    for (built, steps) in [(90.0, 72), (90.0, 90), (90.0, 360), (90.0, 7), (45.0, 8), (30.0, 12), (10.0, 180)] {
        let (m, _) = four_bar(&fb, f64::to_radians(built));
        let sw = m.sweep(0, 0.0, TAU, &SweepSettings { steps, ..SweepSettings::default() });
        assert!(sw.lock.is_none() && sw.closes, "built at {built}, {steps} steps: {:?}", sw.warnings);
        for x in &sw.samples {
            // The rocker turns as the crank does, and the coupler not at all.
            let turn = |i: usize| x.poses[i].rot.rotate(Vec3::X);
            let off = (turn(0) - turn(2)).length() + (turn(1) - Vec3::X).length();
            assert!(off < 1e-3, "built at {built}, {steps} steps: off by {off} at {}", x.drive.to_degrees());
            assert!((x.twists[2].1 - x.twists[0].1).length() < 0.02 && x.twists[1].1.length() < 0.02, "{:?} at {}", x.twists, x.drive.to_degrees());
        }
    }
}
