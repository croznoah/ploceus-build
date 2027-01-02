//! What the view is framed on. A view that was fitted stays fitted as the room for it changes:
//! the card folds, a scale comes up under it, the window is made larger. One that was turned or
//! zoomed since is left as it is.

use std::collections::HashMap;

use egui::{Pos2, Rect, Vec2, pos2};
use glam::{Quat, Vec3};

use super::PartRow;
use crate::assemble::plan::extremes;
use crate::data::ModelKind;
use crate::viewer::Camera;

/// A view fitted to some points: as near as they fit the room, in the middle of it.
#[derive(Clone, Debug)]
pub(crate) struct Fit {
    pub cam: Camera,
    points: Vec<Vec3>,
    size: Vec2,
    room: Rect,
    /// How much of the room is left round them, and the nearest the view goes.
    around: f32,
    nearest: f32,
    /// It is of all that the parts pass through as they move.
    pub reach: bool,
}

impl Fit {
    /// Seen as `side` has it, in the part `room` of a view `size` big.
    pub fn new(points: Vec<Vec3>, side: &Camera, size: Vec2, room: Rect, around: f32, nearest: f32) -> Self {
        let mut f = Self { cam: *side, points, size, room, around, nearest, reach: false };
        f.frame();
        f
    }

    fn frame(&mut self) {
        let r = self.room.shrink(self.room.width().min(self.room.height()) * self.around);
        self.cam.frame_near(&self.points, self.size, r, self.nearest);
        self.cam.shift = Camera::shift_to(self.size, self.room);
        let k = self.clear();
        if k < 1.0 {
            self.cam.frame_near(&self.points, self.size, Rect::from_center_size(r.center(), r.size() * k), self.nearest);
        }
    }

    /// How much smaller it is to be, still in the middle, for the view cube at the top right to
    /// have nothing under it: some straight line parts the two.
    fn clear(&self) -> f32 {
        let c = self.room.center();
        let cube = cube(self.size, self.room) - c;
        if cube.x <= 0.0 || cube.y >= 0.0 {
            return 1.0;
        }
        let ways: Vec<Vec2> = (0..=18).map(|i| Vec2::angled(-(i as f32 * 5.0).to_radians())).collect();
        let mut far = vec![f32::MIN; ways.len()];
        for p in self.points.iter().filter_map(|p| self.cam.project(*p, self.size)) {
            for (f, w) in far.iter_mut().zip(&ways) {
                *f = f.max(w.dot(p - c));
            }
        }
        far.iter().zip(&ways).map(|(f, w)| w.dot(cube) / f.max(1.0)).fold(0.0, f32::max).clamp(0.6, 1.0)
    }

    pub fn shows(&self, cam: &Camera) -> bool {
        let near = 1e-3 * self.cam.dist;
        self.cam.dir().distance(cam.dir()) < 1e-3 && self.cam.target.distance(cam.target) < near && (self.cam.dist - cam.dist).abs() < near
    }
}

/// The corner of the view cube that is nearest the middle, a little out from it. (In a narrow view
/// it is under the folded card, as the room is.)
fn cube(size: Vec2, room: Rect) -> Pos2 {
    pos2(size.x - 122.0, (room.top() + 62.0).max(118.0))
}

/// How many are remembered: the way back from a part, or from another mode, is one of them.
const KEPT: usize = 6;

/// Remember a fit; its camera comes back.
pub(crate) fn add(fits: &mut Vec<Fit>, fit: Fit) -> Camera {
    let cam = fit.cam;
    fits.push(fit);
    if fits.len() > KEPT {
        fits.remove(0);
    }
    cam
}

/// If `cam` is as it was fitted, it goes on to `fit`: what it is of has moved.
pub(crate) fn follow(fits: &mut [Fit], cam: &Camera, fit: Fit) -> Option<Camera> {
    let own = fits.iter_mut().rev().find(|f| f.shows(cam))?;
    let to = fit.cam;
    *own = fit;
    Some(to)
}

/// Whether `cam` is as it was fitted.
pub(crate) fn fitted(fits: &[Fit], cam: &Camera) -> bool {
    fits.iter().any(|f| f.shows(cam))
}

/// If `cam` is as it was fitted, fit it to the room there is now.
pub(crate) fn keep(fits: &mut [Fit], cam: &mut Camera, size: Vec2, room: Rect) {
    let Some(f) = fits.iter_mut().rev().find(|f| f.shows(cam)) else { return };
    let off = |a: Rect, b: Rect| (a.min - b.min).abs().max_elem().max((a.max - b.max).abs().max_elem());
    if off(f.room, room) < 0.25 && (f.size - size).abs().max_elem() < 0.25 {
        return;
    }
    (f.size, f.room) = (size, room);
    f.frame();
    (cam.target, cam.dist) = (f.cam.target, f.cam.dist);
}

/// What fits are made from: the parts where they are drawn, and the room for them.
pub(super) struct Framer<'a> {
    pub build: Option<&'a crate::real::Build>,
    pub rows: &'a [PartRow],
    pub rotations: &'a [(&'static str, Quat)],
    pub offsets: &'a [(&'static str, Vec3)],
    pub size: Vec2,
    pub room: Rect,
    /// On Motion, the joints' values: there all that the parts pass through is framed.
    pub moving: Option<(HashMap<String, f32>, ModelKind)>,
    /// It is still being made, and this is to have room as well.
    pub grows: Option<(Vec3, Vec3)>,
    /// Where the things bought are that are shown alone, which are no parts.
    pub bought: Option<(Vec3, Vec3)>,
}

