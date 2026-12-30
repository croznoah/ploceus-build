//! From one build of a design to the next: a part that is made the same way glides from the one size
//! to the other. Where something came or went there is nothing to glide, and the old picture fades
//! over the new one (see [`super::View::show`]).

use std::collections::HashMap;
use std::sync::Arc;

use glam::Vec3;

use super::{LineVertex, TriVertex, buffer, wgpu};
use crate::real::{Build, Part};

/// How long it takes, seconds; and while something is being pulled, with the next one soon to come.
pub const TAKES: f32 = 0.2;
pub const SOON: f32 = 0.07;

/// Larger ones change at once: each frame of it is made anew.
const MOST: usize = 60_000;

/// A part on its way, as it is drawn instead of what it will be.
#[derive(Clone, Debug)]
pub struct Bent {
    pub tris: wgpu::Buffer,
    pub lines: wgpu::Buffer,
    pub edges: Arc<Vec<[Vec3; 2]>>,
    /// How many corners the triangles have, and where those of each side are (see `GpuPart`).
    pub tri_n: u32,
    pub faces: Vec<(u32, u32, u32)>,
    /// There may be gaps in it, not to be seen as such.
    pub open: bool,
}

impl PartialEq for Bent {
    fn eq(&self, o: &Self) -> bool {
        self.tris == o.tris
    }
}

/// A point, to a ten-thousandth of a mm.
pub(super) type Spot = [i64; 3];

pub(super) fn spot(v: Vec3) -> Spot {
    v.to_array().map(|x| (x as f64 * 1e4).round() as i64)
}

/// Where the points of a part are.
#[derive(Clone)]
struct Form {
    tris: Vec<[Vec3; 3]>,
    normals: Vec<[Vec3; 3]>,
    edges: Vec<[Vec3; 2]>,
    /// (Side, first triangle, count.)
    faces: Vec<(u32, u32, u32)>,
}

impl Form {
    fn of(p: &Part) -> Self {
        Self { tris: p.tris.clone(), normals: p.normals.clone(), edges: p.edges.clone(), faces: p.face_ranges.clone() }
    }

    /// `b` with its points where those were in `a`. (How the sides are cut up may be another each
    /// time, so it goes by the edges: those run between the same sides, in the same order. What is on
    /// none, the tip of a drilled hole, goes with what is next to it. Nothing where they do not.)
    fn back(a: &Part, b: &Part) -> Option<Self> {
        if a.edges.len() != b.edges.len() || a.edge_faces != b.edge_faces || b.tris.len() > MOST {
            return None;
        }
        let mut at: HashMap<Spot, Vec3> = HashMap::new();
        for (was, is) in a.edges.iter().flatten().zip(b.edges.iter().flatten()) {
            if at.insert(spot(*is), *was).is_some_and(|x| x.distance(*was) > 1e-3) {
                return None;
            }
        }
        // (An edge is drawn with fewer points than its sides have there.)
        let mut round: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, faces) in b.edge_faces.iter().enumerate() {
            faces.iter().for_each(|f| round.entry(*f).or_default().push(i));
        }
        for (t, f) in b.tris.iter().zip(&b.tri_face) {
            for v in t {
                if at.contains_key(&spot(*v)) {
                    continue;
                }
                let near = round.get(f)?.iter().map(|&i| {
                    let [p, q] = b.edges[i];
                    let k = ((*v - p).dot(q - p) / (q - p).length_squared().max(1e-12)).clamp(0.0, 1.0);
                    (p.lerp(q, k).distance_squared(*v), i, k)
                });
                let (_, i, k) = near.min_by(|x, y| x.0.total_cmp(&y.0))?;
                let by = (a.edges[i][0] - b.edges[i][0]).lerp(a.edges[i][1] - b.edges[i][1], k);
                at.insert(spot(*v), *v + by);
            }
        }
        let tris = b.tris.iter().map(|t| Some([*at.get(&spot(t[0]))?, *at.get(&spot(t[1]))?, *at.get(&spot(t[2]))?])).collect::<Option<_>>()?;
        Some(Self { tris, normals: b.normals.clone(), edges: a.edges.clone(), faces: b.face_ranges.clone() })
    }

    /// Every point of it moved as `to` says.
    fn moved(mut self, to: &HashMap<Spot, Vec3>) -> Self {
        let go = |v: &mut Vec3| *v = to.get(&spot(*v)).copied().unwrap_or(*v);
        self.tris.iter_mut().flatten().for_each(go);
        self.edges.iter_mut().flatten().for_each(go);
        self
    }

    fn toward(&self, to: &Form, k: f32) -> Form {
        fn mix<const N: usize>(a: &[[Vec3; N]], b: &[[Vec3; N]], k: f32) -> Vec<[Vec3; N]> {
            a.iter().zip(b).map(|(a, b)| std::array::from_fn(|i| a[i].lerp(b[i], k))).collect()
        }
        let mut normals = mix(&self.normals, &to.normals, k);
        normals.iter_mut().flatten().for_each(|n| *n = n.normalize_or_zero());
        Form { tris: mix(&self.tris, &to.tris, k), normals, edges: mix(&self.edges, &to.edges, k), faces: self.faces.clone() }
    }

    /// Nothing turns inside out on the way.
    fn goes_to(&self, to: &Form) -> bool {
        self.tris.iter().zip(&to.tris).all(|(a, b)| {
                let n = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
                let (a, b) = (n(a), n(b));
                a == Vec3::ZERO || b == Vec3::ZERO || a.dot(b) > 0.7
            })
    }
}

