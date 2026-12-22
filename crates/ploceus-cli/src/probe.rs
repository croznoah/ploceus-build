//! Point queries on a part: inside its material, on its surface, or outside, by the mesh's
//! winding number (robust for closed meshes, no ray grazing).

use ploceus_geom::math::Math;
use ploceus_geom::Vec3;
use ploceus_kernel::Mesh;

pub enum Where {
    Inside,
    Surface,
    Outside,
}

pub fn classify(m: &Mesh, p: Vec3) -> Where {
    let mut total = 0.0;
    let mut nearest = f64::INFINITY;
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| m.positions[i as usize] - p);
        nearest = nearest.min(point_triangle_distance(a, b, c));
        let (la, lb, lc) = (a.length(), b.length(), c.length());
        let num = a.dot(b.cross(c));
        let den = la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb;
        total += 2.0 * num.datan2(den);
    }
    if nearest < 0.01 {
        Where::Surface
    } else if total / (4.0 * std::f64::consts::PI) > 0.5 {
        Where::Inside
    } else {
        Where::Outside
    }
}

/// Distance from the origin to triangle abc.
fn point_triangle_distance(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    let nn = n.dot(n);
    if nn > 1e-30 {
        // Projection inside the triangle?
        let d = a.dot(n) / nn;
        let q = n * d; // the origin's foot on the plane, relative to the origin
        let inside = |u: Vec3, v: Vec3| (v - u).cross(q - u).dot(n) >= 0.0;
        if inside(a, b) && inside(b, c) && inside(c, a) {
            return q.length();
        }
    }
    let seg = |u: Vec3, v: Vec3| {
        let d = v - u;
        let t = if d.dot(d) > 0.0 { (-u.dot(d) / d.dot(d)).clamp(0.0, 1.0) } else { 0.0 };
        (u + d * t).length()
    };
    seg(a, b).min(seg(b, c)).min(seg(c, a))
}
