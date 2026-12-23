//! Showing what the pointer is on in the parts menu: which parts hide it from the camera, and how
//! far and which way each has to slide to stop hiding it.

use std::collections::HashSet;

use egui::{Pos2, Vec2};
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

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Plan {
    /// How far each part in the way goes.
    pub moves: Vec<(&'static str, Vec3)>,
    /// Parts to see through instead: the target's own, when it is inside it, and any that no
    /// slide gets out of the way.
    pub faint: Vec<&'static str>,
}

/// Where to look from, and what is cut away.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub cam: Camera,
    pub size: Vec2,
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
/// Room left between the two on screen, in points.
const MARGIN: f32 = 8.0;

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

    fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            let pick = |a: usize| if i >> a & 1 == 0 { self.lo[a] } else { self.hi[a] };
            self.place(Vec3::new(pick(0), pick(1), pick(2)))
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

/// What to move, and what to see through, so that `part` (or the triangles `of` it) can be seen.
pub fn plan(part: &str, of: Option<&HashSet<usize>>, bodies: &[Body], look: &Look) -> Plan {
    let mut plan = Plan::default();
    let Some(me) = bodies.iter().find(|b| b.name == part) else { return plan };
    let (cam, size) = (&look.cam, look.size);
    let tris: Vec<[Vec3; 3]> = me.tris.iter().enumerate().filter(|(i, _)| of.is_none_or(|of| of.contains(i))).map(|(_, t)| t.map(|p| me.place(p))).collect();
    let mut all = samples(&tris, cam.eye());
    all.retain(|p| look.drawn(*p));
    if all.is_empty() {
        return plan;
    }
    // What the part hides of itself is no other's doing.
    let skin = (me.hi - me.lo).length() * 1e-3 + 0.02;
    let open: Vec<Vec3> = all.iter().filter(|p| !me.hides(**p, look, skin)).copied().collect();
    if of.is_some() && !me.reference && (open.len() as f32) < look.own * all.len() as f32 {
        plan.faint.push(me.name);
    }
    let points = if open.len() >= 4 { open } else { all };
    let share = points.len() as f32 * look.share;
    let Some(shape) = points.iter().map(|p| cam.project(*p, size)).collect::<Option<Vec<Pos2>>>().map(|p| hull(&p)) else { return plan };
    let middle = points.iter().sum::<Vec3>() / points.len() as f32;
    for b in bodies.iter().filter(|b| b.name != part && !b.reference) {
        if (points.iter().filter(|p| b.hides(**p, look, 1e-3)).count() as f32) < share.max(1.0) {
            continue;
        }
        match way_out(b, &shape, middle, cam, size) {
            Some(m) => plan.moves.push((b.name, m)),
            None => plan.faint.push(b.name),
        }
    }
    // Those going the same way go as one: a box does not pass through its lid on the way up.
    let all = plan.moves.clone();
    for (_, m) in &mut plan.moves {
        let u = m.normalize_or_zero();
        *m = u * all.iter().filter(|(_, o)| o.normalize_or_zero().dot(u) > 0.999).map(|(_, o)| o.length()).fold(0.0, f32::max);
    }
    plan
}

/// The shortest slide along an axis that takes `b` clear of `shape` on screen; away from the
/// target rather than across it, and not down through the bed if there is another way.
fn way_out(b: &Body, shape: &[Pos2], middle: Vec3, cam: &Camera, size: Vec2) -> Option<Vec3> {
    let corners = b.corners();
    let away = (corners.iter().sum::<Vec3>() / 8.0 - middle).normalize_or(Vec3::Z);
    // (Far enough for anything on screen, whatever the sizes.)
    let most = cam.dist * 1.5;
    let step = cam.dist / 160.0;
    [Vec3::Z, Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::NEG_Z]
        .into_iter()
        .filter_map(|u| {
            let mut s = step;
            while s <= most {
                let on_screen = corners.iter().map(|c| cam.project(*c + u * s, size)).collect::<Option<Vec<Pos2>>>()?;
                if apart(&hull(&on_screen), shape) {
                    let cost = s * (1.5 - 0.5 * u.dot(away)) * if u.z < 0.0 { 1.3 } else { 1.0 };
                    return Some((cost, u * s));
                }
                s += step;
            }
            None
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, m)| m)
}

/// The convex outline of points, in order round it.
fn hull(points: &[Pos2]) -> Vec<Pos2> {
    let mut p = points.to_vec();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let half = |it: &mut dyn Iterator<Item = &Pos2>| {
        let mut h: Vec<Pos2> = vec![];
        for &q in it {
            while h.len() >= 2 {
                let (a, b) = (h[h.len() - 2], h[h.len() - 1]);
                if (b.x - a.x) * (q.y - a.y) - (b.y - a.y) * (q.x - a.x) > 0.0 {
                    break;
                }
                h.pop();
            }
            h.push(q);
        }
        h.pop();
        h
    };
    let mut h = half(&mut p.iter());
    h.extend(half(&mut p.iter().rev()));
    h
}

/// Whether two convex outlines have `MARGIN` between them.
fn apart(a: &[Pos2], b: &[Pos2]) -> bool {
    let sides = |s: &[Pos2]| -> Vec<Vec2> { (0..s.len()).map(|i| (s[(i + 1) % s.len()] - s[i]).rot90()).filter(|n| n.length_sq() > 1e-6).map(|n| n.normalized()).collect() };
    let span = |s: &[Pos2], n: Vec2| s.iter().map(|p| p.to_vec2().dot(n)).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    sides(a).into_iter().chain(sides(b)).any(|n| {
        let ((a0, a1), (b0, b1)) = (span(a, n), span(b, n));
        a1 + MARGIN <= b0 || b1 + MARGIN <= a0
    })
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
        Look { cam: Camera::iso(), size: egui::vec2(1000.0, 800.0), clip: None, share: 0.05, own: 0.15 }
    }

    fn moved<'a>(mut b: Body<'a>, p: &Plan) -> Body<'a> {
        b.off += p.moves.iter().find(|m| m.0 == b.name).map_or(Vec3::ZERO, |m| m.1);
        b
    }

    #[test]
    fn a_lid_lifts_off_and_what_hides_nothing_stays() {
        let (base, lid, far) = (cube(vec3(-30.0, -20.0, 0.0), vec3(30.0, 20.0, 5.0)), cube(vec3(-30.0, -20.0, 6.0), vec3(30.0, 20.0, 9.0)), cube(vec3(100.0, 100.0, 0.0), vec3(110.0, 110.0, 10.0)));
        let bodies = || vec![body("base", &base), body("lid", &lid), body("far", &far)];
        let look = iso();
        let p = plan("base", None, &bodies(), &look);
        assert_eq!(p.moves.len(), 1, "{p:?}");
        assert_eq!(p.moves[0].0, "lid");
        assert!(p.moves[0].1.z > 0.0 && p.moves[0].1.x == 0.0, "up: {p:?}");
        assert!(p.faint.is_empty());
        // Once it has moved, nothing is in the way.
        let after: Vec<Body> = bodies().into_iter().map(|b| moved(b, &p)).collect();
        assert_eq!(plan("base", None, &after, &look), Plan::default());
        // The lid is in full view as it is.
        assert_eq!(plan("lid", None, &bodies(), &look), Plan::default());
    }

    #[test]
    fn a_part_inside_another_comes_into_view() {
        let (inside, shell) = (cube(Vec3::splat(-5.0), Vec3::splat(5.0)), cube(Vec3::splat(-20.0), Vec3::splat(20.0)));
        let look = iso();
        let p = plan("in", None, &[body("in", &inside), body("shell", &shell)], &look);
        assert_eq!(p.moves.len(), 1);
        let after = [body("in", &inside), moved(body("shell", &shell), &p)];
        assert_eq!(plan("in", None, &after, &look), Plan::default());
        // One that is see-through anyway hides nothing.
        let mut glass = body("shell", &shell);
        glass.reference = true;
        assert_eq!(plan("in", None, &[body("in", &inside), glass], &look), Plan::default());
    }

    #[test]
    fn a_box_and_its_lid_leave_together() {
        let (board, tray, lid) = (cube(vec3(-20.0, -15.0, 2.0), vec3(20.0, 15.0, 4.0)), cube(vec3(-30.0, -20.0, 0.0), vec3(30.0, 20.0, 20.0)), cube(vec3(-30.0, -20.0, 20.0), vec3(30.0, 20.0, 23.0)));
        let p = plan("board", None, &[body("board", &board), body("tray", &tray), body("lid", &lid)], &iso());
        assert_eq!(p.moves.len(), 2, "{p:?}");
        assert!((p.moves[0].1 - p.moves[1].1).length() < 1e-2, "{p:?}");
    }

    #[test]
    fn a_feature_inside_its_own_part_is_seen_through_it() {
        // One part of a block with a void in it (its walls face into the void).
        let mut tris = cube(Vec3::splat(-20.0), Vec3::splat(20.0));
        let outer = tris.len();
        tris.extend(cube(Vec3::splat(-6.0), Vec3::splat(6.0)).into_iter().map(|[a, b, c]| [a, c, b]));
        let void: HashSet<usize> = (outer..tris.len()).collect();
        let skin: HashSet<usize> = (0..outer).collect();
        let look = iso();
        let p = plan("block", Some(&void), &[body("block", &tris)], &look);
        assert_eq!((p.moves.len(), p.faint.as_slice()), (0, &["block"][..]));
        assert_eq!(plan("block", Some(&skin), &[body("block", &tris)], &look), Plan::default());
    }

    #[test]
    fn turned_and_moved_parts_are_where_they_are_drawn() {
        let (base, lid) = (cube(vec3(-30.0, -20.0, 0.0), vec3(30.0, 20.0, 5.0)), cube(vec3(-30.0, -20.0, 6.0), vec3(30.0, 20.0, 9.0)));
        // Already lifted out of the way, or opened over on its hinge.
        let mut up = body("lid", &lid);
        up.off = vec3(0.0, 0.0, 120.0);
        assert_eq!(plan("base", None, &[body("base", &base), up], &iso()), Plan::default());
        let mut open = body("lid", &lid);
        open.rot = Quat::from_rotation_x(std::f32::consts::PI);
        open.off = vec3(0.0, 90.0, 0.0);
        assert_eq!(plan("base", None, &[body("base", &base), open], &iso()), Plan::default());
    }

    #[test]
    fn what_a_section_cuts_away_hides_nothing() {
        let (base, lid) = (cube(vec3(-30.0, -20.0, 0.0), vec3(30.0, 20.0, 5.0)), cube(vec3(-30.0, -20.0, 6.0), vec3(30.0, 20.0, 9.0)));
        let cut = Look { clip: Some((Vec3::Z, 5.5)), ..iso() };
        assert_eq!(plan("base", None, &[body("base", &base), body("lid", &lid)], &cut), Plan::default());
    }

    #[test]
    fn outlines() {
        let sq = |x: f32| hull(&[egui::pos2(x, 0.0), egui::pos2(x + 10.0, 0.0), egui::pos2(x + 10.0, 10.0), egui::pos2(x, 10.0), egui::pos2(x + 5.0, 5.0)]);
        assert_eq!(sq(0.0).len(), 4);
        assert!(!apart(&sq(0.0), &sq(5.0)) && !apart(&sq(0.0), &sq(12.0)) && apart(&sq(0.0), &sq(10.0 + MARGIN)));
    }
}
