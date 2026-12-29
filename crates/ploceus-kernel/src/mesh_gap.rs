//! Edge samples where two edges of one face pass close by each other without meeting (a hole
//! 1e-4 mm inside a face's outer edge, a cylinder nearly tangent to a wall). Chords sag
//! inside their curves by up to the chord tolerance, so two edges closer than that can have
//! crossing chords: the face's boundary polygon folds and its triangulation leaves holes.
//! Where the edges are close, each one's stretches between samples are halved until their
//! sag is under a quarter of the gap there, so the chords keep the curves' order.

use ploceus_geom::math::Math;
use crate::mesh::MeshParams;
use crate::topo::Body;
use ploceus_geom::{Curve, Vec3};

/// Gaps under this are a shared vertex or a cusp (`match_cusp_samples`), not a near pass.
const MIN_GAP: f64 = 2e-6;
/// Chords shorter than this (mm) are not split: their sag is far below any gap that matters.
const MIN_CHORD: f64 = 1e-4;
/// At most this many samples added to one edge.
const MAX_ADDED: usize = 4000;

pub(crate) fn dist_to_edge(c: &Curve, t0: f64, t1: f64, p: Vec3) -> f64 {
    let (lo, hi) = (t0.min(t1), t0.max(t1));
    let mut t = c.project(p);
    if c.is_periodic() {
        let mid = 0.5 * (lo + hi);
        t += ((mid - t) / std::f64::consts::TAU).round() * std::f64::consts::TAU;
    }
    let inside = if t >= lo && t <= hi { c.eval(t).distance(p) } else { f64::INFINITY };
    inside.min(c.eval(t0).distance(p)).min(c.eval(t1).distance(p))
}

fn pts_box(pts: &[Vec3], pad: f64) -> (Vec3, Vec3) {
    let mut lo = Vec3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY };
    let mut hi = -lo;
    for &p in pts {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let g = Vec3 { x: pad, y: pad, z: pad };
    (lo - g, hi + g)
}

