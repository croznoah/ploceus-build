//! Watertight tessellation of a B-rep body, for display and STL/3MF export only.
//!
//! Each edge is sampled once and both faces reuse those samples, so the mesh is closed by
//! construction. Each face is triangulated in its (u, v) space with a constrained Delaunay
//! triangulation (scaled so parameter space is roughly isometric), then mapped onto the exact surface.
//! Every triangle remembers its B-rep face, which is how picking maps pixels to names.

use ploceus_geom::math::Math;
use crate::topo::{Body, FaceId};
use ploceus_geom::{Surface, Vec2, Vec3, v2};
use spade::{ConstrainedDelaunayTriangulation, HasPosition, Point2, Triangulation};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug)]
pub struct MeshParams {
    /// Max distance between a triangle and the exact surface (mm).
    pub chord_tol: f64,
    /// Max angle turned per segment on curved edges (rad).
    pub max_angle: f64,
}

impl Default for MeshParams {
    fn default() -> Self {
        MeshParams {
            chord_tol: 0.01,
            max_angle: 0.2,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    /// B-rep face of each triangle.
    pub tri_face: Vec<FaceId>,
}

impl Mesh {
    /// Every undirected edge shared by exactly two triangles, in opposite directions.
    pub fn is_watertight(&self) -> bool {
        let mut count: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &self.triangles {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *count.entry((a, b)).or_default() += 1;
            }
        }
        count
            .iter()
            .all(|(&(a, b), &n)| n == 1 && count.get(&(b, a)) == Some(&1))
    }
    /// Directed triangle edges without an opposite partner, with the face they belong to
    /// (for diagnosing a mesh that is not watertight).
    pub fn open_edges(&self) -> Vec<(Vec3, Vec3, FaceId)> {
        let mut count: HashMap<(u32, u32), (i32, FaceId)> = HashMap::new();
        for (t, f) in self.triangles.iter().zip(&self.tri_face) {
            for k in 0..3 {
                count.entry((t[k], t[(k + 1) % 3])).or_insert((0, *f)).0 += 1;
            }
        }
        count
            .iter()
            .filter(|(k, v)| v.0 != 1 || count.get(&(k.1, k.0)).map(|x| x.0) != Some(1))
            .map(|(&(a, b), &(_, f))| (self.positions[a as usize], self.positions[b as usize], f))
            .collect()
    }
    /// Signed volume of the closed mesh.
    pub fn volume(&self) -> f64 {
        self.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.positions[i as usize]);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }
}

#[derive(Clone, Copy)]
struct V {
    p: Point2<f64>,
    id: u32,
    /// Unscaled (u, v): a seam vertex appears at two positions with one id.
    uv: Vec2,
}
impl HasPosition for V {
    type Scalar = f64;
    fn position(&self) -> Point2<f64> {
        self.p
    }
}

/// The body's mesh within `params`. Remembered by the body's exact content: a build's checks,
/// notes and simulations each ask for the meshes they work on, mostly the same few.
pub fn tessellate(b: &Body, params: &MeshParams) -> Mesh {
    // About 100 MB of meshes.
    const MOST: usize = 2_500_000;
    type Kept = std::collections::VecDeque<((u64, u64), Arc<Mesh>)>;
    static KEPT: Mutex<Kept> = Mutex::new(std::collections::VecDeque::new());
    if crate::pair_cache::is_cold() {
        return tessellate_inner(b, params, None, &Finer::default(), None);
    }
    let key = crate::memo::body_key(b, &[params.chord_tol.to_bits(), params.max_angle.to_bits()]);
    let find = |k: &mut Kept| {
        let i = k.iter().position(|x| x.0 == key)?;
        let hit = k.remove(i)?;
        k.push_back(hit.clone());
        Some(hit.1)
    };
    static DOING: crate::par::Doing = crate::par::Doing::new();
    let make = || {
        let m = Arc::new(tessellate_inner(b, params, None, &Finer::default(), None));
        // (Not one a time budget may have cut short.)
        if !crate::budget::spent()
            && m.triangles.len() < MOST / 4
            && let Ok(mut k) = KEPT.lock()
        {
            k.push_back((key, m.clone()));
            while k.iter().map(|x| x.1.triangles.len()).sum::<usize>() > MOST {
                k.pop_front();
            }
        }
        m
    };
    let m = DOING.once(key, || KEPT.lock().ok().and_then(|mut k| find(&mut k)), make);
    Arc::try_unwrap(m).unwrap_or_else(|m| (*m).clone())
}

/// As `tessellate`, for a mesh that is written out: where triangles of the result pass through
/// each other (two curved faces meeting at a sharp inside corner, each a chord's sag off its
/// surface), the faces and edges there are meshed finer until they do not.
pub fn tessellate_clean(b: &Body, params: &MeshParams) -> Mesh {
    let mut finer = Finer::default();
    let mut mesh = tessellate(b, params);
    let mut left = usize::MAX;
    for _ in 0..6 {
        // Every place, not one per pair of faces: two faces can graze along a whole curve.
        let found = crate::validate::every_crossing(&mesh, 1e-6, 256);
        // (Not where finer meshing does not help: faces that do pass through each other.)
        if found.is_empty() || (found.len() >= left && finer.near.len() > 256) {
            break;
        }
        left = found.len();
        for x in &found {
            let size = |t: usize| {
                let p = mesh.triangles[t].map(|i| mesh.positions[i as usize]);
                p[0].distance(p[1]).max(p[1].distance(p[2])).max(p[2].distance(p[0]))
            };
            finer.near.push((x.at, 0.5 * size(x.a).min(size(x.b))));
            for t in [x.a, x.b] {
                finer.faces.entry(mesh.tri_face[t].0).or_default().push(finer.near.len() - 1);
            }
        }
        mesh = tessellate_inner(b, params, None, &finer, None);
    }
    mesh
}

/// As [`tessellate`], meshing only the faces where `keep[f.ix()]` is true (and sampling only
/// the edges incident to them). Uses the same per-face cache and edge sampling as `tessellate`.
pub fn tessellate_faces(b: &Body, params: &MeshParams, keep: &[bool]) -> Mesh {
    if keep.len() == b.faces.len() && keep.iter().all(|&k| k) {
        return tessellate(b, params);
    }
    tessellate_inner(b, params, None, &Finer::default(), Some(keep))
}

/// Where a mesh has to be finer than its parameters ask.
#[derive(Default)]
struct Finer {
    /// Edges passing within the distance of a point are sampled in steps no longer than it.
    near: Vec<(Vec3, f64)>,
    /// The points of `near` each face has to be finer at.
    faces: HashMap<u32, Vec<usize>>,
}

impl Finer {
    fn sample(&self, b: &Body, ts: &mut [Vec<f64>]) {
        for &(at, step) in &self.near {
            for (e, ts) in b.edges.iter().zip(ts.iter_mut()) {
                for _ in 0..12 {
                    let mut out = Vec::with_capacity(ts.len() + 4);
                    for w in ts.windows(2) {
                        out.push(w[0]);
                        let (p, q, m) = (e.curve.eval(w[0]), e.curve.eval(w[1]), 0.5 * (w[0] + w[1]));
                        let l = p.distance(q).max(2.0 * p.distance(e.curve.eval(m)));
                        let d = q - p;
                        let t = if d.dot(d) > 0.0 { ((at - p).dot(d) / d.dot(d)).clamp(0.0, 1.0) } else { 0.0 };
                        if l > step.max(1e-4) && (p + d * t).distance(at) < l.min(4.0 * step) {
                            out.push(m);
                        }
                    }
                    out.extend(ts.last());
                    let grew = out.len() > ts.len();
                    *ts = out;
                    if !grew {
                        break;
                    }
                }
            }
        }
    }
}

/// Tessellation for analysis meshing (FEA): each curved face in near-equilateral triangles
/// whose sides turn by what `params` allow both ways (a round of radius r: about
/// `max_angle` r), no longer than `max_edge`, so a 1 mm round comes out as triangles about
/// 0.4 mm across along its whole length, not 0.15 mm by 80 mm strips (a tetrahedral mesher
/// keeps every input vertex, so a strip's width would set the element size all along it).
/// Faces curved only outward (convex rounds, which raise no stress) use `convex` instead,
/// which may be coarser. Every edge is sampled no coarser than the faces on it need. Flat
/// faces keep only their boundary samples: the analysis mesher fills them to its own size.
/// Watertight and face-tagged like [`tessellate`].
pub fn tessellate_for_analysis(b: &Body, params: &MeshParams, convex: &MeshParams, max_edge: f64) -> Mesh {
    tessellate_inner(b, params, Some(Analysis { convex: *convex, max_edge: max_edge.max(1e-3), meets: &[], round: *params }), &Finer::default(), None)
}

/// [`tessellate_for_analysis`] of a part that others press on: its faces that `meets` names (by their
/// index) in the steps of `round`, whichever way they curve.
pub fn tessellate_for_contact(b: &Body, params: &MeshParams, convex: &MeshParams, max_edge: f64, meets: &[bool], round: &MeshParams) -> Mesh {
    tessellate_inner(b, params, Some(Analysis { convex: *convex, max_edge: max_edge.max(1e-3), meets, round: *round }), &Finer::default(), None)
}

/// How a mesh for a solver is made ([`tessellate_for_analysis`]).
#[derive(Clone, Copy)]
struct Analysis<'a> {
    convex: MeshParams,
    max_edge: f64,
    meets: &'a [bool],
    round: MeshParams,
}

impl Analysis<'_> {
    fn meets(&self, f: usize) -> bool {
        self.meets.get(f).is_some_and(|m| *m)
    }
}

