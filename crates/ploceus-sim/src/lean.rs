//! The slanted and round surfaces of a body, each as a whole: how far warm air goes along it, and how steeply
//! it stands.
//!
//! On a grid such a surface is steps, and a step is no surface: air that rises along a leaning plate or round
//! a rod passes all of it, not the few millimetres of a step. Taken by its steps, a plate of 100 mm leaning
//! by 45° was cooled nearly twice as well as it is.

use crate::solidmesh::SolidMesh;
use crate::tetmesh::HashMap;
use ploceus_geom::{Vec3, v3};

/// A slanted or round surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lean {
    /// How far the air goes along it from its lowest place to its highest, mm. (Of what runs on smoothly into
    /// flat faces, a rounded edge, with those: the air comes from them.)
    pub long: f64,
    /// How much of its weight drives the air along it: 1 upright, 0 level; its mean over the surface.
    pub upright: f64,
    /// The area it covers seen from above over the length round that, mm.
    pub size: f64,
    /// The longest it is any way, mm.
    pub reach: f64,
}

/// Flat faces that meet at less than this are one round surface (its cosine, 30°).
const SMOOTH: f64 = 0.866;
/// Triangles this alike lie in one plane (0.26°).
const FLAT: f64 = 0.99999;
/// A flat piece so many times as large as any it runs on into smoothly is a face of its own, and no facet.
const OWN: f64 = 3.0;

/// The slanted and round surfaces of `mesh`, and which of them each triangle is of (`None`: of a flat face
/// that looks along x, y or z).
pub(crate) fn leaning(mesh: &SolidMesh) -> (Vec<Lean>, Vec<Option<u16>>) {
    let tris: Vec<[Vec3; 3]> = mesh.triangles.iter().map(|t| t.map(|i| mesh.positions[i as usize])).collect();
    let area2: Vec<Vec3> = tris.iter().map(|[a, b, c]| (*b - *a).cross(*c - *a)).collect();
    let n: Vec<Vec3> = area2.iter().map(|v| if v.length() > 1e-12 { *v * (1.0 / v.length()) } else { Vec3::ZERO }).collect();
    let aligned = |v: Vec3| v.x.abs().max(v.y.abs()).max(v.z.abs()) > FLAT;
    if n.iter().all(|v| aligned(*v) || *v == Vec3::ZERO) {
        return (Vec::new(), vec![None; tris.len()]);
    }
    // (Faces need not share their corners.)
    let key = |p: Vec3| [p.x, p.y, p.z].map(|x| (x * 1e5).round() as i64);
    let mut met: HashMap<([i64; 3], [i64; 3]), Vec<u32>> = HashMap::default();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
            met.entry((a.min(b), a.max(b))).or_default().push(i as u32);
        }
    }
    // Which triangles run on into which, and how much alike the two lie.
    let mut beside: Vec<(u32, u32, f64)> = met.values().flat_map(|v| v.iter().enumerate().flat_map(|(k, &a)| v[k + 1..].iter().map(move |&b| (a.min(b), a.max(b))))).map(|(a, b)| (a, b, n[a as usize].dot(n[b as usize]))).filter(|t| t.2 > SMOOTH).collect();
    beside.sort_unstable_by_key(|t| (t.0, t.1));
    let flat = joined(tris.len(), beside.iter().filter(|t| t.2 > FLAT).map(|t| (t.0, t.1)));
    let mut area = vec![0.0; tris.len()];
    flat.iter().zip(&area2).for_each(|(&f, v)| area[f as usize] += 0.5 * v.length());
    let mut most = vec![0.0f64; tris.len()];
    for &(a, b, _) in &beside {
        let (a, b) = (flat[a as usize] as usize, flat[b as usize] as usize);
        if a != b {
            most[a] = most[a].max(area[b]);
            most[b] = most[b].max(area[a]);
        }
    }
    let own = |t: u32| { let f = flat[t as usize] as usize; area[f] > OWN * most[f] };
    let round = joined(tris.len(), beside.iter().filter(|t| t.2 > FLAT || !own(t.0) && !own(t.1)).map(|t| (t.0, t.1)));
    // (With the flat faces it runs on into.)
    let mut with: Vec<(u32, u32)> = beside.iter().filter(|t| own(t.0) != own(t.1)).map(|t| if own(t.0) { (round[t.1 as usize], round[t.0 as usize]) } else { (round[t.0 as usize], round[t.1 as usize]) }).collect();
    with.sort_unstable();
    with.dedup();
    let mut sums = vec![Sum::default(); tris.len()];
    for (i, t) in tris.iter().enumerate() {
        sums[round[i] as usize].add(t, 0.5 * area2[i].length(), (1.0 - n[i].z * n[i].z).max(0.0).sqrt());
    }
    let mut out: Vec<Lean> = Vec::new();
    let mut which: Vec<Option<u16>> = vec![None; tris.len()];
    let mut named = vec![None; tris.len()];
    for i in 0..tris.len() {
        let r = round[i] as usize;
        if n[i] == Vec3::ZERO || own(i as u32) && aligned(n[i]) {
            continue;
        }
        if named[r].is_none() && out.len() < usize::from(u16::MAX) - 1 {
            let (s, mut all) = (sums[r], sums[r]);
            with[with.partition_point(|w| (w.0 as usize) < r)..].iter().take_while(|w| w.0 as usize == r).for_each(|w| all.join(&sums[w.1 as usize]));
            let d = all.hi - all.lo;
            // (All of the surface over what of it stands upright: so much longer than it is high is the way along it.)
            let long = if all.stands > 1e-3 * all.area { d.z * all.area / all.stands } else { d.x.max(d.y) };
            let e = s.hi - s.lo;
            named[r] = Some(out.len() as u16);
            out.push(Lean { long: long.min(d.x + d.y + d.z), upright: s.stands / s.area.max(1e-12), size: e.x * e.y / (2.0 * (e.x + e.y)).max(1e-9), reach: d.x.max(d.y).max(d.z) });
        }
        which[i] = named[r];
    }
    (out, which)
}