fn box_dist(bx: &(Vec3, Vec3), p: Vec3) -> f64 {
    let d = |v: f64, lo: f64, hi: f64| (lo - v).max(0.0).max(v - hi);
    let (dx, dy, dz) = (d(p.x, bx.0.x, bx.1.x), d(p.y, bx.0.y, bx.1.y), d(p.z, bx.0.z, bx.1.z));
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn boxes_meet(a: &(Vec3, Vec3), b: &(Vec3, Vec3)) -> bool {
    a.0.x <= b.1.x && b.0.x <= a.1.x && a.0.y <= b.1.y && b.0.y <= a.1.y && a.0.z <= b.1.z && b.0.z <= a.1.z
}

/// Refine `ts` (each edge's sample parameters, in its own direction) where edges of one face
/// pass within twice the chord tolerance of each other.
pub(crate) fn refine_close_samples(b: &Body, ts: &mut [Vec<f64>], params: &MeshParams, keep: Option<&[bool]>) {
    let near = 2.0 * params.chord_tol;
    let mut edges_of: Vec<Vec<usize>> = vec![Vec::new(); b.faces.len()];
    // Each edge's coedges, as (face, coedge index).
    let mut uses: Vec<Vec<(usize, usize)>> = vec![Vec::new(); b.edges.len()];
    let mut edge_used = vec![keep.is_none(); b.edges.len()];
    for (ci, ce) in b.coedges.iter().enumerate() {
        let f = b.loops[ce.loop_.ix()].face.ix();
        if keep.is_some_and(|k| !k[f]) {
            continue;
        }
        let ei = ce.edge.ix();
        edge_used[ei] = true;
        uses[ei].push((f, ci));
        if !edges_of[f].contains(&ei) {
            edges_of[f].push(ei);
        }
    }
    let metric: Vec<(f64, f64)> = (0..b.faces.len()).map(|f| {
        if keep.is_some_and(|k| !k[f]) { (1.0, 1.0) } else { b.surfaces[b.faces[f].surface.ix()].metric_scale() }
    }).collect();
    // Each edge's sample points evaluated once (skipped edges stay empty).
    let mut pts: Vec<Vec<Vec3>> = b
        .edges
        .iter()
        .zip(ts.iter())
        .enumerate()
        .map(|(i, (e, t))| if edge_used[i] { t.iter().map(|&t| e.curve.eval(t)).collect() } else { Vec::new() })
        .collect();
    let boxes: Vec<(Vec3, Vec3)> = pts.iter().map(|p| pts_box(p, near)).collect();
    // Unpadded sample boxes widened by the chord sag only, for a cheap reject per stretch
    // before projecting onto the other edge (projection onto splines is costly).
    let tight: Vec<(Vec3, Vec3)> = pts.iter().map(|p| pts_box(p, params.chord_tol)).collect();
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
        // Edges that meet (one's end lying on the other: a cusp, or a shared vertex) close in
        // on each other towards that point; only edges that pass by without meeting have
        // their gap measured at sample points too.
        // Asked only once a stretch comes close (it projects onto splines, which is costly).
        let meet = std::cell::LazyCell::new(|| {
            let (x, y) = (&b.edges[ea], &b.edges[eb]);
            let ends = |c: &crate::topo::Edge| [c.curve.eval(c.t0), c.curve.eval(c.t1)];
            let (ex, ey) = (ends(x), ends(y));
            let on = |p: Vec3, c: &crate::topo::Edge| dist_to_edge(&c.curve, c.t0, c.t1, p) <= 1e-5;
            // (An end on an end, the usual case, needs no projection.)
            ex.iter().any(|p| ey.iter().any(|q| q.distance(*p) <= 1e-5)) || ex.iter().any(|&p| on(p, y)) || ey.iter().any(|&p| on(p, x))
        });
        for (i, other) in [(ea, eb), (eb, ea)] {
            let (e, o) = (&b.edges[i], &b.edges[other]);
            let mut k = 0;
            while k + 1 < ts[i].len() {
                let (t0, t1) = (ts[i][k], ts[i][k + 1]);
                let tm = 0.5 * (t0 + t1);
                let (a, z, m) = (pts[i][k], pts[i][k + 1], e.curve.eval(tm));
                // Off the chord, square to it (the middle parameter need not be the middle
                // of the chord).
                let d = z - a;
                let l2 = d.dot(d);
                let f = if l2 > 0.0 { ((m - a).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let mut sag = m.distance(a + d * f);
                // The triangulation works on each face's (u, v) polygon, where a curve can bend
                // far more than in space (a circle across a sphere's parameter lines): its
                // chords there sag by more, and can cross a hole a hair inside the face. Take
                // the larger sag, in the faces both edges bound, scaled to millimetres.
                if box_dist(&tight[other], m) <= near + 0.5 * l2.sqrt() + sag {
                    for &(fa, ca) in &uses[i] {
                        if !uses[other].iter().any(|&(fb, _)| fb == fa) {
                            continue;
                        }
                        let pc = &b.coedges[ca].pcurve;
                        let (ua, uz, um) = (pc.eval(t0), pc.eval(t1), pc.eval(tm));
                        let (sx, sy) = metric[fa];
                        let (dx, dy) = ((uz.x - ua.x) * sx, (uz.y - ua.y) * sy);
                        let (mx, my) = ((um.x - ua.x) * sx, (um.y - ua.y) * sy);
                        let ll = dx * dx + dy * dy;
                        let g = if ll > 0.0 { ((mx * dx + my * dy) / ll).clamp(0.0, 1.0) } else { 0.0 };
                        let uv_sag = (mx - dx * g).dhypot(my - dy * g);
                        if uv_sag.is_finite() {
                            sag = sag.max(uv_sag);
                        }
                    }
                }
                // Splitting needs gap < 4 * sag and gap < near. The stretch lies within half
                // its chord plus its sag of its middle point, and the other edge within the
                // chord tolerance of its polyline, so if the stretch's ball stays farther than
                // this from the other's sample box (cheap) or polyline, it cannot qualify.
                let reach = (4.0 * sag).min(near) + 0.5 * l2.sqrt() + sag;
                let may_split = l2 > MIN_CHORD * MIN_CHORD && added[i] < MAX_ADDED && (t1 - t0).abs() > 1e-12 * (1.0 + tm.abs());
                if sag <= 0.25 * MIN_GAP || !may_split || box_dist(&tight[other], m) > reach || poly_dist(&pts[other], m, reach + params.chord_tol) > reach + params.chord_tol {
                    k += 1;
                    continue;
                }
                // The closest the other edge comes along this stretch; for edges that do not
                // meet, its ends included (a hole can pass closest to a sample, inside the
                // wedge between the curve and the chords leaving it).
                let mut probes: Vec<Vec3> = [0.25, 0.5, 0.75].iter().map(|&f| e.curve.eval(t0 + (t1 - t0) * f)).collect();
                if !*meet {
                    probes.extend([a, z]);
                }
                // One farther than the widest gap that splits has no say (as above, by the
                // other edge's polyline).
                let far = (4.0 * sag).min(near) + 2.0 * params.chord_tol;
                probes.retain(|&p| poly_dist(&pts[other], p, far) <= far);
                let gap = probes.iter().map(|&p| dist_to_edge(&o.curve, o.t0, o.t1, p)).fold(f64::INFINITY, f64::min);
                if gap < near && gap > MIN_GAP && sag > 0.25 * gap {
                    ts[i].insert(k + 1, tm);
                    pts[i].insert(k + 1, m);
                    added[i] += 1;
                    continue;
                }
                k += 1;
            }
        }
    }
}

/// The distance from `p` to the polyline through `pts`, or anything over `stop` once it is
/// clear the polyline stays farther than that.
fn poly_dist(pts: &[Vec3], p: Vec3, stop: f64) -> f64 {
    let mut best = f64::INFINITY;
    for w in pts.windows(2) {
        let (a, d) = (w[0], w[1] - w[0]);
        let l2 = d.dot(d);
        let f = if l2 > 0.0 { ((p - a).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
        best = best.min(p.distance(a + d * f));
        if best <= stop {
            return best;
        }
    }
    best
}