fn tessellate_inner(b: &Body, params: &MeshParams, analysis: Option<Analysis>, finer: &Finer, keep: Option<&[bool]>) -> Mesh {
    let mut mesh = Mesh::default();
    // Shared vertices.
    let vert_ix: Vec<u32> = b
        .vertices
        .iter()
        .map(|v| {
            mesh.positions.push(v.point);
            mesh.positions.len() as u32 - 1
        })
        .collect();
    // The faces on each edge.
    let mut edge_faces: Vec<Vec<u32>> = vec![Vec::new(); b.edges.len()];
    for ce in &b.coedges {
        edge_faces[ce.edge.ix()].push(b.loops[ce.loop_.ix()].face.0);
    }
    let edge_keep: Option<Vec<bool>> = keep.map(|k| edge_faces.iter().map(|fs| fs.iter().any(|&fi| k[fi as usize])).collect());
    // Shared edge samples: (t, mesh index) from t0 to t1 inclusive (unused edges skipped).
    let mut edge_ts: Vec<Vec<f64>> = b
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| {
            if edge_keep.as_ref().is_some_and(|ek| !ek[i]) {
                vec![e.t0, e.t1]
            } else {
                e.curve.sample_params(e.t0, e.t1, params.chord_tol, params.max_angle)
            }
        })
        .collect();
    // Analysis: the side length each face wants, and every edge sampled at least that finely
    // (both faces on an edge share its samples, so the finer one sets them).
    // Each face: its side length, and whether it is curved only outward (then `convex` sets
    // its steps).
    let face_h: Option<Vec<(f64, bool)>> = analysis.map(|a| {
        (0..b.faces.len())
            .map(|f| {
                let (inward, outward) = if a.meets(f) { (&a.round, &a.round) } else { (params, &a.convex) };
                face_target_size(b, FaceId(f as u32), &edge_ts, inward, outward, a.max_edge)
            })
            .collect()
    });
    // (A round that only takes the edge off what presses falls away from it: the steps of any round do. In those of what presses, a rim of 0.5
    // round a bore of 20 was 13,700 triangles and the bore itself 2,100. The mesh beside it had elements of 0.003 mm, and the stress in the
    // bore was 213, 242, 264, 221 and 376 MPa on finer and finer ones, for 203.)
    let face_h = face_h.zip(analysis).map(|(mut fh, a)| {
        let rims: Vec<usize> = (0..fh.len()).filter(|&f| a.meets(f) && fh[f].1).filter(|&f| takes_the_edge_off(b, f, &edge_faces, &|g| a.meets(g) && fh[g].0 > 4.0 * fh[f].0)).collect();
        rims.into_iter().for_each(|f| fh[f] = face_target_size(b, FaceId(f as u32), &edge_ts, params, params, a.max_edge));
        fh
    });
    if let Some(fh) = &face_h
        && std::env::var_os("PLOCEUS_MESH_PROF").is_some()
    {
        for (f, x) in fh.iter().enumerate() {
            eprintln!("analysis face {f} {}: side {:.3} mm{}", b.faces[f].tag, x.0, if x.1 { ", convex" } else { "" });
        }
    }
    if let (Some(fh), Some(Analysis { convex: cx, .. })) = (&face_h, analysis) {
        let mut edge_h = vec![f64::INFINITY; b.edges.len()];
        // edges whose faces are all flat or convex: sampled at the convex steps
        let mut coarse = vec![true; b.edges.len()];
        for ce in &b.coedges {
            let f = b.loops[ce.loop_.ix()].face.ix();
            edge_h[ce.edge.ix()] = edge_h[ce.edge.ix()].min(fh[f].0);
            coarse[ce.edge.ix()] &= fh[f].1 || matches!(b.surface_of(FaceId(f as u32)), Surface::Plane { .. });
        }
        for (i, e) in b.edges.iter().enumerate() {
            if coarse[i] {
                edge_ts[i] = e.curve.sample_params(e.t0, e.t1, cx.chord_tol, cx.max_angle);
            }
            let h = edge_h[i];
            if !h.is_finite() {
                continue;
            }
            let ts = &edge_ts[i];
            let mut out = Vec::with_capacity(ts.len());
            for k in 0..ts.len() {
                out.push(ts[k]);
                if k + 1 < ts.len() {
                    let (a, c) = (ts[k], ts[k + 1]);
                    let l = e.curve.eval(a).distance(e.curve.eval(c));
                    let n = ((l / h).ceil() as usize).clamp(1, 4096);
                    for j in 1..n {
                        out.push(a + (c - a) * j as f64 / n as f64);
                    }
                }
            }
            edge_ts[i] = out;
        }
    }
    twin_samples(b, &mut edge_ts);
    match_cusp_samples(b, &mut edge_ts, params);
    crate::mesh_gap::refine_close_samples(b, &mut edge_ts, params, keep);
    if let Some(Analysis { max_edge: h, .. }) = analysis {
        blunt_cusps(b, &mut edge_ts, (0.02 * h).clamp(0.01, 0.15));
    }
    finer.sample(b, &mut edge_ts);
    let bare = mesh.clone();
    // Boundary chords that cross each other in a face (two edges of it closer than their
    // chords' sag) are halved and the body meshed again, until none do.
    for round in 0.. {
        let crossed = mesh_faces(b, params, &analysis, &face_h, finer, &vert_ix, &edge_ts, &edge_faces, keep, edge_keep.as_deref(), round < 4, &mut mesh);
        if crossed.is_empty() || round == 10 {
            break;
        }
        let mut split = false;
        for (e, k) in crossed.into_iter().rev() {
            let (ts, ed) = (&mut edge_ts[e as usize], &b.edges[e as usize]);
            if ed.curve.eval(ts[k]).distance(ed.curve.eval(ts[k + 1])) > 1e-6 {
                ts.insert(k + 1, 0.5 * (ts[k] + ts[k + 1]));
                split = true;
            }
        }
        if !split {
            break;
        }
        mesh = bare.clone();
    }
    // A split can touch triangles of another crowded chord, which then waits a round.
    for _ in 0..6 {
        if !split_shared_chords(b, &mut mesh) {
            break;
        }
    }
    mesh
}

/// Every face meshed on the edges' samples `edge_ts`, into `mesh` (which holds the vertices).
/// Returns the boundary stretches that cross (`tessellate_face`), in order, each once.
#[allow(clippy::too_many_arguments)]
fn mesh_faces(
    b: &Body,
    params: &MeshParams,
    analysis: &Option<Analysis>,
    face_h: &Option<Vec<(f64, bool)>>,
    finer: &Finer,
    vert_ix: &[u32],
    edge_ts: &[Vec<f64>],
    edge_faces: &[Vec<u32>],
    keep: Option<&[bool]>,
    edge_keep: Option<&[bool]>,
    grade: bool,
    mesh: &mut Mesh,
) -> Vec<(u32, usize)> {
    let edge_samples: Vec<Vec<(f64, u32)>> = b
        .edges
        .iter()
        .zip(edge_ts)
        .enumerate()
        .map(|(ei, (e, ts))| {
            if edge_keep.is_some_and(|ek| !ek[ei]) {
                return Vec::new();
            }
            let n = ts.len() - 1;
            (0..=n)
                .map(|k| {
                    let t = ts[k];
                    let id = if k == 0 {
                        vert_ix[e.start.ix()]
                    } else if k == n {
                        vert_ix[e.end.ix()]
                    } else {
                        mesh.positions.push(e.curve.eval(t));
                        mesh.positions.len() as u32 - 1
                    };
                    (t, id)
                })
                .collect()
        })
        .collect();

    let prof = std::env::var_os("PLOCEUS_MESH_PROF").is_some();
    let shared = std::mem::take(&mut mesh.positions);
    let one = |&fi: &usize| {
        let t = std::time::Instant::now();
        let near: Vec<(Vec3, f64)> = finer.faces.get(&(fi as u32)).map(|k| k.iter().map(|&k| finer.near[k]).collect()).unwrap_or_default();
        let (fp, h) = match (face_h, analysis) {
            (Some(fh), Some(a)) => (if a.meets(fi) { &a.round } else if fh[fi].1 { &a.convex } else { params }, Some(fh[fi].0)),
            _ => (params, None),
        };
        let mut patch = Patch { shared: &shared, sampled_world: false, positions: Vec::new(), triangles: Vec::new(), tri_face: Vec::new() };
        let crossed = tessellate_face(b, FaceId(fi as u32), &edge_samples, edge_faces, fp, h, &near, grade, &mut patch);
        if prof {
            let mut lo = ploceus_geom::v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let mut hi = -lo;
            for &k in patch.triangles.iter().flatten() {
                lo = lo.min(patch.at(k));
                hi = hi.max(patch.at(k));
            }
            eprintln!("mesh face {} {}: {:?}, {} tris, box {lo:?} {hi:?}", fi, b.faces[fi].tag, t.elapsed(), patch.triangles.len());
        }
        (patch.positions, patch.triangles, patch.tri_face, crossed)
    };
    let faces: Vec<usize> = match keep {
        Some(k) => (0..b.faces.len()).filter(|&fi| k[fi]).collect(),
        None => (0..b.faces.len()).collect(),
    };
    // The pool is persistent. Even a few hundred boundary points can include a costly CDT.
    let made = if shared.len() > 256 || b.surfaces.iter().any(|s| matches!(s, Surface::Spline(_))) { crate::par::map(&faces, one) } else { faces.iter().map(one).collect() };
    let base = shared.len() as u32;
    mesh.positions = shared;
    let mut crossed: Vec<(u32, usize)> = Vec::new();
    for (positions, triangles, tri_face, c) in made {
        // A face's own vertices, numbered from `base`, move to where they land.
        let by = mesh.positions.len() as u32 - base;
        mesh.positions.extend(positions);
        mesh.triangles.extend(triangles.into_iter().map(|t| t.map(|k| if k >= base { k + by } else { k })));
        mesh.tri_face.extend(tri_face);
        crossed.extend(c);
    }
    crossed.sort_unstable();
    crossed.dedup();
    crossed
}

/// Two edges between the same two vertices (where solids touch along a line, each keeps its
/// own copy of the edge): a chord straight from one vertex to the other would be one mesh edge
/// for both, shared by four triangles. Each gets a sample of its own in the middle.
fn twin_samples(b: &Body, ts: &mut [Vec<f64>]) {
    let mut ends: HashMap<(u32, u32), u32> = HashMap::new();
    for e in &b.edges {
        if e.start != e.end {
            *ends.entry((e.start.0.min(e.end.0), e.start.0.max(e.end.0))).or_default() += 1;
        }
    }
    if ends.values().all(|&n| n < 2) {
        return;
    }
    for (e, t) in b.edges.iter().zip(ts.iter_mut()) {
        if e.start != e.end && t.len() == 2 && ends[&(e.start.0.min(e.end.0), e.start.0.max(e.end.0))] > 1 {
            t.insert(1, 0.5 * (t[0] + t[1]));
        }
    }
}

/// Where two edges of one face leave a vertex in the same direction (a cusp: curves tangent
/// there, with a thin wedge of face between them), chords sampled at different distances
/// from the vertex can cross each other and fold the face's polygon. Over the stretch where
/// the edges stay within twice the chord tolerance of each other, each edge gets samples at
/// the other's distances from the vertex, so their chords keep the curves' order.
fn match_cusp_samples(b: &Body, ts: &mut [Vec<f64>], params: &MeshParams) {
    let mut faces_of: Vec<Vec<u32>> = vec![Vec::new(); b.edges.len()];
    for ce in &b.coedges {
        faces_of[ce.edge.ix()].push(b.loops[ce.loop_.ix()].face.0);
    }
    // Edge ends at each vertex: (edge, at its start).
    let mut ends: Vec<Vec<(usize, bool)>> = vec![Vec::new(); b.vertices.len()];
    for (i, e) in b.edges.iter().enumerate() {
        ends[e.start.ix()].push((i, true));
        ends[e.end.ix()].push((i, false));
    }
    for (v, at) in ends.iter().enumerate() {
        if at.len() < 2 {
            continue;
        }
        let vp = b.vertices[v].point;
        let leave: Vec<Vec3> = at
            .iter()
            .map(|&(i, start)| {
                let e = &b.edges[i];
                let (t, sg) = if start { (e.t0, (e.t1 - e.t0).signum()) } else { (e.t1, (e.t0 - e.t1).signum()) };
                (e.curve.deriv(t) * sg).normalized()
            })
            .collect();
        for x in 0..at.len() {
            for y in x + 1..at.len() {
                let ((ea, sa), (eb, sb)) = (at[x], at[y]);
                if ea == eb || leave[x].dot(leave[y]) < 1.0 - 1e-6 || !faces_of[ea].iter().any(|f| faces_of[eb].contains(f)) {
                    continue;
                }
                // Samples from the vertex outward, with their distances from it.
                let outward = |i: usize, start: bool, ts: &[Vec<f64>]| -> Vec<(f64, f64)> {
                    let c = &b.edges[i].curve;
                    let mut l: Vec<(f64, f64)> = ts[i].iter().map(|&t| (t, c.eval(t).distance(vp))).collect();
                    if !start {
                        l.reverse();
                    }
                    l
                };
                let (oa, ob) = (outward(ea, sa, ts), outward(eb, sb, ts));
                // How far out the edges stay close: to the first sample farther than twice the
                // chord tolerance from the other curve.
                let reach = |o: &[(f64, f64)], i: usize, other: usize| -> f64 {
                    let (c, oc) = (&b.edges[i].curve, &b.edges[other].curve);
                    o.iter()
                        .skip(1)
                        .find(|&&(t, _)| {
                            let p = c.eval(t);
                            oc.eval(oc.project(p)).distance(p) > 2.0 * params.chord_tol
                        })
                        .map_or(o.last().map_or(0.0, |l| l.1), |l| l.1)
                };
                let d_max = reach(&oa, ea, eb).max(reach(&ob, eb, ea));
                // (Not the vertex itself: an edge's end can sit a round-off off its vertex. Nor the
                // far ends where both edges stop at one vertex, which is one point of the mesh: a
                // curve that stopped 8e-6 mm short of it had the other sampled that far from the
                // vertex, on the very spot where the face between them holds the vertex, and that
                // face's mesh did not close there.)
                let far = |i: usize, start: bool| if start { b.edges[i].end } else { b.edges[i].start };
                let last = usize::from(far(ea, sa) == far(eb, sb));
                let wanted: Vec<f64> = oa[1..oa.len() - last].iter().chain(&ob[1..ob.len() - last]).map(|l| l.1).filter(|&d| d > 1e-5 && d < d_max).collect();
                for (i, o) in [(ea, &oa), (eb, &ob)] {
                    let c = &b.edges[i].curve;
                    let mut add = Vec::new();
                    for &d in &wanted {
                        if o.iter().any(|l| (l.1 - d).abs() <= 1e-6 * (1.0 + d)) {
                            continue;
                        }
                        // The first stretch between samples that brackets the distance.
                        let Some(k) = (0..o.len() - 1).find(|&k| o[k].1 < d && o[k + 1].1 > d) else { continue };
                        let (mut lo, mut hi) = (o[k].0, o[k + 1].0);
                        for _ in 0..60 {
                            let m = 0.5 * (lo + hi);
                            if c.eval(m).distance(vp) < d { lo = m } else { hi = m }
                        }
                        add.push(0.5 * (lo + hi));
                    }
                    if add.is_empty() {
                        continue;
                    }
                    let e = &b.edges[i];
                    let up = e.t1 >= e.t0;
                    ts[i].extend(add);
                    ts[i].sort_by(|p, q| if up { p.total_cmp(q) } else { q.total_cmp(p) });
                    ts[i].dedup_by(|p, q| (*p - *q).abs() <= 1e-12 * (1.0 + p.abs()));
                }
            }
        }
    }
}

