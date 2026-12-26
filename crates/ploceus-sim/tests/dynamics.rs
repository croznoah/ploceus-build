//! Dynamic rigid bodies against closed forms: bounce heights, pendulum period, sliding on an
//! incline with friction, rolling, spring oscillation, free tumbling, motors, tipping off a
//! table, wear, sleeping and the budget.

use ploceus_geom::{Vec3, v3};
use ploceus_sim::dynamics::*;
use std::f64::consts::PI;
use std::time::Duration;

fn settings(duration: f64) -> Settings {
    Settings { duration, budget: Duration::from_secs(30), trace_every: 1, ..Settings::default() }
}

fn rot_y(theta: f64) -> impl Fn(Vec3) -> Vec3 {
    move |p: Vec3| {
        let (s, c) = theta.sin_cos();
        v3(c * p.x + s * p.z, p.y, -s * p.x + c * p.z)
    }
}

/// Peak heights of a body's centre between bounces.
fn peaks(trace: &[(f64, Vec<Pose>)], body: usize) -> Vec<f64> {
    let z: Vec<f64> = trace.iter().map(|(_, p)| p[body].pos.z).collect();
    let mut out = Vec::new();
    for i in 1..z.len() - 1 {
        if z[i] > z[i - 1] && z[i] >= z[i + 1] {
            out.push(z[i]);
        }
    }
    out
}

#[test]
fn ball_drop_bounce_heights_follow_restitution_squared() {
    for e in [0.5, 0.8] {
        let mut w = World::new().with_floor(0.0);
        w.floor_restitution = 0.0;
        w.floor_friction = 0.0;
        let r = 10.0;
        let h0 = 100.0;
        w.add(BodySpec::new("ball", TriMesh::icosphere(r, v3(0.0, 0.0, r + h0), 3)).restitution(e).friction(0.0));
        let rep = simulate(&w, &settings(2.0));
        assert!(!rep.body("ball").unwrap().tipped, "a ball never tips over");
        let pk = peaks(&rep.trace, 0);
        assert!(pk.len() >= 2, "no bounces: {pk:?}");
        // Mesh sphere: its lowest point is a bit above r below the centre; measure heights of
        // the centre above its resting height.
        let rest = r * 0.99;
        let h1 = pk[0] - rest;
        let h2 = pk[1] - rest;
        let want1 = e * e * h0;
        assert!((h1 - want1).abs() / want1 < 0.05, "e={e}: first bounce {h1}, want {want1}");
        let want2 = e * e * want1;
        assert!((h2 - want2).abs() / want2 < 0.10, "e={e}: second bounce {h2}, want {want2}");
        assert!(rep.impacts.iter().any(|i| i.other == "the floor" && (i.speed - (2.0 * G * h0).sqrt()).abs() < 0.03 * (2.0 * G * h0).sqrt()), "{:?}", rep.impacts);
    }
}

#[test]
fn compound_pendulum_period() {
    // A 4 x 4 x 100 mm bar hanging from a hinge at its top end, let go 5° from vertical.
    let (l, a) = (100.0, 4.0);
    let tilt = 5f64.to_radians();
    let rot = |p: Vec3| {
        let (s, c) = tilt.sin_cos();
        v3(p.x, c * p.y - s * p.z, s * p.y + c * p.z)
    };
    let bar = TriMesh::cuboid(v3(a, a, l), v3(0.0, 0.0, -l / 2.0)).map(rot);
    let mut w = World::new();
    let b = w.add(BodySpec::new("arm", bar));
    w.joints.push(JointSpec::new("pivot", b, None, Vec3::ZERO, JointKind::Hinge { axis: Vec3::X }));
    let mut s = settings(2.0);
    s.sleep = false;
    let rep = simulate(&w, &s);
    // Period from the times the centre crosses y = 0 going the same way.
    let ys: Vec<(f64, f64)> = rep.trace.iter().map(|(t, p)| (*t, p[0].pos.y)).collect();
    let mut ups = Vec::new();
    for k in 1..ys.len() {
        let (t0, y0) = ys[k - 1];
        let (t1, y1) = ys[k];
        if y0 < 0.0 && y1 >= 0.0 {
            ups.push(t0 + (t1 - t0) * (-y0) / (y1 - y0));
        }
    }
    assert!(ups.len() >= 3, "{ups:?}");
    let period = (ups[ups.len() - 1] - ups[0]) / (ups.len() - 1) as f64;
    let d = l / 2.0;
    let ip = (l * l + a * a) / 12.0 + d * d; // per unit mass
    let want = 2.0 * PI * (ip / (G * d)).sqrt();
    // Small-angle correction for 5°: T ≈ T0 (1 + θ²/16).
    let want = want * (1.0 + tilt * tilt / 16.0);
    assert!((period - want).abs() / want < 0.005, "period {period}, want {want}");
    // Energy is kept: the swing is still about 5° after 2 s.
    let max_y = rep.trace.iter().rev().take(800).map(|(_, p)| p[0].pos.y.abs()).fold(0.0, f64::max);
    assert!((max_y - d * tilt.sin()).abs() < 0.05 * d * tilt.sin(), "amplitude {max_y}");
}

