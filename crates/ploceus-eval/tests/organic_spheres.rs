//! Spheres added to and cut from spline bodies (eyes, ears, knobs and dimples on organic
//! shapes), fuzzed: every result is a valid solid, and the add and the cut agree with each
//! other and with the sphere's exact volume: V(body + ball) - V(ball) = V(body - ball).

use ploceus_eval::evaluate;
use std::f64::consts::PI;

const BODIES: &[(&str, &str)] = &[
    ("vase", "revolve(polygon([0, 0], [20, 0], spline([28, 25], [16, 50]), [12, 70], [0, 70]))"),
    ("ring", "revolve(spline([10, 0], [22, -3], [26, 8], [14, 14]))"),
    ("loft", "loft(circle(d: 30), circle(d: 50), circle(d: 20), at: [0, 20, 40])"),
    ("blob", "spline([0, 0], [30, -4], [42, 12], [25, 30], [5, 22], h: 16)"),
];

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn volume(src: &str) -> Result<f64, String> {
    let m = evaluate(src);
    if m.errors() > 0 {
        return Err(m.diags.iter().map(|d| d.render(src, "t.weave")).collect());
    }
    let b = m.parts[0].body.as_ref().ok_or("no body")?;
    let r = ploceus_kernel::check(b);
    if !r.problems.is_empty() {
        return Err(format!("invalid: {:?}", r.problems));
    }
    Ok(ploceus_kernel::mass_props(b).volume)
}

/// A point on the body's surface (or near it) to centre a sphere at: a random ray from
/// inside the body out to its skin, then a random distance in or out.
fn spots(body: &str, n: usize, seed: u64) -> Vec<(f64, f64, f64, f64)> {
    let m = evaluate(&format!("part p material PLA {{\n  body = {body}\n}}\n"));
    let b = m.parts[0].body.as_ref().expect("body");
    let (lo, hi) = b.bounds().expect("bounds");
    let c = (lo + hi) * 0.5;
    let mut rng = Lcg(seed);
    let mut out = Vec::new();
    let mut tries = 0;
    while out.len() < n && tries < 50 * n {
        tries += 1;
        let (th, ph) = (rng.next() * 2.0 * PI, (rng.next() * 2.0 - 1.0).asin());
        let d = ploceus_geom::v3(ph.cos() * th.cos(), ph.cos() * th.sin(), ph.sin());
        let o = ploceus_geom::v3(c.x + (rng.next() - 0.5) * 4.0, c.y + (rng.next() - 0.5) * 4.0, c.z);
        let hits = ploceus_kernel::ray_hits(b, o, d);
        let Some(&(t, _)) = hits.iter().filter(|h| h.0 > 0.0).last() else { continue };
        let r = ((2.0 + rng.next() * 5.0) * 1e4).round() / 1e4;
        let off = (rng.next() - 0.5) * 1.6 * r;
        let p = o + d * (t + off);
        out.push((p.x, p.y, p.z, r));
    }
    out
}

#[test]
fn spheres_on_spline_bodies() {
    let mut fails = Vec::new();
    let mut grazes = Vec::new();
    let mut n = 0;
    for (k, (name, body)) in BODIES.iter().enumerate() {
        let base = volume(&format!("part p material PLA {{\n  body = {body}\n}}\n")).expect("base");
        for (x, y, z, r) in spots(body, 25, 17 + k as u64) {
            n += 1;
            let at = format!("at {{x: {x:.4}, y: {y:.4}, z: {z:.4}}}");
            let add = volume(&format!("part p material PLA {{\n  body = {body}\n  ball = add sphere(r: {r:.4}) {at}\n}}\n"));
            let cut = volume(&format!("part p material PLA {{\n  body = {body}\n  ball = cut sphere(r: {r:.4}) {at}\n}}\n"));
            match (add, cut) {
                (Ok(a), Ok(c)) => {
                    let ball = 4.0 / 3.0 * PI * r.powi(3);
                    // Disjoint balls leave the body alone (the add warns, the cut does nothing).
                    let lhs = a - ball;
                    let err = (lhs - c).abs() / base;
                    if err > 1e-6 && !((a - base - ball).abs() < 1e-6 * base && (c - base).abs() < 1e-6 * base) {
                        fails.push(format!("{name} r {r:.4} {at}: add {a} - ball {ball} = {lhs} but cut {c}"));
                    }
                }
                // A ball that grazes an edge (touching it to within 1e-4 mm) is refused with
                // the place and the fix: precise, and rare.
                (Err(a), Err(c)) if a.contains("only touch") && c.contains("zero thickness") => grazes.push(format!("{name} r {r:.4} {at}")),
                (a, c) => fails.push(format!("{name} r {r:.4} {at}: add {:?} cut {:?}", a.err(), c.err())),
            }
        }
    }
    assert!(grazes.len() * 50 <= n, "too many refused as grazing: {grazes:?}");
    assert!(fails.is_empty(), "{} of {n} failed:\n{}", fails.len(), fails.join("\n"));
}

/// Boxes standing out of an ellipsoid (a tail, a leg), rounded where they leave it. At each corner
/// the two rounds and the body are tangent at one point, where the crease between the rounds ends:
/// it was traced in a zigzag there, and none of these built.
#[test]
fn a_box_out_of_an_ellipsoid_is_rounded_at_its_foot() {
    for (name, tail) in [("high", "box(40, 12, h: 8) at {x: 30, y: 3, z: 23}"), ("low", "box(40, 10, h: 8) at {x: 30, y: 7, z: 14}")] {
        let part = |more: &str| volume(&format!("part p material PLA {{\n  body = ellipsoid(60, 40, h: 40)\n  tail = add {tail}\n{more}}}\n")).unwrap_or_else(|e| panic!("{name} {more}: {e}"));
        let bare = part("");
        // What a round adds goes by its radius squared, but for its corners: a smooth line.
        let [small, mid, large] = [0.5, 1.0, 1.5].map(|r: f64| (part(&format!("  hips = fillet edges(body, tail) {r}\n")) - bare) / (r * r));
        assert!(large > 4.0 && small > mid && mid > large, "{name}: {small} {mid} {large}");
        assert!((mid - 0.5 * (small + large)).abs() < 0.01 * mid, "{name}: {small} {mid} {large}");
    }
}