/// Analysis meshes: where two edges of a face leave a vertex in the same direction (a rib flush
/// with a side whose edge is rounded: its end face runs out in a horn along the round), the
/// samples kept their chords apart by closing in on the vertex, each half as far as the last.
/// Elements that small, in an angle that thin, never settle into a volume mesh, and what is there
/// carries nothing: both edges run straight from the vertex to where they are `gap` apart.
fn blunt_cusps(b: &Body, ts: &mut [Vec<f64>], gap: f64) {
    let mut faces_of: Vec<Vec<u32>> = vec![Vec::new(); b.edges.len()];
    for ce in &b.coedges {
        faces_of[ce.edge.ix()].push(b.loops[ce.loop_.ix()].face.0);
    }
    let mut ends: Vec<Vec<(usize, bool)>> = vec![Vec::new(); b.vertices.len()];
    for (i, e) in b.edges.iter().enumerate().filter(|(_, e)| e.start != e.end) {
        ends[e.start.ix()].push((i, true));
        ends[e.end.ix()].push((i, false));
    }
    for (v, at) in ends.iter().enumerate() {
        let vp = b.vertices[v].point;
        let leave: Vec<Vec3> = at
            .iter()
            .map(|&(i, start)| {
                let e = &b.edges[i];
                let (t, sg) = if start { (e.t0, (e.t1 - e.t0).signum()) } else { (e.t1, (e.t0 - e.t1).signum()) };
                (e.curve.deriv(t) * sg).normalized()
            })
            .collect();
        // Where an edge is `d` from the vertex, on its first half.
        let out = |(i, start): (usize, bool), d: f64| -> f64 {
            let e = &b.edges[i];
            let (from, to) = if start { (e.t0, e.t1) } else { (e.t1, e.t0) };
            let (mut lo, mut hi) = (0.0, 0.5);
            for _ in 0..50 {
                let m = 0.5 * (lo + hi);
                if e.curve.eval(from + (to - from) * m).distance(vp) < d { lo = m } else { hi = m }
            }
            from + (to - from) * hi
        };
        for x in 0..at.len() {
            for y in x + 1..at.len() {
                let (ea, eb) = (at[x].0, at[y].0);
                if ea == eb || leave[x].dot(leave[y]) < 1.0 - 1e-6 || !faces_of[ea].iter().any(|f| faces_of[eb].contains(f)) {
                    continue;
                }
                let far = |k: usize| {
                    let e = &b.edges[at[k].0];
                    e.curve.eval(0.5 * (e.t0 + e.t1)).distance(vp)
                };
                let apart = |d: f64| b.edges[ea].curve.eval(out(at[x], d)).distance(b.edges[eb].curve.eval(out(at[y], d)));
                let (mut lo, mut hi) = (0.0, far(x).min(far(y)));
                let gap = gap.min(0.5 * apart(hi));
                // (Thinner than that all along: a sliver of a face, kept as it is.)
                if !(hi > 1e-3 && gap > 1e-3) {
                    continue;
                }
                for _ in 0..40 {
                    let m = 0.5 * (lo + hi);
                    if apart(m) < gap { lo = m } else { hi = m }
                }
                for k in [x, y] {
                    let (i, start) = at[k];
                    let e = &b.edges[i];
                    let stop = out(at[k], hi);
                    let from = if start { e.t0 } else { e.t1 };
                    let near = |t: f64| (t - from).abs() < (stop - from).abs() * 1.2 && t != from;
                    ts[i].retain(|&t| !near(t) || t == e.t0 || t == e.t1);
                    ts[i].push(stop);
                    let up = e.t1 >= e.t0;
                    ts[i].sort_by(|p, q| if up { p.total_cmp(q) } else { q.total_cmp(p) });
                }
            }
        }
    }
}

/// Two faces that share two edges meeting at a vertex (faces touching at a tangent point,
/// with a thin wedge between their intersection curves) can each join the same two
/// boundary samples by a chord across the wedge: four triangles on one edge. Each face's
/// pair is split at a point of its own surface, so the faces part there.
/// Returns whether a crowded chord was left for another round.
fn split_shared_chords(b: &Body, mesh: &mut Mesh) -> bool {
    // Every side of every triangle as (its later end, the triangle), those with one earlier end
    // together: the sides a chord is shared by are then a run of a short sorted list (this
    // looks at every triangle of every mesh, and sorting them all at once is several times
    // dearer).
    let mut from = vec![0u32; mesh.positions.len() + 1];
    let ends = |t: &[u32; 3], i: usize| (t[i].min(t[(i + 1) % 3]), t[i].max(t[(i + 1) % 3]));
    for t in &mesh.triangles {
        (0..3).for_each(|i| from[ends(t, i).0 as usize + 1] += 1);
    }
    for k in 1..from.len() {
        from[k] += from[k - 1];
    }
    let mut sides = vec![(0u32, 0u32); 3 * mesh.triangles.len()];
    let mut next = from.clone();
    for (k, t) in mesh.triangles.iter().enumerate() {
        for i in 0..3 {
            let (a, c) = ends(t, i);
            let at = &mut next[a as usize];
            sides[*at as usize] = (c, k as u32);
            *at += 1;
        }
    }
    // Chords on more than two triangles, in chord order, each with its triangles in order.
    let mut crowded: Vec<((u32, u32), Vec<usize>)> = Vec::new();
    for a in 0..mesh.positions.len() {
        let own = &mut sides[from[a] as usize..from[a + 1] as usize];
        own.sort_unstable();
        for run in own.chunk_by(|x, y| x.0 == y.0).filter(|r| r.len() > 2) {
            crowded.push(((a as u32, run[0].0), run.iter().map(|s| s.1 as usize).collect()));
        }
    }
    if crowded.is_empty() {
        return false;
    }
    let mut gone = vec![false; mesh.triangles.len()];
    let mut left = false;
    for ((a, c), ts) in crowded {
        if ts.iter().any(|&k| gone[k]) {
            left = true;
            continue;
        }
        let mut faces: Vec<FaceId> = ts.iter().map(|&k| mesh.tri_face[k]).collect();
        faces.sort_by_key(|f| f.0);
        faces.dedup();
        for f in faces {
            let mine: Vec<usize> = ts.iter().copied().filter(|&k| mesh.tri_face[k] == f).collect();
            // A chord inside the face: one triangle on each side of it.
            if mine.len() != 2 {
                continue;
            }
            let s = b.surface_of(f);
            let m = (mesh.positions[a as usize] + mesh.positions[c as usize]) * 0.5;
            let uv = s.project(m);
            mesh.positions.push(s.eval(uv.x, uv.y));
            let mid = mesh.positions.len() as u32 - 1;
            for k in mine {
                let t = mesh.triangles[k];
                // Rotate so the chord is the first side: [p, q, x].
                let i = (0..3).find(|&i| {
                    let (p, q) = (t[i], t[(i + 1) % 3]);
                    (p == a && q == c) || (p == c && q == a)
                });
                let Some(i) = i else { continue };
                let (p, q, x) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
                mesh.triangles[k] = [p, mid, x];
                mesh.triangles.push([mid, q, x]);
                mesh.tri_face.push(f);
                gone[k] = true;
            }
        }
    }
    left
}

/// One face's own part of a mesh: its triangles and the vertices inside it, numbered on from the
/// vertices and edge samples all faces share. Faces are meshed side by side, each into its own,
/// and joined in order.
struct Patch<'a> {
    shared: &'a [Vec3],
    sampled_world: bool,
    positions: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    tri_face: Vec<FaceId>,
}

impl Patch<'_> {
    fn push(&mut self, p: Vec3) -> u32 {
        self.positions.push(p);
        (self.shared.len() + self.positions.len()) as u32 - 1
    }
    fn at(&self, id: u32) -> Vec3 {
        let k = id as usize;
        if k < self.shared.len() { self.shared[k] } else { self.positions[k - self.shared.len()] }
    }
}

/// Triangulate one face into `mesh`. Returns the boundary stretches, as (edge, the sample they
/// start at), whose chords cross each other in the face: they are left out of its outline, so
/// the mesh is only right where there are none.
#[allow(clippy::too_many_arguments)]
fn tessellate_face(
    b: &Body,
    f: FaceId,
    samples: &[Vec<(f64, u32)>],
    edge_faces: &[Vec<u32>],
    params: &MeshParams,
    max_edge: Option<f64>,
    near: &[(Vec3, f64)],
    grade: bool,
    mesh: &mut Patch,
) -> Vec<(u32, usize)> {
    let face = &b.faces[f.ix()];

    // Boundary polygons in uv, each point tagged with its mesh vertex.
    let mut polys: Vec<Vec<(Vec2, u32)>> = Vec::with_capacity(face.loops.len());
    let mut snap = Snap::default();
    for &l in &face.loops {
        let mut poly = Vec::new();
        let coedges = &b.loops[l.ix()].coedges;
        for (i, &c) in coedges.iter().enumerate() {
            let ce = &b.coedges[c.ix()];
            let smp: &[(f64, u32)] = &samples[ce.edge.ix()];
            // Skip the last point: it starts the next coedge.
            let count = smp.len() - 1;
            poly.reserve(count);
            for k in 0..count {
                let (t, id) = smp[if ce.forward { k } else { count - k }];
                poly.push((snap.at(ce.pcurve.eval(t), id), id));
            }
            // A spline that narrows to a point there: the outline runs on along the narrowed
            // side to where the next edge leaves, the same vertex at both its ends. (Without
            // the first, the outline cuts across the face, and what is past it gets no points.)
            if let surf @ Surface::Spline(_) = b.surface_of(f) {
                let ((_, t1), next) = (b.coedge_range(c), coedges[(i + 1) % coedges.len()]);
                let (end, start) = (ce.pcurve.eval(t1), b.coedges[next.ix()].pcurve.eval(b.coedge_range(next).0));
                if end.distance(start) > 1e-3 {
                    if crate::uvpoly::collapses(surf, end) {
                        let id = smp[if ce.forward { count } else { 0 }].1;
                        poly.push((snap.at(end, id), id));
                    }
                }
            }
        }
        polys.push(poly);
    }
    // The same face meshed before (`FaceMesh`), its own vertices and triangles brought here.
    // A row of holes often has exactly the same triangulation in each cylinder's
    // own (u, v). When only the outline was used, neither the frame nor the 3D
    // coordinates entered the result. Only cache that case under the local key.
    let local = max_edge.is_none() && matches!(b.surface_of(f), Surface::Cylinder { .. });
    let make_key = |patch: &Patch, local| face_mesh_key(b, f, samples, edge_faces, params, max_edge, grade, &polys, &snap, patch, local);
    let key = (near.is_empty() && !crate::pair_cache::is_cold()).then(|| make_key(mesh, local));
    let find = |k| FACE_MESHES.lock().ok()?.0.get(&k).cloned();
    let mut full = None;
    if let Some(m) = key.and_then(find).or_else(|| {
        if local && key.is_some() {
            full = Some(make_key(mesh, false));
            full.and_then(find)
        } else {
            None
        }
    }) {
        let base = mesh.shared.len() as u32;
        let edge = snap.ids.len() as u32;
        mesh.positions.extend_from_slice(&m.positions);
        mesh.triangles.extend(m.triangles.iter().map(|t| t.map(|k| if k < edge { snap.ids[k as usize] } else { k - edge + base })));
        mesh.tri_face.resize(mesh.triangles.len(), f);
        return Vec::new();
    }
    let crossed = triangulate_face(b, f, samples, edge_faces, params, max_edge, near, grade, &polys, mesh);
    let key = if local && (mesh.sampled_world || !mesh.positions.is_empty()) { full } else { key };
    if let Some(k) = key
        && crossed.is_empty()
        && !crate::budget::spent()
    {
        let base = mesh.shared.len() as u32;
        let edge = snap.ids.len() as u32;
        let triangles: Vec<[u32; 3]> = mesh.triangles.iter().map(|t| t.map(|k| if k < base { snap.local[&k] } else { k - base + edge })).collect();
        let size = triangles.len() + mesh.positions.len() + 8;
        let saved = Arc::new(FaceMesh { positions: mesh.positions.clone(), triangles });
        let Ok(mut kept) = FACE_MESHES.lock() else { return crossed };
        if kept.1 + size > FACE_MESHES_MOST {
            *kept = Default::default();
        }
        kept.1 += size;
        kept.0.insert(k, saved);
    }
    crossed
}

