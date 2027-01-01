//! Boolean operations on closed B-rep bodies: union, subtract, intersect.
//!
//! General-Fuse style, in five steps:
//! 1. intersect every pair of faces whose boxes overlap, trimming each intersection curve to
//!    the part inside both faces (section edges); coplanar pairs exchange boundaries instead;
//! 2. split every edge at every vertex lying on it, and merge coincident pieces, so both
//!    bodies and all sections share one set of vertices and edges;
//! 3. rebuild each face in its (u, v) space from its boundary pieces and the section pieces
//!    lying on it, giving sub-faces;
//! 4. classify each sub-face against the other body (in, out, or on with the same or the
//!    opposite orientation) at the interior point with the most room from its edges, by a
//!    ray whose signed crossings must sum to 0 or 1; a sliver too thin for a sure probe takes
//!    the class of the patch it joins across edges that do not touch the other body (flood
//!    fill), and keep the ones the operation needs;
//! 5. merge kept faces that lie on one plane, merge collinear edges, and sew the result.
//!
//! Every intersection is closed-form. A surface pair without one is refused with a reason.

use ploceus_geom::math::Math;
use crate::{KernelError, Stage};
use crate::extrude::pcurve_on_plane;
use crate::intersect::{self, Ssi};
use crate::topo::{Body, EdgeId, FaceId, SurfId, Tag, VertexId};
use crate::uvpoly::{FacePoly, UvLoop, face_loops};
use ploceus_geom::{Curve, PCurve, Surface, Vec2, Vec3, tol, v2, v3};
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

const TOL: f64 = tol::LINEAR;
/// A probe this far (mm) from every boundary of its sub-face is clear of every tolerance
/// band the classification tests use (`contains`: `TOL`; the ray test's grazing: `10 TOL`).
const WELL_CLEAR: f64 = 100.0 * TOL;
/// A sub-face classified at a probe this clear of its boundaries decides alone; one decided
/// closer (a sliver) takes its patch's class where the patch has a reliable member (`settle`).
const RELIABLE: f64 = 10.0 * TOL;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    Union,
    Subtract,
    Intersect,
}

/// The boolean of two solids. Where the result's solids would only touch (along a line or
/// at a point: zero thickness there), they are kept as separate closed shells that touch
/// without sharing an edge or vertex (as OCCT's and Parasolid's general booleans give): a
/// valid result, which `contact::contacts` finds again to report. Use `boolean_strict` where
/// such a contact must be refused (a blend's or shell's own tools detect "no room" by it).
pub fn boolean(a: &Body, b: &Body, op: BoolOp) -> Result<Body, KernelError> {
    crate::capture::watch(&[a, b], || crate::capture::Call::Boolean { op }, || boolean_with(a, b, op, true))
}

/// `boolean`, refusing a result whose solids touch only along a line or at a point.
pub fn boolean_strict(a: &Body, b: &Body, op: BoolOp) -> Result<Body, KernelError> {
    boolean_with(a, b, op, false)
}

/// The operand `boolean` runs on in place of `b`: `b` with a coaxial side or concentric ball a hair (within the
/// kernel's resolution, `tol::LINEAR`) off one of `a`'s snapped onto it (`snap`). The result
/// is the boolean of `a` and this body exactly.
pub fn boolean_operand(a: &Body, b: &Body) -> Body {
    crate::snap::snapped(a, b).unwrap_or_else(|| b.clone())
}

fn boolean_with(a: &Body, b: &Body, op: BoolOp, shells: bool) -> Result<Body, KernelError> {
    // Coaxial sides a hair apart in radius: snapped to one radius, they coincide exactly.
    let snapped = crate::snap::snapped(a, b);
    let b0 = snapped.as_ref().unwrap_or(b);
    let r = boolean_snapped(a, b0, op, shells);
    // (A blend's own tools are told what they touch.)
    if shells { crate::rim_touch::told(a, b0, op, r) } else { r }
}

fn boolean_snapped(a: &Body, b0: &Body, op: BoolOp, shells: bool) -> Result<Body, KernelError> {
    let b = b0;
    run_on(a, b0, op, shells).or_else(|e| {
        // Faces a hair apart: snapped to exact coincidence, contact or a clear gap.
        if near_failure(&e) {
            for b1 in crate::near_snap::candidates(a, b0) {
                match run_on(a, &b1, op, shells) {
                    Ok(r) => return Ok(r),
                    // Snapped to touch: nothing in common is an answer too.
                    Err(e) if e.is(crate::FaultKind::Empty) => return Err(e),
                    Err(_) => {}
                }
            }
        }
        Err(near_touch_or(e, a, b))
    })
}

/// A failure that faces a hair apart can cause: a kernel failure, or a contact of zero
/// thickness where the faces may in fact stand apart.
fn near_failure(e: &KernelError) -> bool {
    let k = e.fault.kind;
    k.is_topology() || matches!(k, crate::FaultKind::ZeroThickness | crate::FaultKind::NearTouch)
}

/// `boolean` for a feature the user asked for (`b` is the feature's shape): a failure where
/// the shapes touch awkwardly is refused with a small move of `b` that was tried and builds
/// (`touch`). Speculative booleans (contact and motion checks, a blend's or shell's own
/// tools) use plain `boolean`: their failures are expected and handled, a move of an inner
/// tool is no fix anyone can make, and the retries would multiply their cost.
pub fn feature_boolean(a: &Body, b: &Body, op: BoolOp) -> Result<Body, KernelError> {
    crate::capture::watch(&[a, b], || crate::capture::Call::FeatureBoolean { op }, || feature_boolean_watched(a, b, op))
}

fn feature_boolean_watched(a: &Body, b: &Body, op: BoolOp) -> Result<Body, KernelError> {
    let r = boolean(a, b, op).map_err(|e| crate::touch::refusal(a, b, &e, &|b: &Body| run_on(a, b, op, true)).unwrap_or(e))?;
    match impossible_volume(a, b, &r, op) {
        Some(m) => Err(KernelError::new(m).op(crate::FaultOp::of_bool(op)).kind(crate::FaultKind::InvalidBody).hint("move or resize this feature a little (0.01 mm is enough), or build the shape another way; this is a fault of the kernel, not of the design")),
        None => Ok(r),
    }
}

/// What is wrong with a result whose volume the operands cannot give: a union smaller than
/// one of them, a cut that adds, more in common than one holds. The last guard on a result
/// that is closed and consistent and still not the answer (a face lost where a search on a
/// spline surface went astray). Costs little: a face's integrals are remembered.
fn impossible_volume(a: &Body, b: &Body, r: &Body, op: BoolOp) -> Option<String> {
    let v = |x: &Body| if x.faces.is_empty() { 0.0 } else { crate::mass::body_volume(x) };
    let (va, vb, vr) = (v(a), v(b), v(r));
    let (lo, hi) = match op {
        BoolOp::Union => (va.max(vb), va + vb),
        BoolOp::Subtract => (va - vb, va),
        BoolOp::Intersect => (0.0, va.min(vb)),
    };
    // Fitted edges and surfaces leave a volume known to about this.
    let slack = 1e-4 + 1e-5 * (va.abs() + vb.abs());
    if vr >= lo - slack && vr <= hi + slack {
        return None;
    }
    Some(format!("this came out wrong: {} of {va:.3} mm³ and {vb:.3} mm³ gave {vr:.3} mm³", match op {
        BoolOp::Union => "joining shapes",
        BoolOp::Subtract => "cutting shapes",
        BoolOp::Intersect => "the overlap of shapes",
    }))
}

/// Runs the boolean `make` sets up. Where it fails as a missing piece of a section makes it
/// fail, it is run again with such pieces looked for from the loose ends they leave
/// (`Fuse::mend`); its own failure stands where there is none or that fails too.
fn run_mended(op: BoolOp, make: impl Fn() -> Result<Fuse, KernelError>) -> Result<Body, KernelError> {
    make()?.run(op).or_else(|e| {
        if near_failure(&e) && !crate::budget::spent() {
            let mut f = make()?;
            f.mending = true;
            match f.run(op) {
                Ok(r) => return Ok(r),
                Err(e) if std::env::var_os("PLOCEUS_BOOL_DEBUG").is_some() => eprintln!("after mending: {e}"),
                Err(_) => {}
            }
            // And where a curve runs along part of an edge, with that stretch in one piece.
            let mut f = make()?;
            f.whole_stretches = true;
            match f.run(op) {
                Ok(r) => return Ok(r),
                Err(e) if std::env::var_os("PLOCEUS_BOOL_DEBUG").is_some() => eprintln!("with whole stretches: {e}"),
                Err(_) => {}
            }
            // And where a sliver between two copies of one curve could be put on neither side.
            if e.is(crate::FaultKind::Unclassified)
                && let Ok(r) = crate::uvpoly::by_chords(|| make()?.run(op))
            {
                return Ok(r);
            }
        }
        Err(e.op(crate::FaultOp::of_bool(op)))
    })
}

fn run_on(a: &Body, b: &Body, op: BoolOp, shells: bool) -> Result<Body, KernelError> {
    let mut r = run_mended(op, || {
        let mut f = Fuse::new(a, b, Some(op))?;
        f.shells = shells;
        Ok(f)
    })?;
    r.note_made(a, b);
    match crate::near::inside_out(a, b, &r) {
        Some(e) => Err(e),
        None => Ok(r),
    }
}

/// The union of two solids with their flush faces left apart, so that each face of the result is
/// (a piece of) one face of one of them: for what has to know whose a face was.
pub fn union_apart(a: &Body, b: &Body) -> Result<Body, KernelError> {
    run_mended(BoolOp::Union, || {
        let mut f = Fuse::new(a, b, Some(BoolOp::Union))?;
        (f.shells, f.apart) = (true, true);
        Ok(f)
    })
}

/// `a` with its faces split where the plane through `origin` square to `normal` crosses
/// them: the same solid, with new edges along the plane (an imprint). Each face then lies on
/// one side of the plane. Used to give a piecewise map (a bend's straight and curved parts) a
/// face per piece.
pub fn split_by_plane(a: &Body, origin: Vec3, normal: Vec3) -> Result<Body, KernelError> {
    let Some((lo, hi)) = a.bounds() else { return Ok(a.clone()) };
    let n = normal.normalized();
    let reach = (hi - lo).length() * 2.0 + 10.0;
    let mid = (lo + hi) * 0.5;
    // A block on the far side of the plane, its near face on the plane, wider than the body.
    let base = origin + n * n.dot(mid - origin);
    let fr = ploceus_geom::Frame::new(base - n * n.dot(base - origin), n, n.any_perpendicular());
    let names = crate::extrude::ExtrudeNames { feature: "__split", top: "top", bottom: "bottom" };
    let block = crate::extrude::extrude(&fr, &crate::profile::Profile::rect(2.0 * reach, 2.0 * reach), reach, &names)?;
    let mut f = Fuse::new(a, &block, None)?;
    f.imprint = true;
    let mut r = f.run(BoolOp::Union).map_err(|e| e.op(crate::FaultOp::Imprint))?;
    r.made = a.made.clone();
    Ok(r)
}

/// A kernel failure between faces a hair apart is reported as that (`near::refusal`).
fn near_touch_or(e: KernelError, a: &Body, b: &Body) -> KernelError {
    if e.fault.kind.is_topology()
        && let Some(r) = crate::near::refusal(a, b)
    {
        // The near touch is the reason; where the boolean lost track stays on record.
        let mut r = r.op(e.fault.op);
        r.fault.consequence = Some(format!("{} at {}", e.fault.kind.name(), e.fault.stage.name()));
        return r;
    }
    e
}

/// As `boolean`, where each pair in `touching` (a blend surface and a surface it rolls on)
/// meets only along curves both bodies already have as edges (the blend's contact curves,
/// which its tool also carries on a face of that surface): faces on such a pair are not
/// intersected. The two surfaces touch tangentially there, which marching cannot follow.
pub fn boolean_touching(a: &Body, b: &Body, op: BoolOp, touching: &[(Surface, Surface)]) -> Result<Body, KernelError> {
    run_mended(op, || {
        let mut f = Fuse::new(a, b, Some(op))?;
        f.touching = touching.to_vec();
        Ok(f)
    })
    .map(|mut r| {
        r.note_made(a, b);
        r
    })
    .map_err(|e| near_touch_or(e, a, b))
}

// ---------------------------------------------------------------------------------------
// Input faces

/// One operand face: what it is called and which body's, and its geometry (reached through
/// `Deref`), which it shares with every other use of the same face.
struct FaceData {
    side: usize,
    surf_id: SurfId,
    tag: Tag,
    /// Names of faces merged into this one by earlier booleans; they stay valid.
    merged: Vec<Tag>,
    /// Coedges: (source edge index, forward, pcurve).
    coedges: Vec<(usize, bool, PCurve)>,
    /// Number of coedges in each original loop of the input face (sum == coedges.len()).
    loop_lens: Vec<usize>,
    /// Its edges that are good only to a tolerance of their own, by their place in `edges`, and
    /// that tolerance.
    loose: Vec<(usize, f64)>,
    /// The face's content fingerprint (`memo::face_key`), for the pair cache (`pair_cache`).
    key: crate::memo::FaceKey,
    geom: std::sync::Arc<FaceGeom>,
}

impl std::ops::Deref for FaceData {
    type Target = FaceGeom;
    fn deref(&self) -> &FaceGeom {
        &self.geom
    }
}

/// Heavy UV acceleration structures for a face, built lazily on first use.
struct FaceTrim {
    cache: crate::uvpoly::UvCache,
    poly: FacePoly,
}

/// A face's geometry as the boolean reads it: all of it follows from the face's content
/// (`memo::face_key`), so a face a feature left as it was is not worked out again.
struct FaceGeom {
    surf: Surface,
    sense: bool,
    loops: Vec<UvLoop>,
    trim: std::sync::OnceLock<FaceTrim>,
    /// Boundary edges (curve, t0, t1), for exact on-boundary tests.
    edges: Vec<(Curve, f64, f64)>,
    lo: Vec3,
    hi: Vec3,
    /// `quick_box` of each of `edges`, made when first needed.
    edge_boxes: std::sync::OnceLock<Vec<(Vec3, Vec3)>>,
    /// The face rebuilt with nothing cutting it.
    whole: std::sync::OnceLock<Whole>,
}

/// A face as `Fuse::split_face` rebuilds it where the other body leaves it alone: every edge
/// one piece, no section on it. That depends on the face alone, given which of its edges' ends
/// are one vertex, so each later boolean the face goes through takes it from here.
struct Whole {
    /// Per coedge, the (start, end) vertices of its edge, numbered as they come.
    ends: Vec<(u32, u32)>,
    /// Per coedge, its pcurve.
    pcs: Vec<PCurve>,
    /// The sub-faces' loops, as coedges.
    faces: Vec<Vec<Vec<usize>>>,
    /// The point that stands for the face in `Fuse::classify` and its room, where the first
    /// one tried does.
    probe: std::sync::OnceLock<Option<(Vec2, f64)>>,
}

static FACES: crate::memo::FaceMemo<std::sync::Arc<FaceGeom>> = crate::memo::FaceMemo::new(8192);

/// Fast conservative 3D box for a single face without `FacePoly`, `grid_inside`, `crests`, or
/// Exact edge bounds cached per edge index within a single `Fuse::new` call so shared edges
/// (and `quick_face_box` -> `FaceGeom::new`) never recompute `Section`/`Spline`/`Circle` bounds.
#[inline]
fn exact_edge_box(body: &Body, ei: usize, cache: &mut [Option<(Vec3, Vec3)>]) -> (Vec3, Vec3) {
    if let Some(b) = cache[ei] {
        return b;
    }
    let e = &body.edges[ei];
    let b = e.curve.bounds(e.t0, e.t1);
    cache[ei] = Some(b);
    b
}

/// Fast conservative 3D box for a face without running `FaceGeom::new`'s `face_loops` or
/// `SplineCurve::bounds`. Uses `edge_exact` cache for `Line`/`Circle`/`Section` edges so each
/// edge is bounded at most once per `Fuse::new`.
fn quick_face_box(body: &Body, f: FaceId, edge_exact: &mut [Option<(Vec3, Vec3)>]) -> Option<(Vec3, Vec3)> {
    let face = &body.faces[f.ix()];
    let surf = body.surface_of(f);
    let pad = v3(10.0 * TOL, 10.0 * TOL, 10.0 * TOL);
    match surf {
        Surface::Plane { .. } | Surface::Cylinder { .. } | Surface::Cone { .. } => {
            let (mut lo, mut hi) = (
                v3(f64::INFINITY, f64::INFINITY, f64::INFINITY),
                v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
            );
            for &l in &face.loops {
                for &c in &body.loops[l.ix()].coedges {
                    let ei = body.coedges[c.ix()].edge.ix();
                    let e = &body.edges[ei];
                    let (a, b) = match &e.curve {
                        Curve::Line { .. } => {
                            let (p0, p1) = (e.curve.eval(e.t0), e.curve.eval(e.t1));
                            (p0.min(p1), p0.max(p1))
                        }
                        Curve::Circle { .. } | Curve::Section(_) => exact_edge_box(body, ei, edge_exact),
                        Curve::Spline(sp) => {
                            if let Some(b) = edge_exact[ei] {
                                b
                            } else {
                                if sp.weights.iter().any(|&w| w <= 0.0) {
                                    return None;
                                }
                                sp.hull_box_over(e.t0, e.t1).unwrap_or_else(|| sp.hull_box())
                            }
                        }
                    };
                    lo = lo.min(a);
                    hi = hi.max(b);
                }
            }
            if !lo.x.is_finite() {
                return None;
            }
            Some((lo - pad, hi + pad))
        }
        Surface::Sphere { frame, radius } => {
            let r = v3(*radius, *radius, *radius);
            Some((frame.origin - r - pad, frame.origin + r + pad))
        }
        Surface::Torus { frame, major, minor } => {
            let r = v3(*major + *minor, *major + *minor, *major + *minor);
            Some((frame.origin - r - pad, frame.origin + r + pad))
        }
        Surface::Spline(sp) => {
            if sp.weights.iter().any(|&w| w <= 0.0) || sp.ctrl.is_empty() {
                return None;
            }
            let (mut lo, mut hi) = (sp.ctrl[0], sp.ctrl[0]);
            for &p in &sp.ctrl[1..] {
                lo = lo.min(p);
                hi = hi.max(p);
            }
            Some((lo - pad, hi + pad))
        }
    }
}

/// Fast conservative 3D box for an entire body (`None` if any face cannot be quickly boxed),
/// returning per-face boxes so `FaceData::new` reuses them without re-scanning edges.
fn body_quick_box(body: &Body, edge_exact: &mut [Option<(Vec3, Vec3)>]) -> (Option<(Vec3, Vec3)>, Vec<Option<(Vec3, Vec3)>>) {
    let (mut lo, mut hi) = (
        v3(f64::INFINITY, f64::INFINITY, f64::INFINITY),
        v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
    );
    let mut fboxes = vec![None; body.faces.len()];
    let mut ok = true;
    for i in 0..body.faces.len() {
        match quick_face_box(body, FaceId(i as u32), edge_exact) {
            Some((a, b)) => {
                fboxes[i] = Some((a, b));
                lo = lo.min(a);
                hi = hi.max(b);
            }
            None => {
                ok = false;
                break;
            }
        }
    }
    (if ok && lo.x.is_finite() { Some((lo, hi)) } else { None }, fboxes)
}

#[inline(always)]
fn boxes_disjoint_tol((alo, ahi): (Vec3, Vec3), (blo, bhi): (Vec3, Vec3), tol: f64) -> bool {
    ahi.x + tol < blo.x
        || bhi.x + tol < alo.x
        || ahi.y + tol < blo.y
        || bhi.y + tol < alo.y
        || ahi.z + tol < blo.z
        || bhi.z + tol < alo.z
}

impl FaceData {
    fn new(
        body: &Body,
        side: usize,
        f: FaceId,
        edge_offset: usize,
        other_box: Option<(Vec3, Vec3)>,
        discard_disjoint: bool,
        quick_box: Option<(Vec3, Vec3)>,
        edge_exact: &mut [Option<(Vec3, Vec3)>],
    ) -> FaceData {
        let face = &body.faces[f.ix()];
        let loop_lens: Vec<usize> = face.loops.iter().map(|l| body.loops[l.ix()].coedges.len()).collect();
        let coedges = face
            .loops
            .iter()
            .flat_map(|l| &body.loops[l.ix()].coedges)
            .map(|c| {
                let ce = &body.coedges[c.ix()];
                (edge_offset + ce.edge.ix(), ce.forward, ce.pcurve.clone())
            })
            .collect();
        let key = crate::memo::face_key(body, f);
        let geom = if let Some(g) = FACES.peek(key) {
            g
        } else if discard_disjoint
            && let Some(ob) = other_box
            && let Some((qlo, qhi)) = quick_box.or_else(|| quick_face_box(body, f, edge_exact))
            && boxes_disjoint_tol((qlo, qhi), ob, 20.0 * TOL)
        {
            std::sync::Arc::new(FaceGeom::new_lazy(body, f, qlo, qhi))
        } else {
            FACES.get_at(key, || std::sync::Arc::new(FaceGeom::new(body, f, |ei| exact_edge_box(body, ei, edge_exact))))
        };
        FaceData { side, surf_id: face.surface, tag: face.tag.clone(), merged: face.merged.clone(), coedges, loop_lens, loose: loose_edges(body, f), key, geom }
    }

    /// `FaceData::new` for every face of `body`, in their order, the faces' geometry worked
    /// out together.
    ///
    /// What one face's turn leaves for the next is kept as it is one after another: an
    /// edge's exact box, which the quick box of a later face reads where it is there, and
    /// the geometry itself, which a later face that is the same takes. So each face is
    /// first given its turn without its geometry (which faces are remembered, which are
    /// left as a box, which are to be made, and the edges' boxes those would leave); the
    /// geometry, which is most of the work and follows from the face alone, is then made
    /// for all of them at once.
    fn all(
        body: &Body,
        side: usize,
        edge_offset: usize,
        other_box: Option<(Vec3, Vec3)>,
        discard_disjoint: bool,
        quick: &[Option<(Vec3, Vec3)>],
        edge_exact: &mut [Option<(Vec3, Vec3)>],
    ) -> Vec<FaceData> {
        enum Plan {
            Known(std::sync::Arc<FaceGeom>),
            Lazy(Vec3, Vec3),
            Make,
            /// As the face before it with the same key.
            As(usize),
        }
        let n = body.faces.len();
        let cold = crate::pair_cache::is_cold();
        let mut first: HashMap<crate::memo::FaceKey, usize> = HashMap::new();
        let mut keys = Vec::with_capacity(n);
        let mut plans = Vec::with_capacity(n);
        for i in 0..n {
            let f = FaceId(i as u32);
            let key = crate::memo::face_key(body, f);
            keys.push(key);
            let plan = if let Some(g) = FACES.peek(key) {
                Plan::Known(g)
            } else if !cold && let Some(&j) = first.get(&key) {
                Plan::As(j)
            } else if discard_disjoint
                && let Some(ob) = other_box
                && let Some((qlo, qhi)) = quick.get(i).copied().flatten().or_else(|| quick_face_box(body, f, edge_exact))
                && boxes_disjoint_tol((qlo, qhi), ob, 20.0 * TOL)
            {
                Plan::Lazy(qlo, qhi)
            } else {
                for &l in &body.faces[i].loops {
                    for &c in &body.loops[l.ix()].coedges {
                        exact_edge_box(body, body.coedges[c.ix()].edge.ix(), edge_exact);
                    }
                }
                first.insert(key, i);
                Plan::Make
            };
            plans.push(plan);
        }
        let boxes: &[Option<(Vec3, Vec3)>] = edge_exact;
        let todo: Vec<usize> = (0..n).filter(|&i| matches!(plans[i], Plan::Make | Plan::Lazy(..))).collect();
        let make = |&i: &usize| {
            let f = FaceId(i as u32);
            match plans[i] {
                Plan::Lazy(lo, hi) => std::sync::Arc::new(FaceGeom::new_lazy(body, f, lo, hi)),
                _ => FACES.get_at(keys[i], || {
                    std::sync::Arc::new(FaceGeom::new(body, f, |ei| {
                        boxes[ei].unwrap_or_else(|| {
                            let e = &body.edges[ei];
                            e.curve.bounds(e.t0, e.t1)
                        })
                    }))
                }),
            }
        };
        let made: Vec<std::sync::Arc<FaceGeom>> = if todo.len() < 2 { todo.iter().map(make).collect() } else { crate::par::map(&todo, make) };
        let mut made = made.into_iter();
        let mut out: Vec<FaceData> = Vec::with_capacity(n);
        for (i, plan) in plans.into_iter().enumerate() {
            let geom = match plan {
                Plan::Known(g) => g,
                Plan::As(j) => out[j].geom.clone(),
                Plan::Lazy(..) | Plan::Make => made.next().expect("made for each"),
            };
            let face = &body.faces[i];
            let loop_lens: Vec<usize> = face.loops.iter().map(|l| body.loops[l.ix()].coedges.len()).collect();
            let coedges = face
                .loops
                .iter()
                .flat_map(|l| &body.loops[l.ix()].coedges)
                .map(|c| {
                    let ce = &body.coedges[c.ix()];
                    (edge_offset + ce.edge.ix(), ce.forward, ce.pcurve.clone())
                })
                .collect();
            out.push(FaceData { side, surf_id: face.surface, tag: face.tag.clone(), merged: face.merged.clone(), coedges, loop_lens, loose: loose_edges(body, FaceId(i as u32)), key: keys[i], geom });
        }
        out
    }
}

impl FaceGeom {
    fn new_lazy(body: &Body, f: FaceId, lo: Vec3, hi: Vec3) -> FaceGeom {
        let face = &body.faces[f.ix()];
        let surf = body.surface_of(f).clone();
        let loops = face_loops(body, f);
        let mut edges = Vec::new();
        for &l in &face.loops {
            for &c in &body.loops[l.ix()].coedges {
                let e = &body.edges[body.coedges[c.ix()].edge.ix()];
                edges.push((e.curve.clone(), e.t0, e.t1));
            }
        }
        FaceGeom {
            surf,
            sense: face.sense,
            loops,
            trim: std::sync::OnceLock::new(),
            edges,
            lo,
            hi,
            edge_boxes: std::sync::OnceLock::new(),
            whole: std::sync::OnceLock::new(),
        }
    }

    /// `edge_box`: an edge's exact box, by its number.
    fn new(body: &Body, f: FaceId, mut edge_box: impl FnMut(usize) -> (Vec3, Vec3)) -> FaceGeom {
        let face = &body.faces[f.ix()];
        let surf = body.surface_of(f).clone();
        let loops = face_loops(body, f);
        let mut edges = Vec::new();
        let (mut lo, mut hi) = (
            v3(f64::INFINITY, f64::INFINITY, f64::INFINITY),
            v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
        );
        for &l in &face.loops {
            for &c in &body.loops[l.ix()].coedges {
                let ei = body.coedges[c.ix()].edge.ix();
                let e = &body.edges[ei];
                edges.push((e.curve.clone(), e.t0, e.t1));
                let (a, b) = edge_box(ei);
                lo = lo.min(a);
                hi = hi.max(b);
            }
        }
        let trim = std::sync::OnceLock::new();
        // Doubly curved faces can bulge past their edges.
        if !surf.ruled_in_v() {
            let poly = FacePoly::new(&loops, &surf);
            let cache = crate::uvpoly::contain_cache(&loops);
            let grid = grid_inside(&poly, &loops, &cache, 12);
            for uv in &grid {
                let p = surf.eval(uv.x, uv.y);
                lo = lo.min(p);
                hi = hi.max(p);
            }
            // A grid misses the crest of a bulge between its points (a revolved spline's
            // widest ring at 90 degrees, a sphere's pole): climb from the best sample each way
            // to the crest itself, so the box holds the whole face.
            for (a, b) in crate::bulge::crests(&surf, &grid, |uv| crate::uvpoly::loops_contain_cached(&loops, &cache, uv) == Some(true)) {
                lo = lo.min(a);
                hi = hi.max(b);
            }
            let _ = trim.set(FaceTrim { cache, poly });
        }
        let pad = v3(10.0 * TOL, 10.0 * TOL, 10.0 * TOL);
        FaceGeom { surf, sense: face.sense, loops, trim, edges, lo: lo - pad, hi: hi + pad, edge_boxes: std::sync::OnceLock::new(), whole: std::sync::OnceLock::new() }
    }

    #[inline]
    fn trim(&self) -> &FaceTrim {
        self.trim.get_or_init(|| FaceTrim {
            cache: crate::uvpoly::contain_cache(&self.loops),
            poly: FacePoly::new(&self.loops, &self.surf),
        })
    }

    #[inline]
    fn poly(&self) -> &FacePoly {
        &self.trim().poly
    }

    #[inline]
    fn cache(&self) -> &crate::uvpoly::UvCache {
        &self.trim().cache
    }

    /// The face as the marching takes it.
    fn domain(&self) -> crate::march::FaceDomain<'_> {
        let poly = self.poly();
        crate::march::FaceDomain {
            surf: &self.surf,
            uv_lo: v2(poly.umin, poly.vmin),
            uv_hi: v2(poly.umax, poly.vmax),
            lo: self.lo,
            hi: self.hi,
            edges: &self.edges,
        }
    }

    fn edge_boxes(&self) -> &[(Vec3, Vec3)] {
        self.edge_boxes.get_or_init(|| self.edges.iter().map(|(c, t0, t1)| quick_box(c, *t0, *t1)).collect())
    }

    /// A box holding the whole face for certain: the box of its edges, on a surface whose
    /// faces cannot bulge past their edges (each ruling runs from edge to edge). `None` on a
    /// doubly curved surface, whose box is only sampled.
    fn sure_box(&self) -> Option<(Vec3, Vec3)> {
        self.surf.ruled_in_v().then_some((self.lo, self.hi))
    }

    fn uv(&self, p: Vec3) -> Vec2 {
        self.poly().unwrap_u(&self.surf, self.surf.project(p))
    }

    /// `uv`, placed to about 1e-12 of a spline's domain: for tests by sampling.
    fn uv_nearly(&self, p: Vec3) -> Vec2 {
        match &self.surf {
            Surface::Spline(sp) => self.poly().unwrap_u(&self.surf, sp.project_nearly(p)),
            _ => self.uv(p),
        }
    }

    fn boundary_distance(&self, p: Vec3) -> f64 {
        self.edges
            .iter()
            .map(|(c, t0, t1)| dist_to_edge(c, *t0, *t1, p))
            .fold(f64::INFINITY, f64::min)
    }

    /// On the face, boundary included. Exact to the resolution, as `trim` decides which
    /// pieces of a section lie on the face: a point within a tolerant edge's tube but
    /// outside the face is not on it (the edge's tube is read where curves meet it,
    /// `split_edges`).
    fn contains(&self, p: Vec3) -> bool {
        let uv = self.uv(p);
        if self.surf.eval(uv.x, uv.y).distance(p) > TOL {
            return false;
        }
        self.boundary_distance(p) <= TOL || crate::uvpoly::loops_contain_cached(&self.loops, self.cache(), uv) == Some(true)
    }

    fn outward_normal(&self, p: Vec3) -> Vec3 {
        let uv = self.surf.project(p);
        let n = self.surf.normal(uv.x, uv.y);
        if self.sense { n } else { -n }
    }
}

