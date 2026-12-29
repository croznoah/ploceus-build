//! A flat side things are put on, and where on it: a place keeps a whole number of millimetres from
//! the nearest edges, or is in the middle.

use egui::{Color32, Pos2, Shape, Stroke};
use glam::{Quat, Vec2, Vec3, vec2};

use super::super::measure::Dims;
use super::super::{PickPart, UNITS, length_text};
use super::{Stage, write};
use crate::real::Build;
use crate::theme::alpha;

/// A flat side, in its part's own coordinates.
#[derive(Clone, Debug)]
pub struct Flat {
    /// What the design calls it.
    pub name: Option<String>,
    /// A point on it, the way it looks, and what is to the right on it and up.
    pub o: Vec3,
    pub n: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    /// How far it reaches, and the middle of what there is of it.
    pub lo: Vec2,
    pub hi: Vec2,
    centroid: Vec2,
    /// From the part's coordinates to where it is drawn.
    q: Quat,
    off: Vec3,
}

/// A place on a side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub at: Vec2,
    /// It is in the middle, across and up.
    pub mid: [bool; 2],
}

/// How near the middle, or another line, takes hold, points on screen.
const HOLD: f32 = 8.0;

impl Flat {
    /// The side `face` of `part`, if it is flat. `view`: how the part is turned and moved on screen.
    pub fn of(b: &Build, picks: &[PickPart], part: &str, face: u32, (vq, voff): (Quat, Vec3)) -> Option<Self> {
        let p = b.part(part)?;
        let f = p.faces.get(face as usize)?;
        let (centroid, n) = f.plane?;
        let (sq, soff) = p.stands;
        let own = |v: Vec3| sq.inverse() * (v - soff);
        let (o, n) = (own(centroid), (sq.inverse() * n).normalize());
        let (x, y) = axes(n);
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        let pp = picks.iter().find(|p| p.name == part)?;
        for v in pp.tris.iter().zip(&pp.face).filter(|(_, f)| **f == face).flat_map(|(t, _)| t) {
            let d = own(*v) - o;
            let d = vec2(d.dot(x), d.dot(y));
            (lo, hi) = (lo.min(d), hi.max(d));
        }
        (lo.x <= hi.x).then(|| Self { name: write::face_name(f), o, n, x, y, lo, hi, centroid: Vec2::ZERO, q: vq * sq, off: vq * soff + voff })
    }

    /// Where a point of the part is on it.
    pub fn flat_own(&self, p: Vec3) -> Vec2 {
        vec2((p - self.o).dot(self.x), (p - self.o).dot(self.y))
    }

    pub fn own(&self, at: Vec2) -> Vec3 {
        self.o + self.x * at.x + self.y * at.y
    }

    /// Where it is on screen, `up` out of the side.
    pub fn world(&self, at: Vec2, up: f32) -> Vec3 {
        self.q * (self.own(at) + self.n * up) + self.off
    }

    pub fn normal(&self) -> Vec3 {
        self.turn(self.n)
    }

    /// A way of the part, in the view.
    pub fn turn(&self, way: Vec3) -> Vec3 {
        self.q * way
    }

    /// Where a point of the view is on it.
    pub fn flat_of(&self, world: Vec3) -> Vec2 {
        let d = self.q.inverse() * (world - self.off) - self.o;
        vec2(d.dot(self.x), d.dot(self.y))
    }

    pub fn mid(&self) -> Vec2 {
        (self.lo + self.hi) / 2.0
    }

    /// Points on screen for a millimetre of it.
    pub fn scale(&self, s: &Stage) -> f32 {
        let c = self.mid();
        let far = |d: Vec2| Some(s.to(self.world(c, 0.0))?.distance(s.to(self.world(c + d, 0.0))?));
        far(Vec2::X).unwrap_or(1.0).max(far(Vec2::Y).unwrap_or(1.0)).max(1e-3)
    }

