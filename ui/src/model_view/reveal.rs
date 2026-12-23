//! Showing what the parts menu is on where something hides it: which parts to see through, the
//! part itself for a feature inside it.

use std::collections::HashSet;

use glam::{Quat, Vec3};

use crate::viewer::Camera;

/// A part, one of its features, or one face of that.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Target {
    pub part: &'static str,
    pub feature: Option<String>,
    pub face: Option<u32>,
}

impl Target {
    pub fn part(part: &'static str) -> Self {
        Self { part, feature: None, face: None }
    }
}

/// A part on screen: its triangles, and how it is turned and moved.
pub struct Body<'a> {
    pub name: &'static str,
    /// Drawn see-through: it hides nothing.
    pub reference: bool,
    pub tris: &'a [[Vec3; 3]],
    pub lo: Vec3,
    pub hi: Vec3,
    pub rot: Quat,
    pub off: Vec3,
}

/// Where to look from, and what is cut away.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub cam: Camera,
    /// The section plane: what is past it is not drawn.
    pub clip: Option<(Vec3, f32)>,
    /// A part is in the way once it hides this share of the target.
    pub share: f32,
    /// Its own part is seen through once less than this share of the target is in sight.
    pub own: f32,
}

impl Look {
    fn drawn(&self, p: Vec3) -> bool {
        self.clip.is_none_or(|(n, d)| p.dot(n) <= d)
    }
}

/// Points looked at on the target.
const SAMPLES: usize = 64;

impl Body<'_> {
    fn place(&self, p: Vec3) -> Vec3 {
        self.rot * p + self.off
    }

    /// Whether it stands between `p` and the eye. Hits nearer to `p` than `skin` are `p`'s own
    /// surface.
    fn hides(&self, p: Vec3, look: &Look, skin: f32) -> bool {
        let eye = look.cam.eye();
        let inv = self.rot.inverse();
        let (o, e) = (inv * (p - self.off), inv * (eye - self.off));
        let d = e - o;
        let far = d.length();
        if far <= skin {
            return false;
        }
        let d = d / far;
        // Its box first: most parts are nowhere near the line.
        let (mut near, mut out) = (skin, far);
        for a in 0..3 {
            if d[a].abs() < 1e-9 {
                if o[a] < self.lo[a] - 1e-3 || o[a] > self.hi[a] + 1e-3 {
                    return false;
                }
                continue;
            }
            let (t0, t1) = ((self.lo[a] - 1e-3 - o[a]) / d[a], (self.hi[a] + 1e-3 - o[a]) / d[a]);
            near = near.max(t0.min(t1));
            out = out.min(t0.max(t1));
        }
        near <= out
            && self.tris.iter().any(|[a, b, c]| {
                let (e1, e2) = (*b - *a, *c - *a);
                let h = d.cross(e2);
                let det = e1.dot(h);
                if det.abs() < 1e-9 {
                    return false;
                }
                let s = o - *a;
                let u = s.dot(h) / det;
                let q = s.cross(e1);
                let v = d.dot(q) / det;
                let t = e2.dot(q) / det;
                u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > skin && t < far && look.drawn(p + (eye - p) * (t / far))
            })
    }
}

/// Points spread over triangles by area, on the sides that face `eye` when there are any.
fn samples(tris: &[[Vec3; 3]], eye: Vec3) -> Vec<Vec3> {
    let area = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).length();
    let facing: Vec<[Vec3; 3]> = tris.iter().filter(|t| (t[1] - t[0]).cross(t[2] - t[0]).dot(eye - t[0]) > 0.0).copied().collect();
    let tris = if facing.is_empty() { tris } else { &facing[..] };
    let total: f32 = tris.iter().map(area).sum();
    if total <= 0.0 {
        return vec![];
    }
    let (mut out, mut done) = (Vec::with_capacity(SAMPLES), 0.0);
    for t in tris {
        done += area(t);
        while out.len() < SAMPLES && (out.len() as f32 + 0.5) / SAMPLES as f32 * total <= done {
            // (Two sequences that fill the triangle evenly, folded into it.)
            let n = out.len() as f32;
            let (mut u, mut v) = ((n * 0.754_877_7 + 0.5).fract(), (n * 0.569_840_3 + 0.5).fract());
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            out.push(t[0] + (t[1] - t[0]) * u + (t[2] - t[0]) * v);
        }
    }
    out
}

