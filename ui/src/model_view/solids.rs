//! The parts as things that can be in the way: what a line from the eye comes to first, and whether
//! there is anything before it gets to a place. Each part's triangles are put in boxes in boxes, so
//! that it can be asked for all along a line while the view turns.

use glam::{Quat, Vec3};

use super::PickPart;

struct Node {
    lo: Vec3,
    hi: Vec3,
    /// Its triangles, from the first on; or where the second of its two boxes is (`many` 0: the first
    /// is the next one).
    at: u32,
    many: u32,
}

struct Tree {
    nodes: Vec<Node>,
    /// With the face that each is of.
    tris: Vec<([Vec3; 3], u32)>,
}

impl Tree {
    fn new(mut tris: Vec<([Vec3; 3], u32)>) -> Self {
        let mut nodes = vec![];
        let n = tris.len();
        if n > 0 {
            Self::split(&mut nodes, &mut tris, 0, n);
        }
        Self { nodes, tris }
    }

    fn split(nodes: &mut Vec<Node>, tris: &mut [([Vec3; 3], u32)], from: usize, to: usize) {
        let on = || tris[from..to].iter().flat_map(|t| t.0);
        let (lo, hi) = (on().reduce(Vec3::min).unwrap_or_default(), on().reduce(Vec3::max).unwrap_or_default());
        let me = nodes.len();
        nodes.push(Node { lo, hi, at: from as u32, many: (to - from) as u32 });
        if to - from <= 6 {
            return;
        }
        // (Half of them on each side, along the way it is longest.)
        let d = hi - lo;
        let k = if d.x >= d.y && d.x >= d.z { 0 } else if d.y >= d.z { 1 } else { 2 };
        let mid = (from + to) / 2;
        let of = |t: &([Vec3; 3], u32)| t.0[0][k] + t.0[1][k] + t.0[2][k];
        tris[from..to].select_nth_unstable_by(mid - from, |a, b| of(a).total_cmp(&of(b)));
        Self::split(nodes, tris, from, mid);
        nodes[me].many = 0;
        nodes[me].at = nodes.len() as u32;
        Self::split(nodes, tris, mid, to);
    }

    /// Everything a line from `o` along `d` goes through, up to `far` times that; in no order. `take`
    /// says how far to go on looking.
    fn each(&self, o: Vec3, d: Vec3, mut far: f32, take: &mut dyn FnMut(f32, u32) -> f32) {
        let inv = d.recip();
        let mut next = vec![];
        if !self.nodes.is_empty() {
            next.push(0);
        }
        while let Some(i) = next.pop() {
            let n = &self.nodes[i];
            let (a, b) = ((n.lo - o) * inv, (n.hi - o) * inv);
            // (`min` and `max` leave out what is not a number: a line in the plane of a side.)
            let (near, end) = (a.min(b).max_element().max(0.0), a.max(b).min_element().min(far));
            if near > end + 1e-6 {
                continue;
            }
            if n.many == 0 {
                next.push(n.at as usize);
                next.push(i + 1);
                continue;
            }
            for (t, face) in &self.tris[n.at as usize..(n.at + n.many) as usize] {
                let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
                let p = d.cross(e2);
                let det = e1.dot(p);
                if det == 0.0 {
                    continue;
                }
                let s = o - t[0];
                let u = s.dot(p) / det;
                let q = s.cross(e1);
                let v = d.dot(q) / det;
                let at = e2.dot(q) / det;
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && at > 0.0 && at <= far {
                    far = take(at, *face);
                }
            }
        }
    }
}

