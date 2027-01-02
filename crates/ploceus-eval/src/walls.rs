//! Wall thickness: how much material stands between faces that look away from each other.
//!
//! From points spread over every face (its corners too) a ray goes straight in to the face across.
//! The thinnest spot of each pair of faces is then closed in on, and measured on the exact
//! surfaces. Two inside corners with little between them (pockets that all but meet) have no faces
//! opposite each other: there rays go in from the corner's own edge.

use crate::checks::Bvh;
use crate::reads::{Fp, body_key};
use ploceus_geom::math::Math;
use ploceus_geom::{Surface, Vec3, v3};
use ploceus_kernel::{Body, FaceId, MeshParams};
use std::collections::{HashMap, HashSet};

/// Walls smaller than this (mm²) are corners, not walls.
const MIN_AREA: f64 = 0.5;
/// How squarely two faces must look away from each other to have a wall between them.
const FACING: f64 = -0.9;
const CHORD: f64 = 0.02;
/// How far a cell of a curved face can stand off its own facet's plane, with room to spare.
const SAG: f64 = 0.1;
/// Rays go in this far apart (mm), further apart on a large part: about `MANY` of them.
const APART: f64 = 1.0;
const MANY: f64 = 30_000.0;
/// How fast a wall between facing faces can thin out along itself (they are within 26 degrees).
const SLOPE: f64 = 0.5;
/// A face narrower than this (mm) between two others is a strip, not a side of its own.
const STRIP: f64 = 0.3;

/// Thin walls of one body: per pair of faces, the thinnest spot, where, and how much area.
#[derive(Clone, Debug)]
pub(crate) struct Wall {
    pub thick: f64,
    pub at: Vec3,
    pub faces: (FaceId, FaceId),
    pub area: f64,
}

/// Walls between opposite faces of `b` (thickness measured straight in from each face),
/// grouped by face pair: the thinnest spot of each pair and the area thinner than `under`.
/// Faces of `skip` features are left out; those of `threads` are walls only with other faces (a
/// bore beside the thread's root), not among themselves.
pub(crate) fn walls(b: &Body, skip: &[String], threads: &[String], under: f64) -> Vec<Wall> {
    crate::cache::memo(|| Fp::new("walls").key(body_key(b)).debug(&skip).debug(&threads).num(under).end(), || measured(b, skip, threads, under, &|_| true))
}

/// A piece of a facet, measured at its middle.
#[derive(Clone, Copy)]
struct Cell {
    tri: usize,
    c: [Vec3; 3],
}

impl Cell {
    fn mid(&self) -> Vec3 {
        (self.c[0] + self.c[1] + self.c[2]) / 3.0
    }
    fn size(&self) -> f64 {
        let [p, q, r] = self.c;
        p.distance(q).max(q.distance(r)).max(r.distance(p))
    }
    fn area(&self) -> f64 {
        let [p, q, r] = self.c;
        (q - p).cross(r - p).length() / 2.0
    }
    /// Cut in two across its longest side.
    fn halves(&self) -> [Cell; 2] {
        let [p, q, r] = self.c;
        let (a, b, c) = if p.distance(q) >= q.distance(r) && p.distance(q) >= r.distance(p) {
            (p, q, r)
        } else if q.distance(r) >= r.distance(p) {
            (q, r, p)
        } else {
            (r, p, q)
        };
        let m = (a + b) / 2.0;
        [Cell { tri: self.tri, c: [a, m, c] }, Cell { tri: self.tri, c: [m, b, c] }]
    }
}

/// One measurement: how thick, where, between which faces, and what of the face it stands for.
struct Spot {
    thick: f64,
    at: Vec3,
    faces: (FaceId, FaceId),
    area: f64,
    /// What to look closer at (none where the figure is final).
    cell: Option<Cell>,
    /// Measured from an inside corner's edge: the surfaces themselves are not nearest there.
    corner: bool,
}

struct Group {
    wall: Wall,
    corner: bool,
    cells: Vec<(f64, Cell)>,
}

