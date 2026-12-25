//! Cross-sections of a part's closed triangle mesh: cut by a plane, the area, centroid and
//! second moments of what is cut (Green's theorem over the cut's boundary segments, so holes
//! and several loops come out right without chaining them), how many separate pieces it is in,
//! and the boundary points (the fibres furthest from the neutral axis are among them).

use ploceus_geom::Vec3;
use ploceus_geom::math::Math;
use ploceus_kernel::Mesh;
use ploceus_sim::infill::Core;
use std::collections::HashMap;

/// A plane section of a solid, in the plane's own axes `u`, `v` (perpendicular to the normal
/// `e`; `u × v = e`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Slice {
    /// mm². (This, the centroid and the second moments weigh the infill of a sparse part by how
    /// stiff it is: with them, the formulas for a solid section give what its walls feel.)
    pub area: f64,
    /// All that is inside its outline, and that weighed by the infill's density (mm²).
    pub full: f64,
    pub mass: f64,
    /// Area centroid, in the world.
    pub centroid: Vec3,
    /// Second moments about the centroid: ∫u², ∫v², ∫uv (mm⁴).
    pub iuu: f64,
    pub ivv: f64,
    pub iuv: f64,
    /// Boundary points relative to the centroid, (u, v).
    pub pts: Vec<(f64, f64)>,
    /// How long its sides are together (mm), and whether some of them are round a hole in it.
    pub round: f64,
    pub hollow: bool,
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

    /// How stiff it is in twist (mm⁴), and how far from its middle line the shear is greatest (mm). An
    /// open section, by Saint-Venant's A⁴/40I: thin walls that do not close twist easily.
    pub fn twist(&self) -> (f64, f64) {
        let polar = self.iuu + self.ivv;
        if self.hollow {
            (polar, self.pts.iter().map(|p| p.0.dhypot(p.1)).fold(0.0, f64::max))
        } else {
            ((self.area.powi(4) / (40.0 * polar.max(1e-12))).min(polar), 2.0 * self.area / self.round.max(1e-9))
        }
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
pub(crate) fn slice(mesh: &Mesh, origin: Vec3, e: Vec3, u: Vec3, v: Vec3, s: f64, core: Option<&Core>) -> Slice {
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
    // How thick the wall behind each segment is in the plane, for a sparse part.
    let mut walls: Vec<f64> = Vec::new();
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
        if let Some(c) = core {
            let n = n.normalized();
            walls.push(c.wall([n.x, n.y, n.z]) / (n - e * n.dot(e)).length().max(0.3));
        }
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
    let (full, mut mass) = (a, a);
    if let Some(c) = core {
        let i = inside(&segs, &walls);
        let k = 1.0 - c.stiff;
        mass -= (1.0 - c.fill) * i[0];
        for (whole, i) in [&mut a, &mut su, &mut sv, &mut suu, &mut svv, &mut suv].into_iter().zip(i) {
            *whole -= k * i;
        }
    }
    let (cu, cv) = (su / a, sv / a);
    let (pieces, holes) = count_pieces(&segs, &seg_edges);
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(segs.len());
    for (q, _) in &segs {
        pts.push((q.0 - cu, q.1 - cv));
    }
    Slice {
        area: a,
        full,
        mass,
        centroid: origin + e * s + u * cu + v * cv,
        iuu: suu - a * cu * cu,
        ivv: svv - a * cv * cv,
        iuv: suv - a * cu * cv,
        pts,
        round: segs.iter().map(|(p, q)| (p.0 - q.0).dhypot(p.1 - q.1)).sum(),
        hollow: holes > 0,
        pieces,
        faces,
    }
}

/// What of a section is further from each of its sides than the wall there is thick: ∫1, ∫u, ∫v,
/// ∫u², ∫v², ∫uv. Line by line along u, exactly along each.
fn inside(segs: &[((f64, f64), (f64, f64))], walls: &[f64]) -> [f64; 6] {
    let (lo, hi) = segs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (p, q)| (a.min(p.1).min(q.1), b.max(p.1).max(q.1)));
    let least = walls.iter().copied().fold(f64::INFINITY, f64::min).max(1e-6);
    let n = (4.0 * (hi - lo) / least).clamp(24.0, 160.0) as usize;
    let w = (hi - lo) / n as f64;
    let mut out = [0.0; 6];
    // Per line, where it crosses a side, and its stretches in a wall.
    let mut lines: Vec<(Vec<f64>, Vec<(f64, f64)>)> = vec![Default::default(); n];
    for (&(p, q), &r) in segs.iter().zip(walls) {
        let (low, high) = (p.1.min(q.1) - r, p.1.max(q.1) + r);
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let l = (dx * dx + dy * dy).sqrt();
        // (One more either way: rounding.)
        let from = (((low - lo) / w).floor() - 1.0).max(0.0) as usize;
        let to = (((high - lo) / w).ceil() + 1.0).max(0.0) as usize;
        for (k, (cross, wall)) in lines.iter_mut().enumerate().take(to).skip(from) {
            let y = lo + (k as f64 + 0.5) * w;
            if y < low || y > high {
                continue;
            }
            if (p.1 > y) != (q.1 > y) {
                cross.push(p.0 + (q.0 - p.0) * (y - p.1) / (q.1 - p.1));
            }
            // Within r of the segment: one stretch of the line, from its round ends and long sides.
            let (mut a, mut b) = (f64::INFINITY, f64::NEG_INFINITY);
            let mut to = |x: f64| (a, b) = (a.min(x), b.max(x));
            for c in [p, q] {
                let d = r * r - (y - c.1).powi(2);
                if d > 0.0 {
                    to(c.0 - d.sqrt());
                    to(c.0 + d.sqrt());
                }
            }
            if l > 1e-12 && dy.abs() > 1e-12 {
                for side in [r, -r] {
                    let t = (y - (p.1 + side * dx / l)) / dy;
                    if (0.0..=1.0).contains(&t) {
                        to(p.0 - side * dy / l + t * dx);
                    }
                }
            }
            if b > a {
                wall.push((a, b));
            }
        }
    }
    for (k, (cross, wall)) in lines.iter_mut().enumerate() {
        let y = lo + (k as f64 + 0.5) * w;
        cross.sort_by(f64::total_cmp);
        wall.sort_by(|a, b| a.0.total_cmp(&b.0));
        for c in cross.chunks_exact(2) {
            let mut from = c[0];
            for &(a, b) in wall.iter().chain([&(c[1], c[1])]) {
                let to = a.min(c[1]);
                if to > from {
                    let (l, m) = (to - from, (to * to - from * from) / 2.0);
                    let add = [l, m, l * y, (to.powi(3) - from.powi(3)) / 3.0, l * (y * y + w * w / 12.0), m * y];
                    (0..6).for_each(|i| out[i] += w * add[i]);
                }
                from = from.max(b);
                if from >= c[1] {
                    break;
                }
            }
        }
    }
    out
}

