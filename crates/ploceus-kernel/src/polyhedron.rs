//! Closed solids with flat faces only, from their corners and faces: every face a plane, every
//! edge a line, so the result is exact and booleans against it are closed-form.

use crate::KernelError;
use crate::extrude::pcurve_on_plane;
use crate::topo::{Body, EdgeId, Tag};
use ploceus_geom::{Curve, Frame, Surface, Vec3};
use std::collections::HashMap;

/// A solid from `points` and `faces`: each face a list of point indices running
/// counter-clockwise seen from outside (planar), with its role for the face's name. Every edge
/// must be shared by exactly two faces, running opposite ways in them.
pub fn polyhedron(points: &[Vec3], faces: &[(Vec<usize>, &str)], feature: &str) -> Result<Body, KernelError> {
    polyhedron_inner(points, faces, feature).map_err(|e| e.within(crate::FaultOp::Polyhedron))
}

fn polyhedron_inner(points: &[Vec3], faces: &[(Vec<usize>, &str)], feature: &str) -> Result<Body, KernelError> {
    let mut b = Body::default();
    let shell = b.add_shell();
    let verts: Vec<_> = points.iter().map(|p| b.add_vertex(*p)).collect();
    let mut edges: HashMap<(usize, usize), EdgeId> = HashMap::new();
    let mut uses: HashMap<(usize, usize), usize> = HashMap::new();
    for (f, role) in faces {
        let n = f.len();
        if n < 3 {
            return Err(KernelError::new("a flat face needs three corners or more"));
        }
        // Newell's normal: outward for a counter-clockwise loop.
        let mut nrm = Vec3::ZERO;
        for i in 0..n {
            let (p, q) = (points[f[i]], points[f[(i + 1) % n]]);
            nrm = nrm + p.cross(q);
        }
        let len = nrm.length();
        if len < 1e-18 {
            return Err(KernelError::new("a flat face has no area"));
        }
        let z = nrm * (1.0 / len);
        let o = points[f[0]];
        let x = (0..n).map(|i| points[f[i]] - o).map(|d| d - z * d.dot(z)).find(|d| d.length() > 1e-12).ok_or_else(|| KernelError::new("a flat face has no area"))?.normalized();
        let frame = Frame { origin: o, x, y: z.cross(x), z };
        for &k in f.iter() {
            if (points[k] - o).dot(z).abs() > 1e-9 * (1.0 + (points[k] - o).length()) {
                return Err(KernelError::new("a face's corners do not lie in one plane"));
            }
        }
        let surf = b.add_surface(Surface::Plane { frame });
        let mut lp = Vec::with_capacity(n);
        for i in 0..n {
            let (a, c) = (f[i], f[(i + 1) % n]);
            *uses.entry((a, c)).or_insert(0) += 1;
            let key = (a.min(c), a.max(c));
            let e = match edges.get(&key) {
                Some(e) => *e,
                None => {
                    let (p, q) = (points[key.0], points[key.1]);
                    let l = p.distance(q);
                    if l < 1e-12 {
                        return Err(KernelError::new("two corners of a face are the same point"));
                    }
                    let e = b.add_edge(Curve::Line { origin: p, dir: (q - p) * (1.0 / l) }, 0.0, l, verts[key.0], verts[key.1]);
                    edges.insert(key, e);
                    e
                }
            };
            let pc = pcurve_on_plane(&b.edges[e.ix()].curve, &frame);
            lp.push((e, a == key.0, pc));
        }
        b.add_face(shell, surf, true, Tag::new(feature, role), vec![lp]);
    }
    for (&(a, c), &k) in &uses {
        if k != 1 || uses.get(&(c, a)) != Some(&1) {
            return Err(KernelError::new("the faces do not close up: an edge is not shared by exactly two faces running opposite ways"));
        }
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::v3;

    #[test]
    fn a_tetrahedron_is_valid_with_its_volume() {
        let p = [v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, 0.0, 1.0)];
        let f = vec![(vec![0, 2, 1], "a"), (vec![0, 1, 3], "b"), (vec![1, 2, 3], "c"), (vec![0, 3, 2], "d")];
        let b = polyhedron(&p, &f, "t").unwrap();
        assert!(crate::check(&b).is_valid(), "{:?}", crate::check(&b).problems);
        let v = crate::mass_props(&b).volume;
        assert!((v - 1.0 / 6.0).abs() < 1e-12, "{v}");
        // Open: refused.
        assert!(polyhedron(&p, &f[..3], "t").is_err());
    }
}
