//! Archard wear from a run with momentum: a block sliding down an incline presses on the ramp
//! with m g cos θ, so the force times sliding the run records is m g cos θ times how far it slid,
//! and the volume worn is k times that.

use ploceus_geom::{Vec3, v3};
use ploceus_sim::dynamics::*;
use std::time::Duration;

fn rot_y(theta: f64) -> impl Fn(Vec3) -> Vec3 {
    move |p: Vec3| {
        let (s, c) = theta.sin_cos();
        v3(c * p.x + s * p.z, p.y, -s * p.x + c * p.z)
    }
}

#[test]
fn a_sliding_block_records_its_force_times_sliding() {
    let (theta, mu) = (30f64.to_radians(), 0.2);
    let mut w = World::new();
    w.add(BodySpec::new("ramp", TriMesh::cuboid(v3(400.0, 80.0, 10.0), v3(0.0, 0.0, -5.0)).map(rot_y(theta))).fixed().friction(mu));
    w.add(BodySpec::new("block", TriMesh::cuboid(v3(20.0, 20.0, 10.0), v3(0.0, 0.0, 5.0)).map(rot_y(theta))).friction(mu).restitution(0.0).density(1.24));
    let rep = simulate(&w, &Settings { duration: 0.25, budget: Duration::from_secs(30), sleep: false, trace_every: 1, ..Settings::default() });
    let b = rep.body("block").unwrap();
    let slid = b.moved;
    let normal = b.mass * G * 1e-3 * theta.cos(); // N (G in mm/s²)
    let fs: f64 = rep.wear.iter().filter(|x| x.body == "block" || x.other == "`block`").map(|x| x.force_slide).sum();
    assert!((fs - normal * slid).abs() / (normal * slid) < 0.1, "force x sliding {fs} N·mm, want {} (N {normal} over {slid} mm)", normal * slid);
    // PLA on PLA: k F s.
    let k = ploceus_sim::wear::wear_rate("PLA").unwrap();
    let v = ploceus_sim::wear::volume(k, 1.0, fs);
    assert!((v - k * normal * slid * 1e-3).abs() < 0.1 * v);
}