/// Loops of segments that enclose material (positive area), joined end to end.
fn count_pieces(segs: &[((f64, f64), (f64, f64))], edges: &[((u32, u32), (u32, u32))]) -> (usize, usize) {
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
    let least = 1e-6 * total.max(1e-12);
    (area.values().filter(|x| **x > least).count(), area.values().filter(|x| **x < -least).count())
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
        let m = part_mesh("part a material PLA {\n  b = box(30, 60, h: 12)\n}\n");
        let s = slice(&m, v3(0.0, -30.0, 0.0), Vec3::Y, Vec3::Z, Vec3::X, 20.0, None);
        assert!((s.area - 360.0).abs() < 1e-6, "{}", s.area);
        // u = z: ∫z² = 30·12³/12 = 4320; v = x: 12·30³/12 = 27000.
        assert!((s.iuu - 4320.0).abs() < 1e-6, "{}", s.iuu);
        assert!((s.ivv - 27000.0).abs() < 1e-6, "{}", s.ivv);
        assert!(s.iuv.abs() < 1e-6);
        assert!((s.centroid.z - 6.0).abs() < 1e-9 && (s.centroid.y - (-10.0)).abs() < 1e-9);
        assert_eq!(s.pieces, 1);
        assert!((s.depth_along((1.0, 0.0)) - 12.0).abs() < 1e-9);
        // A tube: a ring, one piece with a hole; I = π(D⁴ − d⁴)/64.
        let m = part_mesh("part a material PLA {\n  b = tube(od: 20, id: 12, h: 50)\n}\n");
        let s = slice(&m, Vec3::ZERO, Vec3::Z, Vec3::X, Vec3::Y, 25.0, None);
        let want = std::f64::consts::PI * (20f64.powi(4) - 12f64.powi(4)) / 64.0;
        assert!((s.iuu - want).abs() < 0.005 * want, "{} vs {want}", s.iuu);
        assert!((s.area - std::f64::consts::PI * (100.0 - 36.0)).abs() < 0.005 * s.area);
        assert_eq!(s.pieces, 1);
    }

    #[test]
    fn a_sparse_box_and_rod_weigh_their_walls() {
        // 30 wide (x), 12 deep (z), 60 long (y), its layers along z: 0.9 mm at the sides, 0.8 on top.
        let core = Core::new(0.15, [0.0, 0.0, 1.0], 0.9, 0.8).unwrap();
        let k = 1.0 - core.stiff;
        let m = part_mesh("part a material PLA {\n  b = box(30, 60, h: 12)\n}\n");
        let s = slice(&m, v3(0.0, -30.0, 0.0), Vec3::Y, Vec3::Z, Vec3::X, 20.0, Some(&core));
        let (bi, hi) = (28.2, 10.4);
        assert!((s.area - (360.0 - k * bi * hi)).abs() < 1.0, "{}", s.area);
        assert!((s.iuu / (4320.0 - k * bi * hi.powi(3) / 12.0) - 1.0).abs() < 0.02, "{}", s.iuu);
        assert!((s.ivv / (27000.0 - k * hi * bi.powi(3) / 12.0) - 1.0).abs() < 0.02, "{}", s.ivv);
        assert!((s.full - 360.0).abs() < 1e-6 && (s.mass - (360.0 - 0.85 * bi * hi)).abs() < 1.0);
        let m = part_mesh("part a material PLA {\n  b = cylinder(d: 14, h: 50)\n}\n");
        let s = slice(&m, Vec3::ZERO, Vec3::Z, Vec3::X, Vec3::Y, 25.0, Some(&core));
        let want = std::f64::consts::PI / 64.0 * (14f64.powi(4) - k * 12.2f64.powi(4));
        assert!((s.iuu / want - 1.0).abs() < 0.02 && (s.ivv / want - 1.0).abs() < 0.02, "{} {} vs {want}", s.iuu, s.ivv);
        // Thinner than its two walls: solid.
        let m = part_mesh("part a material PLA {\n  b = box(30, 60, h: 1.5)\n}\n");
        let of = |c| slice(&m, v3(0.0, -30.0, 0.0), Vec3::Y, Vec3::Z, Vec3::X, 20.0, c);
        assert_eq!(of(Some(&core)).iuu, of(None).iuu);
    }

    #[test]
    fn two_separate_legs_are_two_pieces() {
        let m = part_mesh("part a material PLA {\n  b = box(40, 10, h: 5)\n  l = add box(5, 10, h: 20) on b.top at {x: -15}\n  r = add box(5, 10, h: 20) on b.top at {x: 15}\n}\n");
        let s = slice(&m, Vec3::ZERO, Vec3::Z, Vec3::X, Vec3::Y, 15.0, None);
        assert_eq!(s.pieces, 2);
        assert!((s.area - 100.0).abs() < 1e-6);
    }
}