/// What two faces have in common, for the boolean to record.
enum PairCut {
    /// Coplanar (same surface): where their boundaries cross.
    SameDomain(Vec<Vec3>),
    /// Pieces (curve, t0, t1) of their intersection lying on both.
    Curves(Vec<(Curve, f64, f64)>),
}

/// Points of a uv grid over a face's box that lie inside its loops.
fn grid_inside(poly: &FacePoly, loops: &[UvLoop], cache: &crate::uvpoly::UvCache, n: usize) -> Vec<Vec2> {
    let mut out = Vec::new();
    for i in 0..n {
        for j in 0..n {
            let uv = v2(
                poly.umin + (poly.umax - poly.umin) * (i as f64 + 0.5) / n as f64,
                poly.vmin + (poly.vmax - poly.vmin) * (j as f64 + 0.5) / n as f64,
            );
            if crate::uvpoly::loops_contain_cached(loops, cache, uv) == Some(true) {
                out.push(uv);
            }
        }
    }
    out
}

/// Do two faces pass through each other (not just touch along their boundaries)? Points of
/// each face are sampled and their side of the other face recorded, where they lie over it.
/// Used only for surface pairs without a closed-form intersection, to tell a real crossing
/// (refused) from faces that merely touch (nothing to do).
///
/// Samples on both sides are not enough on their own: a face leaning over another from an
/// edge lying on it (a loft's side over the face its cap stands on) has samples of that face
/// on both sides of it, the change of side being at that edge. So the change of side is
/// looked for between samples of opposite sides: a crossing has one inside both faces. Where
/// none is found (the samples between left the other face), the faces cross only if each has
/// samples on both sides of the other; the leaning face lies on one side of the other.
///
/// `traced`: curves were found where the surfaces meet, all of them off one face or the other
/// (a strap through a slot in a plate it also dips under). Samples on both sides are then no
/// sign of a crossing: only one inside both faces is.
fn faces_cross(a: &FaceData, b: &FaceData, traced: bool) -> bool {
    // Signed distance from p's point at `uv` to q, and q's point, where p's point lies over q.
    // q's points all lie in its box (its sampled box, give or take a bulge between samples
    // on a doubly curved face): a point further than `near` from that box has none of q
    // over it, which is known without projecting.
    let reach = |q: &FaceData| if q.sure_box().is_some() { 1e-4 } else { 1e-4 + 0.25 * (q.hi - q.lo).length() };
    // Samples found far from q's surface, and how far: another sample within that distance of
    // one, less `near`, is farther than `near` too, and needs no projecting.
    let clear: std::cell::RefCell<Vec<(Vec3, f64)>> = Default::default();
    let over = |p: &FaceData, q: &FaceData, uv: Vec2, near: f64| -> Option<(f64, Vec3)> {
        let x = p.surf.eval(uv.x, uv.y);
        let out = (q.lo - x).max(x - q.hi).max(Vec3::ZERO);
        if out.length() > near + reach(q) {
            return None;
        }
        if clear.borrow().iter().rev().any(|c| c.0.distance(x) < c.1) {
            return None;
        }
        let quv = q.uv_nearly(x);
        if matches!(q.surf, Surface::Spline(_)) {
            let free = q.surf.eval(quv.x, quv.y).distance(x) - near - 1e-3;
            if free > 0.0 {
                clear.borrow_mut().push((x, free));
                return None;
            }
        }
        if crate::uvpoly::loops_contain_cached(&q.loops, q.cache(), quv) != Some(true) {
            return None;
        }
        let y = q.surf.eval(quv.x, quv.y);
        let n = q.outward_normal(y);
        let d = (x - y).dot(n);
        // Past the edge of a spline face the nearest point is on its boundary, off to the
        // side: not a point of q's surface over x.
        if d.abs() > near || ((x - y) - n * d).length() > 1e-4 {
            return None;
        }
        Some((d, y))
    };
    // Is a touch at `y` on q only q ending on p: an edge of q right beside it lies on p's surface?
    // (A round flush with a flat face is within TOL of it for some way in from its edge: 7 um
    // for a 5 mm round.)
    let ends_there = |q: &FaceData, y: Vec3, p: &FaceData| {
        q.edges.iter().any(|(e, t0, t1)| {
            let Some(t) = rep_in(e, e.project(y), *t0, *t1, param_eps(e)) else { return false };
            let x = e.eval(t);
            let uv = p.surf.project(x);
            x.distance(y) <= 0.05 && p.surf.eval(uv.x, uv.y).distance(x) <= TOL
        })
    };
    // (crossing found, samples on both sides)
    let sides = |p: &FaceData, q: &FaceData| -> (bool, bool) {
        // Only samples near q count: where p crosses q some lie within a grid step of it on
        // either side, while a face wrapped round another (a cylinder round a plane inside
        // it) has samples on both sides of the plane's surface far from it.
        let near = 3.0 * (p.hi - p.lo).length() / 24.0 + TOL;
        clear.borrow_mut().clear();
        let (mut pos, mut neg) = (Vec::new(), Vec::new());
        for uv in grid_inside(p.poly(), &p.loops, p.cache(), 24) {
            if p.poly().boundary_distance(uv) < 1e-3 {
                continue;
            }
            let Some((d, y)) = over(p, q, uv, near) else { continue };
            if d > TOL {
                pos.push(uv);
            } else if d < -TOL {
                neg.push(uv);
            } else if q.boundary_distance(y) > 1e-3 && !ends_there(q, y, p) {
                return (true, true); // touching inside both: treat as crossing
            }
        }
        if pos.is_empty() || neg.is_empty() {
            return (false, false);
        }
        // From each sample of the rarer side, bisect towards the nearest of the other.
        let (few, many, few_pos) = if pos.len() <= neg.len() { (&pos, &neg, true) } else { (&neg, &pos, false) };
        let (su, sv) = p.poly().scale;
        let dist2 = |s: Vec2, t: Vec2| ((s.x - t.x) * su).powi(2) + ((s.y - t.y) * sv).powi(2);
        for &s in few.iter().take(64) {
            let t = many.iter().copied().min_by(|&x, &y| dist2(s, x).total_cmp(&dist2(s, y))).unwrap();
            let (mut lo, mut hi) = (s, t);
            let mut last = None;
            for _ in 0..60 {
                let m = (lo + hi) * 0.5;
                let Some((d, y)) = over(p, q, m, near) else {
                    last = None;
                    break;
                };
                last = Some((d, m, y));
                if (d > 0.0) == few_pos {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            if let Some((d, m, y)) = last
                && d.abs() <= 10.0 * TOL
                && p.poly().boundary_distance(m) > 1e-3
                && q.boundary_distance(y) > 1e-3
                // (Between two samples of p may lie a hole in it: q passing through a slot in p
                // does not cross it.)
                && crate::uvpoly::loops_contain_cached(&p.loops, p.cache(), m) == Some(true)
            {
                return (true, true);
            }
        }
        (false, true)
    };
    let (c1, b1) = sides(a, b);
    if c1 {
        return true;
    }
    let (c2, b2) = sides(b, a);
    c2 || (b1 && b2 && !traced)
}

fn param_eps(c: &Curve) -> f64 {
    TOL / c.scale()
}

/// Representative of parameter `t` within [t0 - eps, t1 + eps], clamped into [t0, t1].
fn rep_in(c: &Curve, t: f64, t0: f64, t1: f64, eps: f64) -> Option<f64> {
    if !c.is_periodic() {
        return (t >= t0 - eps && t <= t1 + eps).then(|| t.clamp(t0, t1));
    }
    let mid = (t0 + t1) / 2.0;
    let mut best: Option<f64> = None;
    for k in -2..=2 {
        let tt = t + k as f64 * TAU;
        if tt >= t0 - eps
            && tt <= t1 + eps
            && best.is_none_or(|b| (tt - mid).abs() < (b - mid).abs())
        {
            best = Some(tt);
        }
    }
    best.map(|b| b.clamp(t0, t1))
}

/// A lower bound of a curve's length over [t0, t1] (chords through 9 points): the size of
/// the feature an edge is, which bounds how wide its local tolerance may count.
fn chord_length(c: &Curve, t0: f64, t1: f64) -> f64 {
    (0..8).map(|k| c.eval(t0 + (t1 - t0) * k as f64 / 8.0).distance(c.eval(t0 + (t1 - t0) * (k + 1) as f64 / 8.0))).sum()
}

/// The edges of a face that carry a tolerance of their own, by their place in its loops. (Never
/// more than a quarter of the edge, as a boolean counts it.)
fn loose_edges(body: &Body, f: FaceId) -> Vec<(usize, f64)> {
    let edges = body.faces[f.ix()].loops.iter().flat_map(|l| &body.loops[l.ix()].coedges).map(|c| &body.edges[body.coedges[c.ix()].edge.ix()]);
    edges.enumerate().filter(|(_, e)| e.tol > TOL).map(|(k, e)| (k, e.tol.min(0.25 * chord_length(&e.curve, e.t0, e.t1)))).collect()
}

/// Where `c` passes a boundary edge `(ec, e0, e1)` no farther off than `tol`, the edge's own
/// tolerance: they may meet nowhere to the kernel's (an edge a file has a hair off its faces, where
/// they run into each other smoothly and nothing says better where it is).
fn passes(c: &Curve, (ec, e0, e1): (&Curve, f64, f64), tol: f64) -> Vec<f64> {
    // (Fine enough to tell the two places where a thin cut goes over the edge and back.)
    const N: usize = 160;
    let at = |k: f64| ec.eval(e0 + (e1 - e0) * k / N as f64);
    // (Where a section runs steeply in its parameter its own nearest point is a rough one.)
    let nearest = |p: Vec3| {
        let s = c.project(p);
        let mut best = (c.eval(s).distance(p), s);
        for _ in 0..8 {
            let d = c.deriv(best.1);
            let s = best.1 + (p - c.eval(best.1)).dot(d) / d.dot(d).max(1e-300);
            let g = c.eval(s).distance(p);
            if !(g < best.0) {
                break;
            }
            best = (g, s);
        }
        best
    };
    let gap = |k: f64| nearest(at(k)).0;
    let gaps: Vec<f64> = (0..=N).map(|k| gap(k as f64)).collect();
    let mut out: Vec<f64> = Vec::new();
    for k in (0..=N).filter(|&k| gaps[k] <= gaps[k.saturating_sub(1)] && gaps[k] <= gaps[(k + 1).min(N)]) {
        let (mut lo, mut hi) = ((k as f64 - 1.0).max(0.0), (k as f64 + 1.0).min(N as f64));
        // (Not one as far off as the samples are apart.)
        if gaps[k] > tol + at(lo).distance(at(hi)) {
            continue;
        }
        for _ in 0..60 {
            let (x, y) = (lo + (hi - lo) * 0.382, lo + (hi - lo) * 0.618);
            if gap(x) < gap(y) { hi = y } else { lo = x }
        }
        let k = (lo + hi) / 2.0;
        // (Not where it only runs along the edge: a hole the same size but for that much.)
        let along = 20.0 * tol / at(0.0).distance(at(1.0)).max(1e-9);
        let least = gap(k);
        let crosses = [k - along, k + along].iter().any(|&j| gap(j.clamp(0.0, N as f64)) > least + 0.5 * tol);
        if least <= tol && crosses {
            let s = nearest(at(k)).1;
            if out.iter().all(|&o| c.eval(o).distance(c.eval(s)) > tol) {
                out.push(s);
            }
        }
    }
    out
}

/// For each vertex of `b`: a quarter of its shortest edge, the most its local tolerance may
/// count in a boolean (a vertex ball never swallows a neighbouring vertex).
fn feature_caps(b: &Body) -> Vec<f64> {
    let mut cap = vec![f64::INFINITY; b.vertices.len()];
    for e in &b.edges {
        let l = 0.25 * chord_length(&e.curve, e.t0, e.t1);
        for v in [e.start, e.end] {
            cap[v.ix()] = cap[v.ix()].min(l);
        }
    }
    cap
}

/// How far a section curve may be from the exact intersection of its surfaces: a fitted
/// (marched) curve's own tolerance, else `TOL`.
fn section_tol(c: &Curve) -> f64 {
    match c {
        Curve::Spline(sp) => sp.tol.max(TOL),
        _ => TOL,
    }
}

fn dist_to_edge(c: &Curve, t0: f64, t1: f64, p: Vec3) -> f64 {
    match rep_in(c, c.project(p), t0, t1, 0.0) {
        Some(t) => c.eval(t).distance(p),
        None => c.eval(t0).distance(p).min(c.eval(t1).distance(p)),
    }
}

// ---------------------------------------------------------------------------------------
// Shared vertices and edge pieces

/// The shared vertices. Each is a tolerant vertex (Parasolid's, ACIS's TVERTEX): a ball of
/// radius `tol` (at least `TOL`) round its point, and two points are one vertex when their
/// balls overlap that far. A point merged from outside its vertex's ball grows the ball to
/// reach it, bounded by the tolerance the point itself came with (its edge's or operand
/// vertex's), so a vertex is never wider than the entities it stands for. The decision is
/// made here once, and every later stage uses the vertex index.
struct Pool {
    pts: Vec<Vec3>,
    /// Each point's local tolerance (at least `TOL`).
    tol: Vec<f64>,
    /// The points by grid cell (`CELL` wide), so a lookup tries only the cells `TOL` round it.
    grid: HashMap<[i64; 3], Vec<usize>, std::hash::BuildHasherDefault<CellHasher>>,
    /// Points whose tolerance exceeds `TOL` (few): checked one by one.
    wide: Vec<usize>,
    /// `PLOCEUS_POOL_WATCH` (under `PLOCEUS_BOOL_DEBUG`): points added next to this one are
    /// printed with where they came from.
    watch: Option<Vec3>,
}

/// The pool's grid: many times `TOL`, so that most lookups are of one cell.
const CELL: f64 = 16.0 * TOL;

/// Spreads an index with one multiply.
#[derive(Default)]
struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.write_usize(b as usize));
    }
    fn write_usize(&mut self, x: usize) {
        self.0 = (self.0 ^ x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
}

/// Mixes a cell's three numbers with a multiply each.
#[derive(Default)]
struct CellHasher(u64);

impl std::hash::Hasher for CellHasher {
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut w = [0u8; 8];
            w[..c.len()].copy_from_slice(c);
            let m = u128::from(self.0 ^ u64::from_le_bytes(w)) * 0x9e37_79b9_7f4a_7c15_u128;
            self.0 = (m as u64) ^ (m >> 64) as u64 ^ 0xa409_3822_299f_31d1;
        }
    }
    fn write_usize(&mut self, _: usize) {}
    fn finish(&self) -> u64 {
        self.0
    }
}

impl Pool {
    fn new(debug: bool) -> Pool {
        let watch = if debug { std::env::var("PLOCEUS_POOL_WATCH").ok() } else { None };
        let watch = watch.and_then(|w| {
            let c: Vec<f64> = w.split(',').filter_map(|x| x.parse().ok()).collect();
            (c.len() == 3).then(|| v3(c[0], c[1], c[2]))
        });
        Pool { pts: Vec::new(), tol: Vec::new(), grid: HashMap::default(), wide: Vec::new(), watch }
    }
    fn cell(p: Vec3) -> [i64; 3] {
        [p.x, p.y, p.z].map(|x| (x / CELL).floor() as i64)
    }
    fn add(&mut self, p: Vec3) -> usize {
        self.add_tol(p, TOL)
    }

    /// The vertex for point `p`, which is good to `tol` (its entity's local tolerance): the
    /// first vertex added whose ball or `p`'s own reaches the other point.
    fn add_tol(&mut self, p: Vec3, tol: f64) -> usize {
        let tol = tol.max(TOL);
        let mut found: Option<usize> = None;
        // (A little over `TOL`, for round-off.)
        let g = v3(1.01 * TOL, 1.01 * TOL, 1.01 * TOL);
        let (c0, c1) = (Pool::cell(p - g), Pool::cell(p + g));
        for x in c0[0]..=c1[0] {
            for y in c0[1]..=c1[1] {
                for z in c0[2]..=c1[2] {
                    if let Some(ids) = self.grid.get(&[x, y, z]) {
                        for &i in ids {
                            if found.is_none_or(|f| i < f) && self.pts[i].distance(p) <= TOL {
                                found = Some(i);
                            }
                        }
                    }
                }
            }
        }
        // Wider balls: the pool's wide vertices, and every vertex when `p` itself is wide.
        let mut try_wide = |i: usize| {
            if found.is_none_or(|f| i < f) && self.pts[i].distance(p) <= tol.max(self.tol[i]) {
                found = Some(i);
            }
        };
        if tol > TOL {
            (0..self.pts.len()).for_each(&mut try_wide);
        } else {
            self.wide.iter().copied().for_each(&mut try_wide);
        }
        if let Some(i) = found {
            // Merged from outside the vertex's ball (within `p`'s): the ball grows to reach it.
            let d = self.pts[i].distance(p);
            if d > self.tol[i] {
                self.tol[i] = d;
                if !self.wide.contains(&i) {
                    self.wide.push(i);
                }
            }
            return i;
        }
        if self.watch.is_some_and(|w| p.distance(w) < 1e-2) {
            eprintln!("pool add {p:?}\n{}", std::backtrace::Backtrace::force_capture());
        }
        self.pts.push(p);
        self.tol.push(tol);
        if tol > TOL {
            self.wide.push(self.pts.len() - 1);
        }
        self.grid.entry(Pool::cell(p)).or_default().push(self.pts.len() - 1);
        self.pts.len() - 1
    }

    /// A copy of vertex `v` (a vertex split where solids touch at a point).
    fn copy(&mut self, v: usize) -> usize {
        self.pts.push(self.pts[v]);
        self.tol.push(self.tol[v]);
        self.pts.len() - 1
    }
}

#[derive(Clone, Debug)]
struct SrcEdge {
    curve: Curve,
    t0: f64,
    t1: f64,
    /// For a section: the box of the two faces it was trimmed to (it lies in both), for
    /// curves with no closed-form box.
    within: Option<(Vec3, Vec3)>,
    /// For an operand's own edge: which body, its id there and its tolerance (for the
    /// failure record); None for a section.
    owner: Option<(u8, EdgeId, f64)>,
    /// Local tolerance: the operand edge's (`Edge::tol`), or how far a section curve may be
    /// from the exact intersection (a fitted curve's own); at least `TOL`.
    tol: f64,
}

#[derive(Clone, Debug)]
struct Piece {
    curve: Curve,
    t0: f64,
    t1: f64,
    v0: usize,
    v1: usize,
    /// Local tolerance: the widest of the source edges that share the piece (at least `TOL`).
    tol: f64,
    /// The source edge it was cut from first (its curve is that edge's).
    from: usize,
}

impl Piece {
    fn mid(&self) -> Vec3 {
        self.curve.eval((self.t0 + self.t1) / 2.0)
    }
    fn range(&self, fwd: bool) -> (f64, f64) {
        if fwd {
            (self.t0, self.t1)
        } else {
            (self.t1, self.t0)
        }
    }
    fn ends(&self, fwd: bool) -> (usize, usize) {
        if fwd {
            (self.v0, self.v1)
        } else {
            (self.v1, self.v0)
        }
    }
}

/// One use of a piece by a face, with its pcurve on that face.
#[derive(Clone, Debug)]
struct He {
    piece: usize,
    fwd: bool,
    pc: PCurve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    In,
    Out,
    OnSame,
    OnOpposite,
}

/// A sub-face's class, with how far from its boundaries the point that decided it lay (mm;
/// 0 when it was decided by the nearest face's side, not by a ray).
#[derive(Clone, Copy, Debug)]
struct Probe {
    class: Class,
    clear: f64,
}

struct SubFace {
    gi: usize,
    sense: bool,
    loops: Vec<Vec<He>>,
    /// Names of other faces merged into this one.
    merged: Vec<Tag>,
    /// It is the operand's face itself, untouched and in one part, as its `Whole` has it.
    whole: bool,
}

// ---------------------------------------------------------------------------------------

struct Fuse {
    faces: Vec<FaceData>,
    n_a: usize,
    pool: Pool,
    src: Vec<SrcEdge>,
    /// Section source edges lying on each face (by global face index).
    sections_on: Vec<Vec<usize>>,
    /// For each source edge that is a section: the two faces (global indices) it was cut
    /// from. None for the operands' own edges.
    sec_faces: Vec<Option<(usize, usize)>>,
    /// Same-domain face pairs (global indices).
    same_domain: Vec<Vec<usize>>,
    surfaces: [Vec<Surface>; 2],
    /// Surface pairs that only touch along existing edges (see `boolean_touching`).
    touching: Vec<(Surface, Surface)>,
    /// Keep every piece of the first body and none of the second (`split_by_plane`).
    imprint: bool,
    /// Faces that end up flush stay apart, each under its own name (`boolean_apart`).
    apart: bool,
    /// Solids of the result touching only along a line or at a point are kept as separate
    /// shells (`split_contacts`), not refused.
    shells: bool,
    /// Look for pieces of sections missing between loose ends (`mend`).
    mending: bool,
    /// Marched curves are not cut where they run along part of an edge (`shared_stretch`).
    whole_stretches: bool,
    /// Was there one?
    stretches: std::sync::atomic::AtomicBool,
    /// `PLOCEUS_BOOL_DEBUG`: say what is done on stderr.
    debug: bool,
    /// Each operand's faces by where they are.
    trees: [FaceTree; 2],
}

impl Fuse {
    /// Face `gi` (of either operand) as a failure's entity.
    fn entity(&self, gi: usize, role: &str) -> crate::Entity {
        let f = &self.faces[gi];
        let local = if f.side == 0 { gi } else { gi - self.n_a };
        crate::Entity {
            role: role.to_string(),
            body: Some(f.side as u8),
            face: Some(FaceId(local as u32)),
            edge: None,
            tag: Some(f.tag.clone()),
            surface: Some(crate::fault::surface_kind(&f.surf)),
            tol: None,
        }
    }

    /// Face `gi`'s boundary and section pieces in its (u, v), for a failure snapshot.
    fn uv_detail(&self, gi: usize, pieces: &[Piece], boundary: &[He], inner: &[He], mark: Option<Vec2>) -> crate::fault::Detail {
        let f = &self.faces[gi];
        let line = |h: &He| -> Vec<Vec2> {
            let p = &pieces[h.piece];
            let (a, b) = p.range(h.fwd);
            (0..=24).map(|k| h.pc.eval(a + (b - a) * k as f64 / 24.0)).collect()
        };
        let curve = |h: &He| -> Vec<Vec3> {
            let p = &pieces[h.piece];
            (0..=24).map(|k| p.curve.eval(p.t0 + (p.t1 - p.t0) * k as f64 / 24.0)).collect()
        };
        crate::fault::Detail {
            face: Some(format!("{} ({}), body {}", f.tag, crate::fault::surface_kind(&f.surf), f.side)),
            curves: inner.iter().map(curve).collect(),
            uv: boundary.iter().chain(inner).map(line).collect(),
            uv_marks: mark.into_iter().collect(),
        }
    }

    fn new(a: &Body, b: &Body, op: Option<BoolOp>) -> Result<Fuse, KernelError> {
        let discard_a = matches!(op, Some(BoolOp::Intersect));
        let discard_b = matches!(op, Some(BoolOp::Intersect | BoolOp::Subtract) | None);
        let mut edge_exact_a: Vec<Option<(Vec3, Vec3)>> = vec![None; a.edges.len()];
        let mut edge_exact_b: Vec<Option<(Vec3, Vec3)>> = vec![None; b.edges.len()];
        let (box_b, fboxes_b) = if discard_a { body_quick_box(b, &mut edge_exact_b) } else { (None, Vec::new()) };
        let (box_a, fboxes_a) = if discard_b { body_quick_box(a, &mut edge_exact_a) } else { (None, Vec::new()) };
        let mut faces = FaceData::all(a, 0, 0, box_b, discard_a, &fboxes_a, &mut edge_exact_a);
        let n_a = faces.len();
        faces.append(&mut FaceData::all(b, 1, a.edges.len(), box_a, discard_b, &fboxes_b, &mut edge_exact_b));
        let debug = std::env::var_os("PLOCEUS_BOOL_DEBUG").is_some();
        let mut pool = Pool::new(debug);
        for body in [a, b] {
            let caps = feature_caps(body);
            for (v, cap) in body.vertices.iter().zip(caps) {
                pool.add_tol(v.point, v.tol.min(cap));
            }
        }
        // Each edge lies in the faces it bounds: in the box they share.
        let mut within: Vec<Option<(Vec3, Vec3)>> = vec![None; a.edges.len() + b.edges.len()];
        for (fi, f) in faces.iter().enumerate() {
            let (body, off) = if fi < n_a { (a, 0) } else { (b, a.edges.len()) };
            let face = &body.faces[if fi < n_a { fi } else { fi - n_a }];
            for &l in &face.loops {
                for &c in &body.loops[l.ix()].coedges {
                    let w = &mut within[off + body.coedges[c.ix()].edge.ix()];
                    *w = Some(match *w {
                        Some((lo, hi)) => (lo.max(f.lo), hi.min(f.hi)),
                        None => (f.lo, f.hi),
                    });
                }
            }
        }
        let n_ea = a.edges.len();
        let src: Vec<SrcEdge> = a
            .edges
            .iter()
            .chain(&b.edges)
            .zip(within)
            .enumerate()
            .map(|(i, (e, within))| SrcEdge {
                curve: e.curve.clone(),
                t0: e.t0,
                t1: e.t1,
                within,
                owner: Some(if i < n_ea { (0, EdgeId(i as u32), e.tol) } else { (1, EdgeId((i - n_ea) as u32), e.tol) }),
                tol: if e.tol <= TOL { TOL } else { e.tol.min(0.25 * chord_length(&e.curve, e.t0, e.t1)).max(TOL) },
            })
            .collect();
        let nf = faces.len();
        let trees = [FaceTree::new(&faces[..n_a]), FaceTree::new(&faces[n_a..])];
        Ok(Fuse {
            faces,
            n_a,
            pool,
            src,
            sections_on: vec![Vec::new(); nf],
            sec_faces: vec![None; a.edges.len() + b.edges.len()],
            same_domain: vec![Vec::new(); nf],
            surfaces: [a.surfaces.to_vec(), b.surfaces.to_vec()],
            touching: Vec::new(),
            imprint: false, apart: false,
            shells: false,
            mending: false,
            whole_stretches: false,
            stretches: std::sync::atomic::AtomicBool::new(false),
            debug,
            trees,
        })
    }

