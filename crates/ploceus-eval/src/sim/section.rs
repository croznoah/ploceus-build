//! Cross-sections of a part's closed triangle mesh: cut by a plane, the area, centroid and
//! second moments of what is cut (Green's theorem over the cut's boundary segments, so holes
//! and several loops come out right without chaining them), how many separate pieces it is in,
//! and the boundary points (the fibres furthest from the neutral axis are among them).

use ploceus_geom::Vec3;
use ploceus_kernel::Mesh;
use std::collections::HashMap;

/// A plane section of a solid, in the plane's own axes `u`, `v` (perpendicular to the normal
/// `e`; `u × v = e`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Slice {
    /// mm².
    pub area: f64,
    /// Area centroid, in the world.
    pub centroid: Vec3,
    /// Second moments about the centroid: ∫u², ∫v², ∫uv (mm⁴).
    pub iuu: f64,
    pub ivv: f64,
    pub iuv: f64,
    /// Boundary points relative to the centroid, (u, v).
    pub pts: Vec<(f64, f64)>,
    /// Separate pieces of material (loops enclosing material; holes are not counted).
    pub pieces: usize,
    /// The B-rep faces the cut crosses (indices into the body's faces).
    pub faces: Vec<u32>,
}

impl Slice {
    /// Size of the section along `w` (a unit vector in the plane, as (u, v)).
    pub fn depth_along(&self, w: (f64, f64)) -> f64 {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &(a, b) in &self.pts {
            let s = a * w.0 + b * w.1;
            lo = lo.min(s);
            hi = hi.max(s);
        }
        if hi >= lo { hi - lo } else { 0.0 }
    }

    /// The smaller principal second moment (mm⁴): about the axis it bends (and buckles) most
    /// easily about.
    pub fn i_min(&self) -> f64 {
        let m = 0.5 * (self.iuu + self.ivv);
        let r = (0.25 * (self.iuu - self.ivv).powi(2) + self.iuv * self.iuv).sqrt();
        m - r
    }

    /// Bending stress per unit moment: σ at boundary point `p` for moment (mu, mv) about the
    /// plane's axes is `p · I⁻¹ (−mv, mu)`. Returns the inverse of I, or None when degenerate.
    pub fn inv_i(&self) -> Option<[[f64; 2]; 2]> {
        let det = self.iuu * self.ivv - self.iuv * self.iuv;
        if !(det > 1e-12 * (self.iuu * self.ivv).abs().max(1e-30)) {
            return None;
        }
        Some([[self.ivv / det, -self.iuv / det], [-self.iuv / det, self.iuu / det]])
    }
}

/// The section of `mesh` by the plane `(p − origin) · e = s`.
pub(crate) fn slice(mesh: &Mesh, origin: Vec3, e: Vec3, u: Vec3, v: Vec3, s: f64) -> Slice {
    let pos = &mesh.positions;
    // Nudge the plane off any vertex it passes through exactly (a face lying in the plane would
    // otherwise be counted from both sides).
    let mut s = s;
    let near = |s: f64| pos.iter().any(|p| ((*p - origin).dot(e) - s).abs() < 1e-9);
    let mut k = 0;
    while near(s) && k < 8 {
        s += 1.7e-6 * (k as f64 + 1.0);
        k += 1;
    }
    let d: Vec<f64> = pos.iter().map(|p| (*p - origin).dot(e) - s).collect();
    let uv = |p: Vec3| ((p - origin).dot(u), (p - origin).dot(v));
    let (mut a, mut su, mut sv, mut suu, mut svv, mut suv) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut segs: Vec<((f64, f64), (f64, f64))> = Vec::new();
    // The mesh edges each segment's ends lie on: the ends of neighbouring segments meet there.
    let mut seg_edges: Vec<((u32, u32), (u32, u32))> = Vec::new();
    let mut faces: Vec<u32> = Vec::new();
    for (ti, t) in mesh.triangles.iter().enumerate() {
        let ds = [d[t[0] as usize], d[t[1] as usize], d[t[2] as usize]];
        let pos_n = ds.iter().filter(|x| **x > 0.0).count();
        if pos_n == 0 || pos_n == 3 {
            continue;
        }
        let p = [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]];
        let mut hits = Vec::with_capacity(2);
        let mut edges = Vec::with_capacity(2);
        for k in 0..3 {
            let (i, j) = (k, (k + 1) % 3);
            if (ds[i] > 0.0) != (ds[j] > 0.0) {
                let f = ds[i] / (ds[i] - ds[j]);
                hits.push(p[i] + (p[j] - p[i]) * f);
                edges.push((t[i].min(t[j]), t[i].max(t[j])));
            }
        }
        if hits.len() != 2 {
            continue;
        }
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        // Material on the left of the segment, seen from +e: it runs along e × n.
        let dir = e.cross(n);
        let (mut pa, mut pb) = (hits[0], hits[1]);
        let (mut ea, mut eb) = (edges[0], edges[1]);
        if (pb - pa).dot(dir) < 0.0 {
            std::mem::swap(&mut pa, &mut pb);
            std::mem::swap(&mut ea, &mut eb);
        }
        let (q0, q1) = (uv(pa), uv(pb));
        let cr = q0.0 * q1.1 - q1.0 * q0.1;
        a += cr / 2.0;
        su += (q0.0 + q1.0) * cr / 6.0;
        sv += (q0.1 + q1.1) * cr / 6.0;
        suu += (q0.0 * q0.0 + q0.0 * q1.0 + q1.0 * q1.0) * cr / 12.0;
        svv += (q0.1 * q0.1 + q0.1 * q1.1 + q1.1 * q1.1) * cr / 12.0;
        suv += (q0.0 * q1.1 + 2.0 * q0.0 * q0.1 + 2.0 * q1.0 * q1.1 + q1.0 * q0.1) * cr / 24.0;
        segs.push((q0, q1));
        seg_edges.push((ea, eb));
        if let Some(f) = mesh.tri_face.get(ti) {
            let f = f.ix() as u32;
            if !faces.contains(&f) {
                faces.push(f);
            }
        }
    }
    if a <= 1e-12 {
        return Slice::default();
    }
    let (cu, cv) = (su / a, sv / a);
    let pieces = count_pieces(&segs, &seg_edges);
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(segs.len());
    for (q, _) in &segs {
        pts.push((q.0 - cu, q.1 - cv));
    }
    Slice {
        area: a,
        centroid: origin + e * s + u * cu + v * cv,
        iuu: suu - a * cu * cu,
        ivv: svv - a * cv * cv,
        iuv: suv - a * cu * cv,
        pts,
        pieces,
        faces,
    }
}

