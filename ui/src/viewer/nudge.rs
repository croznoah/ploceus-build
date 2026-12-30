//! What is dragged goes with the pointer at once, before it is built there: its sides are drawn as
//! far on as the pointer is from where the build on screen has them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use glam::Vec3;

use super::morph::{Bent, Spot, spot};
use super::{LineVertex, TriVertex, buffer, wgpu};
use crate::real::Part;

/// How far something is on its way.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    /// As the part is built.
    By(Vec3),
    /// Round: its radius is this much more.
    Wider(f32),
}

impl Way {
    pub fn none(&self) -> bool {
        match self {
            Way::By(d) => d.length() < 1e-4,
            Way::Wider(r) => r.abs() < 1e-4,
        }
    }
}

/// Sides of a part that are on their way, and how far.
#[derive(Clone, PartialEq, Debug)]
pub struct Nudge {
    pub part: &'static str,
    pub faces: Vec<u32>,
    pub by: Way,
    /// It is a side that is pulled: what it meets goes with it, longer or shorter. (What is moved
    /// takes along only the flat sides it slides over.)
    pub pulls: bool,
}

/// What a point does.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Goes {
    Not,
    /// It is on what is dragged.
    Along,
    /// It is of the side `.0`, where that meets what is dragged (`.1` of `Held::mine`).
    With(u32, u32),
    /// It is of the side `.0` of what is dragged, where that meets others (`.1` of `Held::others`).
    Meets(u32, u32),
}

/// The points of a part, by what each does.
pub(super) struct Held {
    corners: Vec<[Goes; 3]>,
    others: Vec<Vec<u32>>,
    /// The side that is dragged there.
    mine: Vec<u32>,
    own: HashSet<u32>,
    /// What each of those is round about: a point and which way.
    axes: HashMap<u32, (Vec3, Vec3)>,
}

/// What a round side is about: a point of its axis, and which way that goes.
pub fn axis(p: &Part, face: u32) -> Option<(Vec3, Vec3)> {
    let f = p.faces.get(face as usize).filter(|f| f.surface == "cylinder")?;
    f.radius?;
    let &(_, first, k) = p.face_ranges.iter().find(|x| x.0 == face)?;
    let on = first as usize..(first + k) as usize;
    let all: Vec<(Vec3, Vec3)> = p.tris[on.clone()].iter().flatten().copied().zip(p.normals[on].iter().flatten().copied()).collect();
    let n = all.first()?.1;
    // (Square to all of its normals.)
    let other = all.iter().min_by(|a, b| a.1.dot(n).abs().total_cmp(&b.1.dot(n).abs()))?;
    let d = n.cross(other.1).try_normalize()?;
    let d = if d[(0..3).max_by(|a, b| d[*a].abs().total_cmp(&d[*b].abs())).unwrap_or(2)] < 0.0 { -d } else { d };
    // The circle its points are on, seen along that. (Its normals are only nearly those it has.)
    let (x, y) = (n, d.cross(n));
    let mid = all.iter().map(|v| v.0).sum::<Vec3>() / all.len() as f32;
    let (mut a, mut b) = ([0.0f64; 5], [0.0f64; 3]);
    for (v, _) in &all {
        let (u, w) = ((*v - mid).dot(x) as f64, (*v - mid).dot(y) as f64);
        let q = u * u + w * w;
        [u * u, u * w, w * w, u, w].into_iter().zip(&mut a).for_each(|(v, a)| *a += v);
        [u * q, w * q, q].into_iter().zip(&mut b).for_each(|(v, b)| *b += v);
    }
    let (k, det) = (all.len() as f64, |m: [[f64; 3]; 3]| glam::DMat3::from_cols_array_2d(&m).determinant());
    let (c0, c1, c2) = ([a[0], a[1], a[3]], [a[1], a[2], a[4]], [a[3], a[4], k]);
    let whole = det([c0, c1, c2]);
    if whole.abs() < 1e-9 {
        return None;
    }
    let (u, w) = (det([b, c1, c2]) / whole / 2.0, det([c0, b, c2]) / whole / 2.0);
    let c = mid + x * u as f32 + y * w as f32;
    let c = c - d * c.dot(d);
    Some((c, d))
}