#[derive(Clone, Copy)]
struct Sum {
    area: f64,
    stands: f64,
    lo: Vec3,
    hi: Vec3,
}

impl Default for Sum {
    fn default() -> Sum {
        Sum { area: 0.0, stands: 0.0, lo: v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), hi: v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY) }
    }
}

impl Sum {
    fn add(&mut self, t: &[Vec3; 3], area: f64, upright: f64) {
        self.area += area;
        self.stands += area * upright;
        t.iter().for_each(|p| (self.lo, self.hi) = (self.lo.min(*p), self.hi.max(*p)));
    }
    fn join(&mut self, o: &Sum) {
        (self.area, self.stands) = (self.area + o.area, self.stands + o.stands);
        (self.lo, self.hi) = (self.lo.min(o.lo), self.hi.max(o.hi));
    }
}

/// The first of each group that `pairs` join, for each of `n`.
fn joined(n: usize, pairs: impl Iterator<Item = (u32, u32)>) -> Vec<u32> {
    let mut of: Vec<u32> = (0..n as u32).collect();
    fn first(of: &mut [u32], mut a: u32) -> u32 {
        while of[a as usize] != a {
            of[a as usize] = of[of[a as usize] as usize];
            a = of[a as usize];
        }
        a
    }
    for (a, b) in pairs {
        let (a, b) = (first(&mut of, a), first(&mut of, b));
        of[a.max(b) as usize] = a.min(b);
    }
    (0..n as u32).map(|i| first(&mut of, i)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::math::Math;

    /// A prism of `ring` (y, z), counter-clockwise seen from +x, `long` along x.
    fn prism(ring: &[(f64, f64)], long: f64) -> SolidMesh {
        let n = ring.len() as u32;
        let at = |x: f64| ring.iter().map(move |r| v3(x, r.0, r.1));
        let mut t: Vec<[u32; 3]> = Vec::new();
        for i in 0..n {
            let j = (i + 1) % n;
            t.extend([[i, i + n, j], [j, i + n, j + n]]);
            if i > 1 {
                t.extend([[0, i, i - 1], [n, n + i - 1, n + i]]);
            }
        }
        SolidMesh::new(at(0.0).chain(at(long)).collect(), t)
    }

    /// Air goes half way round a lying rod, a leaning plate's whole length, and what looks along an axis is
    /// neither. (A plate of 100 by 4 mm, 60 wide, leaning by 45°.)
    #[test]
    fn slanted_and_round_surfaces_are_taken_whole() {
        let turn = |a: f64, r: f64| (r * a.dcos(), r * a.dsin());
        let ring: Vec<(f64, f64)> = (0..48).map(|k| turn(f64::from(k) * std::f64::consts::TAU / 48.0, 25.0)).collect();
        let (l, which) = leaning(&prism(&ring, 150.0));
        assert_eq!(l.len(), 1);
        assert!((l[0].long - 78.5).abs() < 1.0 && (l[0].upright - 0.637).abs() < 0.01, "{l:?}");
        assert_eq!(which.iter().filter(|w| w.is_none()).count(), 2 * 46);
        let s = 0.5f64.sqrt();
        let put = |a: f64, b: f64| ((a - b) * s, (a + b) * s);
        let (l, which) = leaning(&prism(&[put(0.0, 0.0), put(100.0, 0.0), put(100.0, 4.0), put(0.0, 4.0)], 60.0));
        assert_eq!(l.len(), 4);
        assert!(l.iter().filter(|l| (l.long - 100.0).abs() < 0.1 && (l.upright - s).abs() < 1e-6).count() == 2, "{l:?}");
        assert_eq!(which.iter().filter(|w| w.is_none()).count(), 4);
        assert!(leaning(&prism(&[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)], 60.0)).0.is_empty());
    }
}