#[test]
fn ball_joint_pendulum_period() {
    // A ball on a light rod: a sphere hanging 80 mm under a ball joint.
    let r = 5.0;
    let l = 80.0;
    let tilt = 4f64.to_radians();
    let c = v3(l * tilt.sin(), 0.0, -l * tilt.cos());
    let mut w = World::new();
    let b = w.add(BodySpec::new("bob", TriMesh::icosphere(r, c, 3)));
    w.joints.push(JointSpec::new("pivot", b, None, Vec3::ZERO, JointKind::Ball));
    let mut s = settings(1.5);
    s.sleep = false;
    let rep = simulate(&w, &s);
    let xs: Vec<(f64, f64)> = rep.trace.iter().map(|(t, p)| (*t, p[0].pos.x)).collect();
    let mut downs = Vec::new();
    for k in 1..xs.len() {
        if xs[k - 1].1 > 0.0 && xs[k].1 <= 0.0 {
            downs.push(xs[k].0);
        }
    }
    let period = (downs[downs.len() - 1] - downs[0]) / (downs.len() - 1) as f64;
    // Sphere about the pivot: I = m (2/5 r² + l²).
    let want = 2.0 * PI * ((0.4 * r * r + l * l) / (G * l)).sqrt() * (1.0 + tilt * tilt / 16.0);
    assert!((period - want).abs() / want < 0.01, "period {period}, want {want}");
}

/// A 400 mm ramp tilted `theta` about y, its top face through the origin; and a block resting
/// on it at the middle.
fn incline(theta: f64, mu: f64) -> World {
    let mut w = World::new();
    let ramp = TriMesh::cuboid(v3(400.0, 80.0, 10.0), v3(0.0, 0.0, -5.0)).map(rot_y(theta));
    w.add(BodySpec::new("ramp", ramp).fixed().friction(mu));
    let block = TriMesh::cuboid(v3(20.0, 20.0, 10.0), v3(0.0, 0.0, 5.0)).map(rot_y(theta));
    w.add(BodySpec::new("block", block).friction(mu).restitution(0.0));
    w
}

#[test]
fn block_slides_down_incline_with_friction() {
    let theta = 30f64.to_radians();
    let mu = 0.2;
    let w = incline(theta, mu);
    let mut s = settings(0.25);
    s.sleep = false;
    let rep = simulate(&w, &s);
    let (t_end, poses) = rep.trace.last().unwrap();
    let start = rep.trace[0].1[1].pos;
    let moved = (poses[1].pos - start).length();
    let a = G * (theta.sin() - mu * theta.cos());
    let want = 0.5 * a * t_end * t_end;
    assert!((moved - want).abs() / want < 0.03, "slid {moved} mm, want {want}");
    // It slides, not tumbles.
    let b = rep.body("block").unwrap();
    assert!(b.turned < 1.0, "turned {}", b.turned);
    // Wear: the block's bottom rubs the ramp by about the distance it slid.
    let rub: f64 = rep.wear.iter().filter(|w| w.body == "block" || w.other == "`block`").map(|w| w.sliding).fold(0.0, f64::max);
    assert!((rub - want).abs() / want < 0.1, "rubbing {rub} mm, slid {want}: {:?}", rep.wear.iter().take(3).collect::<Vec<_>>());
    assert!(rep.lines().iter().any(|l| l.starts_with("rubbing:")), "{:?}", rep.lines());
}