/// It goes all the way round.
pub fn round(p: &Part, face: u32) -> bool {
    let Some(&(_, first, k)) = p.face_ranges.iter().find(|x| x.0 == face) else { return false };
    let on = first as usize..(first + k) as usize;
    let (sum, all) = p.tris[on.clone()].iter().zip(&p.normals[on]).fold((Vec3::ZERO, 0.0), |(s, a), (t, n)| {
        let area = (t[1] - t[0]).cross(t[2] - t[0]).length();
        (s + (n[0] + n[1] + n[2]) / 3.0 * area, a + area)
    });
    all > 0.0 && sum.length() < 0.2 * all
}

impl Held {
    pub fn of(p: &Part, faces: &[u32]) -> Self {
        let own: HashSet<u32> = faces.iter().copied().collect();
        let on: HashSet<Spot> = p.tris.iter().zip(&p.tri_face).filter(|(_, f)| own.contains(f)).flat_map(|(t, _)| t.map(spot)).collect();
        // Where the two meet, and the sides there that are not dragged.
        let (mut at, mut others): (HashMap<Spot, u32>, Vec<Vec<u32>>) = Default::default();
        let whose: HashMap<Spot, u32> = p.tris.iter().zip(&p.tri_face).filter(|(_, f)| own.contains(f)).flat_map(|(t, f)| t.map(|v| (spot(v), *f))).collect();
        let mut mine = vec![];
        for (t, f) in p.tris.iter().zip(&p.tri_face).filter(|(_, f)| !own.contains(f)) {
            for v in t.map(spot).into_iter().filter(|v| on.contains(v)) {
                let i = *at.entry(v).or_insert_with(|| {
                    others.push(vec![]);
                    mine.push(whose[&v]);
                    others.len() as u32 - 1
                });
                let there = &mut others[i as usize];
                if !there.contains(f) {
                    there.push(*f);
                }
            }
        }
        let goes = |v: Vec3, f: u32| match (own.contains(&f), at.get(&spot(v))) {
            (true, None) => Goes::Along,
            (true, Some(i)) => Goes::Meets(f, *i),
            (false, None) => Goes::Not,
            (false, Some(i)) => Goes::With(f, *i),
        };
        let axes = own.iter().filter_map(|f| Some((*f, axis(p, *f)?))).collect();
        Self { corners: p.tris.iter().zip(&p.tri_face).map(|(t, f)| t.map(|v| goes(v, *f))).collect(), others, mine, own, axes }
    }

    /// Where a point of the side `f`, that is dragged, goes.
    fn gone(&self, v: Vec3, f: u32, by: Way) -> Vec3 {
        match by {
            Way::By(d) => v + d,
            Way::Wider(r) => self.axes.get(&f).map_or(v, |(c, d)| {
                let out = v - *c;
                v + (out - *d * out.dot(*d)).normalize_or_zero() * r
            }),
        }
    }