/// One (u, v) position per vertex of a face's outline (two for a seam vertex, a period apart):
/// pcurves meeting at a vertex agree only to round-off. Numbers the vertices as they come.
#[derive(Default)]
struct Snap {
    /// Each mesh vertex's number in the face, and back.
    local: HashMap<u32, u32, std::hash::BuildHasherDefault<IdHasher>>,
    ids: Vec<u32>,
    /// Per vertex, its first position; the others (few) by vertex.
    first: Vec<Vec2>,
    more: Vec<(u32, Vec2)>,
}

impl Snap {
    fn at(&mut self, uv: Vec2, id: u32) -> Vec2 {
        let k = match self.local.entry(id) {
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(self.ids.len() as u32);
                self.ids.push(id);
                self.first.push(uv);
                return uv;
            }
            std::collections::hash_map::Entry::Occupied(e) => *e.get(),
        };
        let near = |q: Vec2| (q - uv).length() < 1e-4;
        if near(self.first[k as usize]) {
            return self.first[k as usize];
        }
        if let Some(&(_, q)) = self.more.iter().find(|x| x.0 == k && near(x.1)) {
            return q;
        }
        self.more.push((k, uv));
        uv
    }
}

/// Vertex numbers spread by one multiply (they are small, dense and nobody's choice).
#[derive(Default)]
struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &x in bytes {
            self.write_u32(u32::from(x));
        }
    }
    fn write_u32(&mut self, x: u32) {
        self.0 = (self.0 ^ u64::from(x)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
}

/// A face's triangles and the vertices inside it, by content: a body is meshed at several
/// tolerances (a flat face with straight sides comes out the same at all of them), and an edit
/// or a feature leaves most faces of it as they were. Vertices are numbered in the face: its
/// outline's in the order they come (`Snap`), then its own.
struct FaceMesh {
    positions: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
}

type FaceMeshes = (HashMap<(u64, u64), Arc<FaceMesh>>, usize);
static FACE_MESHES: std::sync::LazyLock<Mutex<FaceMeshes>> = std::sync::LazyLock::new(Default::default);
/// Triangles and vertices kept at most (about 50 MB); the table starts over past this.
const FACE_MESHES_MOST: usize = 2_500_000;

/// Everything `triangulate_face` reads, as a key: the outline in (u, v) with which points are
/// one vertex, and on a curved face its surface, the outline in space and the steps asked for
/// (on one curved both ways also which edges its points are samples of, and which of those
/// edges share a face across).
#[allow(clippy::too_many_arguments)]
fn face_mesh_key(b: &Body, f: FaceId, samples: &[Vec<(f64, u32)>], edge_faces: &[Vec<u32>], params: &MeshParams, max_edge: Option<f64>, grade: bool, polys: &[Vec<(Vec2, u32)>], snap: &Snap, mesh: &Patch, local: bool) -> (u64, u64) {
    use std::hash::Hasher;
    let (face, s) = (&b.faces[f.ix()], b.surface_of(f));
    crate::memo::key_of(|h| {
        h.write_u8(face.sense as u8);
        let flat = matches!(s, Surface::Plane { .. });
        h.write_u8(if local { 2 } else { flat as u8 });
        if local {
            h.write_u64(s.metric_scale().0.to_bits());
            h.write_u64(params.chord_tol.to_bits());
            h.write_u64(params.max_angle.to_bits());
        } else if !flat {
            ploceus_geom::Fingerprint::fingerprint(s, h);
            for x in [params.chord_tol, params.max_angle, max_edge.unwrap_or(-1.0)] {
                h.write_u64(x.to_bits());
            }
            h.write_u8(grade as u8);
            h.write_usize(snap.ids.len());
            for &id in &snap.ids {
                let p = mesh.at(id);
                for x in [p.x, p.y, p.z] {
                    h.write_u64(x.to_bits());
                }
            }
        }
        for poly in polys {
            h.write_usize(poly.len());
            for (uv, id) in poly {
                h.write_u64(uv.x.to_bits());
                h.write_u64(uv.y.to_bits());
                h.write_u32(snap.local[id]);
            }
        }
        if !s.ruled_in_v() {
            let mut edges: Vec<u32> = Vec::new();
            let mut across: Vec<u32> = Vec::new();
            for &c in face.loops.iter().flat_map(|l| &b.loops[l.ix()].coedges) {
                let ce = &b.coedges[c.ix()];
                let e = edges.iter().position(|&x| x == ce.edge.0).unwrap_or_else(|| {
                    edges.push(ce.edge.0);
                    edges.len() - 1
                });
                h.write_usize(e);
                h.write_u8(ce.forward as u8);
                h.write_usize(samples[ce.edge.ix()].len());
                // (The last sample starts the next coedge, or is its own vertex where it does not.)
                for x in [samples[ce.edge.ix()].first(), samples[ce.edge.ix()].last()].into_iter().flatten() {
                    h.write_u32(snap.local.get(&x.1).copied().unwrap_or(u32::MAX));
                }
                for &g in &edge_faces[ce.edge.ix()] {
                    h.write_usize(if g == f.0 {
                        usize::MAX
                    } else {
                        across.iter().position(|&x| x == g).unwrap_or_else(|| {
                            across.push(g);
                            across.len() - 1
                        })
                    });
                }
            }
        }
    })
}

/// Triangulates a face whose outline in (u, v) is `polys` (see `tessellate_face`).
#[allow(clippy::too_many_arguments)]
fn triangulate_face(
    b: &Body,
    f: FaceId,
    samples: &[Vec<(f64, u32)>],
    edge_faces: &[Vec<u32>],
    params: &MeshParams,
    max_edge: Option<f64>,
    near: &[(Vec3, f64)],
    grade: bool,
    polys: &[Vec<(Vec2, u32)>],
    mesh: &mut Patch,
) -> Vec<(u32, usize)> {
    let face = &b.faces[f.ix()];
    let s = b.surface_of(f).clone();
    let (su, sv) = face_scale(&s, polys, max_edge.is_some());
    // (spade refuses coordinates so tiny they are almost denormal: flush them.)
    let flush = |x: f64| if x.abs() < 1e-30 { 0.0 } else { x };
    // Where each boundary point sits along its edge's samples (few faces ask).
    let along_made = std::cell::OnceCell::new();
    let along = || {
        along_made.get_or_init(|| {
            let mut along: HashMap<u32, Vec<(u32, usize)>> = HashMap::new();
            for &c in face.loops.iter().flat_map(|l| &b.loops[l.ix()].coedges) {
                let e = b.coedges[c.ix()].edge;
                for (k, &(_, id)) in samples[e.ix()].iter().enumerate() {
                    along.entry(id).or_default().push((e.0, k));
                }
            }
            along
        })
    };

    let metric = (su, sv);
    // (A flat face meshed from its outline alone never asks.)
    let bnd = std::cell::LazyCell::new(|| Boundary::new(polys, metric.0, metric.1));
    // A surface curved both ways gets a grid of interior points, its steps set per direction
    // by the tolerance and the angle limit, so a cell can be several times longer one way
    // than the other (a fillet torus: chord-limited round the axis, angle-limited round the
    // tube). Delaunay over such cells joins boundary points to grid points rows away: thin
    // triangles across a wide turn of the surface, which shade as a sawtooth. Triangulate
    // with the grid's cells square instead (u kept in mm, v stretched to match), so each
    // triangle spans about one cell; the cells themselves already meet the tolerance.
    let grid = if s.ruled_in_v() {
        None
    } else {
        let (lo, hi) = uv_bounds(polys);
        let (mut step_u, mut step_v) = match &s {
            Surface::Spline(sp) => spline_steps(sp, params),
            _ => (grid_step(su, params), grid_step(sv, params)),
        };
        if let Some(h) = max_edge {
            step_u = step_u.min(h / su.max(1e-12));
            step_v = step_v.min(h / sv.max(1e-12));
        }
        // At most about a million points on one face, whatever a degenerate surface claims.
        const MAX_SIDE: f64 = 2048.0;
        let nu = (((hi.x - lo.x) / step_u).ceil().clamp(1.0, MAX_SIDE) as usize).max(1);
        let nv = (((hi.y - lo.y) / step_v).ceil().clamp(1.0, MAX_SIDE) as usize).max(1);
        Some((lo, hi, nu, nv))
    };
    let (su, sv) = match grid {
        Some((lo, hi, nu, nv)) => {
            let (du, dv) = ((hi.x - lo.x) / nu as f64, (hi.y - lo.y) / nv as f64);
            let k = su * du / dv;
            if du > 0.0 && dv > 0.0 && k.is_finite() && k > 0.0 { (su, k) } else { (su, sv) }
        }
        None => (su, sv),
    };
    // A spline bent tightly in a few narrow bands (a loft where its path starts to turn) and
    // gently elsewhere: rows and columns spaced for the bend where they are, not all for the
    // tightest. Triangulated in grid cells, so cells stay square there too.
    let graded = match (&s, grid) {
        (Surface::Spline(sp), Some((lo, hi, nu, nv))) if grade && nu * nv > 400 => graded_lines(sp, params, max_edge.map(|h| (h / metric.0.max(1e-12), h / metric.1.max(1e-12))), lo, hi).filter(|(us, vs)| 2 * (us.len() - 1) * (vs.len() - 1) < nu * nv),
        _ => None,
    };
    let warp = |p: Vec2| match &graded {
        Some((us, vs)) => v2(cell_at(us, p.x), cell_at(vs, p.y)),
        None => v2(p.x * su, p.y * sv),
    };
    let scale = |p: Vec2| {
        let q = warp(p);
        Point2::new(flush(q.x), flush(q.y))
    };
    // A boundary chord across rows of different spacing runs a little elsewhere in cells than
    // in (u, v): points are kept on the right side of it in both.
    let bnd_cells = graded.as_ref().map(|_| Boundary::new(&polys.iter().map(|p| p.iter().map(|&(uv, id)| (warp(uv), id)).collect()).collect::<Vec<_>>(), 1.0, 1.0));
    let clear_inside = |uv: Vec2, gap: f64| {
        bnd.inside(uv)
            && bnd.clear_by(uv, gap)
            && bnd_cells.as_ref().is_none_or(|w| {
                let q = warp(uv);
                w.inside(q) && w.clear_by(q, 1e-2)
            })
    };
    // The same for a point of the grid or of the refinement, which must not come to lie past the
    // curve the outline's chords stand for: one scale for a whole face says too much where the
    // surface is narrower than elsewhere (the end of an ellipsoid), so near the outline the
    // surface's own there is taken. (Points past it hung 0.12 mm below the flat foot of a figure
    // cut off level, at a tolerance of 0.05.)
    // How far each straight piece of the outline in (u, v) runs to the side of the chord in space
    // between its ends, on a surface whose u and v do not go evenly: the curve itself is that much
    // further from the piece than from the chord (points 0.05 mm below a level cut through a loft).
    let aside = std::cell::LazyCell::new(|| {
        let of = |&(a, c): &(Vec2, Vec2)| {
            let m = (a + c) * 0.5;
            let d = s.eval(m.x, m.y) - (s.eval(a.x, a.y) + s.eval(c.x, c.y)) * 0.5;
            let (du, dv) = s.derivs(m.x, m.y);
            let n = du.cross(dv);
            let l = n.length();
            if l > 1e-12 { (d - n * (d.dot(n) / (l * l))).length() } else { 0.0 }
        };
        let each: Vec<f64> = if matches!(s, Surface::Spline(_)) { bnd.segs.iter().map(of).collect() } else { Vec::new() };
        let most = each.iter().copied().fold(0.0, f64::max);
        (each, most)
    });
    let clear_of_curve = |uv: Vec2, gap: f64| {
        let reach = 8.0 * gap + aside.1;
        clear_inside(uv, gap)
            && (bnd.clear_by(uv, reach) || {
                let (du, dv) = s.derivs(uv.x, uv.y);
                bnd.clear_there(uv, gap, reach, (du.length(), dv.length()), &aside.0)
            })
    };
    let mut crossed: Vec<(u32, usize)> = Vec::new();
    // How often the outline runs along each side of it (by the triangulation's points).
    let mut sides: HashMap<(usize, usize), u32> = HashMap::new();
    let mut cdt: ConstrainedDelaunayTriangulation<V> = ConstrainedDelaunayTriangulation::new();
    for poly in polys {
        let handles: Vec<_> = poly
            .iter()
            .map(|&(uv, id)| {
                cdt.insert(V {
                    p: scale(uv),
                    id,
                    uv,
                })
                .expect("finite uv")
            })
            .collect();
        for k in 0..handles.len() {
            let (a, c) = (handles[k], handles[(k + 1) % handles.len()]);
            if a != c && cdt.can_add_constraint(a, c) {
                cdt.add_constraint(a, c);
                *sides.entry((a.index().min(c.index()), a.index().max(c.index()))).or_default() += 1;
            } else if a != c {
                // Its chord crosses another boundary chord: both are sampled finer.
                let other = cdt.get_conflicting_edges_between_vertices(a, c).filter(|e| e.is_constraint_edge()).map(|e| (e.from().data().id, e.to().data().id));
                crossed.extend(other.chain([(poly[k].1, poly[(k + 1) % poly.len()].1)]).filter_map(|(p, q)| {
                    let (lp, lq) = (along().get(&p)?, along().get(&q)?);
                    lp.iter().find_map(|&(ea, ka)| lq.iter().find(|&&(eb, kb)| ea == eb && ka.abs_diff(kb) == 1).map(|&(_, kb)| (ea, ka.min(kb))))
                }));
            }
        }
    }

    // Interior points. A surface straight in v (cylinder, cone) needs columns of points only
    // at the heights of its boundary vertices, so no triangle spans a wide angle; a surface
    // curved both ways needs a grid.
    let mut turns = None;
    if s.ruled_in_v() && s.u_period().is_some() {
        let (lo, hi) = uv_bounds(polys);
        let step_u = match max_edge {
            Some(h) => grid_step(su, params).min(h / su.max(1e-12)),
            None => grid_step(su, params),
        };
        let nu = (((hi.x - lo.x) / step_u).ceil().min(4096.0) as usize).max(1);
        let mut levels: Vec<f64> = polys.iter().flatten().map(|p| p.0.y).collect();
        levels.sort_by(f64::total_cmp);
        levels.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        // A boundary sampled at many heights (a swept handle's foot): keep levels about a
        // column spacing apart, or the rows multiply.
        // (On a cylinder from a dozen on: its (u, v) is true to shape, so triangles between
        // rows that far apart stay as narrow as a column. A cone's is not, near its tip.)
        if levels.len() > if matches!(s, Surface::Cylinder { .. }) { 12 } else { 200 } {
            let gap = 0.5 * step_u * su / sv.max(1e-12);
            let mut kept: Vec<f64> = Vec::new();
            // (The last height before a long plain stretch stays too: past a row short of it, a
            // boundary point standing out alone is the nearest to everything over the stretch,
            // and triangles fan out from it across the turn.)
            for (k, &v) in levels.iter().enumerate() {
                if kept.last().is_none_or(|&l| v - l >= gap) || levels.get(k + 1).is_none_or(|&next| next - v > gap) {
                    kept.push(v);
                }
            }
            levels = kept;
        }
        // Analysis: evenly spaced rows the side length apart instead (rows at every boundary
        // height crowd where a boundary runs aslant: a mitre, a sloped end), each point kept
        // a third of a side clear of the boundary, whose own samples are that far apart.
        let clear = match max_edge {
            Some(h) => {
                let n = (((hi.y - lo.y) * sv / h).ceil() as usize).clamp(1, 4096);
                levels = (1..n).map(|j| lo.y + (hi.y - lo.y) * j as f64 / n as f64).collect();
                0.35 * h
            }
            None => 1e-3,
        };
        for &v in &levels {
            for i in 1..nu {
                let uv = v2(lo.x + (hi.x - lo.x) * i as f64 / nu as f64, v);
                if bnd.inside(uv) && bnd.clear_by(uv, clear) {
                    let id = mesh.push(s.eval(uv.x, uv.y));
                    let _ = cdt.insert(V {
                        p: scale(uv),
                        id,
                        uv,
                    });
                }
            }
        }
        let columns = (lo.x, hi.x, nu);
        across_turns(&s, &mut cdt, mesh, &bnd, columns, 2.5, clear, params, &scale);
        turns = Some((columns, clear));
    } else if let Some((lo, hi, nu, nv)) = grid {
        // Grid points kept a chord tolerance clear of the boundary: the face across an edge
        // meshes it with flat triangles on the edge's chords, which lie up to the tolerance off
        // the curve, and a point of this face nearer the boundary than that can lie past those
        // triangles (a round ending on a wall, where its edge runs into the wall's other edge
        // at a cusp and the wall's triangles there are slivers: they crossed by 5e-4 mm).
        let (nu, nv) = graded.as_ref().map_or((nu, nv), |(us, vs)| (us.len() - 1, vs.len() - 1));
        for i in 1..nu {
            for j in 1..nv {
                let uv = match &graded {
                    Some((us, vs)) => v2(us[i], vs[j]),
                    None => v2(
                        lo.x + (hi.x - lo.x) * i as f64 / nu as f64,
                        lo.y + (hi.y - lo.y) * j as f64 / nv as f64,
                    ),
                };
                if clear_of_curve(uv, max_edge.map_or(params.chord_tol, |h| 0.35 * h)) {
                    let id = mesh.push(s.eval(uv.x, uv.y));
                    let _ = cdt.insert(V {
                        p: scale(uv),
                        id,
                        uv,
                    });
                }
            }
        }
    }

    // A chord between two samples of one edge that are not neighbours: on a curved surface
    // the face across the edge may hold the same chord (an intersection curve can bend into
    // both faces), which would put four triangles on it. Split such chords.
    if !s.ruled_in_v() {
        for _round in 0..6 {
            let mut mids = Vec::new();
            for e in cdt.undirected_edges() {
                let [va, vb] = e.vertices().map(|h| *h.data());
                let (Some(la), Some(lb)) = (along().get(&va.id), along().get(&vb.id)) else { continue };
                // Two boundary points the face across shares too (on one edge, or on edges
                // with a common neighbour), and not neighbours along the boundary.
                let across = |e: u32| edge_faces[e as usize].iter().copied().filter(move |&g| g != f.0);
                let shared = la.iter().any(|&(ea, ka)| {
                    lb.iter().any(|&(eb, kb)| (ea == eb && ka.abs_diff(kb) >= 2) || (ea != eb && across(ea).any(|g| across(eb).any(|h| h == g))))
                });
                let chord = shared && !la.iter().any(|&(ea, ka)| lb.iter().any(|&(eb, kb)| ea == eb && ka.abs_diff(kb) == 1));
                if !chord {
                    continue;
                }
                let uv = (va.uv + vb.uv) * 0.5;
                // Not a chord across samples in a straight row (a sliver, dropped later).
                let len = ((va.uv.x - vb.uv.x) * metric.0).dhypot((va.uv.y - vb.uv.y) * metric.1);
                if clear_inside(uv, 1e-4 * len + 1e-9) {
                    mids.push(uv);
                }
            }
            if mids.is_empty() {
                break;
            }
            for uv in mids {
                let id = mesh.push(s.eval(uv.x, uv.y));
                let _ = cdt.insert(V { p: scale(uv), id, uv });
            }
        }
    }

    // A spline face straight one way and curved the other (a blend along its edge) has its
    // grid far finer across than along, and its triangulation may join a boundary point to
    // a grid point several rows away: a chord across a wide turn of the curved direction.
    // Where a triangle's middle is off the surface by more than the tolerance, add the
    // surface point there, for a few rounds.
    if matches!(s, Surface::Spline(_)) {
        for _round in 0..4 {
            let mut adds = Vec::new();
            for tri in cdt.inner_faces() {
                let vs = tri.vertices().map(|h| *h.data());
                let c = (vs[0].uv + vs[1].uv + vs[2].uv) / 3.0;
                let g = (mesh.at(vs[0].id) + mesh.at(vs[1].id) + mesh.at(vs[2].id)) / 3.0;
                if s.eval(c.x, c.y).distance(g) > params.chord_tol && clear_of_curve(c, params.chord_tol) {
                    adds.push(c);
                }
            }
            if adds.is_empty() {
                break;
            }
            for uv in adds {
                let id = mesh.push(s.eval(uv.x, uv.y));
                let _ = cdt.insert(V { p: scale(uv), id, uv });
            }
        }
    }

    // The same on a sphere or torus (a mug's handle where it runs into the wall: triangles
    // from its foot reached rows into the grid, 0.13 mm off at a tolerance of 0.01).
    if matches!(s, Surface::Sphere { .. } | Surface::Torus { .. }) {
        // How far a point is off the surface, to round-off, without finding its (u, v): most
        // triangles are plainly near enough.
        let off = |p: Vec3| match s {
            Surface::Sphere { frame, radius } => Some((p.distance(frame.origin) - radius).abs()),
            Surface::Torus { frame, major, minor } if major > minor => {
                let l = p - frame.origin;
                let z = l.dot(frame.z);
                Some((((l - frame.z * z).length() - major).dhypot(z) - minor).abs())
            }
            _ => None,
        };
        for _round in 0..6 {
            let mut adds = Vec::new();
            for tri in cdt.inner_faces() {
                let vs = tri.vertices().map(|h| *h.data());
                let g = (mesh.at(vs[0].id) + mesh.at(vs[1].id) + mesh.at(vs[2].id)) / 3.0;
                if off(g).is_some_and(|d| d < 1.9 * params.chord_tol) {
                    continue;
                }
                let on = s.project(g);
                if s.eval(on.x, on.y).distance(g) > 2.0 * params.chord_tol {
                    let c = (vs[0].uv + vs[1].uv + vs[2].uv) / 3.0;
                    if clear_inside(c, 1e-3) {
                        adds.push(c);
                    }
                }
            }
            if adds.is_empty() {
                break;
            }
            for uv in adds {
                let id = mesh.push(s.eval(uv.x, uv.y));
                let _ = cdt.insert(V { p: scale(uv), id, uv });
            }
        }
    }

    // Finer near the points asked for: triangles there no longer than the step.
    if !near.is_empty() && !matches!(s, Surface::Plane { .. }) {
        for _round in 0..12 {
            let mut adds = Vec::new();
            for tri in cdt.inner_faces() {
                let vs = tri.vertices().map(|h| *h.data());
                let p = vs.map(|v| mesh.at(v.id));
                let longest = p[0].distance(p[1]).max(p[1].distance(p[2])).max(p[2].distance(p[0]));
                let mid = (p[0] + p[1] + p[2]) / 3.0;
                if near.iter().any(|&(at, step)| longest > 2.0 * step && mid.distance(at) < longest.min(6.0 * step)) {
                    let c = (vs[0].uv + vs[1].uv + vs[2].uv) / 3.0;
                    if clear_inside(c, 1e-4) {
                        adds.push(c);
                    }
                }
            }
            if adds.is_empty() {
                break;
            }
            for uv in adds {
                let id = mesh.push(s.eval(uv.x, uv.y));
                let _ = cdt.insert(V { p: scale(uv), id, uv });
            }
        }
    }

    // (A few points put in one place on a cylinder or cone: triangles from them reach across the
    // turn beside it.)
    if !near.is_empty()
        && let Some((columns, clear)) = turns
    {
        across_turns(&s, &mut cdt, mesh, &bnd, columns, 1.5, clear, params, &scale);
    }

    // Analysis: split what is still longer than the side length asked (cones, splines, grid
    // cells the CDT joined across), at the triangle's middle in (u, v), for a few rounds.
    if let Some(h) = max_edge
        && !matches!(s, Surface::Plane { .. })
    {
        for _round in 0..6 {
            let mut adds = Vec::new();
            for tri in cdt.inner_faces() {
                let vs = tri.vertices().map(|x| *x.data());
                let p = vs.map(|v| mesh.at(v.id));
                let longest = p[0].distance(p[1]).max(p[1].distance(p[2])).max(p[2].distance(p[0]));
                if longest <= 1.5 * h {
                    continue;
                }
                let c = (vs[0].uv + vs[1].uv + vs[2].uv) / 3.0;
                if clear_inside(c, 0.25 * h) {
                    adds.push(c);
                }
            }
            if adds.is_empty() {
                break;
            }
            for uv in adds {
                let id = mesh.push(s.eval(uv.x, uv.y));
                let _ = cdt.insert(V { p: scale(uv), id, uv });
            }
        }
    }

    let mut kept: Vec<[V; 3]> = Vec::new();
    if crossed.is_empty() {
        // The outline's sides are all edges of the triangulation, so which triangles lie in the
        // face follows from walking in from outside it: every side of the outline crossed
        // changes between out and in. Exact however thin a triangle is (boundary samples
        // straight up to round-off leave slivers along the outline, inside or outside it, and
        // the face must have just those inside or its mesh does not close with the next
        // face's). A side the outline runs along twice changes nothing.
        let sides_out = |e: (usize, usize)| sides.get(&(e.0.min(e.1), e.0.max(e.1))).is_none_or(|n| n % 2 == 1);
        let mut state: Vec<Option<bool>> = vec![None; cdt.num_all_faces()];
        let mut todo = Vec::new();
        for e in cdt.convex_hull() {
            let flips = e.is_constraint_edge() && sides_out((e.from().index(), e.to().index()));
            for t in [e.face(), e.rev().face()] {
                if let Some(t) = t.as_inner()
                    && state[t.index()].is_none()
                {
                    state[t.index()] = Some(flips);
                    todo.push(t);
                }
            }
        }
        while let Some(t) = todo.pop() {
            let mine = state[t.index()] == Some(true);
            for e in t.adjacent_edges() {
                if let Some(n) = e.rev().face().as_inner()
                    && state[n.index()].is_none()
                {
                    let flips = e.is_constraint_edge() && sides_out((e.from().index(), e.to().index()));
                    state[n.index()] = Some(mine != flips);
                    todo.push(n);
                }
            }
        }
        for tri in cdt.inner_faces() {
            let vs = tri.vertices().map(|h| *h.data());
            if state[tri.index()] == Some(true) && vs[0].id != vs[1].id && vs[1].id != vs[2].id && vs[0].id != vs[2].id {
                kept.push(vs);
            }
        }
    } else {
        // Some sides are missing (they cross): only for a mesh that is made again, finer.
        for tri in cdt.inner_faces() {
            let vs = tri.vertices().map(|h| *h.data());
            if vs[0].id != vs[1].id && vs[1].id != vs[2].id && vs[0].id != vs[2].id && bnd.inside((vs[0].uv + vs[1].uv + vs[2].uv) / 3.0) {
                kept.push(vs);
            }
        }
    }
    // (Not where the triangulation holds a point for each: the samples of two edges that run
    // together into a cusp lie a hair apart just short of it, and each is a corner of its own.)
    let mut pinches = pinch_corners(polys, face.sense);
    pinches.retain(|x| cdt.vertices().filter(|v| (v.data().uv - x.0).length() <= 1e-9).count() == 1);
    for vs in kept {
        // CDT triangles are counter-clockwise in uv, so they face along the natural normal.
        let [mut a, mut bb, mut cc] = vs.map(|v| v.id);
        if !pinches.is_empty() {
            let c = (vs[0].uv + vs[1].uv + vs[2].uv) / 3.0;
            for (v, id) in vs.iter().zip([&mut a, &mut bb, &mut cc]) {
                if let Some(x) = pinches.iter().find(|x| (x.0 - v.uv).length() <= 1e-9) {
                    let d = c - v.uv;
                    let th = d.y.datan2(d.x);
                    if let Some(k) = x.1.iter().find(|k| (th - k.1).rem_euclid(std::f64::consts::TAU) < k.2) {
                        *id = k.0;
                    }
                }
            }
        }
        mesh.triangles
            .push(if face.sense { [a, bb, cc] } else { [a, cc, bb] });
        mesh.tri_face.push(f);
    }
    crossed
}

/// On a cylinder or cone, triangles that span more than `most` of the columns of points (from u, to
/// u, how many) and cut across the round: a point at the middle of each, for a few rounds. (One
/// to a cone's tip spans any angle and is right.) Where that does not do (triangles fan out from
/// a point alone, and each one added is another such), rows of points at their heights.
#[allow(clippy::too_many_arguments)]
fn across_turns(s: &Surface, cdt: &mut ConstrainedDelaunayTriangulation<V>, mesh: &mut Patch, bnd: &Boundary, (lo, hi, n): (f64, f64, usize), most: f64, clear: f64, params: &MeshParams, scale: &dyn Fn(Vec2) -> Point2<f64>) {
    let wide = most * (hi - lo) / n as f64;
    for round in 0..10 {
        let mut adds = Vec::new();
        let mut rows: std::collections::BTreeSet<(i64, usize)> = Default::default();
        for tri in cdt.inner_faces() {
            let ids = tri.vertices().map(|h| h.data().id);
            let vs = tri.vertices().map(|h| h.data().uv);
            let (a, b) = (vs[0].x.min(vs[1].x).min(vs[2].x), vs[0].x.max(vs[1].x).max(vs[2].x));
            if b - a <= wide {
                continue;
            }
            // The cylinder now depends on its placement, even when the test
            // below decides against further refinement.
            mesh.sampled_world = true;
            let g = (mesh.at(ids[0]) + mesh.at(ids[1]) + mesh.at(ids[2])) / 3.0;
            let on = s.project(g);
            let c = (vs[0] + vs[1] + vs[2]) / 3.0;
            if s.eval(on.x, on.y).distance(g) > 2.0 * params.chord_tol && bnd.inside(c) && bnd.clear_by(c, clear) {
                if round < 6 {
                    adds.push(c);
                } else {
                    // (The columns it spans and one more either side.)
                    let col = |x: f64| ((x - lo) / (hi - lo) * n as f64).clamp(0.0, n as f64);
                    let (i, j) = ((col(a).floor() as usize).max(1), (col(b).ceil() as usize + 1).min(n));
                    rows.extend(vs.iter().flat_map(|v| (i..j).map(|k| ((v.y * 1e6).round() as i64, k))));
                }
            }
        }
        adds.extend(rows.into_iter().map(|(v, i)| v2(lo + (hi - lo) * i as f64 / n as f64, v as f64 * 1e-6)).filter(|&uv| bnd.inside(uv) && bnd.clear_by(uv, clear)));
        if adds.is_empty() {
            break;
        }
        for uv in adds {
            let id = mesh.push(s.eval(uv.x, uv.y));
            let _ = cdt.insert(V { p: scale(uv), id, uv });
        }
    }
}

/// Points where a face's boundary passes one (u, v) position as two different vertices (a
/// face pinched there: where solids touch at a point each keeps its own vertex). The
/// triangulation holds one point there; each triangle at it takes the vertex of the corner
/// whose wedge it lies in. Per point: its (u, v) and the corners there as (vertex, angle the
/// boundary leaves at, angle of the wedge counter-clockwise from that).
fn pinch_corners(polys: &[Vec<(Vec2, u32)>], sense: bool) -> Vec<(Vec2, Vec<(u32, f64, f64)>)> {
    let mut all: Vec<(Vec2, u32, usize, usize)> = Vec::new();
    for (pi, poly) in polys.iter().enumerate() {
        for (k, &(uv, id)) in poly.iter().enumerate() {
            all.push((uv, id, pi, k));
        }
    }
    all.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    let mut out: Vec<(Vec2, Vec<(u32, f64, f64)>)> = Vec::new();
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            if all[j].0.x - all[i].0.x > 1e-9 {
                break;
            }
            if all[i].1 == all[j].1 || (all[i].0 - all[j].0).length() > 1e-9 || out.iter().any(|x| (x.0 - all[i].0).length() <= 1e-9) {
                continue;
            }
            let x = all[i].0;
            let mut corners = Vec::new();
            for &(uv, id, pi, k) in &all {
                if (uv - x).length() > 1e-9 {
                    continue;
                }
                let poly = &polys[pi];
                let n = poly.len();
                let (mut prev, mut next) = (poly[(k + n - 1) % n].0, poly[(k + 1) % n].0);
                // The face lies left of its boundary in (u, v) where its normal is the
                // surface's, right of it where reversed.
                if !sense {
                    std::mem::swap(&mut prev, &mut next);
                }
                let (o, back) = (next - x, prev - x);
                let a = o.y.datan2(o.x);
                corners.push((id, a, (back.y.datan2(back.x) - a).rem_euclid(std::f64::consts::TAU)));
            }
            out.push((x, corners));
        }
    }
    out
}