struct Look<'a> {
    /// Only the thinnest of all is asked for.
    least: bool,
    b: &'a Body,
    bvh: &'a Bvh,
    under: f64,
    skipped: Vec<bool>,
    thread: Vec<bool>,
    beside: HashSet<(FaceId, FaceId)>,
    /// `across_strips`.
    strips: HashSet<(FaceId, FaceId)>,
    /// The points of pits.
    tips: Vec<Tip>,
    /// The normal at each facet's middle, once asked for.
    facing: Vec<std::sync::OnceLock<Option<Vec3>>>,
}

fn pair(a: FaceId, b: FaceId) -> (FaceId, FaceId) {
    if a.0 <= b.0 { (a, b) } else { (b, a) }
}

impl Look<'_> {
    fn corners(&self, i: usize) -> [Vec3; 3] {
        self.bvh.m.triangles[i].map(|k| self.bvh.m.positions[k as usize])
    }
    /// The normal of facet `i` at `x`. (Along the faces' own normals: a long thin facet (along the
    /// crease where two rounds meet) can lean far off its face while staying within the chord
    /// tolerance, and a ray straight in from it runs sideways into the face beside. Only a facet
    /// thin across can lean that far. Projecting onto a spline face is slow, so there it is done
    /// once a facet, and its others keep their own.)
    fn normal(&self, i: usize, x: Vec3) -> Option<Vec3> {
        let sf = self.b.surface_of(self.bvh.m.tri_face[i]);
        if matches!(sf, Surface::Spline(_)) { self.facing(i) } else { Some(self.out(i, sf.project(x))) }
    }
    fn out(&self, i: usize, uv: ploceus_geom::Vec2) -> Vec3 {
        let f = self.bvh.m.tri_face[i];
        self.b.surface_of(f).normal(uv.x, uv.y) * if self.b.faces[f.ix()].sense { 1.0 } else { -1.0 }
    }
    /// The normal at the middle of facet `i`.
    fn facing(&self, i: usize) -> Option<Vec3> {
        *self.facing[i].get_or_init(|| {
            let [p, q, r] = self.corners(i);
            let n = (q - p).cross(r - p);
            let longest = (q - p).length().max((r - q).length()).max((p - r).length());
            let mid = (p + q + r) / 3.0;
            if n.length() < 1e-12 {
                return None;
            }
            Some(match self.b.surface_of(self.bvh.m.tri_face[i]) {
                Surface::Spline(_) if n.length() / longest >= 25.0 * CHORD => n.normalized(),
                Surface::Spline(sp) => self.out(i, sp.project_nearly(mid)),
                sf => self.out(i, sf.project(mid)),
            })
        })
    }
    /// Straight in from `g` on facet `i`: how far to the face across, and the two faces.
    fn across(&self, i: usize, g: Vec3) -> Option<(f64, Vec3, (FaceId, FaceId))> {
        let n = self.normal(i, g)?;
        // Only a crossing nearer than `under` can make a thin wall.
        let (s, j) = self.bvh.first_hit_segment(g, g - n * self.under, -n, self.under, 1e-4, |_| true)?;
        let (f, fj) = (self.bvh.m.tri_face[i], self.bvh.m.tri_face[j]);
        if self.skipped[fj.ix()] || self.thread[f.ix()] && self.thread[fj.ix()] || s >= self.under || self.normal(j, g - n * s)?.dot(n) > FACING {
            return None;
        }
        // (A face across from itself by its facets alone, folded where they are slivers along a
        // seam, looks the same way at both.)
        if f == fj && let Surface::Spline(sp) = self.b.surface_of(f) {
            let [a, b] = [(i, g), (j, g - n * s)].map(|(k, p)| self.out(k, sp.project_nearly(p)));
            if a.dot(b) > FACING {
                return None;
            }
        }
        Some((s, g - n * (s / 2.0), pair(f, fj)))
    }
    /// Whether two faces run into each other in a sharp edge or a point (a wedge's sides, a cone
    /// about its tip): no thickness is the thinnest there, so it is measured mid-facet alone.
    fn runs_out(&self, (f, g): (FaceId, FaceId)) -> bool {
        if f == g { !matches!(self.b.surface_of(f), Surface::Cylinder { .. } | Surface::Torus { .. }) } else { self.beside.contains(&(f, g)) || self.strips.contains(&(f, g)) }
    }
    /// Every measurement of facet `i`, in pieces no larger than `apart`.
    fn facet(&self, i: usize, apart: f64, out: &mut Vec<Spot>) {
        let whole = Cell { tri: i, c: self.corners(i) };
        if whole.area() < 1e-12 {
            return;
        }
        let small = whole.size() <= apart;
        let g = whole.mid();
        if let Some((thick, at, faces)) = self.across(i, g)
            && (small || self.runs_out(faces))
        {
            out.push(Spot { thick, at, faces, area: whole.area(), cell: (!self.runs_out(faces)).then_some(whole), corner: false });
        }
        // Nothing across the whole of it: nothing across any part.
        let f = self.bvh.m.tri_face[i];
        let bare = |c: &Cell| {
            let Some(n) = self.under.is_finite().then(|| self.normal(i, c.mid())).flatten() else { return false };
            // (Only what faces back at it can be the other side: not the walls beside it.)
            let faces_back = |j: usize| {
                let fj = self.bvh.m.tri_face[j];
                if self.skipped[fj.ix()] || self.thread[f.ix()] && self.thread[fj.ix()] {
                    return false;
                }
                let t = self.corners(j).map(|p| (c.c[0] - p).dot(n));
                let (Some(a), Some(b)) = (self.facing(i), self.facing(j)) else { return true };
                a.dot(b) < FACING + 0.35 && t.iter().any(|d| *d > -SAG) && t.iter().any(|d| *d < self.under + SAG) && !self.runs_out(pair(f, fj))
            };
            let far = c.c.map(|p| p - n * self.under);
            let all = [c.c, far].concat();
            let (lo, hi) = all.iter().fold((all[0], all[0]), |(l, h), p| (l.min(*p), h.max(*p)));
            !self.bvh.any_near(lo, hi, faces_back)
        };
        if bare(&whole) {
            return;
        }
        for c in whole.c {
            let d = g - c;
            let p = c + d * (0.01 / d.length().max(1e-9)).min(0.3);
            if let Some((thick, at, faces)) = self.across(i, p)
                && !self.runs_out(faces)
            {
                out.push(Spot { thick, at, faces, area: 0.0, cell: None, corner: false });
            }
        }
        if small {
            return;
        }
        let mut stack = whole.halves().to_vec();
        while let Some(c) = stack.pop() {
            if bare(&c) {
                continue;
            }
            if c.size() > apart {
                stack.extend(c.halves());
            } else if let Some((thick, at, faces)) = self.across(i, c.mid())
                && !self.runs_out(faces)
            {
                out.push(Spot { thick, at, faces, area: c.area(), cell: Some(c), corner: false });
            }
        }
    }
    /// From the edge of an inside corner, into the material between its two faces.
    fn from_corner(&self, e: &Inside, apart: f64, out: &mut Vec<Spot>) {
        let n = (e.p.distance(e.q) / apart).ceil().max(1.0) as usize;
        for k in 0..n {
            let g = e.p + (e.q - e.p) * ((k as f64 + 0.5) / n as f64);
            let best = (1..8)
                .filter_map(|t| {
                    let d = (e.a * (t as f64 / 8.0) + e.b * (1.0 - t as f64 / 8.0)).try_normalized()?;
                    let (s, j) = self.bvh.first_hit_segment(g, g - d * self.under, -d, self.under, 1e-4, |_| true)?;
                    let f = self.bvh.m.tri_face[j];
                    let own = f == e.faces.0 || f == e.faces.1 || self.beside.contains(&pair(f, e.faces.0)) && self.beside.contains(&pair(f, e.faces.1));
                    // (Out through a face at a slant is past a corner of the part, not across a wall.)
                    let squarely = self.normal(j, g - d * s).is_none_or(|n| n.dot(d) < -0.5);
                    (!own && squarely && !self.skipped[f.ix()] && s < self.under).then_some((s, g - d * (s / 2.0), f))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            // (Nearest is a face beside these two but for a strip: no wall, nor is what lies past it.)
            let by = |q: (FaceId, FaceId)| self.beside.contains(&q) || self.strips.contains(&q);
            if let Some((mut thick, mut at, f)) = best.filter(|&(_, _, f)| !(by(pair(f, e.faces.0)) && by(pair(f, e.faces.1)))) {
                // (The mesh cuts across round edges and faces: from the edge itself to the face itself.)
                let [sa, sb, sf] = [e.faces.0, e.faces.1, f].map(|f| self.b.surface_of(f));
                if ![sa, sb, sf].iter().any(|s| matches!(s, Surface::Spline(_))) {
                    let near = |s: &Surface, p: Vec3| {
                        let uv = s.project(p);
                        s.eval(uv.x, uv.y)
                    };
                    let edge = (0..12).fold(g, |p, _| near(sb, near(sa, p)));
                    let there = near(sf, g + (at - g) * 2.0);
                    if edge.distance(g) < 0.1 && (edge.distance(there) - thick).abs() < 0.1 {
                        (thick, at) = (edge.distance(there), (edge + there) / 2.0);
                    }
                }
                out.push(Spot { thick, at, faces: pair(e.faces.0, f), area: thick * e.p.distance(e.q) / n as f64, cell: None, corner: true });
            }
        }
    }
    /// From the point of a pit, on into the material.
    fn from_tip(&self, t: &Tip, out: &mut Vec<Spot>) {
        let side = t.on.any_perpendicular().normalized();
        let other = t.on.cross(side);
        // (Straight on, and round that as far as the pit's own sides look.)
        let ways = std::iter::once(t.on).chain((1..4).flat_map(|k| (0..12).map(move |i| (k as f64 * 0.35, std::f64::consts::TAU * i as f64 / 12.0))).map(|(off, a)| {
            let ((s, c), (sa, ca)) = (off.dsin_cos(), a.dsin_cos());
            t.on * c + (side * ca + other * sa) * s
        }));
        let best = ways.filter_map(|d| {
            let from = t.at + d * 1e-3;
            let (s, j) = self.bvh.first_hit_segment(from, from + d * self.under, d, self.under, 1e-4, |_| true)?;
            let f = self.bvh.m.tri_face[j];
            let squarely = self.normal(j, from + d * s).is_none_or(|n| n.dot(d) > 0.5);
            (f != t.face && squarely && !self.skipped[f.ix()]).then_some((s + 1e-3, d, f))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((mut thick, d, f)) = best else { return };
        let mut there = t.at + d * thick;
        let sf = self.b.surface_of(f);
        if !matches!(sf, Surface::Spline(_)) {
            let uv = sf.project(there);
            let on = sf.eval(uv.x, uv.y);
            if (on.distance(t.at) - thick).abs() < 0.1 {
                (there, thick) = (on, on.distance(t.at));
            }
        }
        if thick < self.under {
            out.push(Spot { thick, at: (t.at + there) / 2.0, faces: pair(t.face, f), area: MIN_AREA, cell: None, corner: true });
        }
    }
    /// The thinnest spot of a group, closed in on from its thinnest pieces.
    fn close_in(&self, g: &mut Group) {
        let mut left = std::mem::take(&mut g.cells);
        for _ in 0..200 {
            let Some(k) = (0..left.len()).min_by(|&i, &j| left[i].0.total_cmp(&left[j].0)) else { return };
            let (low, c) = left.swap_remove(k);
            if low > g.wall.thick - 1e-3 || c.size() < 0.02 {
                return;
            }
            for h in c.halves() {
                let Some((s, at, faces)) = self.across(h.tri, h.mid()) else { continue };
                if faces != g.wall.faces {
                    continue;
                }
                if s < g.wall.thick {
                    (g.wall.thick, g.wall.at, g.corner) = (s, at, false);
                }
                left.push((s - SLOPE * h.size(), h));
            }
        }
    }
}

/// The point of a pit that narrows to one, as a drill leaves it: where, which way that looks into the material, and whose.
struct Tip {
    at: Vec3,
    on: Vec3,
    face: FaceId,
}

/// Those of the faces `takes`. (Their sides look away from nothing square to them, and a hole drilled to 0.3 mm of the other side had walls of 2.6.)
fn tips(b: &Body, m: &ploceus_kernel::Mesh, takes: &dyn Fn(FaceId) -> bool) -> Vec<Tip> {
    let mut out: Vec<Tip> = Vec::new();
    for (k, face) in b.faces.iter().enumerate() {
        let f = FaceId(k as u32);
        let Surface::Cone { frame, radius, half_angle } = b.surface_of(f) else { continue };
        // (Its normal looks away from its axis: a pit's is turned over.)
        if face.sense || half_angle.abs() < 0.05 || !takes(f) {
            continue;
        }
        let t = half_angle.dtan();
        let at = frame.origin + frame.z * (-radius / t);
        let reaches = m.triangles.iter().zip(&m.tri_face).any(|(t, g)| *g == f && t.iter().any(|i| m.positions[*i as usize].distance(at) < 0.02));
        if reaches && !out.iter().any(|o| o.at.distance(at) < 0.02) {
            out.push(Tip { at, on: frame.z * -t.signum(), face: f });
        }
    }
    out
}

/// A piece of an edge where the two faces make an inside corner, with their normals.
struct Inside {
    p: Vec3,
    q: Vec3,
    a: Vec3,
    b: Vec3,
    faces: (FaceId, FaceId),
}

fn inside_corners(body: &Body, m: &ploceus_kernel::Mesh, takes: &dyn Fn(FaceId, FaceId) -> bool) -> Vec<Inside> {
    let mut open: HashMap<(u32, u32), usize> = HashMap::new();
    let mut out = Vec::new();
    let normal = |i: usize| {
        let [p, q, r] = m.triangles[i].map(|k| m.positions[k as usize]);
        (q - p).cross(r - p).try_normalized()
    };
    for (i, t) in m.triangles.iter().enumerate() {
        for k in 0..3 {
            let (u, v) = (t[k], t[(k + 1) % 3]);
            let Some(o) = open.remove(&(v, u)) else {
                open.insert((u, v), i);
                continue;
            };
            let (f, g) = (m.tri_face[i], m.tri_face[o]);
            if f == g || !takes(f, g) {
                continue;
            }
            let (Some(a), Some(b)) = (normal(i), normal(o)) else { continue };
            let (p, q) = (m.positions[u as usize], m.positions[v as usize]);
            let far = m.triangles[o].into_iter().find(|x| *x != u && *x != v).map_or(p, |x| m.positions[x as usize]);
            // (The facets of a face a few hundredths across lean anyhow, so the faces themselves say
            // too: two that run smoothly into each other, as a small round does into the wall
            // beside it, make no corner, and a thin bevel's is an outside one.)
            let real = || {
                let [n, o] = [f, g].map(|f| {
                    let uv = body.surface_of(f).project((p + q) / 2.0);
                    body.face_normal(f, uv.x, uv.y)
                });
                n.dot(o) < 0.9 && n.cross(o).dot(q - p) < 0.0
            };
            if a.dot(b) < 0.9 && a.dot(b) > -0.999 && (far - p).dot(a) > 1e-6 && real() {
                out.push(Inside { p, q, a, b, faces: pair(f, g) });
            }
        }
    }
    out
}

/// Pairs of faces with only a narrow strip between them that look much the same way: beside each
/// other but for the strip (two bevels and the sliver along their mitre). The two sides of a thin
/// wall have one between them too, its rim, but look away from each other.
fn across_strips(b: &Body) -> Vec<(FaceId, FaceId)> {
    let mut out = Vec::new();
    for (i, face) in b.faces.iter().enumerate() {
        let s = FaceId(i as u32);
        let edges: Vec<ploceus_kernel::EdgeId> = face.loops.iter().flat_map(|l| &b.loops[l.ix()].coedges).map(|c| b.coedges[c.ix()].edge).collect();
        if edges.len() > 8 {
            continue;
        }
        let round: f64 = edges.iter().map(|e| &b.edges[e.ix()]).map(|e| e.curve.length(e.t0, e.t1)).sum();
        // (A strip's area is its width times half the way round it.)
        if 2.0 * ploceus_kernel::mass::face_area(b, s).abs() >= STRIP * round {
            continue;
        }
        let around: Vec<(FaceId, Vec3)> = edges
            .iter()
            .filter_map(|&e| {
                let g = b.edge_faces(e).into_iter().find(|g| *g != s)?;
                let ed = &b.edges[e.ix()];
                let uv = b.surface_of(g).project(ed.curve.eval((ed.t0 + ed.t1) / 2.0));
                Some((g, b.face_normal(g, uv.x, uv.y)))
            })
            .collect();
        for (k, (f, n)) in around.iter().enumerate() {
            out.extend(around[..k].iter().filter(|(g, m)| f != g && n.dot(*m) > 0.0).map(|(g, _)| pair(*f, *g)));
        }
    }
    out
}

/// [`walls`], measured only from the faces `from` takes (the rest are still what they meet).
pub(crate) fn walls_from(b: &Body, skip: &[String], under: f64, from: &dyn Fn(FaceId) -> bool) -> Vec<Wall> {
    measured(b, skip, &[], under, from)
}

fn measured(b: &Body, skip: &[String], threads: &[String], under: f64, from: &dyn Fn(FaceId) -> bool) -> Vec<Wall> {
    let nf = b.faces.len();
    let among = |names: &[String]| -> Vec<bool> { b.faces.iter().map(|f| names.iter().any(|s| *s == f.tag.feature)).collect() };
    let (skipped, thread) = (among(skip), among(threads));
    let is_from: Vec<bool> = (0..nf).map(|i| !skipped[i] && from(FaceId(i as u32))).collect();
    let n_from = is_from.iter().filter(|x| **x).count();
    if n_from == 0 {
        return Vec::new();
    }
    let params = MeshParams { chord_tol: CHORD, max_angle: 0.25 };
    // Only faces within `under + pad` of some `from` face can be hit by a ray of length `< under`
    // from a `from` face; skip tessellating the rest of the body.
    let some = || -> Option<Vec<bool>> {
        if n_from == nf {
            return None;
        }
        let boxes = b.all_face_bounds();
        let pad = v3(under + 0.05, under + 0.05, under + 0.05);
        let near: Vec<(Vec3, Vec3)> = (0..nf).filter(|&i| is_from[i]).map(|i| boxes[i].map(|(lo, hi)| (lo - pad, hi + pad))).collect::<Option<_>>()?;
        let meets = |(lo, hi): (Vec3, Vec3)| near.iter().any(|(l, h)| lo.x <= h.x && hi.x >= l.x && lo.y <= h.y && hi.y >= l.y && lo.z <= h.z && hi.z >= l.z);
        Some((0..nf).map(|i| is_from[i] || boxes[i].is_none_or(meets)).collect())
    };
    let bvh = Bvh::new(match some() {
        Some(keep) => ploceus_kernel::tessellate_faces(b, &params, &keep),
        None => ploceus_kernel::tessellate(b, &params),
    });
    let m = &bvh.m;
    let beside = (0..b.edges.len())
        .filter_map(|e| match b.edge_faces(ploceus_kernel::EdgeId(e as u32))[..] {
            [f, g] if f != g => Some(pair(f, g)),
            _ => None,
        })
        .collect();
    let strips = across_strips(b).into_iter().collect();
    let inside = inside_corners(b, m, &|f, g| (is_from[f.ix()] && !skipped[g.ix()] || is_from[g.ix()] && !skipped[f.ix()]) && !thread[f.ix()] && !thread[g.ix()]);
    let tips = tips(b, m, &|f| is_from[f.ix()] && !skipped[f.ix()] && !thread[f.ix()]);
    let mut look = Look { least: !under.is_finite(), b, bvh: &bvh, under, skipped, thread, beside, strips, tips, facing: vec![Default::default(); m.triangles.len()] };
    let todo: Vec<usize> = (0..m.triangles.len()).filter(|&i| is_from[m.tri_face[i].ix()]).collect();
    let area: f64 = todo.iter().map(|&i| Cell { tri: i, c: look.corners(i) }.area()).sum();
    let apart = (2.0 * area / MANY).sqrt().max(APART);
    if under.is_finite() {
        return look.all(&todo, &inside, apart);
    }
    // With no limit given only the thinnest is asked for: a rough look first says how thin that is
    // at most, and then only what may be thinner is looked at closely.
    let rough = look.all(&todo, &[], f64::INFINITY);
    let Some(most) = rough.first().map(|w| w.thick) else { return look.all(&todo, &inside, apart) };
    look.under = 1.2 * most + 0.1;
    let close = look.all(&todo, &inside, apart);
    if close.first().is_some_and(|w| w.thick <= most) { close } else { rough }
}

impl Look<'_> {
/// Every pair's wall thinner than `under`, thinnest first, looked for from the facets `todo` in
/// pieces no larger than `apart`, and from the `inside` corners.
fn all(&self, todo: &[usize], inside: &[Inside], apart: f64) -> Vec<Wall> {
    let (look, b) = (self, self.b);
    // Each facet on its own (on all cores), then grouped in the facets' order.
    let chunks: Vec<&[usize]> = todo.chunks(64).collect();
    let mut found = ploceus_kernel::par::map(&chunks, |c| {
        let mut out = Vec::new();
        c.iter().for_each(|&i| look.facet(i, apart, &mut out));
        out
    });
    let edges: Vec<&[Inside]> = inside.chunks(64).collect();
    found.extend(ploceus_kernel::par::map(&edges, |c| {
        let mut out = Vec::new();
        c.iter().for_each(|e| look.from_corner(e, apart, &mut out));
        out
    }));
    // (Not for a rough look.)
    if apart.is_finite() {
        let mut out = Vec::new();
        self.tips.iter().for_each(|t| look.from_tip(t, &mut out));
        found.push(out);
    }
    let mut index: HashMap<(FaceId, FaceId), usize> = HashMap::new();
    let mut groups: Vec<Group> = Vec::new();
    for one in found.into_iter().flatten() {
        let k = *index.entry(one.faces).or_insert_with(|| {
            groups.push(Group { wall: Wall { thick: f64::INFINITY, at: one.at, faces: one.faces, area: 0.0 }, corner: one.corner, cells: Vec::new() });
            groups.len() - 1
        });
        let g = &mut groups[k];
        g.wall.area += one.area;
        if one.thick < g.wall.thick {
            (g.wall.thick, g.wall.at, g.corner) = (one.thick, one.at, one.corner);
        }
        if let Some(c) = one.cell {
            g.cells.push((one.thick - SLOPE * c.size(), c));
        }
    }
    groups.retain(|g| g.wall.area >= MIN_AREA);
    if self.under.is_finite() {
        groups.iter_mut().for_each(|g| look.close_in(g));
    }
    // The mesh cuts corners on curved faces: measure the thinnest spot on the exact surfaces.
    // (Off by a quarter at most, so when only the thinnest is asked for, the rest can stay.)
    let measured = |g: &Group| {
            let mut w = g.wall.clone();
            // (Two that run into each other in a sharp edge are nearest at that edge: nothing to close in on.)
            if g.corner || self.runs_out(w.faces) {
                return w;
            }
            let (sa, sb) = (b.surface_of(w.faces.0), b.surface_of(w.faces.1));
            let near = |s: &Surface, p: Vec3| {
                let uv = s.project(p);
                s.eval(uv.x, uv.y)
            };
            let mut p = w.at;
            let mut d = f64::INFINITY;
            // (Two that lean towards each other are nearest where they would meet, past the end of
            // the wall: from the point of the face itself that is nearest, there.)
            let on = |f: FaceId, p: Vec3| -> Vec3 {
                let q = near(b.surface_of(f), p);
                let by = if matches!(b.surface_of(f), Surface::Plane { .. }) { 1e-6 } else { 1.5 * CHORD };
                let mut best = (f64::INFINITY, q);
                for r in [by, 0.1, 1.0] {
                    let box_ = v3(r, r, r);
                    let (lo, hi) = (q - box_, q + box_);
                    self.bvh.each_leaf(
                        |l, h| (0..3).all(|i| l.to_array()[i] <= hi.to_array()[i] && h.to_array()[i] >= lo.to_array()[i]),
                        |j| {
                            if self.bvh.m.tri_face[j] == f {
                                let [x, y, z] = self.corners(j);
                                let c = crate::loads::closest_on_triangle(q, x, y, z);
                                if c.distance(q) < best.0 {
                                    best = (c.distance(q), c);
                                }
                            }
                        },
                    );
                    if best.0 <= r {
                        break;
                    }
                }
                if best.0 <= by { q } else { near(b.surface_of(f), best.1) }
            };
            // (Between two round faces that cross the way there is long.)
            let slow = [sa, sb].iter().any(|s| matches!(s, Surface::Spline(_)));
            for _ in 0..if slow { 4 } else { 60 } {
                let (qa, qb) = (on(w.faces.0, p), on(w.faces.1, p));
                let was = std::mem::replace(&mut d, qa.distance(qb));
                p = (qa + qb) / 2.0;
                if (was - d).abs() < 1e-7 {
                    break;
                }
            }
            // Taken when it stayed at the same spot (the surfaces run on past their faces' edges,
            // and a pair found out there is not this wall). The mesh's facets lean a little off
            // the true normals on curved faces, so its figure can be off by a tenth or more.
            // (From inside a wall the nearest point of its rim's round is up on the crest, which no
            // longer faces the other side.)
            if d.is_finite() && self.squarely(w.faces, p) < FACING && p.distance(w.at) < w.thick.max(0.5) && (d - w.thick).abs() < 0.25 * w.thick.max(0.5) {
                w.thick = d;
                w.at = p;
            }
            w
    };
    let mut walls: Vec<Wall> = if self.least {
        groups.sort_by(|a, b| a.wall.thick.total_cmp(&b.wall.thick));
        let mut best = f64::INFINITY;
        groups.iter().map(|g| {
            let w = if 0.7 * g.wall.thick - 0.15 < best { measured(g) } else { g.wall.clone() };
            best = best.min(w.thick);
            w
        }).collect()
    } else {
        ploceus_kernel::par::map(&groups, measured)
    };
    walls.sort_by(|a, b| a.thick.total_cmp(&b.thick));
    // Beside the rim of a wall its round falls away from the other side: that is the rim, and the
    // wall is as thick as it is between the faces the round runs into.
    let by = |f: FaceId, g: FaceId| f == g || self.beside.contains(&pair(f, g));
    let leans = |w: &Wall| [w.faces.0, w.faces.1].iter().any(|f| b.faces[f.ix()].tag.role == "face") && self.squarely(w.faces, w.at) > -0.9999;
    let rim = |w: &Wall| {
        let (f, g) = w.faces;
        // (Between those faces, not at the next side's rim: of a box with walls alike all round and its bottom edge rounded, each side's
        // dropped the next one's, and 1.3 mm left there was said to be 3.)
        leans(w) && walls.iter().any(|x| {
            let (p, q) = x.faces;
            x.faces != w.faces && !leans(x) && x.thick >= w.thick && x.thick < 1.15 * w.thick + 0.1 && (by(f, p) && by(g, q) || by(f, q) && by(g, p))
        })
    };
    let rims: Vec<bool> = walls.iter().map(rim).collect();
    let mut k = rims.iter();
    walls.retain(|_| !k.next().unwrap());
    walls
}
/// How squarely the two faces look away from each other beside `p` (-1: straight away).
fn squarely(&self, (f, g): (FaceId, FaceId), p: Vec3) -> f64 {
    let n = |f: FaceId| {
        let s = self.b.surface_of(f);
        let uv = s.project(p);
        s.normal(uv.x, uv.y) * if self.b.faces[f.ix()].sense { 1.0 } else { -1.0 }
    };
    n(f).dot(n(g))
}
}