    /// The triangles and edges of `p` with the nudge.
    fn moved(&self, p: &Part, n: &Nudge) -> (Vec<[Vec3; 3]>, Vec<[Vec3; 2]>) {
        let way = if let Way::By(d) = n.by { d.normalize_or_zero() } else { Vec3::ZERO };
        // (A side that goes along itself is as it was, but for its outline: a flat one, or the wall of
        // a round peg that is lifted.)
        let slides: HashMap<u32, bool> = p.face_ranges.iter().map(|&(f, first, k)| (f, p.normals[first as usize..(first + k) as usize].iter().flatten().all(|n| n.dot(way).abs() < 0.01))).collect();
        let slides = |f: u32| slides.get(&f).copied().unwrap_or(false);
        // Where a side `f` that is dragged meets `g`: that lets it by, or `f` is only more or less
        // covered by it; else it goes, and is off it.
        let goes = |f: u32, g: u32| n.pulls || slides(g) || !slides(f);
        let tris = p.tris.iter().zip(&self.corners).zip(&p.tri_face).map(|((t, on), face)| {
            std::array::from_fn(|i| {
                let (go, f) = match on[i] {
                    Goes::Not => (false, 0),
                    Goes::Along => (true, *face),
                    Goes::With(g, o) => (n.pulls || slides(g), self.mine[o as usize]),
                    Goes::Meets(f, o) => (self.others[o as usize].iter().all(|g| goes(f, *g)), f),
                };
                if go { self.gone(t[i], f, n.by) } else { t[i] }
            })
        });
        let line = |f: &[u32; 2]| match f.map(|f| self.own.contains(&f)) {
            [true, true] => true,
            [true, false] => goes(f[0], f[1]),
            [false, true] => goes(f[1], f[0]),
            _ => false,
        };
        // (Of a side that is pulled, what runs out from it is longer by that.)
        let lines: Vec<bool> = p.edge_faces.iter().map(line).collect();
        let mine = |f: &[u32; 2]| if self.own.contains(&f[0]) { f[0] } else { f[1] };
        let ends: HashMap<Spot, u32> = if n.pulls { p.edges.iter().zip(&lines).zip(&p.edge_faces).filter(|e| *e.0.1).flat_map(|((e, _), f)| e.map(|v| (spot(v), mine(f)))).collect() } else { HashMap::new() };
        let edges = p.edges.iter().zip(&lines).zip(&p.edge_faces).map(|((e, own), f)| e.map(|v| match if *own { Some(mine(f)) } else { ends.get(&spot(v)).copied() } {
            Some(f) => self.gone(v, f, n.by),
            None => v,
        }));
        (tris.collect(), edges.collect())
    }