/// The side length analysis meshing wants on face `f`, and whether the face curves only
/// outward (convex): the arc over which its most curved direction turns by what `params`
/// allow (`convex` for a direction curving outward; a round of radius r: about `max_angle`
/// r), at most `max_edge` (flat faces just that). The curvature is sampled from the change of
/// the normal on a grid over the face's (u, v) box.
fn face_target_size(b: &Body, f: FaceId, edge_ts: &[Vec<f64>], params: &MeshParams, convex: &MeshParams, max_edge: f64) -> (f64, bool) {
    let s = b.surface_of(f);
    if matches!(s, Surface::Plane { .. }) {
        return (max_edge, false);
    }
    let out = if b.faces[f.ix()].sense { 1.0 } else { -1.0 };
    let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
    for &l in &b.faces[f.ix()].loops {
        for &c in &b.loops[l.ix()].coedges {
            let ce = &b.coedges[c.ix()];
            for &t in &edge_ts[ce.edge.ix()] {
                let uv = ce.pcurve.eval(t);
                lo = v2(lo.x.min(uv.x), lo.y.min(uv.y));
                hi = v2(hi.x.max(uv.x), hi.y.max(uv.y));
            }
        }
    }
    if !(lo.x.is_finite() && hi.x.is_finite() && lo.y.is_finite() && hi.y.is_finite()) {
        return (max_edge, false);
    }
    // (largest outward curvature, largest inward curvature)
    let (mut k_out, mut k_in) = (0.0f64, 0.0f64);
    const N: usize = 6;
    for i in 0..=N {
        for j in 0..=N {
            let u = lo.x + (hi.x - lo.x) * i as f64 / N as f64;
            let v = lo.y + (hi.y - lo.y) * j as f64 / N as f64;
            let (du, dv) = s.derivs(u, v);
            let (p0, n0) = (s.eval(u, v), s.normal(u, v));
            for (d, along_u) in [(du, true), (dv, false)] {
                let l = d.length();
                if !(l > 1e-9) {
                    continue;
                }
                // about a micrometre along the surface, inward of the box's far side
                let step = 1e-3 / l * if (along_u && u > 0.5 * (lo.x + hi.x)) || (!along_u && v > 0.5 * (lo.y + hi.y)) { -1.0 } else { 1.0 };
                let (u1, v1) = if along_u { (u + step, v) } else { (u, v + step) };
                let (p1, n1) = (s.eval(u1, v1), s.normal(u1, v1));
                let ds = p1.distance(p0);
                if !(ds > 1e-9) {
                    continue;
                }
                let dn = n1 - n0;
                let k = dn.length() / ds;
                if !k.is_finite() || k <= 1e-9 {
                    continue;
                }
                // the outward normal turns away from the step on a convex direction
                if out * dn.dot(p1 - p0) > 0.0 {
                    k_out = k_out.max(k);
                } else {
                    k_in = k_in.max(k);
                }
            }
        }
    }
    let arc = |k: f64, p: &MeshParams| if k <= 1e-9 { f64::INFINITY } else { grid_step(1.0 / k, p) / k };
    // (A rounded grip swept along a gentle bend curves inward a little on one side: that bend
    // sets its own long step, and raises no stress the way a tight inside round does.)
    let is_convex = k_out > 1e-9 && k_in <= 0.1 * k_out;
    let h = arc(k_out, if is_convex { convex } else { params }).min(arc(k_in, params));
    (h.clamp(max_edge / 32.0, max_edge), is_convex)
}

