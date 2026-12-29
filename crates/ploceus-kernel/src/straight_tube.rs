//! Straight stretches of a bent tube, as the cylinders they are.
//!
//! A tube swept along a bent path is one spline surface, exactly a cylinder where the path is
//! straight. Two tubes of one radius whose axes cross meet in two curves that cross each other;
//! marching cannot tell them apart there (the surfaces are tangent at the crossings), while for
//! two cylinders they are known exactly. So such a stretch is met as the cylinder it is.

use ploceus_geom::{Frame, SplineSurface, Surface, Vec3, v3};

/// How near a point of the stretch must be to the cylinder (mm).
const ON: f64 = 1e-8;

/// The cylinders `sp` is wherever it lies in the box `near`, each of `other`'s radius and with
/// an axis that crosses its axis. None where any of it there is something else, or where a
/// stretch ends inside the box: that needs marching.
pub(crate) fn crossing_tubes(sp: &SplineSurface, other: &Surface, near: (Vec3, Vec3)) -> Option<Vec<Surface>> {
    let &Surface::Cylinder { frame, radius } = other else { return None };
    let (k, d, n) = (&sp.kv, sp.dv, sp.nv);
    if sp.du > 3 || sp.dv > 3 || sp.closed_v {
        return None;
    }
    let meets = |(lo, hi): (Vec3, Vec3)| lo.x <= near.1.x && near.0.x <= hi.x && lo.y <= near.1.y && near.0.y <= hi.y && lo.z <= near.1.z && near.0.z <= hi.z;
    let mut out: Vec<(Vec3, Vec3)> = Vec::new();
    // The stretch the last span belongs to runs on into the next one.
    let mut open = false;
    for i in d..n {
        if k[i + 1] - k[i] <= 1e-12 {
            continue;
        }
        // The control points of the span hold it.
        let rows = || (0..sp.nu).flat_map(|a| (i - d..=i).map(move |b| sp.ctrl[a * sp.nv + b]));
        let first = sp.ctrl[i - d];
        let hull = rows().fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
        if !meets(hull) {
            open = false;
            continue;
        }
        let (a, b) = axis(sp, k[i], k[i + 1], radius)?;
        match out.last_mut() {
            Some(last) if open && (b - a).normalized().distance((last.1 - last.0).normalized()) < 1e-9 => last.1 = b,
            _ => out.push((a, b)),
        }
        open = true;
    }
    let r = v3(radius, radius, radius);
    let ends = (sp.eval(sp.domain_u().0, k[d]), sp.eval(sp.domain_u().0, k[n]));
    out.into_iter()
        .map(|(a, b)| {
            // Ending in the box, it must be the tube that ends there.
            let own = |c: Vec3, e: Vec3| (c.distance(e) - radius).abs() <= ON;
            if (meets((a - r, a + r)) && !own(a, ends.0)) || (meets((b - r, b + r)) && !own(b, ends.1)) {
                return None;
            }
            let z = (b - a).normalized();
            let n = z.cross(frame.z);
            if n.length() < 1e-3 || (frame.origin - a).dot(n.normalized()).abs() > 1e-7 {
                return None;
            }
            Some(Surface::Cylinder { frame: Frame::from_normal(a, z), radius })
        })
        .collect()
}

/// The two ends of the axis of `sp` between `v0` and `v1`, if it is a cylinder of `radius` there.
fn axis(sp: &SplineSurface, v0: f64, v1: f64, radius: f64) -> Option<(Vec3, Vec3)> {
    let (u0, u1) = sp.domain_u();
    let us: Vec<f64> = (0..=24).map(|k| u0 + (u1 - u0) * k as f64 / 24.0).collect();
    let centre = |v: f64| {
        let [p, q, s] = [0, 7, 13].map(|k| sp.eval(us[k], v));
        let (a, b) = (q - p, s - p);
        let n = a.cross(b);
        let nn = n.dot(n);
        (nn > 1e-9 * radius.powi(4)).then(|| p + (n.cross(a) * b.dot(b) + b.cross(n) * a.dot(a)) / (2.0 * nn))
    };
    let (a, b) = (centre(v0)?, centre(v1)?);
    let z = (b - a).try_normalized()?;
    let on = (0..=6).all(|j| {
        us.iter().all(|&u| {
            let w = sp.eval(u, v0 + (v1 - v0) * j as f64 / 6.0) - a;
            ((w - z * w.dot(z)).length() - radius).abs() <= ON
        })
    });
    on.then_some((a, b))
}