#[test]
fn block_held_by_friction_stays_and_sleeps() {
    let w = incline(10f64.to_radians(), 0.3);
    let rep = simulate(&w, &Settings { duration: 2.0, ..Settings::default() });
    let b = rep.body("block").unwrap();
    assert!(b.moved < 0.1, "moved {}", b.moved);
    assert!(matches!(rep.stop, Stop::Settled(t) if t < 1.0), "{:?}", rep.stop);
    assert!(b.rests_on.contains(&"`ramp`".to_string()), "{:?}", b.rests_on);
}

#[test]
fn cylinder_rolls_down_incline() {
    // Rolling without slipping: a = 2/3 g sinθ for a solid cylinder.
    let theta = 15f64.to_radians();
    let mut w = World::new();
    let ramp = TriMesh::cuboid(v3(600.0, 80.0, 10.0), v3(0.0, 0.0, -5.0)).map(rot_y(theta));
    w.add(BodySpec::new("ramp", ramp).fixed().friction(0.9).restitution(0.0));
    // Axis along y, resting on the ramp.
    let r = 10.0;
    let cyl = TriMesh::cylinder(r, 20.0, v3(0.0, 0.0, -10.0), 128).map(|p| v3(p.x, p.z, -p.y)).map(|p| p + v3(0.0, 0.0, r + 0.05)).map(rot_y(theta));
    w.add(BodySpec::new("roller", cyl).friction(0.9).restitution(0.0));
    let mut s = settings(0.3);
    s.sleep = false;
    let rep = simulate(&w, &s);
    let (t_end, poses) = rep.trace.last().unwrap();
    let moved = (poses[1].pos - rep.trace[0].1[1].pos).length();
    let want = 0.5 * (2.0 / 3.0) * G * theta.sin() * t_end * t_end;
    assert!((moved - want).abs() / want < 0.08, "rolled {moved} mm, want {want}");
    let b = rep.body("roller").unwrap();
    // It turned as it rolled: angle ≈ distance / r.
    assert!((b.spun.to_radians() - moved / r).abs() / (moved / r) < 0.1, "spun {} for {moved}", b.spun);
}

#[test]
fn spring_mass_period() {
    // 20 mm PLA cube on a 0.5 N/mm spring to the world, no gravity.
    let mut w = World::new();
    w.gravity = Vec3::ZERO;
    let b = w.add(BodySpec::new("mass", TriMesh::cuboid(v3(20.0, 20.0, 20.0), v3(10.0, 0.0, 0.0))));
    let k = 0.5;
    w.springs.push(SpringSpec { name: "s".into(), a: b, a_point: v3(10.0, 0.0, 0.0), b: None, b_point: v3(-5.0, 0.0, 0.0), k, damping: 0.0, rest: Some(10.0) });
    let mut s = settings(0.3);
    s.sleep = false;
    let rep = simulate(&w, &s);
    let m = 8000.0 * 1.24e-6; // kg
    let want = 2.0 * PI * (m / (k * 1000.0)).sqrt();
    let xs: Vec<(f64, f64)> = rep.trace.iter().map(|(t, p)| (*t, p[0].pos.x - 5.0)).collect();
    let mut ups = Vec::new();
    for i in 1..xs.len() {
        if xs[i - 1].1 < 0.0 && xs[i].1 >= 0.0 {
            ups.push(xs[i].0);
        }
    }
    let period = (ups[ups.len() - 1] - ups[0]) / (ups.len() - 1) as f64;
    assert!((period - want).abs() / want < 0.01, "period {period}, want {want}");
}

#[test]
fn free_tumbling_keeps_angular_momentum() {
    let mut w = World::new();
    w.gravity = Vec3::ZERO;
    let mesh = TriMesh::cuboid(v3(10.0, 30.0, 60.0), Vec3::ZERO);
    let inertia = mesh.mass().inertia;
    // Spin mostly about the intermediate axis, which tumbles (Dzhanibekov).
    let w0 = v3(0.05, 20.0, 0.05);
    w.add(BodySpec::new("brick", mesh).spin(w0));
    let mut s = settings(2.0);
    s.sleep = false;
    let rep = simulate(&w, &s);
    let b = rep.body("brick").unwrap();
    let l0 = inertia.mul_vec(w0);
    let (_, poses) = rep.trace.last().unwrap();
    let r = poses[0].rot.to_mat();
    let l1 = r.mul(&inertia).mul(&r.transpose()).mul_vec(b.spin);
    assert!((l1 - l0).length() / l0.length() < 0.02, "L {l0:?} -> {l1:?}");
    // It really tumbled: the body flipped at least once.
    assert!(rep.trace.iter().any(|(_, p)| p[0].rot.rotate(Vec3::Z).dot(Vec3::Z) < -0.5));
    // Energy does not grow.
    let e0 = w0.dot(inertia.mul_vec(w0));
    let wb = r.transpose().mul_vec(b.spin);
    let e1 = wb.dot(inertia.mul_vec(wb));
    assert!(e1 <= e0 * 1.01, "energy {e0} -> {e1}");
}

