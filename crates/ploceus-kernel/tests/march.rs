//! General surface/surface intersections (marched, fitted as B-splines): booleans of tori,
//! spheres and cones whose axes do not line up. Each volume is checked against an
//! independent integral: in the torus's own cylindrical coordinates, the circle of radius r
//! at height z lies inside the other solid over an angle with a closed form, which leaves a
//! 2D integral over the torus tube done by adaptive quadrature.

use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::*;
use std::f64::consts::{PI, TAU};

fn torus(name: &str, at: Vec3, major: f64, minor: f64) -> Body {
    let c = Profile { outer: circle_loop(v2(major, 0.0), minor, "tube"), holes: vec![] };
    revolve(&Frame::WORLD.offset(at), &c, TAU, &RevolveNames::new(name)).unwrap()
}
fn sphere(name: &str, at: Vec3, r: f64) -> Body {
    let segs = vec![
        Seg::Arc { c: v2(0.0, 0.0), r, a0: -PI / 2.0, sweep: PI, role: "ball".into() },
        Seg::Line { a: v2(0.0, r), b: v2(0.0, -r), role: "axis".into() },
    ];
    revolve(&Frame::WORLD.offset(at), &Profile { outer: ProfileLoop { segs }, holes: vec![] }, TAU, &RevolveNames::new(name)).unwrap()
}
/// A cone frustum standing on z = at.z: radius r0 at the bottom, r1 at the top, height h.
fn frustum(name: &str, at: Vec3, r0: f64, r1: f64, h: f64) -> Body {
    let pts = [(0.0, 0.0), (r0, 0.0), (r1, h), (0.0, h)];
    let segs = (0..4)
        .map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % 4].0, pts[(i + 1) % 4].1), role: format!("s{i}") })
        .collect();
    revolve(&Frame::WORLD.offset(at), &Profile { outer: ProfileLoop { segs }, holes: vec![] }, TAU, &RevolveNames::new(name)).unwrap()
}

fn valid(b: &Body) {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    let m = tessellate(b, &MeshParams { chord_tol: 0.01, max_angle: 0.1 });
    if !m.is_watertight() {
        let mut cnt: std::collections::HashMap<(u32, u32), Vec<usize>> = Default::default();
        for (t, f) in m.triangles.iter().zip(&m.tri_face) {
            for k in 0..3 {
                cnt.entry((t[k], t[(k + 1) % 3])).or_default().push(f.ix());
            }
        }
        let mut shown = 0;
        for ((a, c), fs) in &cnt {
            let back = cnt.get(&(*c, *a)).cloned().unwrap_or_default();
            if (fs.len() != 1 || back.len() != 1) && shown < 12 {
                shown += 1;
                eprintln!("open {a}->{c} faces {fs:?} back {back:?} at {:?}", m.positions[*a as usize]);
            }
        }
    }
    assert!(m.is_watertight(), "mesh not watertight");
    let (mv, ev) = (m.volume(), mass_props(b).volume);
    assert!((mv - ev).abs() < 0.01 * ev, "mesh volume {mv} vs exact {ev}");
}

/// Adaptive Gauss-Kronrod (7, 15) to an absolute tolerance.
fn gk(f: &dyn Fn(f64) -> f64, a: f64, b: f64, tol: f64, depth: u32) -> f64 {
    const XK: [f64; 8] = [0.991455371120813, 0.949107912342759, 0.864864423359769, 0.741531185599394, 0.586087235467691, 0.405845151377397, 0.207784955007898, 0.0];
    const WK: [f64; 8] = [0.022935322010529, 0.063092092629979, 0.104790010322250, 0.140653259715525, 0.169004726639267, 0.190350578064785, 0.204432940075298, 0.209482141084728];
    const WG: [f64; 4] = [0.129484966168870, 0.279705391489277, 0.381830050505119, 0.417959183673469];
    let (c, h) = ((a + b) / 2.0, (b - a) / 2.0);
    let fc = f(c);
    let (mut k, mut g) = (fc * WK[7], fc * WG[3]);
    for i in 0..7 {
        let (f1, f2) = (f(c - h * XK[i]), f(c + h * XK[i]));
        k += WK[i] * (f1 + f2);
        if i % 2 == 1 {
            g += WG[i / 2] * (f1 + f2);
        }
    }
    let (k, g) = (k * h, g * h);
    // Round-off bounds what a subdivision can gain.
    if (k - g).abs() <= tol.max(1e-14 * k.abs()) || depth == 0 {
        return k;
    }
    gk(f, a, c, tol / 2.0, depth - 1) + gk(f, c, b, tol / 2.0, depth - 1)
}

/// Adaptive quadrature started on 32 pieces, so no kink hides inside an early estimate that
/// happens to agree with itself.
fn pieces(f: &dyn Fn(f64) -> f64, a: f64, b: f64, tol: f64) -> f64 {
    pieces_to(f, a, b, tol, 30)
}