/// Whether face `f` runs smoothly into one that `of` says, along an edge that is not straight: the rim of a bore does. (A cam's nose meets its
/// flanks along straight ones, and it is the nose that presses.)
fn takes_the_edge_off(b: &Body, f: usize, edge_faces: &[Vec<u32>], of: &dyn Fn(usize) -> bool) -> bool {
    let out = |g: usize, c: &crate::topo::Coedge, t: f64| {
        let uv = c.pcurve.eval(t);
        b.surface_of(FaceId(g as u32)).normal(uv.x, uv.y) * if b.faces[g].sense { 1.0 } else { -1.0 }
    };
    b.faces[f].loops.iter().flat_map(|l| &b.loops[l.ix()].coedges).any(|c| {
        let own = &b.coedges[c.ix()];
        let e = &b.edges[own.edge.ix()];
        let t = 0.5 * (e.t0 + e.t1);
        let straight = matches!(e.curve, ploceus_geom::Curve::Line { .. });
        !straight && edge_faces[own.edge.ix()].iter().map(|&g| g as usize).filter(|&g| g != f && of(g)).any(|g| {
            let theirs = b.faces[g].loops.iter().flat_map(|l| &b.loops[l.ix()].coedges).map(|c| &b.coedges[c.ix()]).find(|c| c.edge == own.edge);
            theirs.is_some_and(|c| out(f, own, t).dot(out(g, c, t)) > 0.999)
        })
    })
}