    fn run(mut self, op: BoolOp) -> Result<Body, KernelError> {
        let prof = std::env::var_os("PLOCEUS_PROF").is_some();
        let clock = std::time::Instant::now();
        // The source edges past these are sections (curves where the faces meet).
        let n_edges = self.src.len();
        self.intersect_faces()?;
        if prof { eprintln!("  intersect_faces {:?}", clock.elapsed()); }
        let other_box = [self.trees[1].root_box(), self.trees[0].root_box()];
        // Faces provably outside the other body that `op` discards (e.g. `Intersect`, or
        // `Subtract` on side 1) need neither `split_face` nor their exclusive source edges split.
        let max_wide = self.pool.wide.iter().map(|&i| self.pool.tol[i]).fold(0.0f64, f64::max);
        let discard_margin = 20.0 * TOL + max_wide;
        let mut discard_face = vec![false; self.faces.len()];
        let mut edge_needed: Option<Vec<bool>> = None;
        if !self.mending && !self.debug {
            let mut any_discard = false;
            for gi in 0..self.faces.len() {
                let f = &self.faces[gi];
                let keep_out = if self.imprint {
                    f.side == 0
                } else {
                    matches!((op, f.side), (BoolOp::Union, _) | (BoolOp::Subtract, 0))
                };
                if !keep_out
                    && self.sections_on[gi].is_empty()
                    && self.same_domain[gi].is_empty()
                    && other_box[f.side].is_some_and(|ob| boxes_disjoint_tol((f.lo, f.hi), ob, discard_margin))
                {
                    discard_face[gi] = true;
                    any_discard = true;
                }
            }
            if any_discard {
                let mut needed = vec![false; self.src.len()];
                for (gi, f) in self.faces.iter().enumerate() {
                    if !discard_face[gi] {
                        for &(e, _, _) in &f.coedges {
                            needed[e] = true;
                        }
                    }
                }
                for n in &mut needed[n_edges..] {
                    *n = true;
                }
                edge_needed = Some(needed);
            }
        }
        let (mut pieces, mut src_pieces) = self.split_edges(edge_needed.as_deref());
        if self.mending {
            let mut mended = false;
            for _ in 0..8 {
                if !self.mend(&pieces, &src_pieces[n_edges..]) {
                    break;
                }
                mended = true;
                (pieces, src_pieces) = self.split_edges(None);
            }
            if !mended {
                return Err(KernelError::new("no section is missing a piece"));
            }
        }
        if prof { eprintln!("  split_edges {:?} pieces {}", clock.elapsed(), pieces.len()); }
        if self.debug {
            self.debug_loose_ends(&pieces, &src_pieces[..n_edges], &src_pieces[n_edges..]);
        }
        // The faces to rebuild, each with whether it is known to lie outside the other body.
        let mut todo: Vec<(usize, bool)> = Vec::new();
        for gi in (0..self.faces.len()).filter(|&gi| !discard_face[gi]) {
            let f = &self.faces[gi];
            let disjoint = other_box[f.side].is_some_and(|ob| boxes_disjoint_tol((f.lo, f.hi), ob, 20.0 * TOL));
            let out = disjoint && self.untouched(gi, &pieces, &src_pieces, &[]).is_some();
            let keep_out = if self.imprint {
                f.side == 0
            } else {
                matches!((op, f.side), (BoolOp::Union, _) | (BoolOp::Subtract, 0))
            };
            if !out || keep_out {
                todo.push((gi, out));
            }
        }
        // Those the other body cuts are worked out on several threads; the rest are quick.
        let cut: Vec<usize> = todo.iter().map(|t| t.0).filter(|&gi| !(self.sections_on[gi].is_empty() && self.same_domain[gi].is_empty())).collect();
        let (mut ready, mut failed) = match crate::par::try_map(&cut, |&gi| self.split_face(gi, &pieces, &src_pieces, &[]).map_err(|e| (gi, e))) {
            Ok(r) => (r, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let mut subs = Vec::new();
        let mut known_out: Vec<bool> = Vec::new();
        for (gi, out) in todo {
            let made = match (cut.binary_search(&gi), &failed) {
                (Ok(k), None) => std::mem::take(&mut ready[k]),
                // (Told when the faces before it are found to be right.)
                (Ok(_), Some((bad, _))) if *bad != gi => continue,
                (Ok(_), Some(_)) => return Err(failed.take().expect("a face failed").1),
                _ => self.split_face(gi, &pieces, &src_pieces, &[])?,
            };
            subs.extend(made);
            known_out.resize(subs.len(), out);
        }
        if prof { eprintln!("  split_faces {:?}", clock.elapsed()); }
        let mut kept: Vec<SubFace> = Vec::new();
        // Each sub-face is classified on its own (on several threads, used in order), then
        // slivers take the class of the patch they belong to.
        let sub_idx: Vec<usize> = (0..subs.len()).collect();
        let probes = crate::par::map(&sub_idx, |&i| {
            if known_out[i] {
                Ok(Probe { class: Class::Out, clear: f64::INFINITY })
            } else {
                self.classify(&subs[i], &pieces)
            }
        });
        let mut section = vec![false; pieces.len()];
        for list in &src_pieces[n_edges..] {
            for &(pid, _) in list {
                section[pid] = true;
            }
        }
        let classes = self.settle(&subs, &pieces, &section, probes);
        for (s, class) in subs.into_iter().zip(classes) {
            if let Some(reverse) = self.keep(op, &s, class?) {
                kept.push(if reverse { reversed(s) } else { s });
            }
        }
        if kept.is_empty() {
            return Err(KernelError::new("the result is empty").at_stage(crate::FaultOp::of_bool(op), Stage::ClassifySubface, crate::FaultKind::Empty).hint(match op {
                BoolOp::Subtract => {
                    "the cut removes the whole body; make the cutting shape smaller or move it"
                }
                BoolOp::Intersect => "the shapes do not overlap",
                BoolOp::Union => "nothing to join",
            }));
        }
        let mut pieces = pieces;
        if self.debug {
            self.debug_dump(&kept, &pieces);
        }
        // The refusal a contact split apart would have had (given if the split fails).
        let mut contact: Option<KernelError> = None;
        // Before merging: merging coplanar faces would hide an edge both of them touch.
        if prof { eprintln!("  classify {:?}", clock.elapsed()); }
        if !self.imprint {
            if let Err(e) = self.refuse_zero_thickness(&kept, &pieces, op, false) {
                if !self.shells {
                    return Err(e);
                }
                // Solids touching along a line or at a point: kept apart as separate shells.
                // An edge lying in a face splits it first (OCCT's edge/face interference);
                // one that cannot (a contact ending inside the face) stays a contact of
                // shells that share no topology there.
                self.split_on_edges(&mut kept, &pieces, &src_pieces, op);
                self.split_contacts(&mut kept, &mut pieces);
                if self.refuse_zero_thickness(&kept, &pieces, op, true).is_err() {
                    return Err(e);
                }
                contact = Some(e);
            }
        }
        if prof { eprintln!("  zero_thickness {:?}", clock.elapsed()); }
        let kept = if self.imprint || self.apart { kept } else { self.merge_coplanar(kept, &pieces)? };
        let kept = merge_collinear(kept, &mut pieces, &self.faces, &self.pool);
        if prof { eprintln!("  merges {:?}", clock.elapsed()); }
        let body = self.build(&kept, &pieces);
        if prof { eprintln!("  build {:?}", clock.elapsed()); }
        if let Some(m) = crate::near::sliver_loop(&body) {
            return Err(contact.unwrap_or_else(|| KernelError::new(format!("boolean produced an invalid body: {m}")).at_stage(crate::FaultOp::of_bool(op), Stage::Sew, crate::FaultKind::InvalidBody).consequence("a sliver loop")));
        }
        // Shells split apart where they touch: valid only if they also mesh closed (a face
        // touching itself on its seam can not yet), else the contact is refused as before.
        if let Some(e) = contact
            && (!crate::check::check(&body).is_valid() || !crate::mesh::tessellate(&body, &crate::mesh::MeshParams::default()).is_watertight())
        {
            if self.debug {
                eprintln!("contact split failed: {:?}; watertight {}", crate::check::check(&body).problems, crate::mesh::tessellate(&body, &crate::mesh::MeshParams::default()).is_watertight());
            }
            return Err(e);
        }
        let report = crate::check::check(&body);
        if !report.is_valid() && self.debug {
            for (i, e) in body.edges.iter().enumerate() {
                let n = body.coedges.iter().filter(|c| c.edge.0 as usize == i).count();
                if n != 2 {
                    eprintln!("bad edge {i}: uses {n} curve {:?} mid {:?}", e.curve, e.curve.eval((e.t0 + e.t1) / 2.0));
                }
            }
        }
        if !report.is_valid() {
            // Where: the middle of the first edge without its two faces. (Where the two shapes run
            // along each other, if they do at one of them: a whole face may have gone with it, whose
            // edges run far off.)
            let open: Vec<usize> = (0..body.edges.len()).filter(|&i| body.coedges.iter().filter(|c| c.edge.ix() == i).count() != 2).collect();
            let point = |i: usize, k: f64| {
                let e = &body.edges[i];
                e.curve.eval(e.t0 + (e.t1 - e.t0) * k)
            };
            let along = |p: Vec3| {
                let at = |side: usize| -> Vec<Vec3> {
                    const G: f64 = 1e-3;
                    self.faces.iter().filter(|f| f.side == side && (p - f.lo).x.min((p - f.lo).y).min((p - f.lo).z) >= -G && (f.hi - p).x.min((f.hi - p).y).min((f.hi - p).z) >= -G).filter_map(|f| {
                        let uv = f.surf.project(p);
                        (f.surf.eval(uv.x, uv.y).distance(p) <= G).then(|| f.surf.normal(uv.x, uv.y))
                    }).collect()
                };
                let other = at(1);
                !other.is_empty() && at(0).iter().any(|n| other.iter().any(|m| n.cross(*m).length() <= 1e-3))
            };
            let place = open.iter().flat_map(|&i| [0.5, 0.0, 1.0].map(|k| point(i, k))).find(|&p| along(p)).or_else(|| open.first().map(|&i| point(i, 0.5)));
            let at = place.map(|p| format!(" near {p:?}")).unwrap_or_default();
            let mut e = KernelError::new(format!(
                "boolean produced an invalid body: {}{at}",
                report.problems.join("; ")
            ))
            .at_stage(crate::FaultOp::of_bool(op), Stage::Validate, crate::FaultKind::InvalidBody)
            .num("open edges", open.len() as f64)
            .consequence(if open.is_empty() { report.problems.first().cloned().unwrap_or_default() } else { format!("{} edge{} without two faces", open.len(), if open.len() == 1 { "" } else { "s" }) });
            if let Some(&i) = open.first() {
                e = e.edge(&body, EdgeId(i as u32), "open");
            }
            if let Some(p) = place {
                e = e.place(p);
            }
            return Err(e);
        }
        Ok(body)
    }

    /// For debugging: the places where the curves the two solids meet in stop short. Each
    /// loose end (`loose_ends`), with the nearest other vertex, the
    /// nearest edge of each solid and the nearest section it is not on.
    fn debug_loose_ends(&self, pieces: &[Piece], edges: &[Vec<(usize, bool)>], sections: &[Vec<(usize, bool)>]) {
        let mut section: Vec<usize> = sections.iter().flatten().map(|x| x.0).collect();
        section.sort_unstable();
        section.dedup();
        let n = self.src.len() - sections.len();
        for (v, l) in Self::loose_ends(pieces, sections) {
            let p = self.pool.pts[v];
            let near = (0..self.pool.pts.len()).filter(|&w| w != v).map(|w| self.pool.pts[w].distance(p)).fold(f64::INFINITY, f64::min);
            let edge = |side: u8| {
                let of = |k: usize| self.src[k].owner.as_ref().is_some_and(|o| o.0 == side);
                let on = (0..n).filter(|&k| of(k) && edges[k].iter().any(|&(q, _)| pieces[q].v0 == v || pieces[q].v1 == v)).count();
                let d = (0..n).filter(|&k| of(k)).map(|k| dist_to_edge(&self.src[k].curve, self.src[k].t0, self.src[k].t1, p)).fold(f64::INFINITY, f64::min);
                format!("{on} edges on it, nearest {d:.2e}")
            };
            let other = section.iter().filter(|q| !l.contains(q)).map(|&q| dist_to_edge(&pieces[q].curve, pieces[q].t0, pieces[q].t1, p)).fold(f64::INFINITY, f64::min);
            let of = |q: usize| {
                let k = sections.iter().position(|s| s.iter().any(|x| x.0 == q));
                k.and_then(|k| self.sec_faces[n + k]).map_or(String::new(), |(a, b)| format!("{} x {}", self.faces[a].tag, self.faces[b].tag))
            };
            eprintln!(
                "loose section end v{v} at ({:.4}, {:.4}, {:.4}): {}; nearest vertex {near:.2e}; a: {}; b: {}; nearest other section {other:.2e}",
                p.x, p.y, p.z, l.iter().map(|&q| of(q)).collect::<Vec<_>>().join(", "), edge(0), edge(1)
            );
        }
    }

    /// Whether sub-face `s`, classified `class`, is kept by `op` (and whether reversed).
    fn keep(&self, op: BoolOp, s: &SubFace, class: Class) -> Option<bool> {
        let side = self.faces[s.gi].side;
        match (op, side, class) {
            _ if self.imprint => (side == 0).then_some(false),
            (BoolOp::Union, _, Class::Out) => Some(false),
            (BoolOp::Union, 0, Class::OnSame) => Some(false),
            (BoolOp::Subtract, 0, Class::Out | Class::OnOpposite) => Some(false),
            (BoolOp::Subtract, 1, Class::In) => Some(true),
            (BoolOp::Intersect, _, Class::In) => Some(false),
            (BoolOp::Intersect, 0, Class::OnSame) => Some(false),
            _ => None,
        }
    }

    /// Kept faces with an edge of the other solid lying inside them, where the solids touch
    /// along that edge without crossing (a cylinder tangent to a face along its seam, a block
    /// resting on an edge): each such face is rebuilt with the edge as a section of it
    /// (OCCT's edge/face interference), so the solids then share the edge and
    /// `split_contacts` can keep them apart along it.
    /// True when no edge is left lying in a face.
    fn split_on_edges(&self, kept: &mut Vec<SubFace>, pieces: &[Piece], src_pieces: &[Vec<(usize, bool)>], op: BoolOp) -> bool {
        for _ in 0..4 {
            let found = self.edges_on_faces(kept, pieces);
            if found.is_empty() {
                return true;
            }
            let mut by_face: HashMap<usize, Vec<usize>> = HashMap::new();
            for (p, gi) in found {
                let e = by_face.entry(gi).or_default();
                if !e.contains(&p) {
                    e.push(p);
                }
            }
            let mut gis: Vec<usize> = by_face.keys().copied().collect();
            gis.sort_unstable();
            for gi in gis {
                // The face's sub-faces are rebuilt from scratch with the extra sections.
                let mut extra = by_face[&gi].clone();
                extra.sort_unstable();
                let Ok(subs) = self.split_face(gi, pieces, src_pieces, &extra) else { return false };
                let mut new = Vec::new();
                for s in subs {
                    let Ok(Probe { class, .. }) = self.classify(&s, pieces) else { return false };
                    if let Some(reverse) = self.keep(op, &s, class) {
                        new.push(if reverse { reversed(s) } else { s });
                    }
                }
                kept.retain(|s| s.gi != gi);
                kept.extend(new);
            }
        }
        false
    }

    // ---- step 1: face/face intersections ----

    fn intersect_faces(&mut self) -> Result<(), KernelError> {
        let t0 = std::time::Instant::now();
        let m0 = intersect::MEETS.load(std::sync::atomic::Ordering::Relaxed);
        let r = self.intersect_faces_inner();
        if std::env::var_os("PLOCEUS_PROF").is_some() {
            let ns: Vec<f64> = intersect::PROF_NS.iter().map(|a| a.swap(0, std::sync::atomic::Ordering::Relaxed) as f64 * 1e-6).collect();
            eprintln!("intersect_faces {:?} faces {}x{} meets {} (ms: curve meets {:.1}, spline meets {:.1}, march {:.1}, ssi {:.1})", t0.elapsed(), self.n_a, self.faces.len() - self.n_a, intersect::MEETS.load(std::sync::atomic::Ordering::Relaxed) - m0, ns[0], ns[1], ns[2], ns[3]);
        }
        r
    }

    fn intersect_faces_inner(&mut self) -> Result<(), KernelError> {
        // Face pairs whose boxes meet, worked out independently (on several threads), then
        // recorded in pair order: the result does not depend on the threads.
        let mut pairs = Vec::new();
        let mut near: Vec<u32> = Vec::new();
        for ia in 0..self.n_a {
            let fa = &self.faces[ia];
            self.trees[1].find(|lo, hi| fa.lo.x <= hi.x && lo.x <= fa.hi.x && fa.lo.y <= hi.y && lo.y <= fa.hi.y && fa.lo.z <= hi.z && lo.z <= fa.hi.z, &mut near);
            near.sort_unstable();
            for ib in near.iter().map(|&k| self.n_a + k as usize) {
                let fb = &self.faces[ib];
                if self.touching.iter().any(|(x, y)| {
                    (x.same_domain(&fa.surf, TOL) && y.same_domain(&fb.surf, TOL)) || (x.same_domain(&fb.surf, TOL) && y.same_domain(&fa.surf, TOL))
                }) && !one_over_the_other(fa, fb)
                {
                    // (Past a smooth joint with a stretch of the same surface they lie on each
                    // other instead.)
                    continue;
                }
                pairs.push((ia, ib));
            }
        }
        let found = crate::par::map(&pairs, |&(ia, ib)| self.intersect_pair(&self.faces[ia], &self.faces[ib]));
        if self.whole_stretches && !*self.stretches.get_mut() {
            return Err(KernelError::new("no curve runs along part of an edge").stage(Stage::Intersect));
        }
        let n_pairs = pairs.len();
        for (&(ia, ib), found) in pairs.iter().zip(found) {
            let found = found.map_err(|e| e.stage(Stage::Intersect).entity(self.entity(ia, "a")).entity(self.entity(ib, "b")).num("pairs", n_pairs as f64));
            match found? {
                PairCut::SameDomain(pts) => {
                    for p in pts {
                        self.pool.add(p);
                    }
                    self.same_domain[ia].push(ib);
                    self.same_domain[ib].push(ia);
                }
                PairCut::Curves(cs) => {
                    let (fa, fb) = (&self.faces[ia], &self.faces[ib]);
                    let within = Some((fa.lo.max(fb.lo), fa.hi.min(fb.hi)));
                    for (c, t0, t1) in cs {
                        self.add_section(ia, ib, within, c, t0, t1);
                    }
                }
            }
        }
        Ok(())
    }

    fn add_section(&mut self, ia: usize, ib: usize, within: Option<(Vec3, Vec3)>, c: Curve, t0: f64, t1: f64) {
        let tol = section_tol(&c);
        for p in [c.eval(t0), c.eval(t1)] {
            // (Ending on an edge that is good to so much, it is as good as that.)
            let edge = [ia, ib].iter().flat_map(|&g| {
                let f = &self.faces[g];
                f.loose.iter().filter(move |l| {
                    let (e, a, b) = &f.edges[l.0];
                    dist_to_edge(e, *a, *b, p) <= l.1
                })
            }).map(|l| l.1).fold(tol, f64::max);
            self.pool.add_tol(p, edge);
        }
        self.src.push(SrcEdge { curve: c, t0, t1, within, owner: None, tol });
        self.sec_faces.push(Some((ia, ib)));
        let k = self.src.len() - 1;
        self.sections_on[ia].push(k);
        self.sections_on[ib].push(k);
    }

    /// The vertices where an odd number of section pieces end, with the pieces there. The
    /// curves in which two solids' surfaces meet close up in loops, so such an end is loose:
    /// the piece that carries on from it was not found.
    fn loose_ends(pieces: &[Piece], sections: &[Vec<(usize, bool)>]) -> Vec<(usize, Vec<usize>)> {
        let mut section: Vec<usize> = sections.iter().flatten().map(|x| x.0).collect();
        section.sort_unstable();
        section.dedup();
        let mut ends: HashMap<usize, Vec<usize>> = HashMap::new();
        for &p in &section {
            ends.entry(pieces[p].v0).or_default().push(p);
            ends.entry(pieces[p].v1).or_default().push(p);
        }
        let mut loose: Vec<(usize, Vec<usize>)> = ends.into_iter().filter(|(_, l)| l.len() % 2 == 1).collect();
        loose.sort_unstable();
        loose
    }

    /// Looks for the pieces of section missing at loose ends, and adds them; whether it found
    /// any. The search for where two faces meet starts from places it samples, and can miss a
    /// short stretch (where a corner of one solid just pokes through a face of the other) or
    /// take it for part of a curve beside it. A loose end is a point of what is missing, so
    /// the curve is followed from there, in every pair of faces that meet at it.
    fn mend(&mut self, pieces: &[Piece], sections: &[Vec<(usize, bool)>]) -> bool {
        const AT: f64 = 1e-5;
        let mut found: Vec<(usize, usize, Curve, f64, f64)> = Vec::new();
        let loose: Vec<usize> = Self::loose_ends(pieces, sections).into_iter().map(|x| x.0).collect();
        let points: Vec<Vec3> = loose.iter().map(|&v| self.pool.pts[v]).collect();
        let debug = self.debug;
        for &p in &points {
            if crate::budget::spent() {
                break;
            }
            let at = |f: &FaceData| {
                if (f.lo - p).max(p - f.hi).max(Vec3::ZERO).length() > AT {
                    return false;
                }
                let uv = f.uv(p);
                f.surf.eval(uv.x, uv.y).distance(p) <= AT && (crate::uvpoly::loops_contain_cached(&f.loops, f.cache(), uv) != Some(false) || f.boundary_distance(p) <= AT)
            };
            let here: Vec<usize> = (0..self.faces.len()).filter(|&g| at(&self.faces[g])).collect();
            // Where faces of both lie in one surface, their edges carry on what sections begin.
            if here.iter().any(|&g| self.same_domain[g].iter().any(|h| here.contains(h))) {
                continue;
            }
            for &ia in here.iter().filter(|&&g| g < self.n_a) {
                for &ib in here.iter().filter(|&&g| g >= self.n_a) {
                    let (fa, fb) = (&self.faces[ia], &self.faces[ib]);
                    let cs = crate::march::follow_all(&fa.domain(), &fb.domain(), p);
                    if debug {
                        eprintln!("mend at {p:?}: {} x {}: {:?}", fa.tag, fb.tag, cs.iter().map(|c| trim(c, fa, fb).into_iter().map(|(a, b)| (c.eval(a), c.eval(b))).collect::<Vec<_>>()).collect::<Vec<_>>());
                    }
                    for c in cs {
                    // (A section may end where nothing does: at a turn of the form it has. The
                    // curve followed runs on through there.)
                    for (t0, t1) in split_at(&c, trim(&c, fa, fb), &points) {
                        if c.eval(t0).distance(p).min(c.eval(t1).distance(p)) > AT {
                            continue;
                        }
                        // Not a stretch that is there already, as a section or as an edge of both.
                        let m = c.eval(0.5 * (t0 + t1));
                        let near = |(c, a, b): (&Curve, f64, f64)| dist_to_edge(c, a, b, m) <= 2.0 * TOL;
                        let known = self.sections_on[ia].iter().filter(|k| self.sections_on[ib].contains(k)).any(|&k| near((&self.src[k].curve, self.src[k].t0, self.src[k].t1)));
                        let edge = |f: &FaceData| f.edges.iter().any(|(c, a, b)| near((c, *a, *b)));
                        let new = found.iter().all(|x| (x.0, x.1) != (ia, ib) || !near((&x.2, x.3, x.4)));
                        if !known && new && !(edge(fa) && edge(fb)) {
                            found.push((ia, ib, c.clone(), t0, t1));
                        }
                    }
                    }
                }
            }
        }
        for (ia, ib, c, t0, t1) in &found {
            if self.debug {
                eprintln!("mended {} x {}: {:?} -> {:?}, {:.3e} long", self.faces[*ia].tag, self.faces[*ib].tag, c.eval(*t0), c.eval(*t1), c.length(*t0, *t1));
            }
            let (fa, fb) = (&self.faces[*ia], &self.faces[*ib]);
            let within = Some((fa.lo.max(fb.lo), fa.hi.min(fb.hi)));
            self.add_section(*ia, *ib, within, c.clone(), *t0, *t1);
        }
        if !found.is_empty() {
            return true;
        }
        // Nothing to follow, and two loose ends next to each other: one point, found twice.
        // Where surfaces cross at a small angle a place on their curve is known far less well
        // than the kernel's tolerance along it. One vertex stands for both, as wide as they
        // are apart.
        const SAME: f64 = 5e-5;
        let mut joined = false;
        for (i, &v) in loose.iter().enumerate() {
            let near = loose[i + 1..].iter().copied().map(|w| (self.pool.pts[v].distance(self.pool.pts[w]), w)).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((d, _)) = near
                && d <= SAME
                && self.pool.tol[v] < d
            {
                self.pool.tol[v] = d * 1.01;
                if !self.pool.wide.contains(&v) {
                    self.pool.wide.push(v);
                }
                joined = true;
            }
        }
        // Or a loose end a stub of an edge away from another vertex: where a section meets an
        // edge at a tangent, that place too is known far less well along them than across, and
        // the edge may have a vertex there already from an earlier cut in the same place.
        for x in pieces.iter().filter(|x| x.v0 != x.v1 && self.pool.pts[x.v0].distance(self.pool.pts[x.v1]) <= SAME) {
            if !loose.contains(&x.v0) && !loose.contains(&x.v1) {
                continue;
            }
            let (v, d) = (x.v0.min(x.v1), self.pool.pts[x.v0].distance(self.pool.pts[x.v1]));
            if self.pool.tol[v] < d {
                self.pool.tol[v] = d * 1.01;
                if !self.pool.wide.contains(&v) {
                    self.pool.wide.push(v);
                }
                joined = true;
            }
        }
        joined
    }

    /// Where two faces meet: shared boundary points of coplanar faces, or the pieces of
    /// their intersection curves lying on both.
    fn intersect_pair(&self, fa: &FaceData, fb: &FaceData) -> Result<PairCut, KernelError> {
        crate::budget::guard("intersecting face pairs in a boolean")?;
        // Surfaces that meet in a curve with no simple form take long to intersect, and most
        // such faces keep clear of each other.
        if costly(&fa.surf, &fb.surf) && crate::apart::apart_within(&fa.domain(), &fb.domain(), 64) {
            return Ok(PairCut::Curves(Vec::new()));
        }
        let ts = std::time::Instant::now();
        let ssi = intersect::surfaces(&fa.surf, &fb.surf);
        let ssi = match ssi {
            Ssi::Unsupported(_) if one_over_the_other(fa, fb) => Ssi::SameDomain,
            Ssi::Curves(_) if one_plane(fa, fb) => Ssi::SameDomain,
            s => s,
        };
        intersect::prof_add(3, ts);
        let mut out = Vec::new();
        match ssi {
            Ssi::None => {}
            Ssi::SameDomain => {
                // Boundaries of coplanar faces cross each other: shared vertices there.
                let mut pts = Vec::new();
                for ((c1, a0, a1), ea) in fa.edges.iter().zip(fa.edge_boxes()) {
                    for ((c2, b0, b1), eb) in fb.edges.iter().zip(fb.edge_boxes()) {
                        if !boxes_meet(ea, eb) {
                            continue;
                        }
                        let (a0, a1, b0, b1) = (*a0, *a1, *b0, *b1);
                        for (s, t) in intersect::curves(c1, c2) {
                            if rep_in(c1, s, a0, a1, param_eps(c1)).is_some()
                                && rep_in(c2, t, b0, b1, param_eps(c2)).is_some()
                            {
                                pts.push(parting(c1, (s, a0, a1), c2, (t, b0, b1)).unwrap_or_else(|| c1.eval(s)));
                            }
                        }
                    }
                }
                return Ok(PairCut::SameDomain(pts));
            }
            // A straight stretch of a bent tube, met by a tube of the same size.
            Ssi::Unsupported(_) if let Some(tubes) = straight_tubes(fa, fb) => {
                for (tube, other) in tubes {
                    let Ssi::Curves(cs) = intersect::surfaces(&tube, &other) else { continue };
                    let cross = intersect::self_crossings(&tube, &other);
                    for c in cs {
                        out.extend(split_at(&c, trim(&c, fa, fb), &cross).into_iter().map(|(t0, t1)| (c.clone(), t0, t1)));
                    }
                }
            }
            // Bodies known to touch along a rim: the flat face the rim bounds is cut along its
            // own edge there. A march follows that only to its tolerance, in and out of the face.
            Ssi::Unsupported(_) if !self.touching.is_empty() && let Some(rims) = rims_on(fa, fb) => {
                let cs = crate::march::intersect_faces(&fa.domain(), &fb.domain()).map_err(|m| KernelError::new(m).kind(crate::FaultKind::CannotIntersect))?;
                let beside = |p: Vec3| rims.iter().any(|e| e.eval(e.project(p)).distance(p) <= 1e-4);
                for c in cs {
                    out.extend(trim(&c, fa, fb).into_iter().filter(|(t0, t1)| ![0.2, 0.5, 0.8].iter().all(|k| beside(c.eval(t0 + (t1 - t0) * k)))).map(|(t0, t1)| (c.clone(), t0, t1)));
                }
                for e in &rims {
                    out.extend(trim(e, fa, fb).into_iter().map(|(t0, t1)| (e.clone(), t0, t1)));
                }
            }
            // Marched before for faces with exactly this content (an earlier boolean of this
            // build, or of the build before an edit): the same curves, without marching.
            Ssi::Unsupported(_) if !self.whole_stretches && let Some(cs) = crate::pair_cache::get(fa.key, fb.key) => return Ok(PairCut::Curves(cs)),
            // Faces that keep clear of each other: nothing to march for.
            Ssi::Unsupported(_) if crate::apart::apart(&fa.domain(), &fb.domain()) => crate::pair_cache::put(fa.key, fb.key, &out),
            Ssi::Unsupported(why) => {
                // No closed form: march along the intersection inside the faces.
                let tm = std::time::Instant::now();
                let cs = crate::march::intersect_faces(&fa.domain(), &fb.domain());
                if std::env::var_os("PLOCEUS_PROF").is_some() && tm.elapsed().as_secs_f64() > 0.05 {
                    eprintln!("    march {} x {}: {:?}, {} curves", fa.tag, fb.tag, tm.elapsed(), cs.as_ref().map_or(0, |c| c.len()));
                }
                intersect::prof_add(2, tm);
                let cs = cs.map_err(|m| {
                    KernelError::new(format!("cannot intersect {} with {}: {why} ({m})", fa.tag, fb.tag)).kind(crate::FaultKind::CannotIntersect)
                        .hint("this case is not built yet: a free-form side (of a `sweep`, `loft` or `spline`) runs just along or against a face of the other shape. Move one of them 0.2 mm or more, so that they cross plainly or stay clear; or draw this shape another way (a flat outline pulled out, a `stroke` or `polygon`, then rounded with `fillet`). Reordering does not help; if neither does, leave it out and tell the user")
                })?;
                let mut found = false;
                let traced = !cs.is_empty();
                // Faces meeting along an edge both already have (a loft stacked on a
                // loft): the march retraces it; that edge is there already.
                let on_edge = |f: &FaceData, p: Vec3| {
                    f.edges.iter().any(|(e, e0, e1)| {
                        rep_in(e, e.project(p), *e0, *e1, param_eps(e)).is_some_and(|t| e.eval(t).distance(p) <= 10.0 * TOL)
                    })
                };
                for c in cs {
                    let (kept, shared) = trim_with(&c, fa, fb, self.whole_stretches);
                    if shared {
                        self.stretches.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    found |= !kept.is_empty();
                    // Pieces along an edge already there, or straight (a plane through a
                    // loft's ruling), become that edge's curve or an exact line.
                    for (c, t0, t1) in crate::straighten::snap_marched(&c, kept, &fa.surf, &fb.surf, &[&fa.edges, &fb.edges]) {
                        if [0.25, 0.5, 0.75].iter().all(|k| {
                            let p = c.eval(t0 + (t1 - t0) * k);
                            on_edge(fa, p) && on_edge(fb, p)
                        }) {
                            continue;
                        }
                        if self.debug {
                            eprintln!("march {} x {}: t {t0}..{t1} -> {:?} {:?}", fa.tag, fb.tag, c.eval(t0), c.eval(t1));
                        }
                        out.push((c.clone(), t0, t1));
                    }
                }
                // An analytic face touching a ruled loft along a whole ruling: the march
                // follows crossings, not touches, so the line is found directly.
                for (an, sf) in [(fa, fb), (fb, fa)] {
                    let Surface::Spline(sp) = &sf.surf else { continue };
                    for (p0, p1) in crate::ruling::tangent_rulings(&an.surf, sp, sf.poly().umin, sf.poly().umax) {
                        let (line, _, _) = crate::ruling::line_on(p0, p1, &[&fa.edges, &fb.edges]);
                        for (t0, t1) in trim(&line, fa, fb) {
                            let mid = line.eval(0.5 * (t0 + t1));
                            // Already there: an edge of both faces, or a marched piece.
                            if on_edge(fa, mid) && on_edge(fb, mid) {
                                continue;
                            }
                            if out.iter().any(|(c, s0, s1): &(Curve, f64, f64)| {
                                let s = c.project(mid);
                                s >= s0.min(*s1) - 1e-9 && s <= s0.max(*s1) + 1e-9 && c.eval(s).distance(mid) <= TOL
                            }) {
                                continue;
                            }
                            if self.debug {
                                eprintln!("ruling {} x {}: t {t0}..{t1} -> {:?} {:?}", fa.tag, fb.tag, line.eval(t0), line.eval(t1));
                            }
                            found = true;
                            out.push((line.clone(), t0, t1));
                        }
                    }
                }
                if !found && faces_cross(fa, fb, traced) {
                    return Err(KernelError::new(format!("cannot intersect {} with {}: {why} (no intersection curve found where they cross)", fa.tag, fb.tag)).kind(crate::FaultKind::CannotIntersect)
                        .hint("this case is not built yet: a free-form side (of a `sweep`, `loft` or `spline`) runs just along or against a face of the other shape. Move one of them 0.2 mm or more, so that they cross plainly or stay clear; or draw this shape another way (a flat outline pulled out, a `stroke` or `polygon`, then rounded with `fillet`). Reordering does not help; if neither does, leave it out and tell the user"));
                }
                // Not a march the budget cut short: that one may have stopped part way along.
                if !crate::budget::spent() && !self.whole_stretches {
                    crate::pair_cache::put(fa.key, fb.key, &out);
                }
                return Ok(PairCut::Curves(out));
            }
            Ssi::Curves(cs) => {
                let cross = intersect::self_crossings(&fa.surf, &fb.surf);
                for c in cs {
                    for (t0, t1) in split_at(&c, trim(&c, fa, fb), &cross) {
                        if self.debug {
                            eprintln!("ssi {} x {}: {:?} t {t0}..{t1} -> {:?} {:?}", fa.tag, fb.tag, c, c.eval(t0), c.eval(t1));
                        }
                        out.push((c.clone(), t0, t1));
                    }
                }
            }
        }
        Ok(PairCut::Curves(out))
    }

    // ---- step 2: split edges at shared vertices ----

    /// Whether `q`, a hair from `piece` between the same two vertices, can take its place: it lies
    /// on every face `piece` bounds. (Where a patch of a surface ends beside the joint between two
    /// pieces of a round on it: both lie on the one surface, and a sliver 5e-5 mm wide between
    /// them is nothing but doubt.)
    fn stands_for(&self, q: &Piece, piece: &Piece) -> bool {
        const HAIR: f64 = 1e-4;
        if self.touching.is_empty() {
            return false;
        }
        let along = |p: &Piece, k: usize| p.curve.eval(p.t0 + (p.t1 - p.t0) * k as f64 / 8.0);
        if !(1..8).all(|k| dist_to_edge(&q.curve, q.t0, q.t1, along(piece, k)) <= HAIR) {
            return false;
        }
        let of_section = self.sec_faces.get(piece.from).copied().flatten().into_iter().flat_map(|(a, b)| [a, b]);
        let of_edge = (0..self.faces.len()).filter(|&f| self.faces[f].coedges.iter().any(|c| c.0 == piece.from));
        let mut faces = of_section.chain(of_edge).peekable();
        faces.peek().is_some()
            && faces.all(|f| {
                let s = &self.faces[f].surf;
                (1..8).all(|k| {
                    let p = along(q, k);
                    let uv = s.project(p);
                    s.eval(uv.x, uv.y).distance(p) <= 0.5 * TOL
                })
            })
    }

    fn split_edges(&mut self, needed: Option<&[bool]>) -> (Vec<Piece>, Vec<Vec<(usize, bool)>>) {
        let mut pieces: Vec<Piece> = Vec::new();
        let mut by_ends: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        let mut src_pieces = Vec::with_capacity(self.src.len());
        // The points so far by x, so each edge looks only at those in its box (and at any
        // added since, few).
        let mut base = self.pool.pts.len();
        let mut by_x: Vec<(f64, usize)> = self.pool.pts.iter().enumerate().map(|(i, p)| (p.x, i)).collect();
        by_x.sort_by(|a, b| a.0.total_cmp(&b.0));
        let max_wide_tol = self.pool.wide.iter().map(|&i| self.pool.tol[i]).fold(TOL, f64::max);
        let src = std::mem::take(&mut self.src);
        for (from, s) in src.iter().enumerate() {
            if needed.is_some_and(|n| !n[from]) {
                src_pieces.push(Vec::new());
                continue;
            }
            if self.pool.pts.len() > base + 256 {
                base = self.pool.pts.len();
                by_x = self.pool.pts.iter().enumerate().map(|(i, p)| (p.x, i)).collect();
                by_x.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
            let eps = param_eps(&s.curve);
            let mut ts = vec![s.t0, s.t1];
            let (lo, hi) = src_box(s);
            // A vertex lies on the edge where their tolerances overlap (the edge's tube and the
            // vertex's ball): wider than `src_box`'s pad, the box grows to match.
            let reach = s.tol.max(max_wide_tol);
            let g = v3(reach, reach, reach);
            let (lo, hi) = if reach > TOL { (lo - g, hi + g) } else { (lo, hi) };
            let first = by_x.partition_point(|&(x, _)| x < lo.x);
            let near: Vec<usize> = by_x[first..].iter().take_while(|&&(x, _)| x <= hi.x).map(|&(_, i)| i).chain(base..self.pool.pts.len()).collect();
            for i in near {
                let p = self.pool.pts[i];
                if p.x < lo.x || p.y < lo.y || p.z < lo.z || p.x > hi.x || p.y > hi.y || p.z > hi.z {
                    continue;
                }
                let on = s.tol.max(self.pool.tol[i]);
                if let Some(t) = rep_in(&s.curve, s.curve.project(p), s.t0, s.t1, if on > TOL { on / s.curve.scale() } else { eps })
                    && s.curve.eval(t).distance(p) <= on
                {
                    ts.push(t);
                }
            }
            ts.sort_by(f64::total_cmp);
            // (One place twice; but where a plane cuts a cylinder all but along its axis, the curve
            // runs its whole length within that much of angle.)
            let apart = |a: f64, b: f64| matches!(s.curve, Curve::Section(_)) && a != b && s.curve.eval(a).distance(s.curve.eval(b)) > TOL;
            ts.dedup_by(|a, b| (*a - *b).abs() <= eps * 0.01 && !apart(*a, *b));
            let mut list = Vec::new();
            for w in ts.windows(2) {
                let (t0, t1) = (w[0], w[1]);
                let (p0, p1) = (s.curve.eval(t0), s.curve.eval(t1));
                let v0 = self.pool.add_tol(p0, s.tol);
                let v1 = self.pool.add_tol(p1, s.tol);
                // Arc length >= chord length: skip expensive quadrature when endpoints already
                // differ and sit farther apart than TOL.
                let too_short = if v0 != v1 && p0.distance(p1) > TOL {
                    false
                } else {
                    let len = s.curve.length(t0, t1);
                    // (Back at the vertex it left without going further than a few of its balls: where
                    // two faces touch at a point a march wanders about there, going nowhere.)
                    let ball = self.pool.tol[v0];
                    len <= TOL || (v0 == v1 && (len <= 2.0 * ball || (1..16).all(|k| s.curve.eval(t0 + (t1 - t0) * k as f64 / 16.0).distance(self.pool.pts[v0]) <= 4.0 * ball)))
                };
                if too_short {
                    continue;
                }
                let piece = Piece {
                    curve: s.curve.clone(),
                    t0,
                    t1,
                    v0,
                    v1,
                    tol: s.tol,
                    from,
                };
                let key = (v0.min(v1), v0.max(v1));
                let found = by_ends.get(&key).and_then(|cands| {
                    cands
                        .iter()
                        .copied()
                        .find(|&q| same_piece(&piece, &pieces[q]) || self.stands_for(&pieces[q], &piece))
                });
                let id = match found {
                    Some(q) => {
                        // One edge now stands for both curves: its tube covers how far apart
                        // they run (measured, at most twice the tolerance they were merged
                        // within; further apart they are not one edge, and the pcurve check
                        // still refuses them).
                        let tol = pieces[q].tol.max(s.tol);
                        let gap = (1..8)
                            .map(|k| {
                                let p = piece.curve.eval(piece.t0 + (piece.t1 - piece.t0) * k as f64 / 8.0);
                                // (With room for rounding: exactly the tolerance apart is within it.)
                                dist_to_edge(&pieces[q].curve, pieces[q].t0, pieces[q].t1, p) + 1e-14 * (1.0 + p.length())
                            })
                            .fold(0.0, f64::max);
                        pieces[q].tol = if gap > tol && gap <= 2.0 * tol { gap } else { tol };
                        q
                    }
                    None => {
                        pieces.push(piece);
                        by_ends.entry(key).or_default().push(pieces.len() - 1);
                        pieces.len() - 1
                    }
                };
                let q = &pieces[id];
                let tm = (t0 + t1) / 2.0;
                let tq = rep_in(&q.curve, q.curve.project(s.curve.eval(tm)), q.t0, q.t1, 1.0)
                    .unwrap_or((q.t0 + q.t1) / 2.0);
                let same_dir = q.curve.deriv(tq).dot(s.curve.deriv(tm)) > 0.0;
                list.push((id, same_dir));
            }
            src_pieces.push(list);
        }
        self.src = src;
        (pieces, src_pieces)
    }

    // ---- step 3: rebuild faces from pieces ----

    /// Whether a piece of the section of faces `ia` and `ib` lies on both. The section was
    /// trimmed to both faces before it was split (`trim`), but it is split afterwards at
    /// every shared vertex lying on it, some found by other face pairs (where a third face
    /// crosses): a crossing of a face's boundary the trim missed is such a vertex, and the
    /// piece beyond it lies off that face. One decision per piece, made the same way for
    /// both faces, so the two faces agree on it.
    fn section_piece_on(&self, ia: usize, ib: usize, p: &Piece) -> bool {
        let m = p.mid();
        [ia, ib].iter().all(|&gi| {
            let f = &self.faces[gi];
            let uv = f.uv(m);
            crate::uvpoly::loops_contain_cached(&f.loops, f.cache(), uv) != Some(false) || f.boundary_distance(m) <= 10.0 * TOL
        })
    }

    fn split_face(
        &self,
        gi: usize,
        pieces: &[Piece],
        src_pieces: &[Vec<(usize, bool)>],
        extra: &[usize],
    ) -> Result<Vec<SubFace>, KernelError> {
        crate::budget::guard("rebuilding faces in a boolean")?;
        let f = &self.faces[gi];
        let whole = self.untouched(gi, pieces, src_pieces, extra);
        if let Some((pids, ends)) = &whole {
            if let Some(w) = f.whole.get().filter(|w| w.ends == *ends) {
                let he = |&k: &usize| He { piece: pids[k], fwd: f.coedges[k].1, pc: w.pcs[k].clone() };
                return Ok(w
                    .faces
                    .iter()
                    .map(|loops| SubFace { gi, sense: f.sense, loops: loops.iter().map(|l| l.iter().map(he).collect()).collect(), merged: f.merged.clone(), whole: w.faces.len() == 1 })
                    .collect());
            }
            // Fast path for simple untouched faces: if every original loop is a closed cycle of
            // distinct vertices (in-degree 1, out-degree 1, no seams or merged vertices), the
            // topology and pcurves are unchanged and we can skip pcurve_of + 2D UV trace.
            if !f.loop_lens.is_empty() && f.loop_lens.iter().all(|&len| len >= 1) {
                let mut seen_starts: std::collections::HashSet<usize, std::hash::BuildHasherDefault<IdHasher>> = std::collections::HashSet::with_capacity_and_hasher(f.coedges.len(), Default::default());
                let mut simple = true;
                let mut off = 0usize;
                for &len in &f.loop_lens {
                    for j in 0..len {
                        let k = off + j;
                        let k_next = off + (j + 1) % len;
                        let (v0, v1) = pieces[pids[k]].ends(f.coedges[k].1);
                        let (next_v0, _) = pieces[pids[k_next]].ends(f.coedges[k_next].1);
                        if v1 != next_v0 || (len > 1 && v0 == v1) || !seen_starts.insert(v0) {
                            simple = false;
                            break;
                        }
                    }
                    if !simple {
                        break;
                    }
                    off += len;
                }
                if simple && off == f.coedges.len() {
                    let mut orig_loops: Vec<Vec<usize>> = Vec::with_capacity(f.loop_lens.len());
                    let mut loops: Vec<Vec<He>> = Vec::with_capacity(f.loop_lens.len());
                    let mut o = 0usize;
                    for &len in &f.loop_lens {
                        orig_loops.push((o..o + len).collect());
                        loops.push((o..o + len).map(|k| He { piece: pids[k], fwd: f.coedges[k].1, pc: f.coedges[k].2.clone() }).collect());
                        o += len;
                    }
                    let _ = f.whole.set(Whole {
                        ends: ends.clone(),
                        pcs: f.coedges.iter().map(|c| c.2.clone()).collect(),
                        faces: vec![orig_loops],
                        probe: std::sync::OnceLock::new(),
                    });
                    let is_whole = f.whole.get().is_some_and(|w| w.ends == *ends);
                    return Ok(vec![SubFace { gi, sense: f.sense, loops, merged: f.merged.clone(), whole: is_whole }]);
                }
            }
        }
        let fail = |m: String| {
            KernelError::new(format!("could not rebuild face {}: {m}", f.tag))
                .at_stage(crate::FaultOp::Unknown, Stage::BuildSubfaces, crate::FaultKind::RebuildFace)
                .entity(self.entity(gi, "face"))
        };
        let mut boundary = Vec::new();
        for (src, fwd, pc) in &f.coedges {
            let (src, fwd) = (*src, *fwd);
            let s = &self.src[src];
            for &(pid, same_dir) in &src_pieces[src] {
                let p = &pieces[pid];
                let ts =
                    rep_in(&s.curve, s.curve.project(p.mid()), s.t0, s.t1, 1.0).unwrap_or(s.t0);
                let hint = pc.eval(ts);
                // An edge traced along a spline face (a crease where a round folds: `Track`)
                // keeps its trace, which a search of the face could not find again.
                let traced = matches!(pc, PCurve::OnSurface { surf: Surface::Spline(_), track: Some(_), .. })
                    && p.t0 >= s.t0
                    && p.t1 <= s.t1
                    && [p.t0, 0.5 * (p.t0 + p.t1), p.t1].iter().all(|&t| p.curve.eval(t).distance(s.curve.eval(t)) <= 1e-12 * (1.0 + s.curve.eval(t).length()));
                let pc = if traced { Some(pc.clone()) } else { pcurve_of(p, &f.surf, hint) }.ok_or_else(|| {
                    // The face's own edge, how far off the surface it runs (the farthest of
                    // the samples the projection checks), against the edge's tolerance.
                    let (far, at) = (0..=8)
                        .map(|k| {
                            let q = p.curve.eval(p.t0 + (p.t1 - p.t0) * k as f64 / 8.0);
                            let uv = f.surf.project(q);
                            (f.surf.eval(uv.x, uv.y).distance(q), q)
                        })
                        .fold((0.0f64, p.mid()), |m, x| if x.0 > m.0 { x } else { m });
                    let mut e = fail("edge does not lie on its surface".into()).num("distance", far).num("tol", p.tol).place(at);
                    if let Some((body, id, tol)) = s.owner {
                        e = e.entity(crate::Entity {
                            role: "edge".into(),
                            body: Some(body),
                            edge: Some(id),
                            surface: Some(crate::fault::curve_kind(&s.curve)),
                            tol: Some(tol),
                            ..crate::Entity::default()
                        });
                    }
                    if crate::fault::detail_on() {
                        let mut d = self.uv_detail(gi, pieces, &boundary, &[], Some(f.surf.project(at)));
                        d.curves.push((0..=16).map(|k| p.curve.eval(p.t0 + (p.t1 - p.t0) * k as f64 / 16.0)).collect());
                        e.fault.detail = Some(Box::new(d));
                    }
                    e
                })?;
                boundary.push(He {
                    piece: pid,
                    fwd: fwd == same_dir,
                    pc,
                });
            }
        }
        let on_boundary: Vec<usize> = boundary.iter().map(|h| h.piece).collect();
        let mut interior: Vec<usize> = Vec::new();
        for &s in &self.sections_on[gi] {
            let faces = self.sec_faces[s];
            interior.extend(src_pieces[s].iter().map(|x| x.0).filter(|&pid| faces.is_none_or(|(ia, ib)| self.section_piece_on(ia, ib, &pieces[pid]))));
        }
        for &gj in &self.same_domain[gi] {
            for &(src, _, _) in &self.faces[gj].coedges {
                for &(pid, _) in &src_pieces[src] {
                    if f.contains(pieces[pid].mid()) {
                        interior.push(pid);
                    }
                }
            }
        }
        interior.extend_from_slice(extra);
        interior.sort_unstable();
        interior.dedup();
        interior.retain(|p| !on_boundary.contains(p));
        let mut inner = Vec::new();
        for pid in interior {
            // The section's middle, unwrapped into this face's window, picks the branch.
            let hint = f.uv(pieces[pid].mid());
            let pc = pcurve_of(&pieces[pid], &f.surf, hint).ok_or_else(|| {
                let p = &pieces[pid];
                let m = p.curve.eval((p.t0 + p.t1) / 2.0);
                let uv = f.surf.project(m);
                if self.debug {
                    eprintln!("piece {pid} {:?} t {}..{} mid {:?} off surface by {:e}", p.curve, p.t0, p.t1, m, f.surf.eval(uv.x, uv.y).distance(m));
                }
                let mut e = fail("section does not lie on the surface".into()).num("distance", f.surf.eval(uv.x, uv.y).distance(m)).place(m);
                if crate::fault::detail_on() {
                    let mut d = self.uv_detail(gi, pieces, &boundary, &[], Some(uv));
                    d.curves.push((0..=16).map(|k| p.curve.eval(p.t0 + (p.t1 - p.t0) * k as f64 / 16.0)).collect());
                    e.fault.detail = Some(Box::new(d));
                }
                e
            })?;
            inner.push(He {
                piece: pid,
                fwd: true,
                pc,
            });
        }
        if self.debug {
            eprintln!("split {} sense {}", f.tag, f.sense);
            for (k, h) in boundary.iter().chain(&inner).enumerate() {
                let p = &pieces[h.piece];
                let (a, b) = p.range(h.fwd);
                let kind = if k < boundary.len() { "bnd" } else { "sec" };
                eprintln!(
                    "   {kind} piece {} v{}->v{} uv {:.4?} -> {:.4?} (mid {:.4?})",
                    h.piece,
                    p.ends(h.fwd).0,
                    p.ends(h.fwd).1,
                    h.pc.eval(a),
                    h.pc.eval(b),
                    h.pc.eval((a + b) / 2.0)
                );
            }
        }
        let singular = |uv: Vec2| surface_singular_at(&f.surf, uv);
        let metric = |uv: Vec2| {
            let (su, sv) = f.surf.derivs(uv.x, uv.y);
            su.length().min(sv.length())
        };
        let faces = trace(pieces, &self.pool, &boundary, &inner, f.sense, &singular, &metric, self.debug).map_err(|t| {
            let mut e = fail(t.why).kind(t.kind).num("pieces", (boundary.len() + inner.len()) as f64);
            if let Some(p) = t.at {
                e = e.place(p);
            }
            if crate::fault::detail_on() {
                e.fault.detail = Some(Box::new(self.uv_detail(gi, pieces, &boundary, &inner, t.uv)));
            }
            e
        })?;
        if let Some((pids, ends)) = &whole {
            // (A seam's two coedges are told apart by their directions.)
            let of: HashMap<(usize, bool), usize> = pids.iter().zip(&f.coedges).enumerate().map(|(k, (&p, c))| ((p, c.1), k)).collect();
            let coedge = |h: &He| of.get(&(h.piece, h.fwd)).copied();
            let faces: Option<Vec<Vec<Vec<usize>>>> = faces.iter().map(|ls| ls.iter().map(|l| l.iter().map(coedge).collect()).collect()).collect();
            if let Some(faces) = faces
                && of.len() == pids.len()
            {
                let _ = f.whole.set(Whole { ends: ends.clone(), pcs: boundary.iter().map(|h| h.pc.clone()).collect(), faces, probe: std::sync::OnceLock::new() });
            }
        }
        // (The one kept may be of other ends, and a face in several parts has no one point that
        // stands for it.)
        let whole = faces.len() == 1 && whole.is_some_and(|(_, ends)| f.whole.get().is_some_and(|w| w.ends == ends));
        Ok(faces
            .into_iter()
            .map(|loops| SubFace {
                gi,
                sense: f.sense,
                loops,
                merged: f.merged.clone(),
                whole,
            })
            .collect())
    }

    /// The pieces of face `gi`'s coedges where the other body leaves it alone: each edge one
    /// piece, its own, with ends no wider than the resolution, and nothing lying on the face.
    /// With them, their ends' vertices numbered as they come.
    fn untouched(&self, gi: usize, pieces: &[Piece], src_pieces: &[Vec<(usize, bool)>], extra: &[usize]) -> Option<(Vec<usize>, Vec<(u32, u32)>)> {
        if self.debug || !extra.is_empty() || !self.sections_on[gi].is_empty() || !self.same_domain[gi].is_empty() {
            return None;
        }
        let mut seen: HashMap<usize, u32, std::hash::BuildHasherDefault<IdHasher>> = HashMap::default();
        let mut number = |v: usize| {
            let next = seen.len() as u32;
            *seen.entry(v).or_insert(next)
        };
        let coedges = &self.faces[gi].coedges;
        let (mut pids, mut ends) = (Vec::with_capacity(coedges.len()), Vec::with_capacity(coedges.len()));
        for &(src, _, _) in coedges {
            let &[(pid, true)] = src_pieces[src].as_slice() else { return None };
            let (p, s) = (&pieces[pid], &self.src[src]);
            if p.from != src || p.t0 != s.t0 || p.t1 != s.t1 || [p.tol, self.pool.tol[p.v0], self.pool.tol[p.v1]].iter().any(|&t| t != TOL) {
                return None;
            }
            pids.push(pid);
            ends.push((number(p.v0), number(p.v1)));
        }
        Some((pids, ends))
    }

    // ---- step 4: classify ----

    /// The sub-face's class against the other body, and how clear of every boundary the
    /// point that decided it lies (its reliability, see `settle`).
    ///
    /// The probe point matters: within `TOL` of a boundary, a same-surface face's `contains`
    /// counts the point as on that face, and the ray test counts it as grazing. A thin strip
    /// (a crescent where a cylinder stands 1e-4 mm proud of another) has every centroid of its
    /// sampled triangulation within `TOL` of one side. So points are taken by their clearance:
    /// the first candidate when it is well clear (most faces), else every candidate, each
    /// pushed to the middle of its strip, best first.
    fn classify(&self, s: &SubFace, pieces: &[Piece]) -> Result<Probe, KernelError> {
        crate::budget::guard("sorting faces inside and outside in a boolean")?;
        let f = &self.faces[s.gi];
        let known = if s.whole { f.whole.get() } else { None };
        // An untouched face stands on the same point every time.
        if let Some(&Some((uv, clear))) = known.and_then(|w| w.probe.get())
            && let Ok(inside) = self.point_inside(1 - f.side, f.surf.eval(uv.x, uv.y))
        {
            return Ok(Probe { class: if inside { Class::In } else { Class::Out }, clear });
        }
        // An untouched face whose box clears every face box of the other body by 20*TOL cannot
        // meet or graze the other body anywhere: any vertex of the face has the same Inside/Out
        // class as every interior point, without building UV loops, FacePoly, or contain_cache.
        if s.whole
            && self.sections_on[s.gi].is_empty()
            && self.same_domain[s.gi].is_empty()
            && {
                let pad = v3(20.0 * TOL, 20.0 * TOL, 20.0 * TOL);
                let fb = (f.lo - pad, f.hi + pad);
                !self.trees[1 - f.side].any_overlap(|lo, hi| boxes_meet(&(lo, hi), &fb))
            }
            && let Some(h) = s.loops.first().and_then(|l| l.first())
        {
            let p = self.pool.pts[pieces[h.piece].v0];
            if let Ok(inside) = self.point_inside(1 - f.side, p) {
                if self.debug {
                    eprintln!("classify {} (clear-box) at {p:?}: inside {inside}", f.tag);
                }
                return Ok(Probe { class: if inside { Class::In } else { Class::Out }, clear: f64::INFINITY });
            }
        }
        let loops: Vec<UvLoop> = s
            .loops
            .iter()
            .map(|l| {
                l.iter()
                    .map(|h| {
                        let (a, b) = pieces[h.piece].range(h.fwd);
                        (h.pc.clone(), a, b)
                    })
                    .collect()
            })
            .collect();
        let loops = crate::uvpoly::close_singular_gaps(loops, &f.surf);
        let cache = crate::uvpoly::contain_cache(&loops);
        let inside = |uv: Vec2| crate::uvpoly::loops_contain_cached(&loops, &cache, uv) == Some(true);
        let clear = |uv: Vec2| self.clearance(s, pieces, f.surf.eval(uv.x, uv.y));
        let other = if f.side == 0 { &self.faces[self.n_a..] } else { &self.faces[..self.n_a] };
        // The class at one point, or why it is undecided there.
        let probe = |uv: Vec2, clear: f64| -> Result<Probe, KernelError> {
            let p = f.surf.eval(uv.x, uv.y);
            for &gj in &self.same_domain[s.gi] {
                let g = &self.faces[gj];
                if g.contains(p) {
                    let same = f.outward_normal(p).dot(g.outward_normal(p)) > 0.0;
                    return Ok(Probe { class: if same { Class::OnSame } else { Class::OnOpposite }, clear });
                }
            }
            let r = self.point_inside(1 - f.side, p);
            if self.debug {
                let ps: Vec<usize> = s.loops.iter().flatten().map(|h| h.piece).collect();
                eprintln!("classify {} at {p:?} (clear {clear:.3e}): inside {:?}; pieces {ps:?}", f.tag, r.as_ref().ok());
            }
            r.map(|inside| Probe { class: if inside { Class::In } else { Class::Out }, clear })
        };
        // The usual face has room: a point well inside it, far from every edge, decides.
        // (Triangulating it to find its biggest triangle cost more than the rest of the
        // boolean on faces with long sampled outlines.)
        let deep = FacePoly::new(&loops, &f.surf).deep_point().filter(|&uv| inside(uv)).map(|uv| (uv, clear(uv).0)).filter(|&(_, c)| c >= WELL_CLEAR);
        if let Some(w) = known {
            let _ = w.probe.set(deep);
        }
        if let Some((uv, c)) = deep
            && let Ok(p) = probe(uv, c)
        {
            return Ok(p);
        }
        // Points inside the sampled polygon, kept where they are inside the exact loops. A
        // face narrower than the polygon's chords sag (a strip along a big arc, a tool's
        // run-out) may have none: sample its curves finer until it does.
        let mut candidates: Vec<(Vec2, f64)> = Vec::new();
        let mut first_clear = false;
        for fine in [1, 8, 64] {
            let found: Vec<Vec2> = FacePoly::new_fine(&loops, &f.surf, fine).interior_candidates(8).into_iter().filter(|uv| inside(*uv)).collect();
            if found.is_empty() {
                continue;
            }
            if candidates.is_empty() {
                let c0 = clear(found[0]).0;
                if c0 >= WELL_CLEAR {
                    // The usual face: its biggest triangle's centroid is far from every edge.
                    candidates = found.iter().enumerate().map(|(k, &uv)| (uv, if k == 0 { c0 } else { f64::NAN })).collect();
                    first_clear = true;
                    break;
                }
            }
            candidates.extend(found.into_iter().map(|uv| (uv, f64::NAN)));
        }
        if candidates.is_empty() {
            return Err(KernelError::new(format!(
                "face {} has no interior (sliver)",
                f.tag
            ))
            .at_stage(crate::FaultOp::Unknown, Stage::ClassifySubface, crate::FaultKind::Sliver)
            .entity(self.entity(s.gi, "face"))
            .num("candidates", 0.0)
            .consequence("no point inside the sub-face to probe the other body from"));
        }
        if !first_clear {
            // Every candidate measured, the best few moved to the middle of their strip.
            for c in &mut candidates {
                c.1 = clear(c.0).0;
            }
            candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
            let widened: Vec<(Vec2, f64)> = candidates.iter().take(3).map(|&(uv, c)| self.widen(s, pieces, &inside, uv, c)).collect();
            candidates.extend(widened);
            candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
            candidates.dedup_by(|a, b| (a.0 - b.0).length() < 1e-12);
        }
        let mut last = None;
        // A probe can land where the other body only touches this face (a tangent line):
        // then another interior point decides.
        for &(uv, c) in &candidates {
            let clear = if c.is_nan() { clear(uv).0 } else { c };
            match probe(uv, clear) {
                Ok(p) => return Ok(p),
                Err(e) => last = Some(e),
            }
        }
        // Every probe lies within tolerance of the other body (a strip beside a line where
        // the other body touches this face tangentially, everywhere closer to it than the
        // tolerance): which side of the nearest face of the other body it is on decides,
        // where that is clear of round-off. Not reliable: the patch the strip belongs to
        // decides instead where it can (`settle`).
        for &(uv, _) in &candidates {
            let p = f.surf.eval(uv.x, uv.y);
            if let Some(inside) = side_of_nearest(other, p) {
                return Ok(Probe { class: if inside { Class::In } else { Class::Out }, clear: 0.0 });
            }
        }
        Err(last.unwrap().stage(Stage::ClassifySubface).entity(self.entity(s.gi, "face")))
    }

    /// The sub-faces' classes, with slivers settled by their patch (flood fill across
    /// non-section edges, as production kernels propagate in/out).
    ///
    /// Two sub-faces of one body sharing an edge piece that does not touch the other body's
    /// boundary (not a section, `section`, nor lying on any of its faces) are on the same side of it: a
    /// small ball round any point of the piece is wholly inside or wholly outside. So each
    /// patch of sub-faces joined by such pieces has one class. A member decided at a probe
    /// closer than `RELIABLE` to its boundary (a sliver), or not decided at all, takes the
    /// class of the patch's most clearly decided member when that one is reliable (and no
    /// reliable member of the patch says otherwise).
    ///
    /// Reliable members that disagree mean the faces were split wrong upstream (a section
    /// lost, so one sub-face spans both sides). They keep their own classes and are counted
    /// (`classify_disagreements`) and printed under `PLOCEUS_BOOL_DEBUG` or
    /// `PLOCEUS_CLASSIFY_CHECK`; they are not refused here, since the result is still checked
    /// for validity and some such results are right but for a sliver below tolerance (nightly
    /// loft 0xa002 5476: a march gap of 3e-3 mm at a tangent point). The patches are worked out
    /// only where a member needs them (the classes are the same either way), or always under
    /// `PLOCEUS_CLASSIFY_CHECK` (the fuzz runners' consistency check).
    fn settle(&self, subs: &[SubFace], pieces: &[Piece], section: &[bool], probes: Vec<Result<Probe, KernelError>>) -> Vec<Result<Class, KernelError>> {
        let solid = |c: Class| matches!(c, Class::In | Class::Out);
        let weak = |p: &Result<Probe, KernelError>| match p {
            Ok(p) => solid(p.class) && p.clear < RELIABLE,
            Err(_) => true,
        };
        let checking = std::env::var_os("PLOCEUS_CLASSIFY_CHECK").is_some();
        if !checking && !probes.iter().any(weak) {
            return probes.into_iter().map(|p| p.map(|p| p.class)).collect();
        }
        let n = subs.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(p: &mut [usize], i: usize) -> usize {
            let mut r = i;
            while p[r] != r {
                r = p[r];
            }
            let mut j = i;
            while p[j] != r {
                (p[j], j) = (r, p[j]);
            }
            r
        }
        // The pieces each in/out (or undecided) sub-face uses, by piece.
        let mut uses: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
        for (k, s) in subs.iter().enumerate() {
            if matches!(&probes[k], Ok(p) if !solid(p.class)) {
                continue;
            }
            for h in s.loops.iter().flatten() {
                let u = uses.entry(h.piece).or_default();
                if !u.contains(&k) {
                    u.push(k);
                }
            }
        }
        for (&pid, us) in &uses {
            for side in 0..2 {
                let mine: Vec<usize> = us.iter().copied().filter(|&k| self.faces[subs[k].gi].side == side).collect();
                if mine.len() < 2 || section[pid] || self.barrier(side, &pieces[pid]) {
                    continue;
                }
                for w in mine.windows(2) {
                    let (ra, rb) = (find(&mut parent, w[0]), find(&mut parent, w[1]));
                    if ra != rb {
                        parent[ra.max(rb)] = ra.min(rb);
                    }
                }
            }
        }
        // Each patch's most clearly decided in/out member, and the classes its reliable
        // members have (both: the patch is split wrong and settles nothing).
        let mut best: HashMap<usize, (f64, Class, usize)> = HashMap::new();
        let mut sure: HashMap<usize, (bool, bool)> = HashMap::new();
        for k in 0..n {
            if let Ok(p) = &probes[k]
                && solid(p.class)
            {
                let r = find(&mut parent, k);
                if best.get(&r).is_none_or(|b| p.clear > b.0) {
                    best.insert(r, (p.clear, p.class, k));
                }
                if p.clear >= RELIABLE {
                    let e = sure.entry(r).or_default();
                    if p.class == Class::In { e.0 = true } else { e.1 = true }
                }
            }
        }
        let debug = checking || self.debug;
        let mut out = Vec::with_capacity(n);
        for (k, p) in probes.into_iter().enumerate() {
            let r = find(&mut parent, k);
            let top = best.get(&r).copied();
            // A reliable member against the patch's best: the patch was split wrong.
            if let (Ok(p), Some((c, class, from))) = (&p, top)
                && solid(p.class)
                && p.clear >= RELIABLE
                && p.class != class
            {
                DISAGREE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if debug {
                    eprintln!(
                        "classify: BUG: {} (sub-face {k}) is {:?} at clearance {:.3e} but its patch's {} (sub-face {from}) is {class:?} at {c:.3e}",
                        self.faces[subs[k].gi].tag, p.class, p.clear, self.faces[subs[from].gi].tag
                    );
                }
            }
            let patch = top.filter(|b| b.0 >= RELIABLE && sure.get(&r) != Some(&(true, true)));
            out.push(match (p, patch) {
                (Ok(p), _) if !solid(p.class) || p.clear >= RELIABLE => Ok(p.class),
                (Ok(p), Some((c, class, from))) => {
                    if debug && p.class != class {
                        eprintln!(
                            "classify: sliver {} (sub-face {k}, {:?} at clearance {:.3e}) takes {class:?} from {} (sub-face {from}, clearance {c:.3e})",
                            self.faces[subs[k].gi].tag, p.class, p.clear, self.faces[subs[from].gi].tag
                        );
                    }
                    Ok(class)
                }
                (Ok(p), None) => Ok(p.class),
                (Err(_), Some((_, class, from))) => {
                    if debug {
                        eprintln!("classify: undecided {} (sub-face {k}) takes {class:?} from {} (sub-face {from})", self.faces[subs[k].gi].tag, self.faces[subs[from].gi].tag);
                    }
                    Ok(class)
                }
                (Err(e), None) => Err(e),
            });
        }
        out
    }

    /// Whether piece `p` may separate sub-faces of body `side` of different classes: some
    /// point along it lies on (within `2 TOL` of) a face of the other body. Sampled inside the
    /// piece (its ends are shared vertices, which often lie on the other body where a section
    /// meets an edge).
    fn barrier(&self, side: usize, p: &Piece) -> bool {
        let other = if side == 0 { &self.faces[self.n_a..] } else { &self.faces[..self.n_a] };
        let tol = 2.0 * TOL;
        (1..8).any(|k| {
            let q = p.curve.eval(p.t0 + (p.t1 - p.t0) * k as f64 / 8.0);
            other.iter().any(|g| {
                if q.x < g.lo.x - tol || q.y < g.lo.y - tol || q.z < g.lo.z - tol || q.x > g.hi.x + tol || q.y > g.hi.y + tol || q.z > g.hi.z + tol {
                    return false;
                }
                let uv = g.uv(q);
                g.surf.eval(uv.x, uv.y).distance(q) <= tol
                    && (g.boundary_distance(q) <= tol || crate::uvpoly::loops_contain_cached(&g.loops, g.cache(), uv) != Some(false))
            })
        })
    }

    /// Whether `p` is inside operand `side`.
    fn point_inside(&self, side: usize, p: Vec3) -> Result<bool, KernelError> {
        let faces = if side == 0 { &self.faces[..self.n_a] } else { &self.faces[self.n_a..] };
        point_inside(faces, &self.trees[side], p)
    }

    /// How far `p` (on sub-face `s`) is from the sub-face's boundary and from the boundaries
    /// of the faces lying on its surface, with the nearest boundary point: a lower bound on
    /// the room a probe there has (each distance is to the nearest of the curve's projection
    /// and a few samples along it, so a projection landing on the wrong branch cannot
    /// overstate it by more than the sample spacing).
    fn clearance(&self, s: &SubFace, pieces: &[Piece], p: Vec3) -> (f64, Vec3) {
        let mut best = (f64::INFINITY, p);
        let mut near = |c: &Curve, t0: f64, t1: f64| {
            let mut try_at = |t: f64| {
                let q = c.eval(t);
                let d = q.distance(p);
                if d < best.0 {
                    best = (d, q);
                }
            };
            if let Some(t) = rep_in(c, c.project(p), t0.min(t1), t0.max(t1), 0.0) {
                try_at(t);
            }
            for k in 0..=8 {
                try_at(t0 + (t1 - t0) * k as f64 / 8.0);
            }
        };
        let mut seen: Vec<usize> = Vec::new();
        for h in s.loops.iter().flatten() {
            if seen.contains(&h.piece) {
                continue;
            }
            seen.push(h.piece);
            let pc = &pieces[h.piece];
            near(&pc.curve, pc.t0, pc.t1);
        }
        for &gj in &self.same_domain[s.gi] {
            for (c, t0, t1) in &self.faces[gj].edges {
                near(c, *t0, *t1);
            }
        }
        best
    }

    /// From an interior point of a sub-face with clearance `c`, the middle of the chord
    /// across the face through it and its nearest boundary point, repeated a few times: in a
    /// thin strip, the point on the strip's midline (its largest inscribed distance).
    fn widen(&self, s: &SubFace, pieces: &[Piece], inside: &dyn Fn(Vec2) -> bool, uv: Vec2, c: f64) -> (Vec2, f64) {
        let f = &self.faces[s.gi];
        let (mut best, mut best_c) = (uv, c);
        for _ in 0..4 {
            let (_, q) = self.clearance(s, pieces, f.surf.eval(best.x, best.y));
            // The boundary point's (u, v), taken in the same turn as the probe's.
            let mut uq = f.surf.project(q);
            if let Some(per) = f.surf.u_period() {
                uq.x += ((best.x - uq.x) / per).round() * per;
            }
            if let Some(per) = f.surf.v_period() {
                uq.y += ((best.y - uq.y) / per).round() * per;
            }
            let d = best - uq;
            if d.length() < 1e-14 {
                break;
            }
            // Out along the chord until outside the face, then back to its edge by halving.
            let reach = 2.0 * ((f.poly().umax - f.poly().umin).dhypot(f.poly().vmax - f.poly().vmin)).max(d.length());
            let (mut lo, mut hi) = (1.0, 2.0);
            while inside(uq + d * hi) {
                lo = hi;
                hi *= 2.0;
                if d.length() * hi > reach {
                    break;
                }
            }
            if inside(uq + d * hi) {
                break;
            }
            for _ in 0..40 {
                let mid = 0.5 * (lo + hi);
                if inside(uq + d * mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let m = uq + d * (0.5 * lo);
            if !inside(m) {
                break;
            }
            let cm = self.clearance(s, pieces, f.surf.eval(m.x, m.y)).0;
            if cm <= best_c * (1.0 + 1e-9) {
                break;
            }
            (best, best_c) = (m, cm);
        }
        (best, best_c)
    }

    // ---- step 5: merge and sew ----

    /// Merge kept faces that share an edge and lie on one plane with the same outward normal,
    /// or on one curved surface (coaxial cylinders or cones, one sphere, torus or spline)
    /// parametrised alike up to a shift, facing the same way: a feature filling back a
    /// chamfer leaves its bit of the cylinder beside the body's own.
    fn merge_coplanar(
        &self,
        kept: Vec<SubFace>,
        pieces: &[Piece],
    ) -> Result<Vec<SubFace>, KernelError> {
        let n = kept.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(p: &mut [usize], i: usize) -> usize {
            let mut r = i;
            while p[r] != r {
                r = p[r];
            }
            let mut j = i;
            while p[j] != r {
                let next = p[j];
                p[j] = r;
                j = next;
            }
            r
        }
        let mut uses: HashMap<usize, Vec<usize>> = HashMap::new();
        for (k, s) in kept.iter().enumerate() {
            for h in s.loops.iter().flatten() {
                uses.entry(h.piece).or_default().push(k);
            }
        }
        let plane_normal = |s: &SubFace| -> Option<(Surface, Vec3)> {
            let surf = self.faces[s.gi].surf.clone();
            match surf {
                Surface::Plane { frame } => Some((surf, if s.sense { frame.z } else { -frame.z })),
                _ => None,
            }
        };
        // Curved surfaces whose (u, v) differ by a shift only: one axis, the frames turned about
        // it at most (a solid cut by an arc of one starts its turn where the arc does), and the
        // origins apart along it at most (cylinders, cones).
        let alike = |a: &Surface, b: &Surface| -> bool {
            if !a.same_domain(b, TOL) {
                return false;
            }
            match (a, b) {
                (Surface::Spline(_), Surface::Spline(_)) => true,
                (Surface::Plane { .. }, _) | (_, Surface::Plane { .. }) => false,
                _ => {
                    let (fa, fb) = (a.frame(), b.frame());
                    let turn = |f: &ploceus_geom::Frame| (f.y - f.z.cross(f.x)).length();
                    let axes = (fa.z - fb.z).length() < 1e-12 && turn(&fa) < 1e-12 && turn(&fb) < 1e-12;
                    let off = fb.origin - fa.origin;
                    axes && match a {
                        Surface::Cylinder { .. } | Surface::Cone { .. } => off.cross(fa.z).length() < TOL,
                        _ => off.length() < TOL,
                    }
                }
            }
        };
        let curved_alike = |a: &SubFace, b: &SubFace, p: Vec3| -> bool {
            let (sa, sb) = (&self.faces[a.gi].surf, &self.faces[b.gi].surf);
            if a.sense != b.sense || !alike(sa, sb) {
                return false;
            }
            // (Turned about the axis from each other, only faces of two features: one feature's
            // own were drawn apart.)
            let turned = !matches!(sa, Surface::Spline(_)) && (sa.frame().x - sb.frame().x).length() >= 1e-12;
            if turned && self.faces[a.gi].tag.feature == self.faces[b.gi].tag.feature {
                return false;
            }
            let (ua, ub) = (sa.project(p), sb.project(p));
            sa.normal(ua.x, ua.y).dot(sb.normal(ub.x, ub.y)) > 0.0
        };
        // A ball's faces may have any frames, their (u, v) no shift apart: a face of another
        // feature is merged into one of them (not the ball's own patches into each other, which
        // keep clear of their poles).
        let balls = |a: &SubFace, b: &SubFace| -> bool {
            let (fa, fb) = (&self.faces[a.gi], &self.faces[b.gi]);
            a.sense == b.sense && fa.tag.feature != fb.tag.feature && matches!((&fa.surf, &fb.surf), (Surface::Sphere { .. }, Surface::Sphere { .. })) && fa.surf.same_domain(&fb.surf, TOL)
        };
        let mut any = false;
        let mut taken = vec![false; n];
        let mut piece_ids: Vec<&usize> = uses.keys().collect();
        piece_ids.sort();
        for pid in piece_ids {
            let us = &uses[pid];
            if us.len() != 2 || us[0] == us[1] {
                continue;
            }
            let same = match (plane_normal(&kept[us[0]]), plane_normal(&kept[us[1]])) {
                (Some((sa, na)), Some((sb, nb))) => na.dot(nb) > 0.0 && sa.same_domain(&sb, TOL),
                (None, None) => curved_alike(&kept[us[0]], &kept[us[1]], pieces[*pid].mid()),
                _ => false,
            };
            // (Each into one face only.)
            let ball = !same && !taken[us[0]] && !taken[us[1]] && balls(&kept[us[0]], &kept[us[1]]);
            if same || ball {
                let (ra, rb) = (find(&mut parent, us[0]), find(&mut parent, us[1]));
                if ball && ra != rb {
                    let small = |k: usize| kept[k].loops.iter().map(Vec::len).sum::<usize>();
                    taken[if small(us[0]) < small(us[1]) { us[0] } else { us[1] }] = true;
                }
                if ra != rb {
                    parent[ra.max(rb)] = ra.min(rb);
                    any = true;
                }
            }
        }
        if !any {
            return Ok(kept);
        }
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); n];
        for k in 0..n {
            let r = find(&mut parent, k);
            groups[r].push(k);
        }
        let mut out = Vec::new();
        let mut kept: Vec<Option<SubFace>> = kept.into_iter().map(Some).collect();
        for (r, members) in groups.into_iter().enumerate() {
            if members.is_empty() {
                continue;
            }
            if members.len() == 1 {
                out.push(kept[r].take().unwrap());
                continue;
            }
            let rep_gi = kept[r].as_ref().unwrap().gi;
            let sense = kept[r].as_ref().unwrap().sense;
            // A piece used by two different members is internal to the merged face.
            let mut owner: HashMap<usize, Vec<usize>> = HashMap::new();
            for &m in &members {
                for h in kept[m].as_ref().unwrap().loops.iter().flatten() {
                    owner.entry(h.piece).or_default().push(m);
                }
            }
            let internal = |pid: usize| {
                let os = &owner[&pid];
                os.len() == 2 && os[0] != os[1]
            };
            let faces = if let Surface::Plane { frame } = self.faces[rep_gi].surf {
                let mut boundary = Vec::new();
                for &m in &members {
                    for h in kept[m].as_ref().unwrap().loops.iter().flatten() {
                        if internal(h.piece) {
                            continue;
                        }
                        boundary.push(He {
                            piece: h.piece,
                            fwd: h.fwd,
                            pc: pcurve_on_plane(&pieces[h.piece].curve, &frame),
                        });
                    }
                }
                // Senses are relative to each member's own plane frame; re-express on the rep's.
                trace(pieces, &self.pool, &boundary, &[], sense, &|_| false, &|_| 1.0, self.debug).map_err(|t| {
                    let mut e = KernelError::new(format!(
                        "could not merge faces of {}: {}",
                        self.faces[rep_gi].tag, t.why
                    ))
                    .at_stage(crate::FaultOp::Unknown, Stage::Merge, t.kind)
                    .entity(self.entity(rep_gi, "face"))
                    .num("members", members.len() as f64);
                    if let Some(p) = t.at {
                        e = e.place(p);
                    }
                    e
                })?
            } else {
                // Each member's (u, v) carried onto the rep's by its shift. A merge that cannot
                // be traced (faces round a whole turn of a cylinder from different sides, which
                // would need a new seam) leaves the faces as they were.
                let rep = &self.faces[rep_gi];
                let turn = rep.surf.u_period();
                // Pieces of one face in one frame that were cut from each other along a line where
                // another shape touches it stay apart: joined round the whole turn they would lose
                // the line.
                let touched = |pid: usize| {
                    self.sec_faces[pieces[pid].from].is_some_and(|(a, b)| self.faces[a].side != self.faces[b].side && [a, b].iter().any(|&g| !self.faces[g].surf.same_domain(&rep.surf, TOL)))
                };
                let whole = !owner.keys().any(|&k| internal(k) && touched(k)) || members.iter().any(|&m| (self.faces[kept[m].as_ref().unwrap().gi].surf.frame().x - rep.surf.frame().x).length() >= 1e-12);
                let boundary: Option<Vec<He>> = (|| {
                    let mut boundary = Vec::new();
                    // Where the pieces between two members lie, as the first of them has it.
                    let mut between: HashMap<usize, (Vec2, He)> = HashMap::new();
                    for &m in &members {
                        let hs: Vec<&He> = kept[m].as_ref().unwrap().loops.iter().flatten().collect();
                        // The shift, from a piece that is not a seam (on a seam the rep's window
                        // could put the point at either end of the turn), its own or the rep's.
                        let once = |h: &He| hs.iter().filter(|g| g.piece == h.piece).count() == 1;
                        let mid = |h: &He| 0.5 * (pieces[h.piece].t0 + pieces[h.piece].t1);
                        let place = |h: &He| rep.uv(pieces[h.piece].curve.eval(mid(h)));
                        let off_seam = |h: &He| turn.is_none_or(|w| ((place(h).x / w).round() * w - place(h).x).abs() > 1e-6);
                        let h0 = hs.iter().find(|h| once(h) && off_seam(h)).or_else(|| hs.iter().find(|h| once(h)))?;
                        let d = place(h0) - h0.pc.eval(mid(h0));
                        let shifted = alike(&rep.surf, &self.faces[kept[m].as_ref().unwrap().gi].surf);
                        // (On a ball in another frame: where each piece lies there, in the turn
                        // the first one is in.)
                        let there = |h: &He| {
                            let mut uv = place(h);
                            if let Some(w) = turn {
                                uv.x += ((place(h0).x - uv.x) / w).round() * w;
                            }
                            uv
                        };
                        for h in hs {
                            let p = &pieces[h.piece];
                            let tm = mid(h);
                            let hint = if shifted { h.pc.eval(tm) + d } else { there(h) };
                            let within = internal(h.piece);
                            if within && !whole {
                                continue;
                            }
                            if within && let Some((at, _)) = between.get(&h.piece) {
                                // The two agree: inside the merged face. A turn apart they lie on
                                // the rep's seam, which runs on there.
                                if (*at - hint).length() <= 1e-6 {
                                    between.remove(&h.piece);
                                    continue;
                                }
                                if !turn.is_some_and(|w| ((*at - hint).length() - w).abs() <= 1e-6) {
                                    return None;
                                }
                            }
                            let pc = pcurve_of(p, &rep.surf, hint)?;
                            if (pc.eval(tm) - hint).length() > 1e-6 {
                                return None;
                            }
                            let he = He { piece: h.piece, fwd: h.fwd, pc };
                            if within && !between.contains_key(&h.piece) {
                                between.insert(h.piece, (hint, he));
                            } else {
                                boundary.extend(between.remove(&h.piece).map(|x| x.1));
                                boundary.push(he);
                            }
                        }
                    }
                    Some(boundary)
                })();
                // Nor are faces merged into one whose boundary passes a vertex twice at one
                // (u, v) (two pieces of a cylinder meeting only at the points where two others
                // touch it): a pinched loop is no simpler, and meshes worse. (A seam vertex is
                // passed twice, a turn apart.)
                let simple = |faces: &Vec<Vec<Vec<He>>>| {
                    faces.iter().flatten().all(|l| {
                        let at: Vec<(usize, Vec2)> = l
                            .iter()
                            .map(|h| {
                                let p = &pieces[h.piece];
                                (p.ends(h.fwd).0, h.pc.eval(p.range(h.fwd).0))
                            })
                            .collect();
                        at.iter().enumerate().all(|(i, a)| at[i + 1..].iter().all(|b| a.0 != b.0 || (a.1 - b.1).length() > 1e-6))
                    })
                };
                let metric = |uv: Vec2| {
                    let (su, sv) = rep.surf.derivs(uv.x, uv.y);
                    su.length().min(sv.length())
                };
                match boundary.map(|b| trace(pieces, &self.pool, &b, &[], sense, &|uv| surface_singular_at(&rep.surf, uv), &metric, self.debug)) {
                    Some(Ok(faces)) if simple(&faces) => faces,
                    _ => {
                        for &m in &members {
                            out.push(kept[m].take().unwrap());
                        }
                        continue;
                    }
                }
            };
            let rep_sense = sense;
            let mut merged: Vec<Tag> = Vec::new();
            for &m in &members {
                let s = kept[m].as_ref().unwrap();
                for t in std::iter::once(&self.faces[s.gi].tag).chain(&s.merged) {
                    if *t != self.faces[rep_gi].tag && !merged.contains(t) {
                        merged.push(t.clone());
                    }
                }
            }
            for loops in faces {
                out.push(SubFace {
                    gi: rep_gi,
                    sense: rep_sense,
                    loops,
                    merged: merged.clone(),
                    whole: false,
                });
            }
            for &m in &members {
                kept[m] = None;
            }
        }
        out.sort_by_key(|s| s.gi);
        Ok(out)
    }

    fn debug_dump(&self, kept: &[SubFace], pieces: &[Piece]) {
        for s in kept {
            eprintln!("kept {} sense {}", self.faces[s.gi].tag, s.sense);
            for l in &s.loops {
                for h in l {
                    let p = &pieces[h.piece];
                    let (a, b) = p.range(h.fwd);
                    eprintln!(
                        "   piece {} fwd {} uv {:.3?} -> {:.3?} mid {:.3?}",
                        h.piece,
                        h.fwd,
                        h.pc.eval(a),
                        h.pc.eval(b),
                        p.mid()
                    );
                }
            }
        }
    }

    /// Solids that would touch only along an edge or at a point make a body that is not a
    /// closed manifold (zero thickness there). CAD refuses it; so do we, saying where.
    fn refuse_zero_thickness(
        &self,
        kept: &[SubFace],
        pieces: &[Piece],
        op: BoolOp,
        edges_clean: bool,
    ) -> Result<(), KernelError> {
        let mut uses: HashMap<usize, usize> = HashMap::new();
        for h in kept.iter().flat_map(|s| s.loops.iter().flatten()) {
            *uses.entry(h.piece).or_default() += 1;
        }
        // Solids touching along an edge give it an even number of faces. An odd one is no
        // contact: a section curve ends a hair from where it should meet an edge (a rim
        // passing within a micron or so of a seam), and a face it should cut stayed whole.
        if let Some(p) = uses.iter().filter(|&(_, &n)| n > 2 && n % 2 == 1).map(|(&p, _)| p).min() {
            let at = pieces[p].mid();
            return Err(KernelError::new(format!("the shapes meet too close to an edge or a corner to tell which way they pass it, near ({:.3}, {:.3}, {:.3})", clean(at.x), clean(at.y), clean(at.z)))
                .at_stage(crate::FaultOp::of_bool(op), Stage::ClassifySubface, crate::FaultKind::NearTouch)
                .place(at)
                .hint("where the two have walls of one size lying on each other (a loft or sweep that goes on from a cylinder with the same circle), start the second flush on the end of the first, or 1 mm down inside it; else move one shape by 0.01 mm or more, or change its size by as much"));
        }
        let edge = uses.iter().filter(|&(_, &n)| n > 2).map(|(&p, _)| p).min();
        let at = match edge {
            Some(p) => Some((pieces[p].mid(), "along an edge")),
            None => non_manifold_vertex(kept, pieces)
                .map(|v| (self.pool.pts[v], "at a single point"))
                .or_else(|| {
                    if edges_clean {
                        return None;
                    }
                    self.edges_on_faces(kept, pieces)
                        .first()
                        .map(|&(p, _)| (pieces[p].mid(), "along an edge"))
                }),
        };
        let Some((p, what)) = at else { return Ok(()) };
        if self.debug {
            eprintln!("zero thickness: edge {edge:?} uses {:?}", edge.map(|e| uses[&e]));
            for s in kept {
                for h in s.loops.iter().flatten() {
                    if pieces[h.piece].mid().distance(p) < 1e-6 {
                        eprintln!("   piece {} used by {} fwd {}", h.piece, self.faces[s.gi].tag, h.fwd);
                    }
                }
            }
        }
        let fix = match op {
            BoolOp::Subtract => {
                "the cut leaves a wall of zero thickness there; make the cut smaller, or bigger so it breaks through"
            }
            _ => {
                "the shapes only touch there; move one so they overlap by a visible amount (0.1 mm or more) or stand apart"
            }
        };
        let mut e = KernelError::new(format!(
            "the result would have zero thickness {what} near ({:.3}, {:.3}, {:.3})",
            clean(p.x),
            clean(p.y),
            clean(p.z)
        ))
        .at_stage(crate::FaultOp::of_bool(op), Stage::ZeroThickness, crate::FaultKind::ZeroThickness)
        .place(p)
        .consequence(format!("the solids touch {what}"))
        .hint(fix);
        // Every other place they touch, for a caller that can live with some of them.
        let mut ps: Vec<usize> = uses.iter().filter(|&(_, &n)| n > 2).map(|(&i, _)| i).collect();
        ps.sort_unstable();
        e.fault.also = ps.into_iter().map(|i| pieces[i].mid()).chain(non_manifold_vertices(kept, pieces, false).into_iter().map(|v| self.pool.pts[v])).filter(|q| q.distance(p) > 1e-9).collect();
        // The faces that meet there.
        let mut gis: Vec<usize> = kept.iter().filter(|s| s.loops.iter().flatten().any(|h| pieces[h.piece].mid().distance(p) < 1e-6)).map(|s| s.gi).collect();
        gis.sort_unstable();
        gis.dedup();
        for gi in gis.into_iter().take(4) {
            e = e.entity(self.entity(gi, "face"));
        }
        Err(e)
    }

    /// Solids of the result that touch only along a line or at a point, split apart: each
    /// piece used by more than two kept faces is cloned so every solid wedge round it has its
    /// own edge (the radial-edge rule: faces sorted round the piece, each paired with its
    /// neighbour on the side its material lies), then each vertex whose face corners form
    /// several fans gets a copy per fan. Nothing moves: the shells touch in space and share
    /// no topology. A piece whose faces cannot be paired consistently is left as it is (and
    /// refused as zero thickness).
    fn split_contacts(&mut self, kept: &mut [SubFace], pieces: &mut Vec<Piece>) {
        let mut uses: HashMap<usize, Vec<(usize, usize, usize)>> = HashMap::new();
        for (k, s) in kept.iter().enumerate() {
            for (li, l) in s.loops.iter().enumerate() {
                for (i, h) in l.iter().enumerate() {
                    uses.entry(h.piece).or_default().push((k, li, i));
                }
            }
        }
        let mut many: Vec<usize> = uses.iter().filter(|(_, u)| u.len() > 2).map(|(&p, _)| p).collect();
        if many.is_empty() && non_manifold_vertex(kept, pieces).is_none() {
            return;
        }
        many.sort_unstable();
        for p in many {
            let us = &uses[&p];
            let Some(pairs) = self.radial_pairs(kept, &pieces[p], us) else { continue };
            for (n, (x, y)) in pairs.into_iter().enumerate() {
                if n == 0 {
                    continue;
                }
                pieces.push(pieces[p].clone());
                let q = pieces.len() - 1;
                for (k, li, i) in [us[x], us[y]] {
                    kept[k].loops[li][i].piece = q;
                }
            }
        }
        // Vertices: one copy per fan of face corners.
        let mut at: HashMap<usize, Vec<((usize, bool), (usize, bool))>> = HashMap::new();
        for l in kept.iter().flat_map(|s| s.loops.iter()) {
            for k in 0..l.len() {
                let (hi, ho) = (&l[k], &l[(k + 1) % l.len()]);
                let v = pieces[hi.piece].ends(hi.fwd).1;
                at.entry(v).or_default().push(((hi.piece, hi.fwd), (ho.piece, !ho.fwd)));
            }
        }
        let mut vs: Vec<_> = at.into_iter().collect();
        vs.sort_by_key(|(v, _)| *v);
        for (v, corners) in vs {
            let n = corners.len();
            let mut comp: Vec<usize> = (0..n).collect();
            fn root(c: &mut [usize], i: usize) -> usize {
                let mut r = i;
                while c[r] != r {
                    r = c[r];
                }
                c[i] = r;
                r
            }
            for a in 0..n {
                for b in a + 1..n {
                    let (ca, cb) = (corners[a], corners[b]);
                    if ca.0 == cb.0 || ca.0 == cb.1 || ca.1 == cb.0 || ca.1 == cb.1 {
                        let (ra, rb) = (root(&mut comp, a), root(&mut comp, b));
                        comp[ra.max(rb)] = ra.min(rb);
                    }
                }
            }
            let mut fan_vertex: HashMap<usize, usize> = HashMap::new();
            for i in 0..n {
                let r = root(&mut comp, i);
                if r == root(&mut comp, 0) {
                    continue;
                }
                let nv = *fan_vertex.entry(r).or_insert_with(|| self.pool.copy(v));
                for (p, end) in [corners[i].0, corners[i].1] {
                    if end {
                        pieces[p].v1 = nv;
                    } else {
                        pieces[p].v0 = nv;
                    }
                }
            }
        }
    }

    /// The uses `us` of piece `p` paired into solid wedges (indices into `us`), or None when
    /// the faces round it cannot be paired consistently.
    fn radial_pairs(&self, kept: &[SubFace], p: &Piece, us: &[(usize, usize, usize)]) -> Option<Vec<(usize, usize)>> {
        let m = us.len();
        if m % 2 != 0 {
            return None;
        }
        let tm = 0.5 * (p.t0 + p.t1);
        let at = p.curve.eval(tm);
        let t = p.curve.deriv(tm).normalized();
        let e1 = t.any_perpendicular().normalized();
        let e2 = t.cross(e1);
        // A step into each face, on its surface: faces leaving the piece in one direction
        // (tangent there) are told apart by how they curve away.
        let step = (0.02f64).min(0.25 * at.distance(p.curve.eval(p.t0)).max(1e-3));
        // (angle round t, material on the side of increasing angle, forward)
        let mut rad: Vec<(f64, bool, bool)> = Vec::with_capacity(m);
        for &(k, li, i) in us {
            let s = &kept[k];
            let h = &s.loops[li][i];
            let surf = &self.faces[s.gi].surf;
            let uv = h.pc.eval(tm);
            let n = if s.sense { surf.normal(uv.x, uv.y) } else { -surf.normal(uv.x, uv.y) };
            let d = n.cross(if h.fwd { t } else { -t });
            let q = at + d * step;
            let uq = surf.project(q);
            let w = surf.eval(uq.x, uq.y) - at;
            let w = w - t * t.dot(w);
            if w.length() < 1e-9 || d.length() < 0.5 {
                return None;
            }
            let w = w.normalized();
            rad.push((w.dot(e2).datan2(w.dot(e1)), t.cross(w).dot(-n) > 0.0, h.fwd));
        }
        let mut order: Vec<usize> = (0..m).collect();
        order.sort_by(|&x, &y| rad[x].0.total_cmp(&rad[y].0));
        if self.debug {
            for &x in &order {
                let (k, _, _) = us[x];
                eprintln!("radial at {at:?}: {} angle {:.9} material+ {} fwd {}", self.faces[kept[k].gi].tag, rad[x].0, rad[x].1, rad[x].2);
            }
        }
        let partner = |a: usize| -> usize {
            let x = order[a];
            if rad[x].1 { (a + 1) % m } else { (a + m - 1) % m }
        };
        let mut pairs = Vec::new();
        for a in 0..m {
            let b = partner(a);
            if partner(b) != a {
                return None;
            }
            let (x, y) = (order[a], order[b]);
            if rad[x].2 == rad[y].2 {
                return None;
            }
            // Faces of different wedges in one direction: which wedge is which is not clear.
            let c = if rad[x].1 { (a + m - 1) % m } else { (a + 1) % m };
            let gap = (rad[x].0 - rad[order[c]].0).abs();
            if gap < 1e-9 || (TAU - gap).abs() < 1e-9 {
                return None;
            }
            if x < y {
                pairs.push((x, y));
            }
        }
        (pairs.len() * 2 == m).then_some(pairs)
    }

    /// Edges lying inside a kept face they do not bound (a wall of zero thickness along
    /// each): (piece, the face's global index).
    fn edges_on_faces(&self, kept: &[SubFace], pieces: &[Piece]) -> Vec<(usize, usize)> {
        let mut found: Vec<(usize, usize)> = Vec::new();
        let mut used: Vec<usize> = kept
            .iter()
            .flat_map(|s| s.loops.iter().flatten().map(|h| h.piece))
            .collect();
        used.sort_unstable();
        used.dedup();
        // The used pieces by the x of their middles, so each face looks only at those in its box.
        let mut by_x: Vec<(f64, usize)> = used.iter().map(|&p| (pieces[p].mid().x, p)).collect();
        by_x.sort_by(|a, b| a.0.total_cmp(&b.0));
        // (Each used piece bounds a kept face, so every one's box is asked for; and each face
        // is looked at on its own: both are shared out, the finds kept in the faces' order.)
        let piece_bounds: Vec<(Vec3, Vec3)> = crate::par::map(&used, |&p| pieces[p].curve.bounds(pieces[p].t0, pieces[p].t1));
        let per_face = crate::par::map(kept, |s| {
            let mut found = Vec::new();
            let f = &self.faces[s.gi];
            let mut mine: Vec<usize> = s.loops.iter().flatten().map(|h| h.piece).collect();
            mine.sort_unstable();
            let loops: Vec<UvLoop> = s
                .loops
                .iter()
                .map(|l| {
                    l.iter()
                        .map(|h| {
                            let (a, b) = pieces[h.piece].range(h.fwd);
                            (h.pc.clone(), a, b)
                        })
                        .collect()
                })
                .collect();
            let loops = crate::uvpoly::close_singular_gaps(loops, &f.surf);
            let poly = FacePoly::new(&loops, &f.surf);
            let cache = std::cell::OnceCell::new();
            let (mut lo, mut hi) = (
                v3(f64::INFINITY, f64::INFINITY, f64::INFINITY),
                v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
            );
            for &p in &mine {
                let (a, b) = piece_bounds[used.binary_search(&p).expect("a piece of a kept face")];
                lo = lo.min(a);
                hi = hi.max(b);
            }
            let first = by_x.partition_point(|&(x, _)| x < lo.x - TOL);
            for &(_, p) in by_x[first..].iter().take_while(|&&(x, _)| x <= hi.x + TOL) {
                if mine.binary_search(&p).is_ok() {
                    continue;
                }
                let m = pieces[p].mid();
                if m.x < lo.x - TOL
                    || m.y < lo.y - TOL
                    || m.z < lo.z - TOL
                    || m.x > hi.x + TOL
                    || m.y > hi.y + TOL
                    || m.z > hi.z + TOL
                {
                    continue;
                }
                let uv = poly.unwrap_u(&f.surf, f.surf.project(m));
                if f.surf.eval(uv.x, uv.y).distance(m) > TOL {
                    continue;
                }
                if poly.boundary_distance(uv) > 10.0 * TOL
                    && crate::uvpoly::loops_contain_cached(&loops, cache.get_or_init(|| crate::uvpoly::contain_cache(&loops)), uv) == Some(true)
                    // (Not one that runs along the face's own edge: a crease that leaves an
                    // edge tangent to it stays within the tolerance of it for a stretch, and
                    // the sampled outline does not tell the two apart.)
                    && !mine.iter().any(|&q| dist_to_edge(&pieces[q].curve, pieces[q].t0, pieces[q].t1, m) <= TOL)
                {
                    found.push((p, s.gi));
                }
            }
            found
        });
        found.extend(per_face.into_iter().flatten());
        found
    }

    fn build(&self, kept: &[SubFace], pieces: &[Piece]) -> Body {
        // Shells: faces connected through shared pieces.
        let n = kept.len();
        let mut comp: Vec<usize> = (0..n).collect();
        let mut first_use: HashMap<usize, usize> = HashMap::new();
        fn root(c: &mut [usize], i: usize) -> usize {
            let mut r = i;
            while c[r] != r {
                r = c[r];
            }
            c[i] = r;
            r
        }
        for (k, s) in kept.iter().enumerate() {
            for h in s.loops.iter().flatten() {
                if let Some(&j) = first_use.get(&h.piece) {
                    let (a, b) = (root(&mut comp, k), root(&mut comp, j));
                    if a != b {
                        comp[a.max(b)] = a.min(b);
                    }
                } else {
                    first_use.insert(h.piece, k);
                }
            }
        }
        let mut body = Body::default();
        // Room for all of it at once: the lists are long, and growing one copies it.
        body.faces.reserve(kept.len());
        body.loops.reserve(kept.iter().map(|s| s.loops.len()).sum());
        body.coedges.reserve(kept.iter().flat_map(|s| &s.loops).map(Vec::len).sum());
        body.edges.reserve(first_use.len());
        let mut shell_of: HashMap<usize, crate::topo::ShellId> = HashMap::new();
        let mut surf_map: HashMap<(usize, SurfId), SurfId> = HashMap::new();
        let mut vmap: HashMap<usize, VertexId> = HashMap::with_capacity(first_use.len());
        let mut emap: HashMap<usize, EdgeId> = HashMap::with_capacity(first_use.len());
        for (k, s) in kept.iter().enumerate() {
            let r = root(&mut comp, k);
            let shell = *shell_of.entry(r).or_insert_with(|| body.add_shell());
            let f = &self.faces[s.gi];
            let sid = *surf_map
                .entry((f.side, f.surf_id))
                .or_insert_with(|| body.add_surface(self.surfaces[f.side][f.surf_id.ix()].clone()));
            let mut loops = Vec::with_capacity(s.loops.len());
            for l in &s.loops {
                let mut uses = Vec::with_capacity(l.len());
                for h in l {
                    let p = &pieces[h.piece];
                    let e = match emap.get(&h.piece) {
                        Some(&e) => e,
                        None => {
                            let mut vid = |i: usize, body: &mut Body| {
                                *vmap.entry(i).or_insert_with(|| {
                                    let v = body.add_vertex(self.pool.pts[i]);
                                    body.vertices[v.ix()].tol = self.pool.tol[i];
                                    v
                                })
                            };
                            let a = vid(p.v0, &mut body);
                            let b = vid(p.v1, &mut body);
                            let e = body.add_edge(p.curve.clone(), p.t0, p.t1, a, b);
                            body.edges[e.ix()].tol = p.tol;
                            emap.insert(h.piece, e);
                            e
                        }
                    };
                    uses.push((e, h.fwd, h.pc.clone()));
                }
                loops.push(uses);
            }
            let fid = body.add_face(shell, sid, s.sense, f.tag.clone(), loops);
            body.faces[fid.ix()].merged = s.merged.clone();
        }
        edge_tolerances(&mut body);
        body
    }
}

/// Each edge's local tolerance made to cover how far its pcurves lie from it (Parasolid's
/// tolerant edges): a pcurve by projection is exact only to the accuracy of the curve and
/// surface it projects between (a fitted curve's or surface's own tolerance, `Spline*::tol`),
/// which is what the projection accepts (`march::pcurve_projected_in`). The edge's tolerance
/// grows to the gap measured, never past that accuracy: a pcurve further off still fails the
/// checker. Exact pcurves (lines and circles in (u, v)) are not measured.
fn edge_tolerances(b: &mut Body) {
    // The checker samples 7 points per coedge; these include them.
    const N: usize = 24;
    let accuracy = |c: &Curve, s: &Surface| -> f64 {
        let ct = match c {
            Curve::Spline(sp) => sp.tol,
            _ => 0.0,
        };
        let st = match s {
            Surface::Spline(sp) => sp.tol,
            _ => 0.0,
        };
        tol::LINEAR + 2.0 * ct + 2.0 * st
    };
    for ci in 0..b.coedges.len() {
        let c = &b.coedges[ci];
        if !matches!(c.pcurve, PCurve::OnSurface { .. }) {
            continue;
        }
        let e = &b.edges[c.edge.ix()];
        let s = b.surface_of(b.face_of_coedge(crate::topo::CoedgeId(ci as u32)));
        let allowed = accuracy(&e.curve, s).max(e.tol);
        // Nothing could grow (exact curve and surface): not measured.
        if allowed <= e.tol {
            continue;
        }
        let mut worst: f64 = 0.0;
        for k in 0..=N {
            let t = e.t0 + (e.t1 - e.t0) * k as f64 / N as f64;
            let uv = c.pcurve.eval(t);
            worst = worst.max(s.eval(uv.x, uv.y).distance(e.curve.eval(t)));
        }
        if worst > e.tol && worst <= allowed {
            let grown = (1.25 * worst).min(allowed);
            let ei = c.edge.ix();
            b.edges[ei].tol = grown;
        }
    }
}

/// A vertex whose face corners form more than one fan: solids touching at a point.
fn non_manifold_vertex(kept: &[SubFace], pieces: &[Piece]) -> Option<usize> {
    non_manifold_vertices(kept, pieces, true).pop()
}

/// Every such vertex, or just the `first`.
fn non_manifold_vertices(kept: &[SubFace], pieces: &[Piece], first: bool) -> Vec<usize> {
    // Corners: (vertex, incoming edge end, outgoing edge end) of every loop, an edge end
    // being a piece and which of its ends (a closed piece, a rim round from a vertex back to
    // it, has both at that vertex). Corners at one vertex that share an edge end are
    // neighbours across that edge.
    let mut at: HashMap<usize, Vec<((usize, bool), (usize, bool))>> = HashMap::new();
    for l in kept.iter().flat_map(|s| s.loops.iter()) {
        for k in 0..l.len() {
            let (hi, ho) = (&l[k], &l[(k + 1) % l.len()]);
            let v = pieces[hi.piece].ends(hi.fwd).1;
            at.entry(v).or_default().push(((hi.piece, hi.fwd), (ho.piece, !ho.fwd)));
        }
    }
    let mut vs: Vec<_> = at.into_iter().collect();
    vs.sort_by_key(|(v, _)| *v);
    let mut found = Vec::new();
    for (v, corners) in vs {
        let n = corners.len();
        let mut comp: Vec<usize> = (0..n).collect();
        fn root(c: &mut [usize], i: usize) -> usize {
            let mut r = i;
            while c[r] != r {
                r = c[r];
            }
            c[i] = r;
            r
        }
        for a in 0..n {
            for b in a + 1..n {
                let (ca, cb) = (corners[a], corners[b]);
                if ca.0 == cb.0 || ca.0 == cb.1 || ca.1 == cb.0 || ca.1 == cb.1 {
                    let (ra, rb) = (root(&mut comp, a), root(&mut comp, b));
                    comp[ra.max(rb)] = ra.min(rb);
                }
            }
        }
        let fans = (0..n).filter(|&i| root(&mut comp, i) == i).count();
        if fans > 1 {
            found.push(v);
            if first {
                break;
            }
        }
    }
    found
}

fn clean(x: f64) -> f64 {
    if x.abs() < 5e-4 { 0.0 } else { x }
}

fn reversed(mut s: SubFace) -> SubFace {
    s.sense = !s.sense;
    for l in &mut s.loops {
        l.reverse();
        for h in l.iter_mut() {
            h.fwd = !h.fwd;
        }
    }
    s
}

/// Two pieces between the same vertices are one edge where each runs within the other's
/// tube (the wider of their local tolerances).
fn same_piece(a: &Piece, b: &Piece) -> bool {
    let tol = a.tol.max(b.tol);
    [1.0 / 3.0, 2.0 / 3.0].iter().all(|&f| {
        let p = a.curve.eval(a.t0 + (a.t1 - a.t0) * f);
        dist_to_edge(&b.curve, b.t0, b.t1, p) <= tol
    })
}

fn pcurve_of(p: &Piece, s: &Surface, hint: Vec2) -> Option<PCurve> {
    let tm = (p.t0 + p.t1) / 2.0;
    if let Some(pc) = iso_pcurve(p, s, hint) {
        return Some(pc);
    }
    let exact = if matches!(p.curve, Curve::Spline(_)) || matches!(s, Surface::Spline(_)) {
        crate::march::pcurve_projected_in(&p.curve, s, tm, hint, Some((p.t0, p.t1)))
    } else {
        intersect::pcurve_for(&p.curve, s, tm, hint)
    };
    exact.or_else(|| {
        // No exact form (a piece shared by two curves that agree within tolerance, say a short
        // run where a curve grazes a surface): project it, if it does lie on the surface.
        // Within the piece's tube: its local tolerance, which the result edge keeps.
        let on = (0..=8).all(|k| {
            let q = p.curve.eval(p.t0 + (p.t1 - p.t0) * k as f64 / 8.0);
            let uv = s.project(q);
            s.eval(uv.x, uv.y).distance(q) <= p.tol
        });
        if !on {
            return None;
        }
        let mut uv = s.project(p.curve.eval(tm));
        if s.u_period().is_some() {
            uv.x += ((hint.x - uv.x) / TAU).round() * TAU;
        }
        if s.v_period().is_some() {
            uv.y += ((hint.y - uv.y) / TAU).round() * TAU;
        }
        Some(PCurve::OnSurface { curve: p.curve.clone(), surf: s.clone(), t_c: tm, uv_c: uv, slope: 0.0, vslope: 0.0, track: None })
    })
}

/// An iso-line of a spline face (a sweep's edge along its path, or across it), whose
/// parameter is the face's own: a straight pcurve, exact, instead of a projection.
fn iso_pcurve(p: &Piece, s: &Surface, hint: Vec2) -> Option<PCurve> {
    let (Surface::Spline(sp), Curve::Spline(_)) = (s, &p.curve) else { return None };
    // Off the quarter points too: a curve near an iso-line (an offset's rim) can meet it
    // exactly at the quarters of a symmetric face.
    let ts: Vec<f64> = [0.0, 0.13, 0.25, 0.37, 0.5, 0.61, 0.75, 0.89, 1.0].iter().map(|k| p.t0 + (p.t1 - p.t0) * k).collect();
    let uvs: Vec<Vec2> = ts.iter().map(|&t| s.project(p.curve.eval(t))).collect();
    let on = ts.iter().zip(&uvs).all(|(&t, uv)| s.eval(uv.x, uv.y).distance(p.curve.eval(t)) <= 1e-9);
    if !on {
        return None;
    }
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * (1.0 + a.abs());
    let periodic = |x: f64, h: f64, per: Option<f64>| match per {
        Some(per) => x + ((h - x) / per).round() * per,
        None => x,
    };
    // (On a closed face's seam the projection lands on either side of it, a whole turn apart.)
    if uvs.iter().zip(&ts).all(|(uv, &t)| close(periodic(uv.x, uvs[0].x, s.u_period()), uvs[0].x) && close(uv.y, t)) {
        let u = periodic(uvs[0].x, hint.x, s.u_period());
        let tm = 0.5 * (p.t0 + p.t1);
        let shift = s.v_period().map_or(0.0, |per| ((hint.y - tm) / per).round() * per);
        return Some(PCurve::Line { origin: v2(u, shift), dir: v2(0.0, 1.0) });
    }
    if uvs.iter().zip(&ts).all(|(uv, &t)| close(uv.y, uvs[0].y) && close(uv.x, t)) && !sp.closed_u {
        return Some(PCurve::Line { origin: v2(0.0, uvs[0].y), dir: v2(1.0, 0.0) });
    }
    // Round a closed direction (a sweep's start or end rim): u = t, give or take periods,
    // taken in the hint's period.
    if let Some(per) = s.u_period()
        && uvs.iter().zip(&ts).all(|(uv, &t)| close(uv.y, uvs[0].y) && close(periodic(uv.x, t, Some(per)), t))
    {
        let tm = 0.5 * (p.t0 + p.t1);
        let shift = ((hint.x - tm) / per).round() * per;
        return Some(PCurve::Line { origin: v2(shift, periodic(uvs[0].y, hint.y, s.v_period())), dir: v2(1.0, 0.0) });
    }
    None
}

/// A box round curve `c` over [t0, t1], cheap for section curves (sampled, grown by the
/// longest chord), with a little room.
fn quick_box(c: &Curve, t0: f64, t1: f64) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = match c {
        Curve::Section(sec) => {
            const N: usize = 96;
            let (mut lo, mut hi) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
            let mut prev: Option<Vec3> = None;
            let mut chord: f64 = 0.0;
            let mut ts: Vec<f64> = (0..=N).map(|k| t0 + (t1 - t0) * k as f64 / N as f64).collect();
            // A plane's section of a torus defined over a window of angles narrower than the
            // steps (the plane along the axis, near it: the curve runs round the tube while
            // the angle hardly moves) would show only its ends: sample between them too.
            if sec.tube > 0.0 {
                let step = (t1 - t0).abs() / N as f64;
                let (a, b) = (t0.min(t1), t0.max(t1));
                let mut br: Vec<f64> = intersect::section_breaks(sec).into_iter().flat_map(|x| [x - TAU, x, x + TAU]).filter(|x| *x >= a && *x <= b).collect();
                br.sort_by(f64::total_cmp);
                for w in br.windows(2) {
                    if w[1] - w[0] < 4.0 * step && sec.disc(0.5 * (w[0] + w[1])) >= 0.0 {
                        ts.extend((1..16).map(|k| w[0] + (w[1] - w[0]) * k as f64 / 16.0));
                    }
                }
                if t1 >= t0 { ts.sort_by(f64::total_cmp) } else { ts.sort_by(|x, y| y.total_cmp(x)) }
            }
            for t in ts {
                let p = c.eval(t);
                if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
                    prev = None;
                    continue;
                }
                if let Some(q) = prev {
                    chord = chord.max(q.distance(p));
                }
                prev = Some(p);
                lo = lo.min(p);
                hi = hi.max(p);
            }
            if !lo.x.is_finite() {
                return (v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), v3(f64::INFINITY, f64::INFINITY, f64::INFINITY));
            }
            let g = v3(chord, chord, chord);
            (lo - g, hi + g)
        }
        _ => c.bounds(t0, t1),
    };
    let g = v3(1e-4, 1e-4, 1e-4);
    lo = lo - g;
    hi = hi + g;
    (lo, hi)
}

fn boxes_meet(a: &(Vec3, Vec3), b: &(Vec3, Vec3)) -> bool {
    a.0.x <= b.1.x && b.0.x <= a.1.x && a.0.y <= b.1.y && b.0.y <= a.1.y && a.0.z <= b.1.z && b.0.z <= a.1.z
}

/// Whether the two surfaces are of kinds that meet in a [`Curve::Section`] or in several curves
/// (never one surface: those are told apart by `intersect::surfaces`).
fn costly(a: &Surface, b: &Surface) -> bool {
    use Surface::{Cone, Cylinder, Plane, Sphere, Torus};
    matches!(
        (a, b),
        (Cylinder { .. } | Cone { .. } | Plane { .. }, Torus { .. })
            | (Torus { .. }, Cylinder { .. } | Cone { .. } | Plane { .. })
            | (Cylinder { .. }, Cone { .. } | Sphere { .. })
            | (Cone { .. } | Sphere { .. }, Cylinder { .. })
            | (Cone { .. }, Sphere { .. })
            | (Sphere { .. }, Cone { .. })
    ) || match (a, b) {
        // (Round one axis, they may be one surface.)
        (Cylinder { frame: f, .. }, Cylinder { frame: g, .. }) | (Cone { frame: f, .. }, Cone { frame: g, .. }) => f.z.cross(g.z).length() > 1e-6,
        _ => false,
    }
}

/// The stretch of a line inside a box, as the box of that stretch; `None` when it misses it.
fn in_box(origin: Vec3, dir: Vec3, b: &(Vec3, Vec3)) -> Option<(Vec3, Vec3)> {
    let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
    for (o, d, lo, hi) in [(origin.x, dir.x, b.0.x, b.1.x), (origin.y, dir.y, b.0.y, b.1.y), (origin.z, dir.z, b.0.z, b.1.z)] {
        if d.abs() < 1e-12 {
            if o < lo - 1e-6 || o > hi + 1e-6 {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo - o) / d, (hi - o) / d);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
    }
    if t0 > t1 + 1e-6 || !(t0.is_finite() && t1.is_finite()) {
        return if t0 > t1 + 1e-6 { None } else { Some(*b) };
    }
    let (p, q) = (origin + dir * t0, origin + dir * t1);
    let g = v3(1e-4, 1e-4, 1e-4);
    Some((p.min(q) - g, p.max(q) + g))
}

/// The stretch of the edge `e` that marched curve `c` runs along, if there is one: a flat face
/// in the plane of a loft's seam, covering part of it. (Along it the two cross again and again
/// within round-off, and mean nothing by it.)
fn shared_stretch(c: &Curve, (e, e0, e1): (&Curve, f64, f64)) -> Option<(f64, f64)> {
    let Curve::Spline(sp) = c else { return None };
    if sp.closed {
        return None;
    }
    let (d0, d1) = sp.domain();
    // The shared stretch runs between the ends of either that lie on the other, on `e`.
    let mut ends: Vec<f64> = [e0, e1].into_iter().filter(|&t| {
        let p = e.eval(t);
        !c.clear_of(p, TOL) && c.eval(c.project(p)).distance(p) <= TOL
    }).collect();
    for p in [c.eval(d0), c.eval(d1)] {
        if !e.clear_of(p, TOL)
            && let Some(t) = rep_in(e, e.project(p), e0, e1, param_eps(e))
            && e.eval(t).distance(p) <= TOL
        {
            ends.push(t);
        }
    }
    let lo = ends.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = ends.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    // (Curves that only graze stay within the tolerance for a while too, with a radius of a
    // metre for 0.3 mm; over a short stretch they must agree better than that.)
    let long = if lo < hi { e.eval(lo).distance(e.eval(hi)) } else { 0.0 };
    let near = if long > 1.0 { TOL } else { 0.1 * TOL };
    let one = long > 0.05
        && (1..16).all(|k| {
            let p = e.eval(lo + (hi - lo) * k as f64 / 16.0);
            c.eval(c.project(p)).distance(p) <= near
        });
    one.then_some((lo, hi))
}

/// The cylinders a bent tube's face is where a cylinder of its size crosses it, each with that
/// cylinder (`straight_tube::crossing_tubes`).
fn straight_tubes(fa: &FaceData, fb: &FaceData) -> Option<Vec<(Surface, Surface)>> {
    let near = (fa.lo.max(fb.lo), fa.hi.min(fb.hi));
    let (sp, other) = match (&fa.surf, &fb.surf) {
        (Surface::Spline(sp), other) | (other, Surface::Spline(sp)) => (sp, other),
        _ => return None,
    };
    let tubes = crate::straight_tube::crossing_tubes(sp, other, near)?;
    (!tubes.is_empty()).then(|| tubes.into_iter().map(|t| (t, other.clone())).collect())
}

/// Free-form edges of the flat one of two faces that lie on the other's surface, as far as it goes.
fn rims_on(fa: &FaceData, fb: &FaceData) -> Option<Vec<Curve>> {
    let (flat, other) = match (&fa.surf, &fb.surf) {
        (Surface::Plane { .. }, Surface::Plane { .. }) => return None,
        (Surface::Plane { .. }, _) => (fa, fb),
        (_, Surface::Plane { .. }) => (fb, fa),
        _ => return None,
    };
    let on = |p: Vec3| {
        let q = other.surf.project(p);
        other.surf.eval(q.x, q.y).distance(p) <= TOL
    };
    let rims: Vec<Curve> = flat
        .edges
        .iter()
        .filter(|(c, t0, t1)| matches!(c, Curve::Spline(_)) && (0..24).filter(|&i| on(c.eval(t0 + (t1 - t0) * (i as f64 + 0.5) / 24.0))).count() >= 6)
        .map(|e| e.0.clone())
        .collect();
    (!rims.is_empty()).then_some(rims)
}

/// Intervals of curve `c` lying on both faces.
fn trim(c: &Curve, fa: &FaceData, fb: &FaceData) -> Vec<(f64, f64)> {
    trim_with(c, fa, fb, false).0
}

/// `trim`, or (`whole`) leaving out the crossings with an edge along a stretch the two share;
/// and whether there was such a stretch.
fn trim_with(c: &Curve, fa: &FaceData, fb: &FaceData, whole: bool) -> (Vec<(f64, f64)>, bool) {
    let mut stretch = false;
    let mut ts = Vec::new();
    // Breaks where the curve grazes an edge: placed badly along the curve (a curve tangent
    // to an edge meets it within round-off of the surfaces over a long stretch).
    let mut grazing: Vec<(f64, &(Curve, f64, f64))> = Vec::new();
    // Breaks that are well placed whatever grazes there too: where the curve crosses an edge
    // squarely, and where it ends.
    let mut square: Vec<f64> = Vec::new();
    // The pieces kept lie on both faces, so within both faces' boxes: an edge outside
    // either can only split the curve where it is off a face, and the pieces there are
    // dropped whether split or not.
    let mut sure: Option<(Vec3, Vec3)> = None;
    for f in [fa, fb] {
        if let Some((lo, hi)) = f.sure_box() {
            sure = Some(match sure {
                Some((l, h)) => (l.max(lo), h.min(hi)),
                None => (lo, hi),
            });
        }
    }
    let cbox = match c {
        Curve::Section(sec) => Some(intersect::section_box(sec, || quick_box(c, 0.0, TAU))),
        Curve::Spline(sp) => {
            let (lo, hi) = sp.hull_box();
            let g = v3(1e-4, 1e-4, 1e-4);
            Some((lo - g, hi + g))
        }
        Curve::Circle { .. } => {
            let (lo, hi) = c.bounds(0.0, TAU);
            let g = v3(1e-4, 1e-4, 1e-4);
            Some((lo - g, hi + g))
        }
        &Curve::Line { origin, dir } => match &sure {
            // (It leaves the box once: past there it is on neither face.)
            Some(sb) => match in_box(origin, dir, sb) {
                Some(b) => Some(b),
                None => return (Vec::new(), false),
            },
            None => None,
        },
    };
    // A curve that keeps out of the faces' common box has no piece on both.
    if let (Some(cb), Some(sb)) = (&cbox, &sure)
        && !boxes_meet(cb, sb)
    {
        return (Vec::new(), false);
    }
    for f in [fa, fb] {
        for (k, (edge, eb)) in f.edges.iter().zip(f.edge_boxes()).enumerate() {
            let (ec, e0, e1) = (&edge.0, edge.1, edge.2);
            if let Some(cb) = &cbox
                && !boxes_meet(cb, eb)
            {
                continue;
            }
            if let Some(sb) = &sure
                && !boxes_meet(sb, eb)
            {
                continue;
            }
            // A section running along the edge (faces meeting at an edge of one of them)
            // meets it everywhere: only its ends split it.
            let along = matches!(c, Curve::Spline(_))
                && [0.2, 0.5, 0.8].iter().all(|k| {
                    let p = ec.eval(e0 + (e1 - e0) * k);
                    !c.clear_of(p, TOL) && c.eval(c.project(p)).distance(p) <= TOL
                });
            // (Along part of it, the same goes for that part.)
            let shared = if along || !whole { None } else { shared_stretch(c, (ec, e0, e1)) };
            stretch |= shared.is_some();
            let before = ts.len();
            for (s, t) in if along { Vec::new() } else { intersect::curves_near(c, ec, eb) } {
                if let Some(t) = rep_in(ec, t, e0, e1, param_eps(ec)) {
                    if shared.is_some_and(|(lo, hi)| t > lo && t < hi) {
                        continue;
                    }
                    ts.push(s);
                    // How squarely the curve crosses the edge there (0: grazing).
                    let cross = c.deriv(s).try_normalized().zip(ec.deriv(t).try_normalized()).map_or(1.0, |(a, b)| a.cross(b).length());
                    if cross < GRAZING {
                        grazing.push((s, edge));
                    } else {
                        square.push(s);
                    }
                }
            }
            for p in [ec.eval(e0), ec.eval(e1)] {
                if c.clear_of(p, TOL) {
                    continue;
                }
                let s = c.project(p);
                if c.eval(s).distance(p) <= TOL {
                    ts.push(s);
                }
            }
            if !along && let Some(&(_, tol)) = f.loose.iter().find(|l| l.0 == k) {
                for s in passes(c, (ec, e0, e1), tol) {
                    // (Not where they were found to meet already.)
                    if ts[before..].iter().all(|&t| c.eval(t).distance(c.eval(s)) > 4.0 * tol) {
                        ts.push(s);
                    }
                }
            }
        }
    }
    if let Curve::Section(sec) = c {
        ts.extend(intersect::section_breaks(sec));
    }
    if let Curve::Spline(sp) = c
        && !sp.closed
    {
        let (d0, d1) = sp.domain();
        ts.push(d0);
        ts.push(d1);
        square.push(d0);
        square.push(d1);
        ts.retain(|&t| t >= d0 - 1e-12 && t <= d1 + 1e-12);
    }
    let periodic = c.is_periodic();
    if periodic {
        for t in &mut ts {
            *t = t.rem_euclid(TAU);
        }
    }
    ts.sort_by(f64::total_cmp);
    let eps = param_eps(c) * 0.01;
    ts.dedup_by(|a, b| (*a - *b).abs() <= eps);
    // A grazing break next to a square one is the same point, badly placed: the square one
    // stands (the piece between them would be a sliver of the march's error).
    if !grazing.is_empty() && ts.len() > 1 {
        let is_grazing = |t: f64| grazing.iter().any(|g| (g.0 - t).abs() <= eps) && !square.iter().any(|&g| (g - t).abs() <= eps);
        let mut keep = vec![true; ts.len()];
        for k in 0..ts.len() {
            if !is_grazing(ts[k]) {
                continue;
            }
            // (Curves that leave each other gently keep within the tolerance for as long as they
            // bend alike, 4 um for a round of 8 mm: on the edge all the way from one break to
            // the other, they are one. Where a formula gives the crossings they are well placed.)
            let on_the_way = |a: f64, b: f64| {
                grazing.iter().filter(|g| (g.0 - ts[k]).abs() <= eps && searched(c, &g.1.0)).any(|(_, (e, e0, e1))| (0..=4).all(|i| dist_to_edge(e, *e0, *e1, c.eval(a + (b - a) * i as f64 / 4.0)) <= TOL))
            };
            // (There may be several such on the way.)
            let beside = [(0..k).rev().find(|&j| !is_grazing(ts[j])), (k + 1..ts.len()).find(|&j| !is_grazing(ts[j]))];
            let near_square = beside.into_iter().flatten().any(|j| {
                let gap = c.eval(ts[j]).distance(c.eval(ts[k]));
                gap <= GRAZING_GAP || gap <= GRAZING_RUN && on_the_way(ts[k], ts[j])
            });
            if near_square {
                keep[k] = false;
            }
        }
        let mut k = 0;
        ts.retain(|_| {
            k += 1;
            keep[k - 1]
        });
    }
    if periodic && ts.len() > 1 && (ts[0] + TAU - ts[ts.len() - 1]).abs() <= eps {
        ts.pop();
    }
    let mut intervals = Vec::new();
    if periodic {
        if ts.is_empty() {
            intervals.push((0.0, TAU));
        } else {
            for k in 0..ts.len() {
                let t0 = ts[k];
                let t1 = if k + 1 < ts.len() {
                    ts[k + 1]
                } else {
                    ts[0] + TAU
                };
                intervals.push((t0, t1));
            }
        }
    } else {
        for w in ts.windows(2) {
            intervals.push((w[0], w[1]));
        }
    }
    let scale = c.scale();
    let kept = intervals
        .into_iter()
        .filter(|&(t0, t1)| {
            // A section moves fast in t next to a turn (as the square root): a piece 1e-6
            // rad long there can be 0.01 mm long, so its points decide.
            let short = if matches!(c, Curve::Section(_)) {
                let (p0, pm, p1) = (c.eval(t0), c.eval((t0 + t1) / 2.0), c.eval(t1));
                p0.distance(pm) + pm.distance(p1) <= TOL
            } else {
                (t1 - t0) * scale <= TOL
            };
            if short {
                return false;
            }
            if let Curve::Section(sec) = c
                && sec.branch != 0
                && sec.disc((t0 + t1) / 2.0) < 0.0
            {
                return false; // where the section does not exist
            }
            let m = c.eval((t0 + t1) / 2.0);
            fa.contains(m) && fb.contains(m)
        })
        .collect();
    (kept, stretch)
}

/// Whether `p` is inside the body of `faces` by the side of its nearest face it lies on:
/// only where that face's nearest point is well inside it and `p` is off its surface by
/// more than round-off but within tolerance (the only case the ray test cannot decide).
fn side_of_nearest(faces: &[FaceData], p: Vec3) -> Option<bool> {
    let mut best: Option<(f64, Vec3, &FaceData)> = None;
    for g in faces {
        let uv = g.surf.project(p);
        let q = g.surf.eval(uv.x, uv.y);
        let d = q.distance(p);
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, q, g));
        }
    }
    let (d, q, g) = best?;
    if d > TOL || d < 1e-14 * (1.0 + p.length()) || !g.contains(q) || g.boundary_distance(q) <= 10.0 * TOL {
        return None;
    }
    Some((p - q).dot(g.outward_normal(q)) < 0.0)
}