/// The parts to see through so that `part` (or the triangles `of` it) can be seen: its own, when
/// the target is inside it, and any that stands before it.
pub fn plan(part: &str, of: Option<&HashSet<usize>>, bodies: &[Body], look: &Look) -> Vec<&'static str> {
    let mut faint = vec![];
    let Some(me) = bodies.iter().find(|b| b.name == part) else { return faint };
    let tris: Vec<[Vec3; 3]> = me.tris.iter().enumerate().filter(|(i, _)| of.is_none_or(|of| of.contains(i))).map(|(_, t)| t.map(|p| me.place(p))).collect();
    let mut all = samples(&tris, look.cam.eye());
    all.retain(|p| look.drawn(*p));
    if all.is_empty() {
        return faint;
    }
    // What the part hides of itself is no other's doing.
    let skin = (me.hi - me.lo).length() * 1e-3 + 0.02;
    let open: Vec<Vec3> = all.iter().filter(|p| !me.hides(**p, look, skin)).copied().collect();
    if of.is_some() && !me.reference && (open.len() as f32) < look.own * all.len() as f32 {
        faint.push(me.name);
    }
    let points = if open.len() >= 4 { open } else { all };
    let share = (points.len() as f32 * look.share).max(1.0);
    faint.extend(bodies.iter().filter(|b| b.name != part && !b.reference && points.iter().filter(|p| b.hides(**p, look, 1e-3)).count() as f32 >= share).map(|b| b.name));
    faint
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    /// A box's twelve triangles, facing out.
    fn cube(lo: Vec3, hi: Vec3) -> Vec<[Vec3; 3]> {
        let c = |i: usize| vec3(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
        [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]].iter().flat_map(|q| [[c(q[0]), c(q[1]), c(q[2])], [c(q[0]), c(q[2]), c(q[3])]]).collect()
    }

    fn body<'a>(name: &'static str, tris: &'a [[Vec3; 3]]) -> Body<'a> {
        let all = tris.iter().flatten();
        let (lo, hi) = all.fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
        Body { name, reference: false, tris, lo, hi, rot: Quat::IDENTITY, off: Vec3::ZERO }
    }

    fn iso() -> Look {
        Look { cam: Camera::iso(), clip: None, share: 0.05, own: 0.15 }
    }

    const NONE: [&str; 0] = [];

    #[test]
    fn a_part_that_hides_another_is_seen_through() {
        let (base, lid, far) = (cube(vec3(-30.0, -20.0, 0.0), vec3(30.0, 20.0, 5.0)), cube(vec3(-30.0, -20.0, 6.0), vec3(30.0, 20.0, 9.0)), cube(vec3(100.0, 100.0, 0.0), vec3(110.0, 110.0, 10.0)));
        let bodies = [body("base", &base), body("lid", &lid), body("far", &far)];
        assert_eq!(plan("base", None, &bodies, &iso()), ["lid"]);
        // The lid is in full view as it is.
        assert_eq!(plan("lid", None, &bodies, &iso()), NONE);
        // One that is see-through anyway hides nothing.
        let mut glass = body("lid", &lid);
        glass.reference = true;
        assert_eq!(plan("base", None, &[body("base", &base), glass], &iso()), NONE);
    }

    #[test]
    fn a_feature_inside_its_own_part_is_seen_through_it() {
        // One part of a block with a void in it (its walls face into the void).
        let mut tris = cube(Vec3::splat(-20.0), Vec3::splat(20.0));
        let outer = tris.len();
        tris.extend(cube(Vec3::splat(-6.0), Vec3::splat(6.0)).into_iter().map(|[a, b, c]| [a, c, b]));
        let void: HashSet<usize> = (outer..tris.len()).collect();
        let skin: HashSet<usize> = (0..outer).collect();
        assert_eq!(plan("block", Some(&void), &[body("block", &tris)], &iso()), ["block"]);
        assert_eq!(plan("block", Some(&skin), &[body("block", &tris)], &iso()), NONE);
    }

    #[test]
    fn turned_and_moved_parts_are_where_they_are_drawn() {
        let (base, lid) = (cube(vec3(-30.0, -20.0, 0.0), vec3(30.0, 20.0, 5.0)), cube(vec3(-30.0, -20.0, 6.0), vec3(30.0, 20.0, 9.0)));
        // Lifted off, or opened over on its hinge.
        let mut up = body("lid", &lid);
        up.off = vec3(0.0, 0.0, 120.0);
        assert_eq!(plan("base", None, &[body("base", &base), up], &iso()), NONE);
        let mut open = body("lid", &lid);
        open.rot = Quat::from_rotation_x(std::f32::consts::PI);
        open.off = vec3(0.0, 90.0, 0.0);
        assert_eq!(plan("base", None, &[body("base", &base), open], &iso()), NONE);
    }

    #[test]
    fn what_a_section_cuts_away_hides_nothing() {
        let (base, lid) = (cube(vec3(-30.0, -20.0, 0.0), vec3(30.0, 20.0, 5.0)), cube(vec3(-30.0, -20.0, 6.0), vec3(30.0, 20.0, 9.0)));
        let cut = Look { clip: Some((Vec3::Z, 5.5)), ..iso() };
        assert_eq!(plan("base", None, &[body("base", &base), body("lid", &lid)], &cut), NONE);
    }
}