/// What the view last showed, and the way from there to what it shows now.
pub struct Morph {
    since: f64,
    takes: f32,
    /// Each part that is not where it was: as it was, and as it will be.
    parts: Vec<(&'static str, Form, Form)>,
}

impl Morph {
    /// From `was`, or as far as `on` had come with it. Nothing where there is something new, or
    /// something gone.
    /// (Only of what is `shown`: the rest is there at once.)
    pub fn new(was: &Build, on: Option<&Morph>, to: &Build, shown: impl Fn(&str) -> bool, now: f64, takes: f32) -> Option<Self> {
        if was.parts.len() != to.parts.len() {
            return None;
        }
        let at = on.map(|m| (m, m.at(now)));
        let mut parts = vec![];
        for (a, b) in was.parts.iter().zip(&to.parts) {
            if a.name != b.name {
                return None;
            }
            if !shown(b.name) {
                continue;
            }
            // (Where the last one had come to, for each point of what it was on the way to.)
            let half = at.and_then(|(m, k)| m.parts.iter().find(|p| p.0 == a.name).map(|(_, x, y)| (x.toward(y, k), y)));
            if half.is_none() && a.tris == b.tris {
                continue;
            }
            // (Cut up as it will be, or as it was: with either the last frame looks the same.)
            let there = Form::back(a, b).map(|from| (from, Form::of(b))).filter(|(x, y)| x.goes_to(y));
            let (from, to) = there.or_else(|| Form::back(b, a).map(|to| (Form::of(a), to)).filter(|(x, y)| x.goes_to(y)))?;
            let from = match half {
                Some((x, y)) => {
                    let now = y.tris.iter().flatten().zip(x.tris.iter().flatten()).chain(y.edges.iter().flatten().zip(x.edges.iter().flatten()));
                    // (Those of `a`, wherever `from` has them.)
                    from.moved(&now.map(|(y, x)| (spot(*y), *x)).collect())
                }
                None => from,
            };
            parts.push((b.name, from, to));
        }
        Some(Self { since: now, takes, parts })
    }

    pub fn at(&self, now: f64) -> f32 {
        crate::widgets::cubic_out((((now - self.since) as f32) / self.takes).clamp(0.0, 1.0))
    }

    pub fn over(&self, now: f64) -> bool {
        self.parts.is_empty() || now - self.since >= self.takes as f64
    }