/// Whether two flat faces lie in one plane as far as the resolution goes, though their planes are
/// turned a hair (two walls at an angle worked out with `3.14159265`): each face's edges are
/// within `TOL` of the other's plane.
fn one_plane(fa: &FaceData, fb: &FaceData) -> bool {
    let (Surface::Plane { frame: a }, Surface::Plane { frame: b }) = (&fa.surf, &fb.surf) else { return false };
    a.z.cross(b.z).length() < 1e-7
        && [(fa, b), (fb, a)].iter().all(|(f, g)| f.edges.iter().all(|(c, t0, t1)| (0..=8).all(|k| (c.eval(t0 + (t1 - t0) * k as f64 / 8.0) - g.origin).dot(g.z).abs() <= TOL)))
}

/// Whether two free-form faces lie on each other, though each is a spline of its own: two
/// stretches of one helix, fitted apart, differ by 1e-8 mm. Where one face's edges run over the
/// other's inside, they are on it (within `TOL`, and facing the same way or the opposite way)
/// everywhere, over an area and not along a line alone.
fn one_over_the_other(fa: &FaceData, fb: &FaceData) -> bool {
    if !matches!((&fa.surf, &fb.surf), (Surface::Spline(_), Surface::Spline(_))) {
        return false;
    }
    let mut on: Vec<Vec3> = Vec::new();
    // (In a strip so thin that all of it is beside an edge.)
    let mut edgy: Vec<Vec3> = Vec::new();
    for (f, g) in [(fa, fb), (fb, fa)] {
        for (c, t0, t1) in &f.edges {
            for k in 0..=16 {
                let p = c.eval(t0 + (t1 - t0) * k as f64 / 16.0);
                let pad = 10.0 * TOL;
                if p.x < g.lo.x - pad || p.y < g.lo.y - pad || p.z < g.lo.z - pad || p.x > g.hi.x + pad || p.y > g.hi.y + pad || p.z > g.hi.z + pad {
                    continue;
                }
                let uv = g.uv(p);
                let q = g.surf.eval(uv.x, uv.y);
                let inside = if g.contains(q) { g.boundary_distance(q) } else { 0.0 };
                if inside <= 10.0 * TOL {
                    if inside > TOL && q.distance(p) <= TOL {
                        edgy.push(p);
                    }
                    continue;
                }
                if q.distance(p) > TOL || f.outward_normal(p).cross(g.outward_normal(q)).length() > 1e-4 {
                    return false;
                }
                on.push(p);
            }
        }
    }
    let thin = on.is_empty();
    if thin {
        on = edgy;
    }
    let Some(&first) = on.first() else { return false };
    let far = on.iter().copied().fold(first, |a, p| if p.distance(first) > a.distance(first) { p } else { a });
    let along = far - first;
    if along.length() <= 0.01 {
        return false;
    }
    // Wider than the resolution; or a strip narrower than that, where the two do not part to the
    // side of it: a line they only touch along (a round and the face it rolls on) they do.
    !thin && on.iter().any(|&p| (p - first).cross(along).length() / along.length() > 0.01) || on.iter().step_by(on.len().div_ceil(3)).all(|&p| one_beside(fa, fb, p, along.normalized()))
}