#[test]
fn motor_reaches_speed_set_by_its_curve_and_friction() {
    // A disc on a hinge driven by a motor: stall 50 N·mm, free 30 rad/s, viscous 1 N·mm·s/rad.
    let mut w = World::new();
    w.gravity = Vec3::ZERO;
    let b = w.add(BodySpec::new("wheel", TriMesh::cylinder(20.0, 5.0, Vec3::ZERO, 48)));
    let mut j = JointSpec::new("axle", b, None, v3(0.0, 0.0, 2.5), JointKind::Hinge { axis: Vec3::Z });
    j.motor = Some(Motor { stall: 50.0, free_speed: 30.0 });
    j.friction = JointFriction { coulomb: 0.0, viscous: 1.0 };
    w.joints.push(j);
    let rep = simulate(&w, &settings(3.0));
    let spin = rep.body("wheel").unwrap().spin.z;
    let want = 50.0 / (1.0 + 50.0 / 30.0);
    assert!((spin - want).abs() / want < 0.02, "spin {spin}, want {want}");
}

#[test]
fn where_along_its_axis_a_hinge_is_pinned_changes_nothing() {
    // An arm out to one side, turned by a motor: pinned level with it, and well below and above.
    let turned = |z: f64| {
        let mut w = World::new();
        let b = w.add(BodySpec::new("arm", TriMesh::cuboid(v3(60.0, 8.0, 8.0), v3(33.0, 0.0, 34.0))));
        let mut j = JointSpec::new("pin", b, None, v3(0.0, 0.0, z), JointKind::Hinge { axis: Vec3::Z });
        j.motor = Some(Motor { stall: 500.0, free_speed: 1.5 });
        w.joints.push(j);
        simulate(&w, &settings(0.5)).bodies[0].turned
    };
    let level = turned(34.0);
    assert!((level - (0.75f64).to_degrees()).abs() < 0.2, "{level}");
    for z in [0.0, -60.0, 120.0] {
        assert!((turned(z) - level).abs() < 0.05, "pinned at {z}: {} for {level}", turned(z));
    }
}

#[test]
fn coulomb_joint_friction_holds_below_breakaway() {
    // A bar on a hinge, horizontal: its weight's torque is m g L/2.
    let mut w = World::new();
    let bar = TriMesh::cuboid(v3(100.0, 4.0, 4.0), v3(50.0, 0.0, 0.0));
    let b = w.add(BodySpec::new("arm", bar));
    let m = 1600.0 * 1.24e-6;
    let torque = m * G * 50.0 / 1000.0; // N·mm
    let mut j = JointSpec::new("pivot", b, None, Vec3::ZERO, JointKind::Hinge { axis: Vec3::Y });
    j.friction.coulomb = torque * 1.2;
    w.joints.push(j.clone());
    let rep = simulate(&w, &Settings { duration: 1.0, ..Settings::default() });
    assert!(rep.body("arm").unwrap().turned < 0.5, "turned {}", rep.body("arm").unwrap().turned);
    w.joints[0].friction.coulomb = torque * 0.8;
    let rep = simulate(&w, &Settings { duration: 0.3, ..Settings::default() });
    assert!(rep.body("arm").unwrap().turned > 10.0);
}