/// Loops of segments that enclose material (positive area), joined end to end.
fn count_pieces(segs: &[((f64, f64), (f64, f64))], edges: &[((u32, u32), (u32, u32))]) -> usize {
    let mut ids: HashMap<(u32, u32), usize> = HashMap::new();
    let mut parent: Vec<usize> = Vec::new();
    fn find(p: &mut Vec<usize>, mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let mut id = |p: (u32, u32), parent: &mut Vec<usize>| {
        let n = ids.len();
        *ids.entry(p).or_insert_with(|| {
            parent.push(n);
            n
        })
    };
    let mut ends = Vec::with_capacity(segs.len());
    for (a, b) in edges {
        let (i, j) = (id(*a, &mut parent), id(*b, &mut parent));
        let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
        if ri != rj {
            parent[ri] = rj;
        }
        ends.push(i);
    }
    let mut area: HashMap<usize, f64> = HashMap::new();
    for (k, (a, b)) in segs.iter().enumerate() {
        let r = find(&mut parent, ends[k]);
        *area.entry(r).or_default() += (a.0 * b.1 - b.0 * a.1) / 2.0;
    }
    let total: f64 = area.values().map(|x| x.abs()).sum();
    area.values().filter(|x| **x > 1e-6 * total.max(1e-12)).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::v3;

    fn part_mesh(src: &str) -> Mesh {
        let m = crate::evaluate(src);
        ploceus_kernel::tessellate(m.parts[0].body.as_ref().unwrap(), &ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.1 })
    }

    #[test]
    fn a_box_and_a_tube_cut_across() {
        // 30 wide (x), 12 deep (z), 60 long (y).
        let m = part_mesh("part a {\n  b = box(30, 60, h: 12)\n}\n");
        let s = slice(&m, v3(0.0, -30.0, 0.0), Vec3::Y, Vec3::Z, Vec3::X, 20.0);
        assert!((s.area - 360.0).abs() < 1e-6, "{}", s.area);
        // u = z: ∫z² = 30·12³/12 = 4320; v = x: 12·30³/12 = 27000.
        assert!((s.iuu - 4320.0).abs() < 1e-6, "{}", s.iuu);
        assert!((s.ivv - 27000.0).abs() < 1e-6, "{}", s.ivv);
        assert!(s.iuv.abs() < 1e-6);
        assert!((s.centroid.z - 6.0).abs() < 1e-9 && (s.centroid.y - (-10.0)).abs() < 1e-9);
        assert_eq!(s.pieces, 1);
        assert!((s.depth_along((1.0, 0.0)) - 12.0).abs() < 1e-9);
        // A tube: a ring, one piece with a hole; I = π(D⁴ − d⁴)/64.
        let m = part_mesh("part t {\n  b = tube(od: 20, id: 12, h: 50)\n}\n");
        let s = slice(&m, Vec3::ZERO, Vec3::Z, Vec3::X, Vec3::Y, 25.0);
        let want = std::f64::consts::PI * (20f64.powi(4) - 12f64.powi(4)) / 64.0;
        assert!((s.iuu - want).abs() < 0.005 * want, "{} vs {want}", s.iuu);
        assert!((s.area - std::f64::consts::PI * (100.0 - 36.0)).abs() < 0.005 * s.area);
        assert_eq!(s.pieces, 1);
    }

    #[test]
    fn two_separate_legs_are_two_pieces() {
        let m = part_mesh("part a {\n  b = box(40, 10, h: 5)\n  l = add box(5, 10, h: 20) on b.top at {x: -15}\n  r = add box(5, 10, h: 20) on b.top at {x: 15}\n}\n");
        let s = slice(&m, Vec3::ZERO, Vec3::Z, Vec3::X, Vec3::Y, 15.0);
        assert_eq!(s.pieces, 2);
        assert!((s.area - 100.0).abs() < 1e-6);
    }
}