/// Whether two free-form faces that lie on each other at `p` still do a little to one side of
/// `along` there: one surface, each face with a spline of its own.
fn one_beside(fa: &FaceData, fb: &FaceData, p: Vec3, along: Vec3) -> bool {
    let n = fa.outward_normal(p);
    let Some(out) = n.cross(along).try_normalized() else { return false };
    [1.0, -1.0].iter().any(|side| {
        [0.1, 0.2, 0.3].iter().all(|h| {
            let on = |f: &FaceData, x: Vec3| {
                let uv = f.surf.project(x);
                f.surf.eval(uv.x, uv.y)
            };
            // (Off the edge of its spline the nearest point stays behind.)
            let a = on(fa, p + out * (side * h));
            (a - p).dot(out) * side > 0.9 * h && on(fb, a).distance(a) <= 0.2 * TOL
        })
    })
}

/// Pieces (t0, t1) of `c` split where they pass through any of `pts`.
fn split_at(c: &Curve, pieces: Vec<(f64, f64)>, pts: &[Vec3]) -> Vec<(f64, f64)> {
    if pts.is_empty() {
        return pieces;
    }
    let eps = param_eps(c);
    let mut out = Vec::new();
    for (t0, t1) in pieces {
        let mut ts = vec![t0, t1];
        for &p in pts {
            if !c.clear_of(p, TOL)
                && let Some(t) = rep_in(c, c.project(p), t0, t1, eps)
                && c.eval(t).distance(p) <= TOL
                && (t - t0).abs() > eps
                && (t - t1).abs() > eps
            {
                ts.push(t);
            }
        }
        if t1 >= t0 { ts.sort_by(f64::total_cmp) } else { ts.sort_by(|x, y| y.total_cmp(x)) }
        out.extend(ts.windows(2).map(|w| (w[0], w[1])));
    }
    out
}