#[test]
fn hinge_with_stop_and_spring() {
    // A lid on a torsion spring: rests where spring torque balances weight, past no stop.
    let mut w = World::new();
    let lid = TriMesh::cuboid(v3(60.0, 40.0, 3.0), v3(30.0, 0.0, 0.0));
    let b = w.add(BodySpec::new("lid", lid));
    let m = 60.0 * 40.0 * 3.0 * 1.24e-6;
    let k = 20.0; // N·mm/rad
    let mut j = JointSpec::new("hinge", b, None, Vec3::ZERO, JointKind::Hinge { axis: Vec3::Y });
    j.spring = Some(JointSpring { k, rest: 0.0, damping: 2.0 });
    j.limits = Some((-1.0, 0.2));
    w.joints.push(j);
    let rep = simulate(&w, &Settings { duration: 3.0, budget: Duration::from_secs(20), ..Settings::default() });
    // Weight turns it about +y (down at +x is a positive turn about y): k q = m g 30 cos q.
    let mut q: f64 = 0.0;
    for _ in 0..50 {
        q = m * G * 30.0 * q.cos() / 1000.0 / k;
    }
    let turned = rep.body("lid").unwrap().turned.to_radians();
    if q <= 0.2 {
        assert!((turned - q).abs() < 0.02, "rests at {turned} rad, want {q}");
    } else {
        assert!((turned - 0.2).abs() < 0.02, "should sit on its stop at 0.2 rad: {turned}");
    }
}

#[test]
fn box_overhanging_a_table_tips_off_and_falls() {
    let mut w = World::new().with_floor(0.0);
    w.add(BodySpec::new("table", TriMesh::cuboid(v3(100.0, 100.0, 50.0), v3(0.0, 0.0, 25.0))).fixed());
    // Centre of mass 10 mm past the edge.
    w.add(BodySpec::new("box", TriMesh::cuboid(v3(40.0, 20.0, 20.0), v3(60.0, 0.0, 60.0))));
    let rep = simulate(&w, &Settings { duration: 3.0, budget: Duration::from_secs(30), ..Settings::default() });
    let b = rep.body("box").unwrap();
    assert!(b.left.contains(&"`table`".to_string()), "{b:?}");
    assert!(b.rests_on.contains(&"the floor".to_string()), "{b:?}");
    assert!(b.center.z < 30.0);
    let lines = rep.lines();
    assert!(lines[0].contains("leaves `table`") && lines[0].contains("on the floor"), "{lines:?}");
    assert!(rep.impacts.iter().any(|i| i.other == "the floor"));
}

#[test]
fn box_well_on_the_table_stays_and_run_stops_early() {
    let mut w = World::new().with_floor(0.0);
    w.add(BodySpec::new("table", TriMesh::cuboid(v3(100.0, 100.0, 50.0), v3(0.0, 0.0, 25.0))).fixed());
    w.add(BodySpec::new("box", TriMesh::cuboid(v3(40.0, 20.0, 20.0), v3(20.0, 0.0, 61.0))));
    let rep = simulate(&w, &Settings { duration: 5.0, ..Settings::default() });
    let b = rep.body("box").unwrap();
    assert!(b.left.is_empty() && !b.tipped, "{b:?}");
    assert!((b.center.z - 60.0).abs() < 0.2, "{}", b.center.z);
    assert!(matches!(rep.stop, Stop::Settled(t) if t < 1.5), "{:?}", rep.stop);
}

#[test]
fn stack_of_boxes_stays_up() {
    let mut w = World::new().with_floor(0.0);
    for k in 0..4 {
        w.add(BodySpec::new(&format!("b{k}"), TriMesh::cuboid(v3(20.0, 20.0, 10.0), v3(0.0, 0.0, 5.0 + 10.0 * k as f64 + 0.01 * k as f64))));
    }
    let rep = simulate(&w, &Settings { duration: 3.0, budget: Duration::from_secs(30), ..Settings::default() });
    for (k, b) in rep.bodies.iter().enumerate() {
        assert!((b.center.z - (5.0 + 10.0 * k as f64)).abs() < 0.3, "{} at {}", b.name, b.center.z);
        assert!(b.center.x.abs() < 0.3 && !b.tipped);
    }
}

#[test]
fn budget_stops_the_run_and_says_so() {
    let mut w = World::new().with_floor(0.0);
    w.add(BodySpec::new("ball", TriMesh::icosphere(10.0, v3(0.0, 0.0, 200.0), 3)));
    let rep = simulate(&w, &Settings { duration: 100.0, budget: Duration::from_millis(30), sleep: false, ..Settings::default() });
    assert!(matches!(rep.stop, Stop::Budget { .. }), "{:?}", rep.stop);
    assert!(rep.lines().last().unwrap().contains("budget ran out"), "{:?}", rep.lines());
}