/// Grid steps in (u, v) on a spline surface: the parameter step over which the surface
/// turns by the angle a chord of the tolerance allows, at its most curved sample.
fn spline_steps(sp: &ploceus_geom::SplineSurface, params: &MeshParams) -> (f64, f64) {
    let (gu, gv) = sp.grid_dims();
    let (mut su, mut sv) = (f64::INFINITY, f64::INFINITY);
    let (mut lu, mut lv) = (0.0f64, 0.0f64);
    // Twist off the tangent plane: a patch straight both ways (a ruled loft between two
    // lines that are not parallel) still bends away from its flat triangles.
    let mut twist = 0.0f64;
    // Where the patch pinches to a point (a round's end tapering to nothing) its tangent there
    // all but vanishes and its turn per unit parameter blows up: those points set no step.
    let derivs: Vec<_> = (0..gu).flat_map(|i| (0..gv).map(move |j| (i, j))).map(|(i, j)| {
        let (u, v, _) = sp.grid_point(i, j);
        sp.derivs(u, v)
    }).collect();
    let (top_u, top_v) = derivs.iter().fold((0.0f64, 0.0f64), |(a, b), d| (a.max(d[1][0].length()), b.max(d[0][1].length())));
    for d in &derivs {
        {
            lu = lu.max(d[1][0].length());
            lv = lv.max(d[0][1].length());
            if let Some(n) = d[1][0].cross(d[0][1]).try_normalized() {
                twist = twist.max(d[1][1].dot(n).abs());
            }
            for (t, tt, step, top) in [(d[1][0], d[2][0], &mut su, top_u), (d[0][1], d[0][2], &mut sv, top_v)] {
                let l = t.length();
                if l < 1e-12 || l < 1e-3 * top {
                    continue;
                }
                let turn = t.cross(tt).length() / (l * l); // radians per unit parameter
                if turn < 1e-12 {
                    continue;
                }
                *step = step.min(grid_step(l / turn, params) / turn);
            }
        }
    }
    // Straight one way (a NURBS cylinder along its axis): rows there as far apart as the
    // columns are, so no triangle reaches across a wide turn of the curved direction.
    if su.is_finite() && !sv.is_finite() && lv > 0.0 {
        sv = su * lu / lv;
    } else if sv.is_finite() && !su.is_finite() && lu > 0.0 {
        su = sv * lv / lu;
    }
    let (a, b) = (sp.domain_u(), sp.domain_v());
    let (mut su, mut sv) = (su.min(a.1 - a.0), sv.min(b.1 - b.0));
    // A cell's middle leaves its corners' plane by about twist su sv / 4.
    if twist * su * sv > 4.0 * params.chord_tol {
        let k = (4.0 * params.chord_tol / (twist * su * sv)).sqrt();
        su *= k;
        sv *= k;
    }
    (su, sv)
}

/// Where `x` lies among sorted `lines`, in cells (straight on past either end).
fn cell_at(lines: &[f64], x: f64) -> f64 {
    let k = lines.partition_point(|&l| l <= x).clamp(1, lines.len() - 1);
    (k - 1) as f64 + (x - lines[k - 1]) / (lines[k] - lines[k - 1])
}

/// Grid lines in u and v over `lo..hi` on a spline surface, each as far from the next as the
/// bend there allows (`spline_steps` takes the tightest bend anywhere for all of them). `cap`:
/// the longest steps allowed. None where the surface repeats past its domain or the steps
/// say nothing.
fn graded_lines(sp: &ploceus_geom::SplineSurface, params: &MeshParams, cap: Option<(f64, f64)>, lo: Vec2, hi: Vec2) -> Option<(Vec<f64>, Vec<f64>)> {
    let (gu, gv) = sp.grid_dims();
    let (dom_u, dom_v) = (sp.domain_u(), sp.domain_v());
    let slack = |d: (f64, f64)| 1e-6 * (d.1 - d.0);
    if gu < 2 || gv < 2 || lo.x < dom_u.0 - slack(dom_u) || hi.x > dom_u.1 + slack(dom_u) || lo.y < dom_v.0 - slack(dom_v) || hi.y > dom_v.1 + slack(dom_v) {
        return None;
    }
    let us: Vec<f64> = (0..gu).map(|i| sp.grid_point(i, 0).0).collect();
    let vs: Vec<f64> = (0..gv).map(|j| sp.grid_point(0, j).1).collect();
    let derivs: Vec<_> = us.iter().flat_map(|&u| vs.iter().map(move |&v| (u, v))).map(|(u, v)| sp.derivs(u, v)).collect();
    let (top_u, top_v) = derivs.iter().fold((0.0f64, 0.0f64), |(a, b), d| (a.max(d[1][0].length()), b.max(d[0][1].length())));
    if top_u <= 0.0 || top_v <= 0.0 {
        return None;
    }
    // The longest step at each sampled column and row, and how much each row twists.
    let wide = |d: (f64, f64)| d.1 - d.0;
    let (cap_u, cap_v) = cap.unwrap_or((f64::INFINITY, f64::INFINITY));
    let mut su = vec![wide(dom_u).min(cap_u); gu];
    let mut sv = vec![wide(dom_v).min(cap_v); gv];
    let mut twist = vec![0.0f64; gv];
    for (k, d) in derivs.iter().enumerate() {
        let (i, j) = (k / gv, k % gv);
        if let Some(n) = d[1][0].cross(d[0][1]).try_normalized() {
            twist[j] = twist[j].max(d[1][1].dot(n).abs());
        }
        for (t, tt, step, top) in [(d[1][0], d[2][0], &mut su[i], top_u), (d[0][1], d[0][2], &mut sv[j], top_v)] {
            let l = t.length();
            if l < 1e-12 || l < 1e-3 * top {
                continue;
            }
            let turn = t.cross(tt).length() / (l * l);
            if turn >= 1e-12 {
                *step = step.min(grid_step(l / turn, params) / turn);
            }
        }
    }
    // Twist needs short cells one way or the other (a cell's middle leaves its corners' plane
    // by about twist su sv / 4): the split that takes the fewest cells.
    let mut best: Option<(Vec<f64>, Vec<f64>)> = None;
    for m in 0..10 {
        let k = 0.5f64.powi(m);
        let u_steps: Vec<f64> = su.iter().map(|s| s * k).collect();
        let long = u_steps.iter().copied().fold(0.0, f64::max);
        let v_steps: Vec<f64> = sv.iter().zip(&twist).map(|(&s, &t)| if t * long * s > 4.0 * params.chord_tol { 4.0 * params.chord_tol / (t * long) } else { s }).collect();
        let (a, b) = (spaced(&us, &u_steps, lo.x, hi.x), spaced(&vs, &v_steps, lo.y, hi.y));
        let cells = |x: &(Vec<f64>, Vec<f64>)| (x.0.len() - 1) * (x.1.len() - 1);
        let now = (a, b);
        // (Well under, not a few cells: a tie is settled by the first, longest columns.)
        if best.as_ref().is_none_or(|x| 5 * cells(&now) < 4 * cells(x)) {
            best = Some(now);
        }
    }
    best
}

/// Lines from `lo` to `hi`, as far apart as `steps` (at the sorted `at`, the shorter of its
/// two ends between them) say, easing out by at most half of the distance from a short step.
fn spaced(at: &[f64], steps: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    const EASE: f64 = 0.5;
    let n = at.len();
    let mut s: Vec<f64> = (0..n - 1).map(|k| steps[k].min(steps[k + 1])).collect();
    let mid = |k: usize| 0.5 * (at[k] + at[k + 1]);
    for k in 1..s.len() {
        s[k] = s[k].min(s[k - 1] + EASE * (mid(k) - mid(k - 1)));
    }
    for k in (0..s.len().saturating_sub(1)).rev() {
        s[k] = s[k].min(s[k + 1] + EASE * (mid(k + 1) - mid(k)));
    }
    // Cells from the start of the samples to `x`: each stretch holds its length over its step.
    let mut sum = vec![0.0];
    for k in 0..s.len() {
        sum.push(sum[k] + (at[k + 1] - at[k]) / s[k]);
    }
    let count = |x: f64| {
        let k = at.partition_point(|&a| a <= x).clamp(1, n - 1) - 1;
        sum[k] + (x - at[k]) / s[k]
    };
    let (a, b) = (count(lo), count(hi));
    let cells = ((b - a).ceil().clamp(1.0, 2048.0)) as usize;
    let mut out = vec![lo];
    for i in 1..cells {
        let c = a + (b - a) * i as f64 / cells as f64;
        let k = sum.partition_point(|&q| q <= c).clamp(1, n - 1) - 1;
        out.push(at[k] + (c - sum[k]) * s[k]);
    }
    out.push(hi);
    out
}