/// Whether the crossings of two curves are searched for, not given by a formula: one is a spline.
fn searched(a: &Curve, b: &Curve) -> bool {
    matches!(a, Curve::Spline(_)) || matches!(b, Curve::Spline(_))
}

/// Where edges that graze each other at `s` and `t` end together, if one keeps to the other all
/// the way there: curves that leave a common end alike (a round's end beside the side it is
/// tangent to) meet anywhere along that stretch as well as in the end, which is where they part.
fn parting(c1: &Curve, (s, a0, a1): (f64, f64, f64), c2: &Curve, (t, b0, b1): (f64, f64, f64)) -> Option<Vec3> {
    let cross = c1.deriv(s).try_normalized().zip(c2.deriv(t).try_normalized()).map_or(1.0, |(a, b)| a.cross(b).length());
    if cross >= GRAZING || !searched(c1, c2) {
        return None;
    }
    let here = c1.eval(s);
    [(a0, c2, b0, b1, c1), (a1, c2, b0, b1, c1), (b0, c1, a0, a1, c2), (b1, c1, a0, a1, c2)].into_iter().find_map(|(end, other, o0, o1, own)| {
        let p = own.eval(end);
        let from = if std::ptr::eq(own, c1) { s } else { t };
        // (Of a closed edge the way round may be the other one: then it is not on it.)
        (p.distance(here) <= GRAZING_RUN && (0..=4).all(|i| dist_to_edge(other, o0, o1, own.eval(from + (end - from) * i as f64 / 4.0)) <= TOL)).then_some(p)
    })
}