fn pieces_to(f: &dyn Fn(f64) -> f64, a: f64, b: f64, tol: f64, depth: u32) -> f64 {
    const N: usize = 32;
    let h = (b - a) / N as f64;
    (0..N).map(|k| gk(f, a + h * k as f64, a + h * (k + 1) as f64, tol / N as f64, depth)).sum()
}

/// Volume of (torus about the z axis through `o`, radii `major`, `minor`) intersected with a
/// solid given by `arc(r, z)`: the angle of the circle of radius r at height z (about the
/// torus axis) that lies inside it.
fn torus_overlap(major: f64, minor: f64, arc: &dyn Fn(f64, f64) -> f64) -> f64 {
    // Over the tube in polar coordinates (s, a) about its centre circle.
    let inner = |a: f64| {
        let (ca, sa) = (a.cos(), a.sin());
        pieces(&|s: f64| {
            let (r, z) = (major + s * ca, s * sa);
            r * arc(r, z) * s
        }, 0.0, minor, 1e-10)
    };
    pieces(&inner, 0.0, TAU, 1e-8)
}

/// Angle of the circle radius r (about the origin, in its plane) whose points lie at a
/// distance from (d, 0) between lo and hi.
fn ring_arc(r: f64, d: f64, lo: f64, hi: f64) -> f64 {
    if r <= 0.0 {
        return 0.0;
    }
    // |p - (d, 0)|^2 = r^2 + d^2 - 2 r d cos(phi): cos(phi) between these.
    let c_of = |rho: f64| ((r * r + d * d - rho * rho) / (2.0 * r * d)).clamp(-1.0, 1.0);
    let (c_hi, c_lo) = (c_of(lo.max(0.0)), c_of(hi));
    2.0 * (c_lo.acos() - c_hi.acos()).max(0.0)
}

fn check_ops(a: &Body, b: &Body, expect_overlap: f64) {
    let (va, vb) = (mass_props(a).volume, mass_props(b).volume);
    let t = std::time::Instant::now();
    let i = boolean(a, b, BoolOp::Intersect).unwrap();
    let ti = t.elapsed();
    valid(&i);
    let vi = mass_props(&i).volume;
    let u = boolean(a, b, BoolOp::Union).unwrap();
    valid(&u);
    let s = boolean(a, b, BoolOp::Subtract).unwrap();
    valid(&s);
    let (vu, vs) = (mass_props(&u).volume, mass_props(&s).volume);
    eprintln!("overlap {vi:.9} expected {expect_overlap:.9} (rel {:.1e}); union {vu:.6}; intersect in {ti:?}", (vi - expect_overlap).abs() / expect_overlap);
    assert!((vi - expect_overlap).abs() < 1e-7 * expect_overlap, "overlap {vi} expected {expect_overlap}");
    assert!((vu + vi - va - vb).abs() < 1e-7 * (va + vb), "union {vu} + overlap {vi} != {va} + {vb}");
    assert!((vs + vi - va).abs() < 1e-7 * va, "difference {vs} + overlap {vi} != {va}");
}

#[test]
fn reference_integral_converges() {
    let full = torus_overlap(10.0, 3.0, &|_, _| TAU);
    assert!((full - 2.0 * PI * PI * 10.0 * 9.0).abs() < 1e-9 * full, "{full}");
    let (d, zb, big, small) = (7.0, 1.0, 8.0, 2.5);
    let arc = |r: f64, z: f64| {
        let w2 = small * small - (z - zb) * (z - zb);
        if w2 <= 0.0 {
            return 0.0;
        }
        let w = w2.sqrt();
        ring_arc(r, d, big - w, big + w)
    };
    // The same overlap integrated over the other torus's tube.
    let a = torus_overlap(10.0, 3.0, &arc);
    let b = torus_overlap(big, small, &|r: f64, z: f64| {
        let z = z + zb;
        let w2 = 9.0 - z * z;
        if w2 <= 0.0 {
            return 0.0;
        }
        let w = w2.sqrt();
        ring_arc(r, d, 10.0 - w, 10.0 + w)
    });
    eprintln!("overlap by a {a:.10} by b {b:.10}");
    assert!((a - b).abs() < 2e-8 * a);
}

#[test]
fn torus_meets_parallel_torus() {
    let a = torus("a", v3(0.0, 0.0, 0.0), 10.0, 3.0);
    let (d, zb, big, small) = (7.0, 1.0, 8.0, 2.5);
    let b = torus("b", v3(d, 0.0, zb), big, small);
    let expect = torus_overlap(10.0, 3.0, &|r, z| {
        let w2 = small * small - (z - zb) * (z - zb);
        if w2 <= 0.0 {
            return 0.0;
        }
        let w = w2.sqrt();
        ring_arc(r, d, big - w, big + w)
    });
    check_ops(&a, &b, expect);
}