#[test]
fn tumbling_die_comes_to_rest_flat() {
    // A cube thrown spinning onto the floor ends flat on a face.
    let mut w = World::new().with_floor(0.0);
    w.add(BodySpec::new("die", TriMesh::cuboid(v3(16.0, 16.0, 16.0), v3(0.0, 0.0, 40.0))).velocity(v3(300.0, 0.0, 0.0)).spin(v3(8.0, 15.0, 3.0)).restitution(0.4));
    let rep = simulate(&w, &Settings { duration: 5.0, budget: Duration::from_secs(30), ..Settings::default() });
    let b = rep.body("die").unwrap();
    assert!(b.rest_at.is_some(), "{b:?}");
    assert!((b.center.z - 8.0).abs() < 0.1, "z {}", b.center.z);
    let f = b.placement;
    let flat = [f.x, f.y, f.z].iter().any(|a| a.z.abs() > 0.999);
    assert!(flat, "not flat: {f:?}");
    assert!(b.spun > 90.0 && b.max_speed > 300.0);
    let lines = rep.lines();
    assert!(lines[0].starts_with("`die` (5.1 g): comes to rest at ") && lines[0].contains(" on the floor;"), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("impact: `die` hits the floor at ")), "{lines:?}");
    assert!(lines.last().unwrap().starts_with("dynamics: everything at rest after "), "{lines:?}");
}

#[test]
fn motor_driven_four_bar_stays_closed() {
    // Crank-rocker (ground 100, crank 30, coupler 90, rocker 70) of 6 x 6 mm bars in a plane,
    // driven by a motor on the crank, with gravity across the plane.
    let bar = |p: Vec3, q: Vec3| {
        let d = q - p;
        let len = d.length();
        let ang = d.y.atan2(d.x);
        TriMesh::cuboid(v3(len, 6.0, 6.0), v3(len / 2.0, 0.0, 0.0)).map(move |v| {
            let (s, c) = ang.sin_cos();
            p + v3(c * v.x - s * v.y, s * v.x + c * v.y, v.z)
        })
    };
    let o2 = Vec3::ZERO;
    let o4 = v3(100.0, 0.0, 0.0);
    let a = v3(0.0, 30.0, 0.0);
    // B: |B − A| = 90, |B − O4| = 70.
    let f = (o4 - a).length();
    let x = (90.0f64 * 90.0 - 70.0 * 70.0 + f * f) / (2.0 * f);
    let y = (90.0f64 * 90.0 - x * x).sqrt();
    let e = (o4 - a) / f;
    let b = a + e * x + v3(-e.y, e.x, 0.0) * y;
    let mut w = World::new();
    w.gravity = v3(0.0, -G, 0.0);
    let crank = w.add(BodySpec::new("crank", bar(o2, a)));
    let coupler = w.add(BodySpec::new("coupler", bar(a, b)));
    let rocker = w.add(BodySpec::new("rocker", bar(o4, b)));
    let hinge = JointKind::Hinge { axis: Vec3::Z };
    let mut drive = JointSpec::new("j0", crank, None, o2, hinge);
    drive.motor = Some(Motor { stall: 500.0, free_speed: 6.0 });
    w.joints.push(drive);
    w.joints.push(JointSpec::new("j1", coupler, Some(crank), a, hinge));
    w.joints.push(JointSpec::new("j2", rocker, Some(coupler), b, hinge));
    w.joints.push(JointSpec::new("j3", rocker, None, o4, hinge));
    let s = Settings { duration: 2.0, budget: Duration::from_secs(30), trace_every: 20, ..Settings::default() };
    let rep = simulate(&w, &s);
    // Pins stay together: compare where each body carries the shared points.
    let (_, poses) = rep.trace.last().unwrap();
    let c0: Vec<Vec3> = w.bodies.iter().map(|b| b.mesh.mass().centroid).collect();
    let at = |i: usize, p: Vec3| poses[i].to_world(p - c0[i]);
    assert!((at(crank, a) - at(coupler, a)).length() < 0.05, "crank pin opens {}", (at(crank, a) - at(coupler, a)).length());
    assert!((at(coupler, b) - at(rocker, b)).length() < 0.05);
    assert!((at(rocker, o4) - o4).length() < 0.05);
    // It turned more than once round, near its free speed less the load.
    let crank_rep = rep.body("crank").unwrap();
    assert!(crank_rep.spun > 400.0, "crank turned {}°", crank_rep.spun);
    // The rocker only swings: never past the closed-form extremes (about 46°).
    assert!(rep.trace.iter().all(|(_, p)| p[rocker].rot.angle().to_degrees() < 50.0));
}