/// Sine of the angle below which a curve meeting an edge grazes it.
const GRAZING: f64 = 0.05;
/// A grazing break this close (mm) to a square one is taken for it.
const GRAZING_GAP: f64 = 1e-3;
/// And how far at most where the curve keeps to the edge all the way between the two, mm.
const GRAZING_RUN: f64 = 0.1;

/// Sub-faces whose own probe and their patch's reliable member disagreed (`Fuse::settle`):
/// each one a kernel bug. Process-wide; read by the fuzz runners.
static DISAGREE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many classification disagreements (`Fuse::settle`) this process has met: 0 unless the
/// kernel has a bug. Every boolean is checked under `PLOCEUS_CLASSIFY_CHECK=1`, else only those
/// with a sliver to settle.
pub fn classify_disagreements() -> usize {
    DISAGREE.load(std::sync::atomic::Ordering::Relaxed)
}

/// The boxes of one operand's faces in a tree, so that a ray or a box looks only at the faces
/// near it. A node's box holds its children's.
struct FaceTree {
    nodes: Vec<TreeNode>,
    order: Vec<u32>,
    boxes: Vec<(Vec3, Vec3)>,
}

struct TreeNode {
    lo: Vec3,
    hi: Vec3,
    /// The faces under it, in `order`.
    from: u32,
    to: u32,
    /// Its second child (the first follows it); 0 for a leaf.
    second: u32,
}

impl FaceTree {
    fn new(faces: &[FaceData]) -> FaceTree {
        let mut t = FaceTree { nodes: Vec::new(), order: (0..faces.len() as u32).collect(), boxes: faces.iter().map(|f| (f.lo, f.hi)).collect() };
        if !faces.is_empty() {
            t.build(0, faces.len());
        }
        t
    }

    fn build(&mut self, from: usize, to: usize) {
        let (mut lo, mut hi) = self.boxes[self.order[from] as usize];
        for &i in &self.order[from + 1..to] {
            let b = self.boxes[i as usize];
            lo = lo.min(b.0);
            hi = hi.max(b.1);
        }
        let id = self.nodes.len();
        self.nodes.push(TreeNode { lo, hi, from: from as u32, to: to as u32, second: 0 });
        if to - from <= 4 {
            return;
        }
        let e = hi - lo;
        let axis = if e.x >= e.y && e.x >= e.z { 0 } else if e.y >= e.z { 1 } else { 2 };
        let boxes = &self.boxes;
        let mid = |i: u32| boxes[i as usize].0[axis] + boxes[i as usize].1[axis];
        let half = (to - from) / 2;
        self.order[from..to].select_nth_unstable_by(half, |&a, &b| mid(a).total_cmp(&mid(b)));
        self.build(from, from + half);
        self.nodes[id].second = self.nodes.len() as u32;
        self.build(from + half, to);
    }

    fn root_box(&self) -> Option<(Vec3, Vec3)> {
        self.nodes.first().map(|n| (n.lo, n.hi))
    }

    /// Whether any face box in the tree satisfies `meets` (stops on the first hit, zero alloc).
    fn any_overlap(&self, meets: impl Fn(Vec3, Vec3) -> bool) -> bool {
        let mut stack = [0u32; 64];
        let mut n = usize::from(!self.nodes.is_empty());
        while n > 0 {
            n -= 1;
            let k = stack[n] as usize;
            let node = &self.nodes[k];
            if !meets(node.lo, node.hi) {
                continue;
            }
            if node.second == 0 {
                if self.order[node.from as usize..node.to as usize]
                    .iter()
                    .any(|&i| meets(self.boxes[i as usize].0, self.boxes[i as usize].1))
                {
                    return true;
                }
            } else {
                (stack[n], stack[n + 1]) = (node.second, k as u32 + 1);
                n += 2;
            }
        }
        false
    }

    /// The faces whose boxes `meets` takes (a box in a box it takes must not be needed where
    /// the outer one is refused), into `out`.
    fn find(&self, meets: impl Fn(Vec3, Vec3) -> bool, out: &mut Vec<u32>) {
        out.clear();
        let mut stack = [0u32; 64];
        let mut n = usize::from(!self.nodes.is_empty());
        while n > 0 {
            n -= 1;
            let k = stack[n] as usize;
            let node = &self.nodes[k];
            if !meets(node.lo, node.hi) {
                continue;
            }
            if node.second == 0 {
                out.extend(self.order[node.from as usize..node.to as usize].iter().filter(|&&i| meets(self.boxes[i as usize].0, self.boxes[i as usize].1)));
            } else {
                (stack[n], stack[n + 1]) = (node.second, k as u32 + 1);
                n += 2;
            }
        }
    }
}

/// Point-in-solid by a ray against the faces of one body, counting crossings by their sign:
/// leaving the solid (the outward normal along the ray) +1, entering -1. Along a ray from a
/// point of a closed solid the sum is 1 inside and 0 outside; any other sum means a hit was
/// missed or counted twice (a seam, a face boundary the loop test put on both faces), which
/// parity alone would turn silently into the wrong answer: that direction is not trusted and
/// the next one decides. Each crossing's sign is taken only where the ray is clearly not
/// tangent, so it is free of round-off.
fn point_inside(faces: &[FaceData], tree: &FaceTree, p: Vec3) -> Result<bool, KernelError> {
    const DIRS: [[f64; 3]; 7] = [
        [0.5773, 0.6251, 0.5254],
        [-0.3013, 0.8412, 0.4489],
        [0.7013, -0.1234, -0.7021],
        [-0.6132, -0.5521, 0.5649],
        [0.1111, 0.2222, -0.9686],
        [0.9013, 0.4012, 0.1634],
        [-0.2718, -0.9134, -0.3029],
    ];
    let mut hits = Vec::new();
    'dir: for d in DIRS {
        let d = v3(d[0], d[1], d[2]).normalized();
        let mut wind = 0i32;
        // Where the ray misses a face's box (a little grown), it misses the face.
        let meets = |flo: Vec3, fhi: Vec3| {
            let (mut t0, mut t1) = (-1.0f64, f64::INFINITY);
            for (o, dd, lo, hi) in [(p.x, d.x, flo.x, fhi.x), (p.y, d.y, flo.y, fhi.y), (p.z, d.z, flo.z, fhi.z)] {
                let (lo, hi) = (lo - 20.0 * TOL, hi + 20.0 * TOL);
                let (a, b) = ((lo - o) / dd, (hi - o) / dd);
                t0 = t0.max(a.min(b));
                t1 = t1.min(a.max(b));
            }
            !(t1 < t0 || t1 < -TOL)
        };
        // (In any order: a direction is given up at any doubtful face, else the crossings add up.)
        tree.find(meets, &mut hits);
        for f in hits.iter().map(|&k| &faces[k as usize]) {
            for s in intersect::ray_surface(p, d, &f.surf) {
                let q = p + d * s;
                if s <= TOL {
                    if s.abs() <= TOL && f.contains(q) {
                        continue 'dir; // starts on this face: ambiguous
                    }
                    continue;
                }
                if f.boundary_distance(q) <= 10.0 * TOL {
                    continue 'dir; // grazes an edge
                }
                let along = f.outward_normal(q).dot(d);
                if along.abs() < 1e-6 {
                    continue 'dir; // tangent
                }
                // A hit on a sheet of the surface the face's (u, v) do not reach (the inner
                // lemon of a spindle torus, whose points' (u, v) lie half a turn round)
                // projects to another point: not on the face.
                let uv = f.uv(q);
                if f.surf.eval(uv.x, uv.y).distance(q) > 10.0 * TOL {
                    continue;
                }
                match crate::uvpoly::loops_contain_cached(&f.loops, f.cache(), uv) {
                    Some(true) => wind += if along > 0.0 { 1 } else { -1 },
                    Some(false) => {}
                    None => continue 'dir,
                }
            }
        }
        match wind {
            0 => return Ok(false),
            1 => return Ok(true),
            _ => {
                if std::env::var_os("PLOCEUS_BOOL_DEBUG").is_some() {
                    eprintln!("point_inside {p:?}: crossings along {d:?} sum to {wind}: another direction decides");
                }
                continue 'dir;
            }
        }
    }
    Err(KernelError::new(
        "could not decide whether a face is inside the other body",
    )
    .at_stage(crate::FaultOp::Unknown, Stage::ClassifySubface, crate::FaultKind::Unclassified)
    .num("probe directions", 7.0)
    .place(p)
    .hint("two faces lie almost on each other here: move one shape at least 0.01 mm so they clearly meet or clearly overlap (often a size equal to another, such as a wall the same as a radius)"))
}

// ---------------------------------------------------------------------------------------
// Rebuilding faces in (u, v): trace cycles keeping the face on the left.

/// How far a pcurve reaches over [ta, tb] in (u, v), for scaling the short chords that order
/// pieces at a node: the chord between its ends, or for a loop that comes back to where it
/// started (a section touching a seam), how far its middle is.
fn uv_span(pc: &PCurve, ta: f64, tb: f64) -> f64 {
    let (a, b) = (pc.eval(ta), pc.eval(tb));
    let m = pc.eval(0.5 * (ta + tb));
    (b - a).length().max((m - a).length().min((m - b).length())).max(1e-9)
}

/// Why `trace` could not rebuild a face's loops: in words, with the kind and the place (in
/// space and in the face's (u, v)) when there is one.
struct TraceErr {
    why: String,
    kind: crate::FaultKind,
    at: Option<Vec3>,
    uv: Option<Vec2>,
}

impl TraceErr {
    fn new(why: &str) -> TraceErr {
        TraceErr { why: why.to_string(), kind: crate::FaultKind::RebuildFace, at: None, uv: None }
    }
}