/// The parts of a design.
pub(super) struct Solids(Vec<(&'static str, bool, Tree)>);

/// Where they are, which there are, and what is cut off.
pub(super) struct Stand<'a> {
    pub place: &'a dyn Fn(&str) -> (Quat, Vec3),
    pub there: &'a dyn Fn(&str) -> bool,
    pub clip: Option<(Vec3, f32)>,
}

impl Solids {
    pub fn new(picks: &[PickPart]) -> Self {
        Self(picks.iter().map(|p| (p.name, p.reference, Tree::new(p.tris.iter().copied().zip(p.face.iter().copied()).collect()))).collect())
    }

    /// What a line from `o` comes to first, and how far off. Of what is only there for reference (it
    /// is seen through), only where there is nothing else.
    pub fn first(&self, s: &Stand, o: Vec3, d: Vec3) -> Option<(&'static str, u32, f32)> {
        [false, true].into_iter().find_map(|reference| {
            let mut best: Option<(&'static str, u32, f32)> = None;
            for (name, _, tree) in self.0.iter().filter(|p| p.1 == reference && (s.there)(p.0)) {
                let (q, off) = (s.place)(name);
                let back = q.inverse();
                tree.each(back * (o - off), back * d, best.map_or(f32::MAX, |b| b.2), &mut |at, face| {
                    if s.clip.is_none_or(|(n, k)| (o + d * at).dot(n) <= k) && best.is_none_or(|b| at < b.2) {
                        best = Some((name, face, at));
                    }
                    best.map_or(f32::MAX, |b| b.2)
                });
            }
            best
        })
    }

    /// Something is before `p` as it is seen from `eye`, by more than `slack` mm.
    pub fn hide(&self, s: &Stand, eye: Vec3, p: Vec3, slack: f32) -> bool {
        let d = p - eye;
        let far = 1.0 - slack / d.length().max(1e-3);
        self.0.iter().filter(|part| !part.1 && (s.there)(part.0)).any(|(name, _, tree)| {
            let (q, off) = (s.place)(name);
            let back = q.inverse();
            let mut hit = false;
            tree.each(back * (eye - off), back * d, far, &mut |at, _| {
                hit |= s.clip.is_none_or(|(n, k)| (eye + d * at).dot(n) <= k);
                if hit { 0.0 } else { far }
            });
            hit
        })
    }

    /// The part `p` is inside of, but for `not`.
    pub fn inside(&self, s: &Stand, p: Vec3, not: &str) -> bool {
        // (Any way will do: one that is not along anything.)
        let d = Vec3::new(0.137, 0.291, 0.947);
        self.0.iter().filter(|part| !part.1 && part.0 != not && (s.there)(part.0)).any(|(name, _, tree)| {
            let (q, off) = (s.place)(name);
            let back = q.inverse();
            let mut n = 0;
            tree.each(back * (p - off), back * d, f32::MAX, &mut |_, _| { n += 1; f32::MAX });
            n % 2 == 1
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    #[test]
    fn what_is_in_the_way_is_what_going_through_all_of_it_finds() {
        let b = crate::real::build("part a material PLA {\n  body = box(40, 20, h: 5)\n  hole = cut hole(d: 6) on body.top at {x: 10} through\n}\npart b material PLA {\n  post = cylinder(d: 4, h: 30) at {x: 10}\n}\n", std::path::Path::new("solids.weave"));
        assert_eq!(b.errors, 0, "{}", b.digest);
        let picks: Vec<PickPart> = b.parts.iter().map(|p| PickPart { core: vec![], name: p.name, reference: false, tris: p.tris.clone(), face: p.tri_face.clone() }).collect();
        let solids = Solids::new(&picks);
        let s = Stand { place: &|_| (Quat::IDENTITY, Vec3::ZERO), there: &|_| true, clip: None };
        let eye = vec3(60.0, -80.0, 70.0);
        for i in 0..400 {
            let to = vec3((i % 20) as f32 * 2.3 - 22.0, (i / 20) as f32 * 1.3 - 12.0, 2.0);
            let d = (to - eye).normalize();
            let (a, b) = (solids.first(&s, eye, d), super::super::pick(&picks, &[], &[], |_| true, |_| false, None, eye, d));
            assert!(a.is_some() == b.is_some() && a.zip(b).is_none_or(|(a, b)| a.0 == b.0 && (a.2 - b.2).abs() < 1e-3), "{a:?} {b:?}");
        }
        let top = b.part("a").unwrap().hi.z;
        assert!(solids.inside(&s, vec3(-5.0, 0.0, top - 1.0), "b") && !solids.inside(&s, vec3(-5.0, 0.0, top - 1.0), "a") && !solids.inside(&s, vec3(-5.0, 0.0, top + 1.0), ""));
        // Behind the post, and before it.
        assert!(solids.hide(&s, vec3(10.0, -50.0, 20.0), vec3(10.0, 8.0, 20.0), 0.1));
        assert!(!solids.hide(&s, vec3(10.0, -50.0, 20.0), vec3(10.0, -2.0, 20.0), 0.1));
    }
}