fn grid_step(scale: f64, params: &MeshParams) -> f64 {
    // Arc step for the chord tolerance on a radius ~ scale, expressed in parameter units.
    let r = scale.max(1e-6);
    let a = if params.chord_tol >= r {
        1.0
    } else {
        2.0 * (1.0 - params.chord_tol / r).dacos()
    };
    a.min(params.max_angle).max(1e-3)
}

/// About how many mm a unit of u and of v are on a face. A cone's u is measured where the face
/// is widest, not at the cone's own radius: a file may give a cone from its tip (radius 0),
/// where all of u is one point, and a face far out would be triangulated as a line. `even`: for the
/// evenly sized triangles of an analysis.
fn face_scale(s: &Surface, polys: &[Vec<(Vec2, u32)>], even: bool) -> (f64, f64) {
    let (su, sv) = s.metric_scale();
    let Surface::Cone { radius, half_angle, .. } = *s else { return (su, sv) };
    let widest = polys.iter().flatten().map(|p| (radius + p.0.y * half_angle.dtan()).abs()).fold(0.0, f64::max);
    if even && widest.is_finite() {
        return (widest.max(1e-3), sv);
    }
    // (As it was where the cone's radius is about the face's.)
    if widest.is_finite() && widest > 4.0 * su { (widest, sv) } else { (su, sv) }
}

fn uv_bounds(polys: &[Vec<(Vec2, u32)>]) -> (Vec2, Vec2) {
    let mut lo = v2(f64::INFINITY, f64::INFINITY);
    let mut hi = v2(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in polys.iter().flatten() {
        lo = v2(lo.x.min(p.0.x), lo.y.min(p.0.y));
        hi = v2(hi.x.max(p.0.x), hi.y.max(p.0.y));
    }
    (lo, hi)
}

/// A face's boundary segments in (u, v), indexed so that the inside and distance tests on
/// a face with many holes (a perforated wall) look only at the segments near the point.
/// Each test computes the same quantities per segment as a scan of every segment would and
/// skips only segments that cannot change the answer, so answers are the same.
struct Boundary {
    /// Segments (a, c) in (u, v), and scaled by (su, sv) (≈ mm).
    segs: Vec<(Vec2, Vec2)>,
    scaled: Vec<(Vec2, Vec2)>,
    /// Segments by the rows of v they span (for the even–odd crossing count).
    rows: Grid1,
    /// Segments by the cells of the scaled plane their boxes touch (for the distance test).
    cells: Grid2,
    su: f64,
    sv: f64,
}

/// Bins over [lo, hi]: `bin` is monotone in x, so a range's bins hold every x inside it.
struct Bins {
    lo: f64,
    inv: f64,
    n: usize,
}

impl Bins {
    fn new(lo: f64, hi: f64, n: usize) -> Bins {
        let w = hi - lo;
        Bins { lo, inv: if w > 0.0 && w.is_finite() { n as f64 / w } else { 0.0 }, n }
    }
    fn bin(&self, x: f64) -> usize {
        let k = ((x - self.lo) * self.inv).floor();
        if k >= self.n as f64 {
            self.n - 1
        } else if k > 0.0 {
            k as usize
        } else {
            0
        }
    }
}

struct Grid1 {
    bins: Bins,
    items: Vec<Vec<u32>>,
}

struct Grid2 {
    bx: Bins,
    by: Bins,
    items: Vec<Vec<u32>>,
}

impl Boundary {
    fn new(polys: &[Vec<(Vec2, u32)>], su: f64, sv: f64) -> Boundary {
        let sc = |q: Vec2| v2(q.x * su, q.y * sv);
        let mut segs = Vec::new();
        for poly in polys {
            let n = poly.len();
            for k in 0..n {
                segs.push((poly[k].0, poly[(k + 1) % n].0));
            }
        }
        let scaled: Vec<(Vec2, Vec2)> = segs.iter().map(|&(a, c)| (sc(a), sc(c))).collect();
        let span = |pts: &mut dyn Iterator<Item = f64>| pts.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
        let n = segs.len().max(1);
        let (ylo, yhi) = span(&mut segs.iter().flat_map(|s| [s.0.y, s.1.y]));
        let rows_n = (n / 4).clamp(1, 4096);
        let mut rows = Grid1 { bins: Bins::new(ylo, yhi, rows_n), items: vec![Vec::new(); rows_n] };
        for (i, &(a, c)) in segs.iter().enumerate() {
            let (l, h) = (rows.bins.bin(a.y.min(c.y)), rows.bins.bin(a.y.max(c.y)));
            for r in l..=h {
                rows.items[r].push(i as u32);
            }
        }
        let (xlo, xhi) = span(&mut scaled.iter().flat_map(|s| [s.0.x, s.1.x]));
        let (ylo, yhi) = span(&mut scaled.iter().flat_map(|s| [s.0.y, s.1.y]));
        let side = ((n as f64).sqrt().ceil() as usize).clamp(1, 512);
        let (w, h) = ((xhi - xlo).max(0.0), (yhi - ylo).max(0.0));
        // Cells about square.
        let (nx, ny) = if w >= h {
            (side, ((side as f64 * h / w.max(1e-300)).ceil() as usize).clamp(1, side))
        } else {
            (((side as f64 * w / h.max(1e-300)).ceil() as usize).clamp(1, side), side)
        };
        let mut cells = Grid2 { bx: Bins::new(xlo, xhi, nx), by: Bins::new(ylo, yhi, ny), items: vec![Vec::new(); nx * ny] };
        for (i, &(a, c)) in scaled.iter().enumerate() {
            let (x0, x1) = (cells.bx.bin(a.x.min(c.x)), cells.bx.bin(a.x.max(c.x)));
            let (y0, y1) = (cells.by.bin(a.y.min(c.y)), cells.by.bin(a.y.max(c.y)));
            for x in x0..=x1 {
                for y in y0..=y1 {
                    cells.items[x * ny + y].push(i as u32);
                }
            }
        }
        Boundary { segs, scaled, rows, cells, su, sv }
    }

    /// Even–odd point-in-polygon over all loops. Only segments whose v range holds p.y can
    /// cross its row, and those are all in p.y's bin.
    fn inside(&self, p: Vec2) -> bool {
        let mut odd = false;
        for &i in &self.rows.items[self.rows.bins.bin(p.y)] {
            let (a, c) = self.segs[i as usize];
            if (a.y > p.y) != (c.y > p.y) {
                let x = a.x + (p.y - a.y) / (c.y - a.y) * (c.x - a.x);
                if x > p.x {
                    odd = !odd;
                }
            }
        }
        odd
    }

    /// Whether every boundary segment is farther than `gap` from `p`, in scaled (≈ mm)
    /// units. Segments whose boxes are clear of the square of half-side `gap` round p (with
    /// room for round-off) are farther, so only the cells that square touches are searched.
    fn clear_by(&self, p: Vec2, gap: f64) -> bool {
        let ps = v2(p.x * self.su, p.y * self.sv);
        let r = gap + 1e-9 * (1.0 + gap + ps.x.abs() + ps.y.abs());
        let g = &self.cells;
        let (x0, x1) = (g.bx.bin(ps.x - r), g.bx.bin(ps.x + r));
        let (y0, y1) = (g.by.bin(ps.y - r), g.by.bin(ps.y + r));
        let ny = g.by.n;
        for x in x0..=x1 {
            for y in y0..=y1 {
                for &i in &g.items[x * ny + y] {
                    let (a, c) = self.scaled[i as usize];
                    if seg_dist(a, c, ps) <= gap {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Whether every boundary segment within `reach` of `p` (in the face's scaled units) is
    /// farther than `gap` (and what that segment has `more`) from it where one unit of u and of v
    /// are `there` long.
    fn clear_there(&self, p: Vec2, gap: f64, reach: f64, there: (f64, f64), more: &[f64]) -> bool {
        let ps = v2(p.x * self.su, p.y * self.sv);
        let k = (there.0 / self.su.max(1e-12), there.1 / self.sv.max(1e-12));
        let here = |q: Vec2| v2(q.x * k.0, q.y * k.1);
        let g = &self.cells;
        let ny = g.by.n;
        (g.bx.bin(ps.x - reach)..=g.bx.bin(ps.x + reach)).all(|x| {
            (g.by.bin(ps.y - reach)..=g.by.bin(ps.y + reach)).all(|y| {
                g.items[x * ny + y].iter().all(|&i| {
                    let (a, c) = self.scaled[i as usize];
                    seg_dist(here(a), here(c), here(ps)) > gap + more.get(i as usize).copied().unwrap_or(0.0)
                })
            })
        })
    }
}

/// Distance from `ps` to the segment a-c.
fn seg_dist(a: Vec2, c: Vec2, ps: Vec2) -> f64 {
    let d = c - a;
    let l2 = d.dot(d);
    let t = if l2 > 0.0 { ((ps - a).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (a + d * t - ps).length()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::v3;

    /// A round's face that tapers to nothing at one end: there its tangent all but vanishes
    /// and turns sharply per unit parameter. That end must not set the grid's step (it made
    /// the grid billions of points across, and meshing never finished).
    #[test]
    fn pinched_spline_face_keeps_a_sane_grid() {
        let arc = |r: f64| [v3(r, 0.0, 0.0), v3(r, r, 0.0), v3(0.0, r, 0.0)];
        let (thin, wide) = (arc(1e-7), arc(2.0));
        // u: around the arc (degree 2); v: from the pinched end to the full one (degree 1).
        let mut ctrl = Vec::new();
        for i in 0..3 {
            ctrl.push(thin[i]);
            ctrl.push(wide[i] + v3(0.0, 0.0, 5.0));
        }
        let w = vec![1.0, 1.0, std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2, 1.0, 1.0];
        let sp = ploceus_geom::SplineSurface::new(2, 1, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], vec![0.0, 0.0, 1.0, 1.0], 3, 2, ctrl, w, false, false, 0.0);
        let (su, sv) = spline_steps(&sp, &MeshParams { chord_tol: 0.02, max_angle: 0.25 });
        assert!(su > 1e-3 && sv > 1e-3, "steps {su} {sv}");
    }

    /// A peg meshed finer at a few places along it: triangles from there must not reach across
    /// the turn (they lay 0.8 mm off a pocket's wall at a tolerance of 0.02).
    #[test]
    fn finer_places_on_a_round_face_leave_no_triangle_across_it() {
        for (r, h) in [(3.2, 10.0), (4.2, 14.0), (4.0, 60.0)] {
            let b = crate::extrude(&ploceus_geom::Frame::WORLD, &crate::Profile::circle(r, "side"), h, &crate::ExtrudeNames::new("peg")).unwrap();
            let side = (0..b.faces.len() as u32).find(|&f| matches!(b.surface_of(FaceId(f)), Surface::Cylinder { .. })).unwrap();
            let params = MeshParams { chord_tol: 0.02, max_angle: 0.3 };
            let mut finer = Finer::default();
            for (a, z, step) in [(0.4f64, 0.3, 0.2), (0.7, 0.4, 0.05), (3.0, 0.5, 0.1), (3.1, 0.35, 0.02)] {
                finer.near.push((v3(r * a.dcos(), r * a.dsin(), z * h), step));
                finer.faces.entry(side).or_default().push(finer.near.len() - 1);
            }
            let m = tessellate_inner(&b, &params, None, &finer, None);
            assert!(m.is_watertight());
            let worst = m.triangles.iter().zip(&m.tri_face).filter(|(_, f)| f.0 == side).map(|(t, _)| {
                let c = t.iter().fold(Vec3::ZERO, |s, &i| s + m.positions[i as usize]) / 3.0;
                r - c.x.dhypot(c.y)
            });
            let worst = worst.fold(0.0, f64::max);
            assert!(worst < 0.06, "r {r} h {h}: {worst} mm off");
        }
    }
}