    /// The parts as they are now, in the colors of what they will be.
    pub(super) fn bent(&self, device: &wgpu::Device, now: f64, looks: impl Fn(&str, u32) -> [f32; 4], ink: [f32; 4]) -> Vec<(&'static str, Bent)> {
        let k = self.at(now);
        self.parts
            .iter()
            .map(|(name, a, b)| {
                let f = a.toward(b, k);
                let mut verts: Vec<TriVertex> = Vec::with_capacity(f.tris.len() * 3);
                for &(face, first, n) in &f.faces {
                    let (color, on) = (looks(name, face), first as usize..(first + n) as usize);
                    let of = f.tris[on.clone()].iter().flatten().zip(f.normals[on].iter().flatten());
                    verts.extend(of.map(|(p, n)| TriVertex { pos: p.to_array(), normal: n.to_array(), color }));
                }
                let lines: Vec<LineVertex> = f.edges.iter().flatten().map(|v| LineVertex { pos: v.to_array(), color: ink }).collect();
                let faces = f.faces.iter().map(|&(f, first, n)| (f, first * 3, n * 3)).collect();
                (*name, Bent { tri_n: verts.len() as u32, faces, tris: buffer(device, &verts), lines: buffer(device, &lines), edges: Arc::new(f.edges), open: false })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(body: &str) -> Arc<Build> {
        crate::real::sketch(&format!("part a material PLA {{\n  {body}\n}}\n"), None).into()
    }

    #[test]
    fn a_part_glides_to_its_new_size_and_from_half_way_on() {
        let (a, b, c) = (built("body = box(20, 20, h: 10)"), built("body = box(30, 20, h: 10)"), built("body = box(30, 20, h: 16)"));
        let m = Morph::new(&a, None, &b, |_| true, 0.0, 1.0).unwrap();
        let wide = |f: &Form| f.tris.iter().flatten().map(|v| v.x).fold(f32::MIN, f32::max) * 2.0;
        assert_eq!((wide(&m.parts[0].1), wide(&m.parts[0].2)), (20.0, 30.0));
        // (The next one goes on from where that one is.)
        let n = Morph::new(&b, Some(&m), &c, |_| true, 0.3, 1.0).unwrap();
        let from = wide(&n.parts[0].1);
        assert!(from > 20.0 && from < 30.0, "{from}");
        assert!(!m.over(0.5) && m.over(1.0));
    }

    #[test]
    fn a_window_grows_without_tearing_what_it_is_in() {
        let with = |w: u32| built(&format!("body = rounded_plate(size(50, 40), t: 2, r: 3)\n  holes = cut hole(d: 2) on body.top at corners(40, 30) through\n  window = cut box({w}, 10) on body.top through"));
        let (a, b) = (with(20), with(30));
        let Some(m) = Morph::new(&a, None, &b, |_| true, 0.0, 1.0) else { return };
        // (All of the top is there all the while: as much as is not cut out.)
        for k in [0.0f32, 0.3, 0.7, 1.0] {
            let f = m.parts[0].1.toward(&m.parts[0].2, k);
            let top: f32 = f.tris.iter().filter(|t| t.iter().all(|v| (v.z - f.tris.iter().flatten().map(|v| v.z).fold(f32::MIN, f32::max)).abs() < 1e-3)).map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0).sum();
            let part = |b: &Build| b.parts[0].faces.iter().find(|f| f.role == "top" && f.feature == "body").unwrap().area as f32;
            let want = part(&a) + (part(&b) - part(&a)) * k;
            assert!((top - want).abs() < 2.0, "{k}: {top} for {want}");
        }
    }

    #[test]
    fn a_design_with_drilled_holes_glides_as_it_is_pulled() {
        let src = include_str!("../../../examples/sensor_box.weave");
        let wide = src.replace("board_w + 2*wall + 6", "board_w + 2*wall + 9");
        let of = |s: &str| crate::real::sketch(s, None);
        let (a, b) = (of(src), of(&wide));
        let m = Morph::new(&a, None, &b, |n| n == "box", 0.0, 1.0).expect("it glides");
        // (No point is off by more than what an edge is off by.)
        let (_, x, y) = &m.parts[0];
        let most = x.tris.iter().flatten().zip(y.tris.iter().flatten()).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
        assert!((1.4..1.6).contains(&most), "{most}");
    }

    #[test]
    fn what_has_something_new_does_not_glide() {
        let (a, b) = (built("body = box(20, 20, h: 10)"), built("body = box(20, 20, h: 10)\n  hole = cut hole(d: 5) on body.top through"));
        assert!(Morph::new(&a, None, &b, |_| true, 0.0, 1.0).is_none());
        assert!(Morph::new(&a, None, &a, |_| true, 0.0, 1.0).unwrap().over(0.0));
    }
}
