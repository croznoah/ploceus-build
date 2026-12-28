//! A mechanism one joint drives, run with momentum, against closed forms.

use ploceus_geom::{Vec3, v3};
use ploceus_sim::dynamics::{Motor, TriMesh};
use ploceus_sim::kinematics::momentum::{Drive, How, Track};
use ploceus_sim::kinematics::{JointSpec, Link, Load, Mechanism, SweepSettings};
use std::f64::consts::{PI, TAU};

const G: f64 = 9806.65;

fn settings() -> SweepSettings {
    SweepSettings { steps: 360, mesh_every: 100_000, ..SweepSettings::default() }
}

/// A wheel on x = 0 and what else is asked, driven by it.
fn wheel(m: &mut Mechanism, x: f64, r: f64) -> usize {
    let mesh = TriMesh::cylinder(r, 5.0, v3(x, 0.0, 0.0), 128);
    let k = m.add_link(Link::with_mesh("wheel", mesh, 7.85));
    m.add_joint(JointSpec::revolute("wheel", None, k, v3(x, 0.0, 0.0), Vec3::Z))
}

#[test]
fn a_motor_brings_a_geared_wheel_up_to_speed() {
    // The second, twice as large, turns half as fast the other way: a quarter of its inertia is felt. On the motor's
    // line the speed nears the free one as 1 - exp(-t / T), T = J w0 / stall.
    let mut m = Mechanism::new();
    let (a, b) = (wheel(&mut m, 0.0, 15.0), wheel(&mut m, 45.0, 30.0));
    m.add_joint(JointSpec::gear("pair", a, b, -0.5));
    let turns = 3.0 * TAU;
    let sw = m.sweep(a, 0.0, turns, &settings());
    let j = |k: usize| m.links[k].inertia.mul_vec(Vec3::Z).z;
    let own = |r: f64| 7.85e-6 * PI * r.powi(4) / 2.0 * 5.0;
    assert!((j(0) / own(15.0) - 1.0).abs() < 0.01 && (j(1) / own(30.0) - 1.0).abs() < 0.01);
    let felt = j(0) + j(1) / 4.0;
    let (stall, free) = (2.0, 40.0);
    let track = Track::new(&m, &sw, &[]).unwrap();
    let r = track.run(0.0, &Drive { motor: Some(Motor { stall, free_speed: free }), to: Some(turns), ..Default::default() });
    let long = felt * free / (stall * 1e3);
    // Where it is at t: w0 (t - T (1 - exp(-t / T))).
    let at = free * (r.time - long * (1.0 - (-r.time / long).exp()));
    assert_eq!(r.how, How::There);
    assert!((at / turns - 1.0).abs() < 1e-5, "{at} of {turns} at {} s, T {long}", r.time);
    // A motor on next to nothing (stiff): as fast as it runs free.
    let r = track.run(0.0, &Drive { motor: Some(Motor { stall: 2e6, free_speed: free }), to: Some(turns), ..Default::default() });
    assert!((r.time * free / turns - 1.0).abs() < 1e-4, "{}", r.time);
}

/// A bar on a hinge at its end, along x where it is built, turning in the x-z plane.
fn pendulum() -> (Mechanism, usize) {
    let mut m = Mechanism::new();
    let k = m.add_link(Link::with_mesh("bar", TriMesh::cuboid(v3(100.0, 6.0, 6.0), v3(50.0, 0.0, 0.0)), 7.85));
    // (Its value grows as it goes up.)
    let j = m.add_joint(JointSpec::revolute("hinge", None, k, Vec3::ZERO, -Vec3::Y));
    (m, j)
}

#[test]
fn a_bar_let_go_swings_as_far_up_and_as_fast_as_energy_says() {
    let (m, j) = pendulum();
    let weight = [Load::Weight { g: v3(0.0, 0.0, -G) }];
    let track = Track::new(&m, &m.sweep(j, -3.4, 0.5, &settings()), &weight).unwrap();
    let r = track.run(0.0, &Drive::default());
    let How::Swings(a, b) = r.how else { panic!("{r:?}") };
    assert!((a + PI).abs() < 1e-4, "{r:?}");
    assert!(b.abs() < 1e-4, "{r:?}");
    let about = m.links[0].inertia.mul_vec(Vec3::Y).y + m.links[0].mass * 2500.0;
    let top = (2.0 * m.links[0].mass * G * 50.0 / about).sqrt();
    assert!((r.top / top - 1.0).abs() < 1e-4, "{} of {top}", r.top);
    // There and back: the period of a pendulum let go level, 1.18034 times that of small swings.
    let small = TAU * (about / (m.links[0].mass * G * 50.0)).sqrt();
    assert!((r.time / (1.180_340_6 * small) - 1.0).abs() < 1e-3, "{} of {small}", r.time);
}

#[test]
fn friction_holds_it_or_stops_it_and_a_weak_motor_stalls() {
    let (m, j) = pendulum();
    let weight = [Load::Weight { g: v3(0.0, 0.0, -G) }];
    let track = Track::new(&m, &m.sweep(j, -3.0, 1.5, &settings()), &weight).unwrap();
    let flat = m.links[0].mass * G * 50.0 / 1000.0;
    assert!((track.push(0.0) + flat).abs() < 1e-3 * flat, "{} of {flat}", track.push(0.0));
    assert_eq!(track.run(0.0, &Drive { friction: 1.01 * flat, ..Default::default() }).how, How::Rest);
    // Down from level with half of that rubbing: it stops where the friction has taken what the fall gave, sin q = q / 2.
    let r = track.run(0.0, &Drive { friction: 0.5 * flat, ..Default::default() });
    assert!(r.how == How::Rest && (r.end.sin() - 0.5 * r.end).abs() < 1e-3, "{r:?}");
    // A motor too weak to hold it level gets it up no further.
    let motor = |stall: f64| Drive { motor: Some(Motor { stall, free_speed: 3.0 }), to: Some(1.0), ..Default::default() };
    assert_eq!(track.run(-1.5, &motor(0.8 * flat)).how, How::Rest);
    assert_eq!(track.run(-1.5, &motor(1.2 * flat)).how, How::There);
    // Up against the end of its range.
    assert_eq!(track.run(1.5, &motor(2.0 * flat)).how, How::Stop);
}