    pub fn bent(&self, device: &wgpu::Device, p: &Part, n: &Nudge, looks: impl Fn(u32) -> [f32; 4], ink: [f32; 4]) -> Bent {
        let (tris, edges) = self.moved(p, n);
        let mut verts: Vec<TriVertex> = Vec::with_capacity(tris.len() * 3);
        for &(face, first, k) in &p.face_ranges {
            let (color, on) = (looks(face), first as usize..(first + k) as usize);
            let of = tris[on.clone()].iter().flatten().zip(p.normals[on].iter().flatten());
            verts.extend(of.map(|(p, n)| TriVertex { pos: p.to_array(), normal: n.to_array(), color }));
        }
        let lines: Vec<LineVertex> = edges.iter().flatten().map(|v| LineVertex { pos: v.to_array(), color: ink }).collect();
        let faces = p.face_ranges.iter().map(|&(f, first, n)| (f, first * 3, n * 3)).collect();
        Bent { tri_n: verts.len() as u32, faces, tris: buffer(device, &verts), lines: buffer(device, &lines), edges: Arc::new(edges), open: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    fn part(body: &str) -> Part {
        crate::real::sketch(&format!("part a material PLA {{\n  {body}\n}}\n"), None).parts.remove(0)
    }

    fn faces(p: &Part, feature: &str, role: Option<&str>) -> Vec<u32> {
        (0..p.faces.len() as u32).filter(|f| p.faces[*f as usize].feature == feature && role.is_none_or(|r| p.faces[*f as usize].role == r)).collect()
    }

    fn nudged(p: &Part, faces: Vec<u32>, by: Vec3, pulls: bool) -> (Vec<[Vec3; 3]>, Vec<[Vec3; 2]>) {
        let n = Nudge { part: p.name, faces, by: Way::By(by), pulls };
        Held::of(p, &n.faces).moved(p, &n)
    }

    /// How much is within it.
    fn volume(tris: &[[Vec3; 3]]) -> f32 {
        tris.iter().map(|[a, b, c]| a.dot(b.cross(*c)) / 6.0).sum()
    }

    #[test]
    fn a_hole_that_is_dragged_is_where_it_will_be_built() {
        let at = |x: i32| part(&format!("body = box(40, 30, h: 10)\n  hole = cut hole(d: 6, depth: 4) on body.top at {{x: {x}}}"));
        let (a, b) = (at(0), at(5));
        let (tris, edges) = nudged(&a, faces(&a, "hole", None), vec3(5.0, 0.0, 0.0), false);
        // (All of it is closed, with as much in it as there will be.)
        assert!((volume(&tris) - volume(&b.tris)).abs() < 0.5, "{} {}", volume(&tris), volume(&b.tris));
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        let mid = |e: &[[Vec3; 2]]| e.iter().flatten().map(|v| v.x).sum::<f32>() / e.len() as f32 / 2.0;
        assert!(near(mid(&edges), mid(&b.edges)));
    }

    #[test]
    fn a_hole_that_is_pulled_wider_is_as_it_will_be_built() {
        for (hole, r) in [("hole = cut hole(d: D, depth: 4) on body.top at {x: 5}", 1.5), ("hole = cut hole(d: D) on body.top at row(3, 10) through", 1.0), ("peg = add cylinder(d: D, h: 5) on body.side(+x)", -1.0)] {
            let of = |d: f32| part(&format!("body = box(40, 30, h: 10)\n  {}", hole.replace('D', &format!("{d}"))));
            let (a, b) = (of(6.0), of(6.0 + 2.0 * r));
            let faces: Vec<u32> = (0..a.faces.len() as u32).filter(|f| a.faces[*f as usize].surface == "cylinder").collect();
            assert!(faces.iter().all(|f| round(&a, *f) && axis(&a, *f).is_some()));
            let n = Nudge { part: a.name, by: Way::Wider(r), pulls: true, faces };
            let (tris, _) = Held::of(&a, &n.faces).moved(&a, &n);
            assert!((volume(&tris) - volume(&b.tris)).abs() < 0.01 * volume(&b.tris), "{hole}: {} {}", volume(&tris), volume(&b.tris));
        }
    }

    #[test]
    fn a_side_that_is_pulled_takes_its_walls_along() {
        let of = |h: i32| part(&format!("body = box(40, 30, h: {h})"));
        let (a, b) = (of(10), of(17));
        let (tris, edges) = nudged(&a, faces(&a, "body", Some("top")), vec3(0.0, 0.0, 7.0), true);
        assert!((volume(&tris) - volume(&b.tris)).abs() < 0.5);
        let long = |e: &[[Vec3; 2]]| e.iter().map(|[a, b]| a.distance(*b)).sum::<f32>();
        assert!((long(&edges) - long(&b.edges)).abs() < 1e-2);
    }

    #[test]
    fn what_slides_out_from_under_something_leaves_no_gap() {
        let at = |x: i32| part(&format!("body = cylinder(d: 14, h: 20)\n  foot = add cylinder(d: 20, h: 6) at {{x: {x}, y: 0, z: -6}}"));
        let (a, b) = (at(1), at(3));
        let (tris, _) = nudged(&a, faces(&a, "foot", None), vec3(2.0, 0.0, 0.0), false);
        assert!((volume(&tris) - volume(&b.tris)).abs() < 1.0, "{} {}", volume(&tris), volume(&b.tris));
    }

    #[test]
    fn what_is_lifted_off_stays_closed_and_leaves_the_rest_as_it_is() {
        for (peg, area) in [("box(6, 4, h: 5)", 24.0), ("cylinder(d: 6, h: 5)", 28.27)] {
            let p = part(&format!("body = box(40, 30, h: 10)\n  peg = add {peg} on body.top"));
            let (tris, _) = nudged(&p, faces(&p, "peg", None), vec3(0.0, 0.0, 3.0), false);
            assert!((volume(&tris) - volume(&p.tris) - 3.0 * area).abs() < 0.5, "{peg}");
            let body = tris.iter().zip(&p.tris).zip(&p.tri_face).filter(|(_, f)| p.faces[**f as usize].feature == "body");
            assert!(body.into_iter().all(|((t, was), _)| t == was));
        }
    }
}