impl Framer<'_> {
    /// All of the design, seen as `side` has it.
    pub fn all(&self, side: &Camera) -> Fit {
        let mut points = self.points(None, side.dir());
        points.extend(self.grows.into_iter().flat_map(|(lo, hi)| corners(lo, hi)));
        Fit { reach: self.moving.is_some(), ..Fit::new(points, side, self.size, self.room, 0.0, 40.0) }
    }

    /// Some of its parts, with room for their dimensions round them; all of it without any.
    pub fn parts(&self, parts: &[&'static str], side: &Camera) -> Fit {
        if parts.is_empty() {
            return self.all(side);
        }
        let mut points = self.points(Some(parts), side.dir());
        points.extend(self.bought.into_iter().flat_map(|(lo, hi)| corners(lo, hi)));
        Fit::new(points, side, self.size, self.room, 0.12, 5.0)
    }

    /// A box.
    pub fn span(&self, lo: Vec3, hi: Vec3, side: &Camera) -> Fit {
        Fit::new(corners(lo, hi), side, self.size, self.room, 0.12, 40.0)
    }

    fn points(&self, of: Option<&[&'static str]>, dir: Vec3) -> Vec<Vec3> {
        if let (None, Some((values, kind)), Some(b)) = (of, &self.moving, self.build) {
            let own: Vec<(&str, Vec<Vec3>)> = b.parts.iter().map(|p| (p.name, [Vec3::X, Vec3::Y, Vec3::Z].into_iter().flat_map(|d| extremes(p, d)).collect())).collect();
            let still = vec![vec![]];
            let all = crate::assembly::reach(values, *kind);
            return still
                .iter()
                .chain(&all)
                .enumerate()
                .flat_map(|(i, poses)| own.iter().filter_map(move |(n, own)| poses.iter().find(|p| p.0 == *n).map(|p| (p.1, p.2)).or((i == 0).then_some((Quat::IDENTITY, Vec3::ZERO))).map(|at| (own, at))))
                .flat_map(|(own, (rot, off))| own.iter().map(move |v| rot * *v + off))
                .collect();
        }
        let mut out = vec![];
        for r in self.rows.iter().filter(|r| of.is_none_or(|p| p.contains(&r.name))) {
            let off = self.offsets.iter().find(|o| o.0 == r.name).map_or(Vec3::ZERO, |o| o.1);
            let rot = self.rotations.iter().find(|o| o.0 == r.name).map_or(Quat::IDENTITY, |o| o.1);
            let own = match self.build.and_then(|b| b.part(r.name)) {
                Some(p) => extremes(p, rot.inverse() * dir),
                None => corners(r.lo, r.hi),
            };
            out.extend(own.into_iter().map(|v| rot * v + off));
        }
        out
    }
}

/// The outermost points of these designs as they are built, seen along `dir`.
pub(crate) fn outermost(kinds: &[ModelKind], dir: Vec3) -> Vec<Vec3> {
    kinds.iter().filter_map(|k| crate::real::get(*k)).flat_map(|b| b.parts.iter().flat_map(|p| extremes(p, dir)).collect::<Vec<_>>()).collect()
}

pub(crate) fn corners(lo: Vec3, hi: Vec3) -> Vec<Vec3> {
    (0..8).map(|i| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    fn seen(cam: &Camera, points: &[Vec3], size: Vec2) -> Rect {
        Rect::from_points(&points.iter().map(|p| cam.project(*p, size).unwrap()).collect::<Vec<_>>())
    }

    /// A long thing seen from a corner touches the room's edges one way and is in its middle the
    /// other, and still is once the room is another.
    #[test]
    fn a_fit_fills_the_room_and_stays_fitted() {
        let size = vec2(1200.0, 800.0);
        let points = corners(Vec3::ZERO, Vec3::new(300.0, 40.0, 60.0));
        let in_middle = |cam: &Camera, size: Vec2, room: Rect| {
            let r = seen(cam, &points, size);
            assert!((r.center() - room.center()).length() < 2.0, "{r:?} in {room:?}");
            assert!((r.width() / room.width()).max(r.height() / room.height()) > 0.97, "{r:?} in {room:?}");
            assert!(room.expand(2.0).contains_rect(r), "{r:?} in {room:?}");
        };
        let beside = Rect::from_min_max(pos2(380.0, 20.0), pos2(1180.0, 730.0));
        let mut fits = vec![];
        let mut cam = add(&mut fits, Fit::new(points.clone(), &Camera::iso(), size, beside, 0.0, 40.0));
        in_middle(&cam, size, beside);
        let all = beside.with_min_x(20.0);
        keep(&mut fits, &mut cam, size, all);
        cam.shift = Camera::shift_to(size, all);
        in_middle(&cam, size, all);
        // Zoomed by hand, it is left alone.
        cam.dist *= 0.8;
        let by_hand = cam;
        keep(&mut fits, &mut cam, size, beside);
        assert_eq!(cam, by_hand);
    }

    /// What would reach under the view cube is made smaller, still in the middle.
    #[test]
    fn a_fit_leaves_the_view_cube_clear() {
        let (size, room) = (vec2(900.0, 700.0), Rect::from_min_max(pos2(380.0, 40.0), pos2(860.0, 520.0)));
        let points = corners(Vec3::ZERO, Vec3::new(100.0, 100.0, 100.0));
        let front = Camera::from_dir(Vec3::NEG_Y);
        let r = seen(&Fit::new(points.clone(), &front, size, room, 0.0, 40.0).cam, &points, size);
        let c = cube(size, room);
        assert!(r.right() <= c.x + 3.0 || r.top() >= c.y - 3.0, "{r:?} under {c:?}");
        assert!((r.center() - room.center()).length() < 3.0 && r.width() > 0.6 * room.width(), "{r:?}");
    }
}