#[test]
fn torus_meets_off_axis_sphere() {
    let a = torus("a", v3(0.0, 0.0, 0.0), 10.0, 3.0);
    let (c, rs) = (v3(9.0, 2.0, 1.0), 4.0);
    let b = sphere("s", c, rs);
    let d = (c.x * c.x + c.y * c.y).sqrt();
    let expect = torus_overlap(10.0, 3.0, &|r, z| {
        let w2 = rs * rs - (z - c.z) * (z - c.z);
        if w2 <= 0.0 { 0.0 } else { ring_arc(r, d, 0.0, w2.sqrt()) }
    });
    check_ops(&a, &b, expect);
}

#[test]
fn torus_meets_off_axis_cone() {
    let a = torus("a", v3(0.0, 0.0, 0.0), 10.0, 3.0);
    let (d, z0, r0, r1, h) = (11.0, -4.0, 5.0, 2.0, 7.5);
    let b = frustum("c", v3(d, 0.0, z0), r0, r1, h);
    let expect = torus_overlap(10.0, 3.0, &|r, z| {
        let k = (z - z0) / h;
        if !(0.0..=1.0).contains(&k) { 0.0 } else { ring_arc(r, d, 0.0, r0 + (r1 - r0) * k) }
    });
    check_ops(&a, &b, expect);
}

/// Volume inside both a torus (major R, minor r, about the z axis at the origin) and the
/// region `f(p) < 0`: over the tube in coordinates (phi round the axis, a round the tube, s
/// out from the centre circle), each ray's in-and-out points found by bisection.
fn torus_and(major: f64, minor: f64, f: &dyn Fn(Vec3) -> f64) -> f64 {
    let ray = |phi: f64, a: f64| {
        let (cp, sp, ca, sa) = (phi.cos(), phi.sin(), a.cos(), a.sin());
        let at = |s: f64| {
            let r = major + s * ca;
            f(v3(r * cp, r * sp, s * sa))
        };
        // Antiderivative of the volume element s (R + s cos a) in s.
        let g = |s: f64| 0.5 * major * s * s + s * s * s * ca / 3.0;
        const N: usize = 96;
        let mut total = 0.0;
        let mut prev = (0.0, at(0.0));
        let mut start = if prev.1 < 0.0 { Some(0.0) } else { None };
        for k in 1..=N {
            let s = minor * k as f64 / N as f64;
            let v = at(s);
            if (v < 0.0) != (prev.1 < 0.0) {
                let (mut lo, mut hi) = (prev.0, s);
                for _ in 0..60 {
                    let m = 0.5 * (lo + hi);
                    if (at(m) < 0.0) == (prev.1 < 0.0) { lo = m } else { hi = m }
                }
                let x = 0.5 * (lo + hi);
                match start.take() {
                    Some(s0) => total += g(x) - g(s0),
                    None => start = Some(x),
                }
            }
            prev = (s, v);
        }
        if let Some(s0) = start {
            total += g(minor) - g(s0);
        }
        total
    };
    let t = std::time::Instant::now();
    let v = pieces_to(&|phi: f64| pieces_to(&|a: f64| ray(phi, a), 0.0, TAU, 1e-8, 14), 0.0, TAU, 1e-6, 14);
    eprintln!("reference by rays in {:?}", t.elapsed());
    v
}

/// Axes at an angle: the intersection curve is a general space curve with three loops (the
/// tilted tube dents one side of the other and passes through it), against a direct
/// quadrature of the overlap.
#[test]
fn tilted_tori() {
    let a = torus("a", v3(0.0, 0.0, 0.0), 10.0, 3.0);
    let (o, z) = (v3(8.0, 1.0, 0.5), v3(0.3, 0.2, 1.0).normalized());
    let fb = Frame::new(o, z, v3(1.0, 0.0, 0.0));
    let c = Profile { outer: circle_loop(v2(7.0, 0.0), 2.0, "tube"), holes: vec![] };
    let b = revolve(&fb, &c, TAU, &RevolveNames::new("b")).unwrap();
    check_ops(&a, &b, TILTED_OVERLAP);
}

/// `torus_and` for the tilted pair (about 90 s, so stored; run with --ignored to recompute).
const TILTED_OVERLAP: f64 = 163.25756546616904;

#[test]
#[ignore]
fn tilted_reference() {
    let (o, z) = (v3(8.0, 1.0, 0.5), v3(0.3, 0.2, 1.0).normalized());
    let v = torus_and(10.0, 3.0, &|p: Vec3| {
        let q = p - o;
        let h = q.dot(z);
        let r = (q - z * h).length();
        (r - 7.0) * (r - 7.0) + h * h - 4.0
    });
    assert!((v - TILTED_OVERLAP).abs() < 1e-8 * v, "{v}");
}