    /// The place nearest `at` that one would mean: the middle where it is near that, else whole
    /// steps of `step` in from the nearest edges.
    pub fn snap(&self, at: Vec2, step: f32, scale: f32) -> Spot {
        let (c, mut out) = (self.mid(), Spot { at, mid: [false; 2] });
        for i in 0..2 {
            let (lo, hi) = (self.lo[i], self.hi[i]);
            if self.name.is_some() && (at[i] - c[i]).abs() * scale < HOLD {
                (out.at[i], out.mid[i]) = (c[i], true);
            } else if at[i] < c[i] {
                out.at[i] = lo + ((at[i] - lo) / step).round() * step;
            } else {
                out.at[i] = hi - ((hi - at[i]) / step).round() * step;
            }
        }
        out
    }

    /// What says so in the design: nothing, for the middle of it.
    pub fn said(&self, s: &Spot) -> Option<String> {
        // (Left out, the design takes the middle of what there is of it: it stays there as the side
        // gets larger.)
        let goes = [0, 1].map(|i| s.mid[i] && (self.mid()[i] - self.centroid[i]).abs() < 0.01);
        if goes == [true; 2] {
            return None;
        }
        let whole = write::record(self.own(s.at), self.n);
        let square = self.n.abs().max_element() > 0.9999;
        let which = if !square { None } else { goes.iter().position(|g| *g) };
        let Some(i) = which else { return Some(whole) };
        // (Only across it, or only up.)
        let out = [self.x, self.y][i].abs();
        let gone = ["x", "y", "z"][(0..3).max_by(|a, b| out[*a].total_cmp(&out[*b])).unwrap_or(0)];
        let kept: Vec<&str> = whole.trim_matches(['{', '}']).split(", ").filter(|f| !f.starts_with(gone)).collect();
        Some(format!("{{{}}}", kept.join(", ")))
    }

    /// How far a place is from the edges next to it, drawn; a dashed line where it is in the middle.
    pub fn rule(&self, s: &Stage, p: &egui::Painter, dims: &Dims, spot: &Spot) {
        let c = self.mid();
        // (Far off it, there is nothing to be so far from.)
        let around = (self.hi - self.lo) * 0.2 + 5.0;
        if (0..2).any(|i| spot.at[i] < self.lo[i] - around[i] || spot.at[i] > self.hi[i] + around[i]) {
            return;
        }
        for i in 0..2 {
            let (mut a, mut b) = (spot.at, spot.at);
            let j = 1 - i;
            if spot.mid[i] {
                (a[j], b[j]) = (self.lo[j], self.hi[j]);
                if let (Some(a), Some(b)) = (s.to(self.world(a, 0.0)), s.to(self.world(b, 0.0))) {
                    dashed(p, &[a, b], Stroke::new(3.0, alpha(s.t.viewer, 0.5)), 5.0, 4.0);
                    dashed(p, &[a, b], Stroke::new(1.5, Color32::WHITE), 5.0, 4.0);
                }
                continue;
            }
            b[i] = if spot.at[i] < c[i] { self.lo[i] } else { self.hi[i] };
            let far = (a[i] - b[i]).abs();
            if far < 0.05 {
                continue;
            }
            if let (Some(a), Some(b)) = (s.to(self.world(a, 0.0)), s.to(self.world(b, 0.0))) {
                dims.dimension(a, b, &format!("{} {}", length_text(far, s.unit), UNITS[s.unit].0));
            }
        }
    }
}

/// What is to the right on a side that looks along `n`, seen from outside, and up. (As the design
/// has it, for the points of an outline.)
pub fn axes(n: Vec3) -> (Vec3, Vec3) {
    let x = if n.z.abs() > 1.0 - 1e-6 { Vec3::X } else { Vec3::Z.cross(n).normalize() };
    (x, n.cross(x))
}

