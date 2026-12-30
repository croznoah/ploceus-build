//! What a blend is asked to be.

use crate::topo::{Body, EdgeId};
use ploceus_geom::math::Math;
use ploceus_geom::{Curve, Vec3};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendKind {
    Fillet,
    Chamfer,
}

impl BlendKind {
    pub fn name(self) -> &'static str {
        match self {
            BlendKind::Fillet => "fillet",
            BlendKind::Chamfer => "chamfer",
        }
    }
}

/// A blend's size. Along a chain of edges: `start` at the chain's end toward -x (or -y or -z:
/// along whichever axis the chain spans most), `end` at the other end, linear in arc length
/// between; a closed loop has no ends and takes one size. Or, with `along`, a size that
/// follows position: `start` where the picked edges reach least far along the direction,
/// `end` where they reach furthest, linear in between, for every edge (closed loops too).
/// Edges that meet agree on the size there, whichever blend they are in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub start: f64,
    pub end: f64,
    /// The direction the size follows, and how far along it the balls (a fillet's centres;
    /// a chamfer's edge points) at the picked edges' extremes reach: the size is `start` at
    /// the first, `end` at the second (see `blend_sized`).
    pub along: Option<(Vec3, f64, f64)>,
}

impl Size {
    pub fn constant(s: f64) -> Size {
        Size { start: s, end: s, along: None }
    }
    /// From `start` at the chain's -x (-y, -z) end to `end` at the other.
    pub fn range(start: f64, end: f64) -> Size {
        Size { start, end, along: None }
    }
    /// From `start` to `end` along `dir` across the picked edges (their reach is filled in
    /// by `blend_sized`).
    pub fn along(start: f64, end: f64, dir: Vec3) -> Size {
        Size { start, end, along: Some((dir.normalized(), f64::NAN, f64::NAN)) }
    }
    /// From `start` at position `lo` along the unit direction of `dir` (`p · dir`) to `end`
    /// at `hi`, whatever edges it is used on (one law shared by several blends: they agree
    /// where they meet).
    pub fn along_span(start: f64, end: f64, dir: Vec3, lo: f64, hi: f64) -> Size {
        Size { start, end, along: Some((dir.normalized(), lo, hi)) }
    }
    pub fn varies(&self) -> bool {
        (self.start - self.end).abs() > 1e-12
    }
    /// Does the size follow position (rather than run along each chain)?
    pub fn by_position(&self) -> bool {
        self.varies() && self.along.is_some()
    }
    pub fn at(&self, f: f64) -> f64 {
        self.start + (self.end - self.start) * f
    }
    /// The size at point `p` (a fillet ball's centre, a chamfer's edge point); `start` if the
    /// size does not follow position.
    pub fn at_point(&self, p: Vec3) -> f64 {
        match self.along {
            Some((d, lo, hi)) if self.varies() && hi > lo => self.at(((p.dot(d) - lo) / (hi - lo)).clamp(0.0, 1.0)),
            _ => self.start,
        }
    }
    /// With `along`: the points of `edges` reaching least and most far along it, (edge,
    /// parameter, how far); every edge through such a point (a corner) is there.
    pub fn extremes(b: &Body, edges: &[EdgeId], d: Vec3) -> Option<[Vec<(EdgeId, f64, f64)>; 2]> {
        let mut all: Vec<(EdgeId, f64, f64)> = Vec::new();
        for &e in edges {
            let ed = &b.edges[e.ix()];
            let mut see = |t: f64| all.push((e, t, ed.curve.eval(t).dot(d)));
            let (t0, t1) = (ed.t0.min(ed.t1), ed.t0.max(ed.t1));
            match &ed.curve {
                Curve::Circle { frame, .. } => {
                    // The circle's extremes along d, where they lie on the arc.
                    let a = frame.y.dot(d).datan2(frame.x.dot(d));
                    for t in [a, a + std::f64::consts::PI] {
                        let t = t + ((t0 - t) / TAU).ceil() * TAU;
                        if t <= t1 {
                            see(t);
                        }
                    }
                }
                Curve::Line { .. } => {}
                _ => {
                    let n = 256;
                    for i in 1..n {
                        see(t0 + (t1 - t0) * i as f64 / n as f64);
                    }
                }
            }
            see(t0);
            see(t1);
        }
        let lo = all.iter().map(|x| x.2).fold(f64::INFINITY, f64::min);
        let hi = all.iter().map(|x| x.2).fold(f64::NEG_INFINITY, f64::max);
        if !lo.is_finite() {
            return None;
        }
        let at = |v: f64| all.iter().copied().filter(|x| (x.2 - v).abs() < 1e-9 * (1.0 + v.abs())).collect::<Vec<_>>();
        Some([at(lo), at(hi)])
    }
}