fn trace(
    pieces: &[Piece],
    pool: &Pool,
    boundary: &[He],
    interior: &[He],
    sense: bool,
    singular: &dyn Fn(Vec2) -> bool,
    metric: &dyn Fn(Vec2) -> f64,
    debug: bool,
) -> Result<Vec<Vec<Vec<He>>>, TraceErr> {
    let sigma = if sense { 1.0 } else { -1.0 };
    let m = |v: Vec2| v2(sigma * v.x, v.y);

    let mut hes: Vec<He> = boundary.to_vec();
    let mut twin: Vec<Option<usize>> = vec![None; hes.len()];
    for h in interior {
        let i = hes.len();
        hes.push(He { fwd: true, ..h.clone() });
        hes.push(He { fwd: false, ..h.clone() });
        twin.push(Some(i + 1));
        twin.push(Some(i));
    }
    // Nodes: a vertex at one (u, v) position (a seam vertex has two).
    let mut nodes: Vec<(usize, Vec2)> = Vec::new();
    // The nodes of each vertex, in the order made (the first that matches is taken).
    let mut of_vertex: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut node = |vid: usize, uv: Vec2| -> usize {
        // A tolerant vertex (a ball wider than the resolution) spans that much (u, v) round
        // it, at most 1e-3 (near a pole the scale vanishes).
        let reach = if pool.tol[vid] > TOL { (2.0 * pool.tol[vid] / metric(uv).max(1e-12)).clamp(1e-4, 1e-3) } else { 1e-4 };
        let mine = of_vertex.entry(vid).or_default();
        if let Some(&i) = mine
            .iter()
            // One vertex reached along two curves can land a little apart in (u, v) where a
            // curve's parameter is ill-conditioned (a section's turning point); its copies
            // across a seam are a whole period apart.
            .find(|&&i| (nodes[i].1 - uv).length() < reach)
        {
            return i;
        }
        nodes.push((vid, uv));
        mine.push(nodes.len() - 1);
        nodes.len() - 1
    };
    let mut ends = Vec::with_capacity(hes.len());
    for h in &hes {
        let p = &pieces[h.piece];
        let (ta, tb) = p.range(h.fwd);
        let (va, vb) = p.ends(h.fwd);
        ends.push((node(va, h.pc.eval(ta)), node(vb, h.pc.eval(tb))));
        if debug {
            eprintln!("    he piece {} t {ta}..{tb} uv {:?} -> {:?}", h.piece, h.pc.eval(ta), h.pc.eval(tb));
        }
    }
    // Two edges of the face that run on one another to within the resolution next to the
    // corner between them (the arc of a round's end cap and the straight edge it touches
    // there, cut a little way from the corner) are one piece there, which the face uses both
    // ways: it bounds nothing, and is pruned below as an inner edge that leads nowhere is.
    // (A seam is used both ways too, a period apart: at other nodes.)
    for i in 0..boundary.len() {
        if twin[i].is_some() {
            continue;
        }
        let back = (i + 1..boundary.len()).find(|&j| twin[j].is_none() && hes[j].piece == hes[i].piece && hes[j].fwd != hes[i].fwd && ends[j] == (ends[i].1, ends[i].0) && ends[i].0 != ends[i].1);
        if let Some(j) = back {
            (twin[i], twin[j]) = (Some(j), Some(i));
        }
    }
    let nn = nodes.len();
    // A node at a singular point of the surface with another copy of its vertex along the
    // same row is joined to it through the row (no edge): it is not a dangling end.
    let pole_deg: Vec<usize> = (0..nn)
        .map(|i| {
            let (v, q) = nodes[i];
            let row = |r: Vec2| (r.y - q.y).abs() < 1e-6 || (r.x - q.x).abs() < 1e-6;
            usize::from(singular(q) && nodes.iter().enumerate().any(|(k, &(w, r))| k != i && w == v && row(r) && singular(r)))
        })
        .collect();
    // Prune dangling interior edges.
    let mut alive = vec![true; hes.len()];
    loop {
        let mut deg = pole_deg.clone();
        for (i, &(a, b)) in ends.iter().enumerate() {
            if alive[i] && twin[i].is_none_or(|t| t > i) {
                deg[a] += 1;
                deg[b] += 1;
            }
        }
        let mut changed = false;
        for i in 0..hes.len() {
            if alive[i] && twin[i].is_some() && (deg[ends[i].0] == 1 || deg[ends[i].1] == 1) {
                alive[i] = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); nn];
    for (i, &(a, _)) in ends.iter().enumerate() {
        if alive[i] {
            out_of[a].push(i);
        }
    }
    // Direction (as an angle) and signed curvature leaving the node along a half-edge (at its
    // start), or back along it (at its end). Curvature orders half-edges that leave a node
    // along the same tangent, as tangent curves do.
    // The third value is a curvature estimate from a short chord, which still tells apart
    // curves that touch to higher order (curvatures equal); the fourth is its round-off.
    // The last is the round-off of the curvature itself: none for a line or a circle in
    // (u, v); a projected curve's comes from differences of points 1e-4 apart in its
    // parameter, and is good only to their round-off over that step squared.
    let dir_made = |h: &He, at_start: bool| -> (f64, f64, f64, f64, f64) {
        let p = &pieces[h.piece];
        let (ta, tb) = p.range(h.fwd);
        let (t, sgn) = if at_start {
            (ta, (tb - ta).signum())
        } else {
            (tb, (ta - tb).signum())
        };
        let d1 = m(h.pc.deriv_toward(t, sgn) * sgn);
        let d2 = m(h.pc.deriv2_toward(t, sgn));
        let len = d1.length();
        let by_derivs = (d1.y.datan2(d1.x), d1.cross(d2) / (len * len * len));
        let k_tol = match h.pc {
            PCurve::OnSurface { .. } => 4e-14 * (1.0 + h.pc.eval(t).length()) / (1e-4 * len).powi(2).max(1e-300),
            _ => 0.0,
        };
        // Where the curve's parameter is singular (a section curve where its two branches
        // meet) the derivatives point the wrong way: check them against short chords, and
        // use the chords if they disagree.
        let p0 = h.pc.eval(t);
        let at = |s: f64| -> (Vec2, f64) {
            // The point a uv distance `s` along the curve, by bisection on the parameter.
            let (mut lo, mut hi) = (0.0, (tb - ta).abs());
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if (h.pc.eval(t + sgn * mid) - p0).length() < s {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            (m(h.pc.eval(t + sgn * 0.5 * (lo + hi)) - p0), 0.5 * (lo + hi))
        };
        let span = uv_span(&h.pc, ta, tb);
        let s = 1e-4 * span;
        let ((c1, dt1), (c2, _)) = (at(s), at(2.0 * s));
        if c1.length() < 0.5 * s {
            return (by_derivs.0, by_derivs.1, by_derivs.1, 0.0, k_tol);
        }
        let lat = {
            let u = c1 / c1.length();
            2.0 * u.cross(c2) / c2.dot(c2).max(1e-300)
        };
        let lat_tol = 1e-13 * (1.0 + p0.length()) / (s * s);
        let a1 = c1.y.datan2(c1.x);
        let off = (a1 - by_derivs.0 + PI).rem_euclid(TAU) - PI;
        // At a turning point the derivative is a stand-in (huge, along the generator): its
        // direction may be right but its curvature is not.
        let singular = len * dt1 > 1e2 * s;
        if off.abs() < 1e-2 && !singular {
            return (by_derivs.0, by_derivs.1, lat, lat_tol, k_tol);
        }
        let e = c2 - c1;
        let k = 2.0 * c1.cross(e) / (c1.length() * e.length() * c2.length()).max(1e-300);
        (a1, k, lat, lat_tol, 0.0)
    };
    // Each is asked for at every turn past its node, and a section's two half-edges run along
    // one curve: worked out once per curve and end.
    let dirs = std::cell::RefCell::new(vec![[None::<(f64, f64, f64, f64, f64)>; 2]; hes.len()]);
    let dir5 = |i: usize, at_start: bool| -> (f64, f64, f64, f64, f64) {
        let (k, end) = (twin[i].map_or(i, |t| t.min(i)), usize::from(at_start == hes[i].fwd));
        if let Some(d) = dirs.borrow()[k][end] {
            return d;
        }
        let d = dir_made(&hes[i], at_start);
        dirs.borrow_mut()[k][end] = Some(d);
        d
    };
    let dir = |i: usize, at_start: bool| -> (f64, f64, f64, f64) {
        let d = dir5(i, at_start);
        (d.0, d.1, d.2, d.3)
    };
    // How far apart two curvatures must be to tell two half-edges apart: beyond round-off.
    let k_sure = |i: usize, i_start: bool, j: usize, j_start: bool| 1e-9 + dir5(i, i_start).4 + dir5(j, j_start).4;
    // `dir`'s angle alone, where it is plainly the derivative's: a step of `dir`'s first
    // chord's length along the tangent stays by the curve (two evaluations, not a hundred).
    let angles = std::cell::RefCell::new(vec![[None::<Option<f64>>; 2]; hes.len()]);
    let plain_angle = |i: usize, at_start: bool| -> Option<f64> {
        let (k, end) = (twin[i].map_or(i, |t| t.min(i)), usize::from(at_start == hes[i].fwd));
        if let Some(a) = angles.borrow()[k][end] {
            return a;
        }
        let h = &hes[i];
        let (ta, tb) = pieces[h.piece].range(h.fwd);
        let (t, sgn) = if at_start { (ta, (tb - ta).signum()) } else { (tb, (ta - tb).signum()) };
        let d1 = m(h.pc.deriv_toward(t, sgn) * sgn);
        let span = uv_span(&h.pc, ta, tb);
        let (len, s) = (d1.length(), 1e-4 * span);
        let straight = match h.pc {
            PCurve::Line { .. } => len > 1e-6,
            _ => {
                let c = m(h.pc.eval(t + sgn * (s / len)) - h.pc.eval(t));
                (c.length() - s).abs() < 0.1 * s && d1.cross(c).abs() < 1e-3 * len * s && d1.dot(c) > 0.0
            }
        };
        let a = (straight && span > 1e-6).then(|| d1.y.datan2(d1.x));
        angles.borrow_mut()[k][end] = Some(a);
        a
    };
    // Curves touching to fourth order or more (a section touching a rim where a third face
    // is tangent to both) agree even on short chords: a curvature estimate from a chord a
    // twentieth of the piece long, in the same sense as `dir`'s, tells them apart.
    let far = |h: &He, at_start: bool| -> f64 {
        let p = &pieces[h.piece];
        let (ta, tb) = p.range(h.fwd);
        let (t, sgn) = if at_start { (ta, (tb - ta).signum()) } else { (tb, (ta - tb).signum()) };
        let p0 = h.pc.eval(t);
        let at = |s: f64| -> Vec2 {
            let (mut lo, mut hi) = (0.0, (tb - ta).abs());
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if (h.pc.eval(t + sgn * mid) - p0).length() < s {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            m(h.pc.eval(t + sgn * 0.5 * (lo + hi)) - p0)
        };
        let span = uv_span(&h.pc, ta, tb);
        let (c1, c3) = (at(1e-6 * span), at(0.05 * span));
        if c1.length() < 1e-300 {
            return 0.0;
        }
        2.0 * (c1 / c1.length()).cross(c3) / c3.dot(c3).max(1e-300)
    };
    // The direction from the node to the point a uv distance `s` along a half-edge. Half-edges
    // that leave almost along one tangent (a marched curve's tangent where it touches a seam
    // is good only to ~1e-4 rad) are ordered by these chords: pieces meet only at vertices,
    // so their order a short way out is their order at the node.
    let span_of = |h: &He| {
        let (ta, tb) = pieces[h.piece].range(h.fwd);
        uv_span(&h.pc, ta, tb)
    };
    let chord = |h: &He, at_start: bool, s: f64| -> f64 {
        let (ta, tb) = pieces[h.piece].range(h.fwd);
        let (t, sgn) = if at_start { (ta, (tb - ta).signum()) } else { (tb, (ta - tb).signum()) };
        let p0 = h.pc.eval(t);
        let (mut lo, mut hi) = (0.0, (tb - ta).abs());
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if (h.pc.eval(t + sgn * mid) - p0).length() < s {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let c = m(h.pc.eval(t + sgn * 0.5 * (lo + hi)) - p0);
        c.y.datan2(c.x)
    };
    // A point a share `f` of the way along a half-edge, from the node.
    let on_way = |h: &He, at_start: bool, s: f64| -> Vec3 {
        let (ta, tb) = pieces[h.piece].range(h.fwd);
        let f = (s / span_of(h).max(1e-300)).min(1.0);
        pieces[h.piece].curve.eval(if at_start { ta + (tb - ta) * f } else { tb + (ta - tb) * f })
    };
    // Two half-edges that leave a node within round-off of one direction and are still beside
    // each other half way along the shorter, 3e-5 mm apart (a ball's seam beside the joint of a
    // round that runs over it): apart there beyond what curves are fitted to, they are in that
    // order here.
    let beside = |i: usize, i_start: bool, j: usize, j_start: bool| -> Option<f64> {
        let s = 0.5 * span_of(&hes[i]).min(span_of(&hes[j]));
        let c = &pieces[hes[j].piece].curve;
        let p = on_way(&hes[i], i_start, s);
        let gap = c.eval(c.project(p)).distance(p);
        if gap <= 0.2 * TOL || gap > 1e-3 {
            return None;
        }
        let d = (chord(&hes[i], i_start, s) - chord(&hes[j], j_start, s)).rem_euclid(TAU);
        (d.min(TAU - d) < 1e-3).then_some(d)
    };

    let mut used = vec![false; hes.len()];
    let mut cycles: Vec<Vec<usize>> = Vec::new();
    let mut cws: Vec<(f64, usize)> = Vec::new();
    for start in 0..hes.len() {
        if !alive[start] || used[start] {
            continue;
        }
        let mut cyc = Vec::new();
        let mut cur = start;
        loop {
            used[cur] = true;
            cyc.push(cur);
            let n = ends[cur].1;
            // One way on (besides straight back along the same piece), away from a singular
            // point: no angles to compare.
            let others: Vec<usize> = out_of[n].iter().copied().filter(|&o| twin[cur] != Some(o)).collect();
            let only = (others.len() == 1 && !singular(nodes[n].1)).then(|| others[0]);
            // Turn as far clockwise as possible: smallest clockwise angle from the way back.
            // Where every way on leaves in a direction of its own (none within `APART` of
            // another or of the way back: past all that is told apart below by more than its
            // angle), the angles settle it.
            const APART: f64 = 3e-2;
            // (At a singular point the way along its row is weighed against `dir`'s own angle.)
            let plain = if only.is_some() || singular(nodes[n].1) {
                None
            } else {
                (|| {
                    let reference = plain_angle(cur, false)?;
                    cws.clear();
                    for &o in &others {
                        cws.push(((reference - plain_angle(o, true)?).rem_euclid(TAU), o));
                    }
                    cws.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                    let clear = cws.first()?.0 > APART && cws.last()?.0 < TAU - APART && cws.windows(2).all(|w| w[1].0 - w[0].0 > APART);
                    clear.then(|| (reference, cws[0]))
                })()
            };
            let settled = only.is_some() || plain.is_some();
            let (reference, k_ref, l_ref, lt_ref) = match plain {
                Some((r, _)) => (r, 0.0, 0.0, 0.0),
                None if only.is_some() => (0.0, 0.0, 0.0, 0.0),
                None => dir(cur, false),
            };
            let mut best: Option<((f64, f64, f64, f64), usize)> = only.map(|o| ((0.0, 0.0, 0.0, 0.0), o)).or(plain.map(|(_, (cw, o))| ((cw, 0.0, 0.0, 0.0), o)));
            for &o in if settled { &[][..] } else { &out_of[n][..] } {
                let (a, k, l, lt) = dir(o, true);
                let mut cw = (reference - a).rem_euclid(TAU);
                // Near-tangent directions come out of tangent intersections only to ~1e-8 rad,
                // and from chords near a section's singular end only to ~1e-6.
                const ANG: f64 = 1e-5;
                // A marched curve's end where the two surfaces are tangent: its direction there
                // comes from normals nearly alike, good only to the square root of its error.
                let marched = |o: usize| matches!(pieces[hes[o].piece].curve, Curve::Spline(_));
                let near = |a: bool| if a { 2e-2 } else { 1e-3 };
                let this_near = near(marched(cur) || marched(o));
                // Chords a short way out this far apart (rad) are apart beyond round-off.
                const SURE: f64 = 1e-4;
                // Clockwise angle from the way back to `o`'s chord, `s` out.
                let cw_chord = |o: usize, s: f64| (chord(&hes[cur], false, s) - chord(&hes[o], true, s)).rem_euclid(TAU);
                // A twentieth of the shortest piece compared.
                let s_of = |os: &[usize]| 0.05 * os.iter().fold(span_of(&hes[cur]), |m, &o| m.min(span_of(&hes[o])));
                if (ANG..this_near).contains(&cw) || (TAU - this_near..=TAU - ANG).contains(&cw) {
                    cw = if cw_chord(o, s_of(&[o])) < PI { 0.0 } else { TAU };
                } else if cw < ANG || cw > TAU - ANG {
                    // Leaves along the way back: just clockwise of it if it bends left of it.
                    // Where the two stand clearly apart a short way out (a twentieth of the
                    // shorter piece, or further where they stay close), that settles it: a
                    // marched curve's derivatives at its end are good only to round-off, and a
                    // curve touching an edge to high order (a section where a third face is
                    // tangent to both) agrees with it near the node to within the tolerance.
                    let apart = [1.0, 3.0, 8.0].into_iter().map(|f| cw_chord(o, f * s_of(&[o]))).find(|&c| c > SURE && c < TAU - SURE);
                    let right = if let Some(c) = apart.or_else(|| beside(cur, false, o, true)) {
                        c < PI
                    } else if (k_ref - k).abs() > k_sure(cur, false, o, true) {
                        k_ref - k > 0.0
                    } else if (l_ref - l).abs() > lt_ref + lt {
                        l_ref - l > 0.0
                    } else {
                        far(&hes[cur], false) - far(&hes[o], true) > 0.0
                    };
                    cw = if right { 0.0 } else { TAU };
                }
                // Same angle: the one bending further left is reached first.
                let key = if twin[cur] == Some(o) {
                    (TAU, f64::INFINITY, f64::INFINITY, 0.0)
                } else {
                    (cw, -k, -l, lt)
                };
                let better = |b: (f64, f64, f64, f64), bo: usize| {
                    if (key.0 - b.0).abs() > ANG && (key.0 - b.0).abs() < near(marched(o) || marched(bo)) && key.1.is_finite() && b.1.is_finite() {
                        let s = s_of(&[o, bo]);
                        cw_chord(o, s) < cw_chord(bo, s)
                    } else if (key.0 - b.0).abs() > ANG {
                        key.0 < b.0
                    } else if let Some(x) = [1.0, 3.0, 8.0]
                        .into_iter()
                        .filter(|_| key.1.is_finite() && b.1.is_finite())
                        .map(|f| {
                            let s = f * s_of(&[o, bo]);
                            (cw_chord(o, s), cw_chord(bo, s))
                        })
                        .find(|(x, y)| (x - y).abs() > SURE && (x - y).abs() < PI)
                    {
                        // Clearly apart a short way out (see above).
                        x.0 < x.1
                    } else if let Some(d) = (key.1.is_finite() && b.1.is_finite()).then(|| beside(o, true, bo, true)).flatten() {
                        // (The further left of the two is reached first.)
                        d < PI
                    } else if (key.1 - b.1).abs() > k_sure(o, true, bo, true) || key.1.is_infinite() || b.1.is_infinite() {
                        key.1 < b.1 - 1e-9
                    } else if (key.2 - b.2).abs() > key.3 + b.3 {
                        key.2 < b.2
                    } else {
                        far(&hes[o], true) > far(&hes[bo], true)
                    }
                };
                if best.is_none_or(|(b, bo)| better(b, bo)) {
                    best = Some((key, o));
                }
            }
            // Along the row of a singular point (a cone's apex) to another copy of the vertex,
            // if that turns less far than every edge here; then on from that copy, turning as
            // far clockwise as possible from the way back along the row.
            if only.is_none()
                && let Some((pn, row_a)) = pole_jump(&nodes, &out_of, n, &hes[cur], &pieces[hes[cur].piece], &m, singular)
            {
                let cw = (reference - row_a).rem_euclid(TAU);
                if best.is_none_or(|(b, _)| cw < b.0 - 1e-9) {
                    let back = row_a + PI;
                    let pick = out_of[pn]
                        .iter()
                        .map(|&o| {
                            let c = (back - dir(o, true).0).rem_euclid(TAU);
                            (if c < 1e-9 { TAU } else { c }, o)
                        })
                        .min_by(|x, y| x.0.total_cmp(&y.0));
                    if let Some((_, o)) = pick {
                        best = Some(((cw, 0.0, 0.0, 0.0), o));
                    }
                }
            }
            let Some((_, next)) = best else {
                let at = pool.pts[nodes[n].0];
                return Err(TraceErr { why: format!("open boundary at {at:?}"), kind: crate::FaultKind::RebuildFace, at: Some(at), uv: Some(nodes[n].1) });
            };
            if next == start {
                break;
            }
            if used[next] {
                if debug {
                    for &c in &cyc {
                        eprintln!(
                            "  cyc he {c} piece {} fwd {} nodes {:?}",
                            hes[c].piece, hes[c].fwd, ends[c]
                        );
                    }
                    eprintln!(
                        "  next he {next} piece {} at node {n}; out_of {:?}",
                        hes[next].piece, out_of[n]
                    );
                    for &o in &out_of[n] {
                        eprintln!(
                            "    cand he {o} piece {} dir {:?}",
                            hes[o].piece,
                            dir(o, true)
                        );
                    }
                    eprintln!("    ref {:?}", dir(cur, false));
                }
                let at = pool.pts[nodes[n].0];
                return Err(TraceErr { why: format!("edges cross without a shared vertex near {at:?}"), kind: crate::FaultKind::CrossingEdges, at: Some(at), uv: Some(nodes[n].1) });
            }
            if cyc.len() > hes.len() {
                return Err(TraceErr::new("boundary does not close"));
            }
            cur = next;
        }
        if debug {
            eprintln!(
                "  cycle {:?}",
                cyc.iter()
                    .map(|&c| (c, hes[c].piece, hes[c].fwd))
                    .collect::<Vec<_>>()
            );
        }
        cycles.push(cyc);
    }
    // Outer cycles have positive area (in mirrored uv), holes negative.
    let steps = |h: &He| match h.pc {
        PCurve::Line { .. } => 1,
        PCurve::Circle { .. } => 32,
        PCurve::OnSurface { .. } => 64,
    };
    // The points along a cycle, and its area: of the polygon through them, and of what a
    // parabola through each three of a curve's bulges out of it (a boundary can run nearer
    // another than the polygon stands off it).
    let sample = |c: &[usize]| -> (Vec<Vec2>, f64) {
        let mut pts = Vec::new();
        let mut bulge = 0.0;
        for &i in c {
            let h = &hes[i];
            let (ta, tb) = pieces[h.piece].range(h.fwd);
            let k = steps(h);
            let own: Vec<Vec2> = (0..=k).map(|j| m(h.pc.eval(ta + (tb - ta) * j as f64 / k as f64))).collect();
            bulge += own.windows(3).step_by(2).map(|w| (w[1] - w[0]).cross(w[2] - w[1]) / 6.0).sum::<f64>();
            pts.extend_from_slice(&own[..k]);
        }
        let around: f64 = (0..pts.len()).map(|i| pts[i].cross(pts[(i + 1) % pts.len()])).sum();
        (pts, around / 2.0 + bulge)
    };
    // The box round a cycle's points, and round its curves: between two points one stays within
    // their distance.
    let around = |pts: &[Vec2]| -> (Vec2, Vec2) {
        let r = (0..pts.len()).map(|i| (pts[(i + 1) % pts.len()] - pts[i]).length()).fold(0.0, f64::max);
        let (lo, hi) = pts.iter().fold((pts[0], pts[0]), |(l, h), q| (v2(l.x.min(q.x), l.y.min(q.y)), v2(h.x.max(q.x), h.y.max(q.y))));
        (lo - v2(r, r), hi + v2(r, r))
    };
    // Whether the point is inside a cycle: the polygon follows its curves more closely where
    // they pass near the point.
    let holds = |c: &[usize], pts: &[Vec2], p: Vec2| -> bool {
        let mut poly = Vec::new();
        // Where each piece's own points start in `pts`.
        let mut first = 0;
        for &i in c {
            let h = &hes[i];
            let (ta, tb) = pieces[h.piece].range(h.fwd);
            let at = |t: f64| m(h.pc.eval(ta + (tb - ta) * t));
            let k = steps(h);
            if k == 1 {
                poly.push(pts[first]);
                first += 1;
                continue;
            }
            // Spans still to do, the next one last.
            let mut spans: Vec<(f64, Vec2, f64, Vec2, u32)> = Vec::new();
            let mut own = pts[first..first + k].to_vec();
            own.push(at(1.0));
            first += k;
            spans.extend((0..k).rev().map(|j| (j as f64 / k as f64, own[j], (j + 1) as f64 / k as f64, own[j + 1], 0)));
            while let Some((t0, a, t1, b, depth)) = spans.pop() {
                let away = segment_distance(p, a, b);
                // (A curve that turns less than a right angle stays within its chord's length.)
                if depth < 24 && away < (b - a).length() {
                    let tm = 0.5 * (t0 + t1);
                    let q = at(tm);
                    if away < 4.0 * segment_distance(q, a, b) + 1e-15 {
                        spans.push((tm, q, t1, b, depth + 1));
                        spans.push((t0, a, tm, q, depth + 1));
                        continue;
                    }
                }
                poly.push(a);
            }
        }
        poly_contains(&poly, p)
    };
    let mut outers: Vec<(Vec<usize>, Vec<Vec2>, (Vec2, Vec2), f64)> = Vec::new();
    let mut holes: Vec<(Vec<usize>, Vec2)> = Vec::new();
    for c in cycles {
        let (pts, a) = sample(&c);
        if a.abs() < 1e-14 {
            continue;
        }
        if a > 0.0 {
            let within = around(&pts);
            outers.push((c, pts, within, a));
        } else {
            let h = &hes[c[0]];
            let (ta, tb) = pieces[h.piece].range(h.fwd);
            holes.push((c, m(h.pc.eval((ta + tb) / 2.0))));
        }
    }
    let mut faces: Vec<Vec<Vec<He>>> = outers
        .iter()
        .map(|(c, ..)| vec![c.iter().map(|&i| hes[i].clone()).collect()])
        .collect();
    for (c, probe) in holes {
        let mut best: Option<(f64, usize)> = None;
        for (k, (oc, pts, (lo, hi), a)) in outers.iter().enumerate() {
            if best.is_some_and(|(ba, _)| *a >= ba) || probe.x < lo.x || probe.y < lo.y || probe.x > hi.x || probe.y > hi.y {
                continue;
            }
            // An outer cycle running along the hole's own edges is the region inside the hole.
            let shares = oc
                .iter()
                .any(|&i| c.iter().any(|&j| hes[i].piece == hes[j].piece));
            if !shares && holds(oc, pts, probe) {
                best = Some((*a, k));
            }
        }
        let Some((_, k)) = best else {
            return Err(TraceErr::new("a hole lies outside every boundary"));
        };
        faces[k].push(c.iter().map(|&i| hes[i].clone()).collect());
    }
    Ok(faces)
}

/// True where the surface's (u, v) collapse: a whole row maps to one point (a cone's apex).
fn surface_singular_at(s: &Surface, uv: Vec2) -> bool {
    crate::uvpoly::collapses(s, uv)
}

/// Where a boundary reaches a point at which the surface is singular (a cone's apex: one 3D
/// point along a whole row of (u, v)), the loop runs on from that vertex's other (u, v) along
/// the row, with no edge (the loop is open in (u, v) there, as the face's own loop is). The
/// face lies on the side of the row the boundary came from, so the loop goes along the row the
/// way that keeps it on the left, to the nearest copy of the vertex that way.
fn pole_jump(
    nodes: &[(usize, Vec2)],
    out_of: &[Vec<usize>],
    n: usize,
    arrived: &He,
    piece: &Piece,
    m: &dyn Fn(Vec2) -> Vec2,
    singular: &dyn Fn(Vec2) -> bool,
) -> Option<(usize, f64)> {
    let (vid, at) = nodes[n];
    if !singular(at) {
        return None;
    }
    let (ta, tb) = piece.range(arrived.fwd);
    let from = m(arrived.pc.eval(0.5 * (ta + tb)));
    let here = m(at);
    let mut best: Option<(f64, usize)> = None;
    for (k, &(v, q)) in nodes.iter().enumerate() {
        if k == n || v != vid || out_of[k].is_empty() || !singular(q) {
            continue;
        }
        let q = m(q);
        // Along a row of constant v (singular in u), or of constant u (singular in v).
        let ahead = if (q.y - here.y).abs() < 1e-6 {
            (q.x - here.x) * (from.y - here.y).signum()
        } else if (q.x - here.x).abs() < 1e-6 {
            -(q.y - here.y) * (from.x - here.x).signum()
        } else {
            continue;
        };
        if ahead > 1e-9 && best.is_none_or(|(d, _)| ahead < d) {
            best = Some((ahead, k));
        }
    }
    let (_, k) = best?;
    let q = m(nodes[k].1);
    // The way along the row, as an angle in the mirrored (u, v) the trace turns in.
    let row = if (q.y - here.y).abs() < 1e-6 { v2(q.x - here.x, 0.0) } else { v2(0.0, q.y - here.y) };
    Some((k, row.y.datan2(row.x)))
}

/// How far `p` is from the segment `a`-`b`.
fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let d = b - a;
    let t = ((p - a).dot(d) / d.dot(d).max(1e-300)).clamp(0.0, 1.0);
    (p - (a + d * t)).length()
}

/// Whether `p` lies inside the polygon (even-odd). Which side of each crossing edge `p` is on
/// decides which boundary a hole belongs to: an exact sign (`predicates::orient2d`), so a
/// probe within round-off of an edge is never counted on both sides.
fn poly_contains(poly: &[Vec2], p: Vec2) -> bool {
    let mut odd = false;
    for k in 0..poly.len() {
        let (a, c) = (poly[k], poly[(k + 1) % poly.len()]);
        if (a.y > p.y) != (c.y > p.y) {
            // The edge crosses p's row to the right of p: p is left of an upward edge, right
            // of a downward one.
            let side = ploceus_geom::predicates::orient2d(a, c, p);
            if (c.y > a.y && side > 0) || (c.y < a.y && side < 0) {
                odd = !odd;
            }
        }
    }
    odd
}

/// Merge two collinear line pieces meeting at a vertex no other piece uses.
fn merge_collinear(
    mut kept: Vec<SubFace>,
    pieces: &mut Vec<Piece>,
    faces: &[FaceData],
    pool: &Pool,
) -> Vec<SubFace> {
    loop {
        let mut at_vertex: HashMap<usize, Vec<usize>> = HashMap::new();
        for h in kept.iter().flat_map(|s| s.loops.iter().flatten()) {
            let p = &pieces[h.piece];
            for v in [p.v0, p.v1] {
                let e = at_vertex.entry(v).or_default();
                if !e.contains(&h.piece) {
                    e.push(h.piece);
                }
            }
        }
        let mut verts: Vec<_> = at_vertex
            .into_iter()
            .filter(|(_, ps)| ps.len() == 2)
            .collect();
        verts.sort();
        let mut merged = false;
        for (v, ps) in verts {
            let (p, q) = (pieces[ps[0]].clone(), pieces[ps[1]].clone());
            let (Curve::Line { dir: d1, .. }, Curve::Line { dir: d2, .. }) = (p.curve, q.curve)
            else {
                continue;
            };
            if d1.cross(d2).length() > 1e-12 {
                continue;
            }
            let far_p = if p.v0 == v { p.v1 } else { p.v0 };
            let far_q = if q.v0 == v { q.v1 } else { q.v0 };
            if far_p == far_q {
                continue;
            }
            // Only where every use of one runs on into the other (a vertex split where solids
            // touch can leave the two pieces meeting there in different loops).
            let joined = kept.iter().flat_map(|s| s.loops.iter()).all(|l| {
                let n = l.len();
                (0..n).all(|i| {
                    let other = if l[i].piece == ps[0] {
                        ps[1]
                    } else if l[i].piece == ps[1] {
                        ps[0]
                    } else {
                        return true;
                    };
                    l[(i + 1) % n].piece == other || l[(i + n - 1) % n].piece == other
                })
            });
            if !joined {
                continue;
            }
            let (a, b) = (pool.pts[far_p], pool.pts[far_q]);
            let r = Piece {
                curve: Curve::line_through(a, b),
                t0: 0.0,
                t1: a.distance(b),
                v0: far_p,
                v1: far_q,
                tol: p.tol.max(q.tol),
                from: usize::MAX,
            };
            pieces.push(r.clone());
            let rid = pieces.len() - 1;
            for s in kept.iter_mut() {
                let surf = faces[s.gi].surf.clone();
                // A seam is used twice by one loop: replace every use.
                for l in s.loops.iter_mut() {
                    let mut from = 0;
                    while let Some(off) =
                        l[from.min(l.len())..].iter().position(|h| h.piece == ps[0])
                    {
                        let i = from + off;
                        let n = l.len();
                        let (prev, next) = ((i + n - 1) % n, (i + 1) % n);
                        // Traversal p then q goes far_p -> v -> far_q (forward on r), q then p the reverse.
                        let (first, fwd) = if l[next].piece == ps[1] {
                            (i, true)
                        } else if l[prev].piece == ps[1] {
                            (prev, false)
                        } else {
                            from = i + 1;
                            continue;
                        };
                        let hint = l[i].pc.eval({
                            let (ta, tb) = pieces[ps[0]].range(l[i].fwd);
                            (ta + tb) / 2.0
                        });
                        // The old pcurve belongs to the old piece's parameter: never reuse it.
                        let pc = pcurve_of(&r, &surf, hint).unwrap_or_else(|| l[i].pc.clone());
                        let second = (first + 1) % n;
                        l[first] = He {
                            piece: rid,
                            fwd,
                            pc,
                        };
                        l.remove(second);
                        from = 0;
                    }
                }
            }
            merged = true;
            break;
        }
        if !merged {
            return kept;
        }
    }
}

/// A box holding the edge, padded by TOL: points outside cannot split it.
fn src_box(s: &SrcEdge) -> (Vec3, Vec3) {
    let pad = v3(TOL * 4.0, TOL * 4.0, TOL * 4.0);
    let all = (v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), v3(f64::INFINITY, f64::INFINITY, f64::INFINITY));
    let bound = |pts: &mut dyn Iterator<Item = Vec3>| {
        let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut hi = -lo;
        for p in pts {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        (lo - pad, hi + pad)
    };
    match &s.curve {
        Curve::Line { origin, dir } => bound(&mut [*origin + *dir * s.t0, *origin + *dir * s.t1].into_iter()),
        Curve::Circle { frame, radius } => {
            // The whole circle's box: r sqrt(1 - n_i^2) each way along axis i.
            let n = frame.z;
            let e = |c: f64| *radius * (1.0 - c * c).max(0.0).sqrt();
            let r = v3(e(n.x), e(n.y), e(n.z));
            (frame.origin - r - pad, frame.origin + r + pad)
        }
        Curve::Spline(c) if !c.closed && s.t0 <= s.t1 && c.weights.iter().all(|w| *w > 0.0) => {
            // The control points of the spans the edge covers hold it (convex hull).
            let p = c.degree;
            let k = &c.knots;
            let span = |t: f64| (p..k.len() - p - 1).rev().find(|&i| k[i] <= t).unwrap_or(p);
            let (a, b) = (span(s.t0), span(s.t1));
            bound(&mut c.ctrl[a - p..=b.min(c.ctrl.len() - 1)].iter().copied())
        }
        _ => match s.within {
            Some((lo, hi)) => (lo - pad, hi + pad),
            None => all,
        },
    }
}


/// Where two closed shells of a body touch without sharing topology: along a line or at a
/// point (zero thickness there). `boolean` keeps solids that would only touch so (OCCT's and
/// Parasolid's general booleans do the same); a later check reports them.
#[derive(Clone, Debug)]
pub struct Contact {
    /// A point of the contact (the middle of a line contact).
    pub at: Vec3,
    /// Along a line (an edge of one shell lies on the other); else at a point.
    pub line: bool,
    /// A face of each shell through it.
    pub faces: (Tag, Tag),
}

/// The contacts of `b`: where its solids touch with zero thickness between them. Twin edges
/// (one curve, each solid its own copy) and vertex copies at one point, within a shell (a cut
/// leaving a wall of zero thickness) or between shells; and, between separate shells, an
/// edge of one lying on a face of the other.
pub fn contacts(b: &Body) -> Vec<Contact> {
    let mut out: Vec<Contact> = Vec::new();
    // Vertex copies: distinct vertices at one point.
    let mut order: Vec<usize> = (0..b.vertices.len()).collect();
    order.sort_by(|&x, &y| b.vertices[x].point.x.total_cmp(&b.vertices[y].point.x));
    let mut same: Vec<usize> = (0..b.vertices.len()).collect();
    let mut any = false;
    for i in 0..order.len() {
        for j in i + 1..order.len() {
            let (p, q) = (b.vertices[order[i]].point, b.vertices[order[j]].point);
            if q.x - p.x > TOL {
                break;
            }
            if p.distance(q) <= TOL {
                same[order[j]] = same[order[i]];
                any = true;
            }
        }
    }
    let face_tag = |e: usize| b.edge_faces(EdgeId(e as u32)).first().map(|f| b.faces[f.ix()].tag.clone()).unwrap_or_else(|| Tag::new("", ""));
    if any {
        let key = |e: &crate::topo::Edge| {
            let (s, t) = (same[e.start.ix()], same[e.end.ix()]);
            (s.min(t), s.max(t))
        };
        let mut lines: Vec<usize> = Vec::new();
        for (i, e) in b.edges.iter().enumerate() {
            for (j, f) in b.edges.iter().enumerate().skip(i + 1) {
                if key(e) == key(f) && e.t0 == f.t0 && e.t1 == f.t1 && e.curve == f.curve && (e.start != f.start || e.end != f.end) {
                    let at = e.curve.eval(0.5 * (e.t0 + e.t1));
                    if !out.iter().any(|c| c.at.distance(at) < 1e-6) {
                        // Two faces of different features where there are.
                        let tags: Vec<Tag> = [i, j].iter().flat_map(|&k| b.edge_faces(EdgeId(k as u32))).map(|f| b.faces[f.ix()].tag.clone()).collect();
                        let first = tags.first().cloned().unwrap_or_else(|| face_tag(i));
                        let other = tags.iter().find(|t| t.feature != first.feature).cloned().unwrap_or_else(|| face_tag(j));
                        out.push(Contact { at, line: true, faces: (first, other) });
                    }
                    lines.extend([e.start.ix(), e.end.ix(), f.start.ix(), f.end.ix()]);
                }
            }
        }
        for v in 0..b.vertices.len() {
            if same[v] != v || lines.iter().any(|&l| same[l] == v) {
                continue;
            }
            if let Some(w) = (0..b.vertices.len()).find(|&w| w != v && same[w] == v) {
                let e = |x: usize| (0..b.edges.len()).find(|&i| b.edges[i].start.ix() == x || b.edges[i].end.ix() == x);
                let (fa, fb) = (e(v).map(face_tag), e(w).map(face_tag));
                if let (Some(fa), Some(fb)) = (fa, fb) {
                    out.push(Contact { at: b.vertices[v].point, line: false, faces: (fa, fb) });
                }
            }
        }
    }
    if b.shells.len() < 2 {
        return out;
    }
    let ns = b.shells.len();
    let mut edge_exact: Vec<Option<(Vec3, Vec3)>> = vec![None; b.edges.len()];
    let faces: Vec<FaceData> = (0..b.faces.len()).map(|i| FaceData::new(b, 0, FaceId(i as u32), 0, None, false, None, &mut edge_exact)).collect();
    let shell_of = |f: usize| b.faces[f].shell.ix();
    let mut boxes = vec![(v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)); ns];
    for (i, f) in faces.iter().enumerate() {
        let s = &mut boxes[shell_of(i)];
        s.0 = s.0.min(f.lo);
        s.1 = s.1.max(f.hi);
    }
    // Edges of each shell (once each).
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); ns];
    for (ci, c) in b.coedges.iter().enumerate() {
        let f = b.face_of_coedge(crate::topo::CoedgeId(ci as u32));
        let s = shell_of(f.ix());
        if !edges[s].contains(&c.edge.ix()) {
            edges[s].push(c.edge.ix());
        }
    }
    let on = |p: Vec3, s: usize| -> Option<usize> {
        (0..faces.len()).find(|&j| {
            let f = &faces[j];
            shell_of(j) == s && p.x >= f.lo.x && p.y >= f.lo.y && p.z >= f.lo.z && p.x <= f.hi.x && p.y <= f.hi.y && p.z <= f.hi.z && f.contains(p)
        })
    };
    for i in 0..ns {
        for j in 0..ns {
            let ((li, hi_), (lj, hj)) = (boxes[i], boxes[j]);
            if i == j || li.x > hj.x || li.y > hj.y || li.z > hj.z || lj.x > hi_.x || lj.y > hi_.y || lj.z > hi_.z {
                continue;
            }
            for &e in &edges[i] {
                let ed = &b.edges[e];
                let ts = [0.0, 0.25, 0.5, 0.75, 1.0].map(|k| ed.t0 + (ed.t1 - ed.t0) * k);
                let hits: Vec<Option<usize>> = ts.iter().map(|&t| on(ed.curve.eval(t), j)).collect();
                let mine = face_tag(e);
                let line = hits.iter().all(|h| h.is_some());
                let found: Vec<(Vec3, usize)> = if line {
                    vec![(ed.curve.eval(ts[2]), hits[2].unwrap())]
                } else {
                    [(0, hits[0]), (4, hits[4])].into_iter().filter_map(|(k, h)| h.map(|h| (ed.curve.eval(ts[k]), h))).collect()
                };
                for (p, fj) in found {
                    match out.iter_mut().find(|c| c.at.distance(p) < 1e-3 || (c.line && line && c.faces.0 == mine && c.faces.1 == faces[fj].tag)) {
                        Some(c) => c.line |= line,
                        None => out.push(Contact { at: p, line, faces: (mine.clone(), faces[fj].tag.clone()) }),
                    }
                }
            }
        }
    }
    // A line contact holds its own end points.
    let lines: Vec<Contact> = out.iter().filter(|c| c.line).cloned().collect();
    out.retain(|c| c.line || !lines.iter().any(|l| l.faces.0 == c.faces.0 || l.faces.1 == c.faces.1 || l.faces.0 == c.faces.1 || l.faces.1 == c.faces.0));
    out
}