/// A line of dashes through these.
pub fn dashed(p: &egui::Painter, on: &[Pos2], stroke: Stroke, dash: f32, gap: f32) {
    p.extend(Shape::dashed_line(on, stroke, dash, gap));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(src: &str, role: &str) -> Flat {
        let b = crate::real::sketch(src, None);
        let p = b.part("a").unwrap();
        let picks = [PickPart { core: vec![], name: p.name, reference: false, tris: p.tris.clone(), face: p.tri_face.clone() }];
        let i = p.faces.iter().position(|f| f.role == role).unwrap();
        Flat::of(&b, &picks, "a", i as u32, (Quat::IDENTITY, Vec3::ZERO)).unwrap()
    }

    #[test]
    fn a_place_is_a_whole_way_in_from_the_edges_or_in_the_middle() {
        let f = side("part a material PLA { body = box(45, 30, h: 10) at {x: 10} }\n", "top");
        assert_eq!((f.lo, f.hi), (vec2(-22.5, -15.0), vec2(22.5, 15.0)));
        // 12.3 mm in from the left edge, and by the middle the other way.
        let s = f.snap(vec2(-10.2, 0.9), 1.0, 2.0);
        assert_eq!((s.at, s.mid), (vec2(-10.5, 0.0), [false, true]));
        assert_eq!(f.said(&s).as_deref(), Some("{x: -0.5}"));
        assert_eq!(f.said(&f.snap(vec2(0.1, -0.2), 1.0, 2.0)), None);
        assert_eq!(f.said(&f.snap(vec2(20.2, 11.8), 1.0, 2.0)).as_deref(), Some("{x: 30.5, y: 12}"));
    }

    #[test]
    fn a_hole_is_built_where_it_was_put() {
        // On the top, a side seen from behind, and one that leans; and where a cut has moved the
        // middle of what is left.
        let of = |body: &str, role: &str, at: Vec2| {
            let src = format!("part a material PLA {{\n  body = {body}\n}}\n");
            let f = side(&src, role);
            let spot = f.snap(at, 1.0, 1.0);
            let line = format!("hole = cut hole(d: 3, depth: 4) on {}{}", f.name.as_ref().unwrap(), f.said(&spot).map_or(String::new(), |a| format!(" at {a}")));
            let src = write::append(&src, "a", &line).unwrap();
            let b = crate::real::sketch(&src, None);
            assert_eq!(b.errors, 0, "{src}");
            let p = b.part("a").unwrap();
            let want = f.own(spot.at);
            let floor = p.faces.iter().find(|x| x.feature == "hole" && x.plane.is_some()).unwrap().plane.unwrap().0;
            assert!((floor - (want - f.n * 4.0)).length() < 0.02, "{line}: {floor} is not under {want}");
        };
        of("box(40, 30, h: 20) at {x: 5, y: 3}", "top", vec2(-11.0, 9.0));
        of("box(40, 30, h: 20) at {x: 5, y: 3}", "side(+y)", vec2(12.0, 4.0));
        of("box(40, 30, h: 20)", "side(-x)", vec2(0.0, -5.0));
        of("box(40, 30, h: 20)", "bottom", vec2(-12.0, 9.0));
        of("polygon([0, 0], [40, 0], [0, 30], h: 20)", "side(2)", vec2(9.0, 3.0));
        of("polygon([0, 0], [40, 0], [40, 10], [10, 10], [10, 30], [0, 30], h: 5)", "top", vec2(-10.0, 0.0));
    }

    #[test]
    fn an_outline_is_built_as_it_was_drawn() {
        for role in ["top", "bottom", "side(+y)", "side(-x)"] {
            let src = "part a material PLA {\n  body = box(40, 40, h: 40)\n}\n";
            let f = side(src, role);
            let line = format!("cut = cut polygon([0, 0], [10, 0], [0, 6], depth: 2) on {} at {}", f.name.as_ref().unwrap(), write::record(f.own(vec2(3.0, 5.0)), f.n));
            let b = crate::real::sketch(&write::append(src, "a", &line).unwrap(), None);
            assert_eq!(b.errors, 0, "{line}");
            let p = b.part("a").unwrap();
            let floor = p.faces.iter().position(|x| x.feature == "cut" && x.plane.is_some_and(|q| q.1.dot(f.n) > 0.9)).unwrap() as u32;
            let (lo, hi) = p.tris.iter().zip(&p.tri_face).filter(|t| *t.1 == floor).flat_map(|t| t.0).fold((Vec2::MAX, Vec2::MIN), |(lo, hi), v| {
                let v = f.flat_of(*v);
                (lo.min(v), hi.max(v))
            });
            assert!(lo.distance(vec2(3.0, 5.0)) < 0.01 && hi.distance(vec2(13.0, 11.0)) < 0.01, "{role}: {lo} {hi}");
        }
    }
}
