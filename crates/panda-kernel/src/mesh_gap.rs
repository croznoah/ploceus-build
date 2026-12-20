//! Edge samples where two edges of one face pass close by each other without meeting (a hole
//! 1e-4 mm inside a face's outer edge, a cylinder nearly tangent to a wall). Chords sag
//! inside their curves by up to the chord tolerance, so two edges closer than that can have
//! crossing chords: the face's boundary polygon folds and its triangulation leaves holes.
//! Where the edges are close, each one's stretches between samples are halved until their
//! sag is under a quarter of the gap there, so the chords keep the curves' order.

use crate::mesh::MeshParams;
use crate::topo::Body;
use panda_geom::{Curve, Vec3};

/// Gaps under this are a shared vertex or a cusp (`match_cusp_samples`), not a near pass.
const MIN_GAP: f64 = 2e-6;
/// Chords shorter than this (mm) are not split: their sag is far below any gap that matters.
const MIN_CHORD: f64 = 1e-4;
/// At most this many samples added to one edge.
const MAX_ADDED: usize = 4000;

fn dist_to_edge(c: &Curve, t0: f64, t1: f64, p: Vec3) -> f64 {
    let (lo, hi) = (t0.min(t1), t0.max(t1));
    let mut t = c.project(p);
    if c.is_periodic() {
        let mid = 0.5 * (lo + hi);
        t += ((mid - t) / std::f64::consts::TAU).round() * std::f64::consts::TAU;
    }
    let inside = if t >= lo && t <= hi { c.eval(t).distance(p) } else { f64::INFINITY };
    inside.min(c.eval(t0).distance(p)).min(c.eval(t1).distance(p))
}

fn sample_box(c: &Curve, ts: &[f64], pad: f64) -> (Vec3, Vec3) {
    let mut lo = Vec3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY };
    let mut hi = -lo;
    for &t in ts {
        let p = c.eval(t);
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let g = Vec3 { x: pad, y: pad, z: pad };
    (lo - g, hi + g)
}

fn boxes_meet(a: &(Vec3, Vec3), b: &(Vec3, Vec3)) -> bool {
    a.0.x <= b.1.x && b.0.x <= a.1.x && a.0.y <= b.1.y && b.0.y <= a.1.y && a.0.z <= b.1.z && b.0.z <= a.1.z
}

/// Refine `ts` (each edge's sample parameters, in its own direction) where edges of one face
/// pass within twice the chord tolerance of each other.
pub(crate) fn refine_close_samples(b: &Body, ts: &mut [Vec<f64>], params: &MeshParams) {
    let near = 2.0 * params.chord_tol;
    let mut edges_of: Vec<Vec<usize>> = vec![Vec::new(); b.faces.len()];
    for ce in &b.coedges {
        let f = b.loops[ce.loop_.ix()].face.ix();
        if !edges_of[f].contains(&ce.edge.ix()) {
            edges_of[f].push(ce.edge.ix());
        }
    }
    let boxes: Vec<(Vec3, Vec3)> = b.edges.iter().zip(ts.iter()).map(|(e, t)| sample_box(&e.curve, t, near)).collect();
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for es in &edges_of {
        for (x, &ea) in es.iter().enumerate() {
            for &eb in &es[x + 1..] {
                if boxes_meet(&boxes[ea], &boxes[eb]) {
                    pairs.push((ea.min(eb), ea.max(eb)));
                }
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    let mut added = vec![0usize; b.edges.len()];
    for (ea, eb) in pairs {
        for (i, other) in [(ea, eb), (eb, ea)] {
            let (e, o) = (&b.edges[i], &b.edges[other]);
            let mut k = 0;
            while k + 1 < ts[i].len() {
                let (t0, t1) = (ts[i][k], ts[i][k + 1]);
                let tm = 0.5 * (t0 + t1);
                let (a, z, m) = (e.curve.eval(t0), e.curve.eval(t1), e.curve.eval(tm));
                // Off the chord, square to it (the middle parameter need not be the middle
                // of the chord).
                let d = z - a;
                let l2 = d.dot(d);
                let f = if l2 > 0.0 { ((m - a).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let sag = m.distance(a + d * f);
                // The closest the other edge comes along this stretch.
                let gap = [0.25, 0.5, 0.75].iter().map(|&f| dist_to_edge(&o.curve, o.t0, o.t1, e.curve.eval(t0 + (t1 - t0) * f))).fold(f64::INFINITY, f64::min);
                if gap < near && gap > MIN_GAP && sag > 0.25 * gap && l2 > MIN_CHORD * MIN_CHORD && added[i] < MAX_ADDED && (t1 - t0).abs() > 1e-12 * (1.0 + tm.abs()) {
                    ts[i].insert(k + 1, tm);
                    added[i] += 1;
                    continue;
                }
                k += 1;
            }
        }
    }
}
