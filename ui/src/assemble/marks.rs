//! Where glue goes in a step: the patch of one part that another lies on, as it is drawn there.

use glam::Vec3;
use ploceus_eval::guide::{Guide, Item};

use crate::real::{Build, Part};

/// A patch on part `on` where `part` goes.
pub struct Mark {
    pub on: &'static str,
    pub part: &'static str,
    pub tris: Vec<[Vec3; 3]>,
    /// Out of `on`.
    pub out: Vec3,
    pub mid: Vec3,
}

/// Those of each step.
pub fn marks(b: &Build, guide: &Guide, names: &[&'static str]) -> Vec<Vec<Mark>> {
    let one = |&(a, c): &(usize, usize)| lies(b.part(names.get(a)?)?, b.part(names.get(c)?)?);
    guide.stages.iter().map(|s| s.glued.iter().flat_map(|g| &g.pairs).filter_map(one).collect()).collect()
}

/// Whether part `i` of the design is one that is stuck on in a step.
pub fn stuck_on(s: &ploceus_eval::guide::Stage, it: Item) -> bool {
    matches!(it, Item::Part(i) if s.glued.iter().any(|g| g.pairs.iter().any(|p| p.0 == i)))
}

/// Where `a` lies on `b`.
fn lies(a: &Part, b: &Part) -> Option<Mark> {
    let near = |q: &[Vec3; 3]| {
        let (lo, hi) = (q[0].min(q[1]).min(q[2]), q[0].max(q[1]).max(q[2]));
        lo.cmple(a.hi + 1.0).all() && hi.cmpge(a.lo - 1.0).all()
    };
    let face = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
    let host: Vec<([Vec3; 3], Vec3)> = b.tris.iter().filter(|t| near(t)).map(|t| (*t, face(t))).collect();
    let fine = ((a.hi - a.lo).length() / 14.0).max(0.4);
    let lift = 0.08 + 0.002 * (a.hi - a.lo).length();
    // (Close by: a peg has room round it in its hole.)
    for far in [0.12, 0.6] {
        let (mut tris, mut out) = (vec![], Vec3::ZERO);
        for t in &a.tris {
            let n = face(t);
            let facing: Vec<_> = host.iter().filter(|(_, m)| m.dot(n) < -0.9).collect();
            if n == Vec3::ZERO || facing.is_empty() || !close(t, &facing, far) {
                continue;
            }
            for s in split(*t, fine) {
                let c = (s[0] + s[1] + s[2]) / 3.0;
                if let Some((_, m)) = facing.iter().find(|(q, m)| (c - q[0]).dot(*m).abs() < far && inside(c, q, *m)) {
                    // (Just over the face, to be seen on it.)
                    tris.push(s.map(|v| v + *m * lift));
                    out += *m * (s[1] - s[0]).cross(s[2] - s[0]).length();
                }
            }
        }
        if !tris.is_empty() {
            let mid = tris.iter().flatten().sum::<Vec3>() / (tris.len() * 3) as f32;
            return Some(Mark { on: b.name, part: a.name, tris, out: out.normalize_or(Vec3::Z), mid });
        }
    }
    None
}

/// Whether the plane of a triangle is that of any of these.
fn close(t: &[Vec3; 3], of: &[&([Vec3; 3], Vec3)], far: f32) -> bool {
    of.iter().any(|(q, m)| {
        let d = t.map(|v| (v - q[0]).dot(*m));
        d.iter().cloned().fold(f32::MAX, f32::min) < far && d.iter().cloned().fold(f32::MIN, f32::max) > -far
    })
}

fn inside(p: Vec3, t: &[Vec3; 3], n: Vec3) -> bool {
    (0..3).all(|i| (t[(i + 1) % 3] - t[i]).cross(p - t[i]).dot(n) >= -1e-3)
}

/// In pieces no side of which is longer than `most`, but never in very many.
fn split(t: [Vec3; 3], most: f32) -> Vec<[Vec3; 3]> {
    let (mut todo, mut out) = (vec![t], vec![]);
    while let Some(t) = todo.pop() {
        let len = |i: usize| t[i].distance(t[(i + 1) % 3]);
        let i = (0..3).max_by(|a, b| len(*a).total_cmp(&len(*b))).unwrap();
        if len(i) <= most || todo.len() + out.len() > 3000 {
            out.push(t);
            continue;
        }
        let (a, b, c) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
        let m = (a + b) / 2.0;
        todo.extend([[a, m, c], [m, b, c]]);
    }
    out
}

/// A patch in stripes: each piece of it, and whether it is of a dark one.
pub fn stripes(m: &Mark) -> Vec<([Vec3; 3], bool)> {
    // Across the patch, level as it is seen.
    let along = if m.out.z.abs() > 0.8 { glam::vec3(1.0, 1.0, 0.0).normalize() } else { (Vec3::Z + 0.35 * m.out.cross(Vec3::Z)).normalize() };
    let (lo, hi) = m.tris.iter().flatten().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v.dot(along)), hi.max(v.dot(along))));
    let wide = ((hi - lo) / 15.0).max(0.05);
    let mut out = vec![];
    for t in &m.tris {
        let d = t.map(|v| (v.dot(along) - lo) / wide);
        let from = d.iter().cloned().fold(f32::MAX, f32::min).floor() as i32;
        let to = d.iter().cloned().fold(f32::MIN, f32::max).ceil() as i32;
        for k in from..to.max(from + 1) {
            let mut poly = t.to_vec();
            for (at, sign) in [(k as f32, 1.0), (k as f32 + 1.0, -1.0)] {
                let of = |v: Vec3| ((v.dot(along) - lo) / wide - at) * sign;
                let mut next = vec![];
                for i in 0..poly.len() {
                    let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                    let (x, y) = (of(a), of(b));
                    if x >= 0.0 {
                        next.push(a);
                    }
                    if (x < 0.0) != (y < 0.0) {
                        next.push(a + (b - a) * (x / (x - y)));
                    }
                }
                poly = next;
            }
            out.extend((1..poly.len().saturating_sub(1)).map(|i| ([poly[0], poly[i], poly[i + 1]], k % 2 == 0)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glue_is_marked_where_one_part_lies_on_the_other() {
        let b = crate::real::build("part wall material PLA { b = box(60, 60, h: 6) }\npart plate material PLA { b = box(20, 10, h: 3) at {x: 8, z: 6} }\npart pin material PLA { b = cylinder(d: 5, h: 9) at {x: -20, z: 6} }\nglue plate to wall with superglue\nglue pin to wall with superglue\n", std::path::Path::new("p.weave"));
        assert_eq!(b.errors, 0, "{}", b.digest);
        let p = super::super::plan::make(&b).unwrap();
        let all: Vec<&Mark> = p.marks.iter().flatten().collect();
        assert_eq!(all.len(), 2);
        for m in all {
            let area = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0;
            let whole: f32 = m.tris.iter().map(area).sum();
            let want = if m.part == "plate" { 200.0 } else { 19.6 };
            assert_eq!(m.on, "wall");
            assert!((whole - want).abs() < want * 0.03 && m.out.z > 0.99 && m.mid.z > 6.05 && m.mid.z < 6.2, "{whole} {}", m.mid);
            let s = stripes(m);
            assert!((s.iter().map(|s| area(&s.0)).sum::<f32>() - whole).abs() < whole * 0.01);
            assert!(s.iter().any(|s| s.1) && s.iter().any(|s| !s.1));
        }
    }
}
