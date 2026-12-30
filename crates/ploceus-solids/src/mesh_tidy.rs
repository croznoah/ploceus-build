//! A surface mesh made fit to fill with tetrahedra: sides far shorter than an element are
//! merged away, and triangles with next to no height are flipped onto their neighbour. Where
//! faces meet at next to no angle, or two edges all but coincide, a solid's exact mesh has such
//! triangles; an element that small beside ordinary ones never settles, and carries nothing.

use crate::mesh::Mesh;
use ploceus_geom::Vec3;
use std::collections::{BTreeSet, HashMap};

/// Merge the sides shorter than `short` and flip the triangles lower than `low` (mm), where that
/// turns no other triangle over and leaves the surface closed.
pub fn tidy(mesh: &mut Mesh, short: f64, low: f64) {
    let n = mesh.positions.len();
    let mut at: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (t, v) in mesh.triangles.iter().enumerate() {
        v.iter().for_each(|&x| at[x as usize].push(t as u32));
    }
    let mut dead = vec![false; mesh.triangles.len()];
    let normal = |p: &[Vec3], v: [u32; 3]| {
        let [a, b, c] = v.map(|x| p[x as usize]);
        (b - a).cross(c - a)
    };
    // The height of a triangle over its longest side.
    let height = |p: &[Vec3], v: [u32; 3]| {
        let long = (0..3).map(|i| p[v[i] as usize].distance(p[v[(i + 1) % 3] as usize])).fold(0.0, f64::max);
        if long > 0.0 { normal(p, v).length() / long } else { 0.0 }
    };
    for _ in 0..8 {
        let mut changed = false;
        // Short sides, the shortest first.
        let mut sides: Vec<(f64, u32, u32)> = Vec::new();
        for (t, v) in mesh.triangles.iter().enumerate().filter(|x| !dead[x.0]) {
            let _ = t;
            for i in 0..3 {
                let (a, b) = (v[i], v[(i + 1) % 3]);
                let l = mesh.positions[a as usize].distance(mesh.positions[b as usize]);
                if a < b && l < short {
                    sides.push((l, a, b));
                }
            }
        }
        sides.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2).cmp(&(y.1, y.2))));
        for (_, a, b) in sides {
            let faces = |x: u32| at[x as usize].iter().map(|&t| mesh.tri_face[t as usize].0).collect::<BTreeSet<_>>();
            // The corner of more faces stays where it is.
            let (fa, fb) = (faces(a), faces(b));
            let ways = if fa.len() >= fb.len() { [(b, a), (a, b)] } else { [(a, b), (b, a)] };
            for (gone, stays) in ways {
                // (What leaves an edge of the solid for a point off it would dent it.)
                let (g, s) = if gone == a { (&fa, &fb) } else { (&fb, &fa) };
                if !g.is_subset(s) && g.len() > 1 || at[gone as usize].is_empty() || at[stays as usize].is_empty() {
                    continue;
                }
                let around = |x: u32| at[x as usize].iter().flat_map(|&t| mesh.triangles[t as usize]).filter(|&y| y != x).collect::<BTreeSet<u32>>();
                let (ng, ns) = (around(gone), around(stays));
                if !ng.contains(&stays) || ng.intersection(&ns).count() != 2 {
                    continue;
                }
                let p = &mesh.positions;
                let fine = at[gone as usize].iter().filter(|&&t| !mesh.triangles[t as usize].contains(&stays)).all(|&t| {
                    let was = mesh.triangles[t as usize];
                    let now = was.map(|x| if x == gone { stays } else { x });
                    let (n0, n1) = (normal(p, was), normal(p, now));
                    height(p, was) < low || (n0.dot(n1) > 0.9 * n0.length() * n1.length() && height(p, now) >= low.min(0.5 * height(p, was)))
                });
                if !fine {
                    continue;
                }
                for t in std::mem::take(&mut at[gone as usize]) {
                    let v = mesh.triangles[t as usize];
                    if v.contains(&stays) {
                        dead[t as usize] = true;
                        v.iter().filter(|&&x| x != gone).for_each(|&x| at[x as usize].retain(|&y| y != t));
                    } else {
                        mesh.triangles[t as usize] = v.map(|x| if x == gone { stays } else { x });
                        at[stays as usize].push(t);
                    }
                }
                changed = true;
                break;
            }
        }
        // Flat triangles: the long side turned to the corner over it.
        for t in 0..mesh.triangles.len() as u32 {
            let v = mesh.triangles[t as usize];
            if dead[t as usize] || height(&mesh.positions, v) >= low {
                continue;
            }
            let p = &mesh.positions;
            let len = |i: usize| p[v[i] as usize].distance(p[v[(i + 1) % 3] as usize]);
            let i = (0..3).max_by(|&x, &y| len(x).total_cmp(&len(y)).then(y.cmp(&x))).unwrap_or(0);
            let (a, b, c) = (v[i], v[(i + 1) % 3], v[(i + 2) % 3]);
            let Some(&o) = at[a as usize].iter().find(|&&o| o != t && mesh.triangles[o as usize].contains(&b)) else { continue };
            let w = mesh.triangles[o as usize];
            let Some(&d) = w.iter().find(|&&x| x != a && x != b) else { continue };
            // (The side there would then be must not be there already.)
            if d == c || at[c as usize].iter().any(|&x| mesh.triangles[x as usize].contains(&d)) {
                continue;
            }
            let (x, y) = ([a, d, c], [d, b, c]);
            let n = normal(p, w);
            let good = |f: [u32; 3]| {
                let m = normal(p, f);
                m.dot(n) > 0.9 * m.length() * n.length() && height(p, f) > height(p, v)
            };
            if height(p, w) <= height(p, v) || !good(x) || !good(y) {
                continue;
            }
            mesh.triangles[t as usize] = x;
            mesh.triangles[o as usize] = y;
            mesh.tri_face[t as usize] = mesh.tri_face[o as usize];
            at[b as usize].retain(|&k| k != t);
            at[a as usize].retain(|&k| k != o);
            at[d as usize].push(t);
            at[c as usize].push(o);
            changed = true;
        }
        if !changed {
            break;
        }
    }
    if dead.iter().any(|&d| d) {
        let mut k = 0..;
        let mut live = dead.iter();
        mesh.triangles.retain(|_| !live.next().unwrap());
        mesh.tri_face.retain(|_| !dead[k.next().unwrap()]);
    }
    // Only the points still used, in their order.
    let mut to: HashMap<u32, u32> = HashMap::new();
    let mut used = vec![false; n];
    mesh.triangles.iter().flatten().for_each(|&x| used[x as usize] = true);
    let mut kept = Vec::with_capacity(n);
    for (i, p) in mesh.positions.iter().enumerate().filter(|(i, _)| used[*i]) {
        to.insert(i as u32, kept.len() as u32);
        kept.push(*p);
    }
    mesh.positions = kept;
    mesh.triangles.iter_mut().flatten().for_each(|x| *x = to[x]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topo::FaceId;

    fn closed(m: &Mesh) -> bool {
        let mut e: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &m.triangles {
            (0..3).for_each(|i| *e.entry((t[i], t[(i + 1) % 3])).or_default() += 1);
        }
        e.iter().all(|(&(a, b), &n)| n == 1 && e.get(&(b, a)) == Some(&1))
    }

    /// A square pyramid with a point `off` from the middle of one bottom side, so near it that its
    /// triangle has no height to speak of, and another a hair from a corner.
    #[test]
    fn slivers_go_and_the_solid_stays_closed() {
        let v = |x: f64, y: f64, z: f64| Vec3 { x, y, z };
        let mut m = Mesh::default();
        m.positions = vec![v(0.0, 0.0, 0.0), v(10.0, 0.0, 0.0), v(10.0, 10.0, 0.0), v(0.0, 10.0, 0.0), v(5.0, 5.0, 8.0), v(5.0, 1e-6, 0.0), v(0.01, 0.0, 0.0)];
        // bottom (down), with 5 on the side 0-1 and 6 just past 0; the side over it a flat one to 5
        m.triangles = vec![[0, 2, 6], [6, 2, 5], [5, 2, 1], [0, 3, 2], [6, 5, 1], [0, 6, 4], [6, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]];
        m.tri_face = [0, 0, 0, 0, 1, 1, 1, 2, 3, 4].map(FaceId).to_vec();
        assert!(closed(&m));
        tidy(&mut m, 0.05, 1e-3);
        assert!(closed(&m), "{:?}", m.triangles);
        assert_eq!(m.positions.len(), 6);
        for t in &m.triangles {
            let [a, b, c] = t.map(|x| m.positions[x as usize]);
            assert!((b - a).cross(c - a).length() > 1.0, "{t:?}");
        }
    }
}
