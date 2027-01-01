//! Fillets and chamfers.
//!
//! Each edge gets a tool solid: the corner region between its two faces and the blend
//! surface, swept along the edge. A convex edge loses its tool (boolean subtract); a concave
//! edge gains it (boolean union). The blend surfaces are exact:
//!
//! | edge                                   | fillet   | chamfer |
//! |----------------------------------------|----------|---------|
//! | straight, between two flat faces       | cylinder | plane   |
//! | round, flat face square to a round one | torus    | cone    |
//!
//! Tools along a tangent chain of edges meet on shared end planes and merge cleanly. Tools
//! of edges meeting at a sharp corner overlap there, and the corner is what both cut.

use ploceus_geom::math::Math;
use crate::boolean::{BoolOp, boolean_strict as boolean, boolean_touching};
use crate::rollball::Size;
use crate::extrude::{ExtrudeNames, extrude};
use crate::revolve::{RevolveNames, revolve};
use crate::uvpoly::{FacePoly, face_loops, point_on_face};
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::topo::{Body, EdgeId, FaceId, VertexId};
use crate::{KernelError, Spot};
use ploceus_geom::{Curve, Frame, Surface, Vec2, Vec3, tol, v2, v3};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendKind {
    Fillet,
    Chamfer,
}

impl BlendKind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            BlendKind::Fillet => "fillet",
            BlendKind::Chamfer => "chamfer",
        }
    }
}

/// A sharp crease between two curved faces (where two earlier blends meet in a mitre) that
/// edge `e` runs into at its vertex `v`.
fn crease_at(b: &Body, e: EdgeId, v: VertexId, picked: &[EdgeId]) -> Option<EdgeId> {
    b.edges_at(v).iter().copied().find(|&o| {
        o != e
            && !picked.contains(&o)
            && !edge_is_smooth(b, o)
            && b.edge_faces(o).iter().all(|&f| !flat(b.surface_of(f)))
    })
}

/// Where a blend along `e` would end at its vertex `v` on a crease between `e`'s side face
/// and the next side face (a loft's or sweep's sides at a sharp corner of its outline, on
/// curved faces), with the next outline edge carrying on along the face the two edges share:
/// the crease. The blends along the two meet in a mitre (their tools run on past the corner,
/// `through_crease`, and are cut in turn where they do not join), but not everywhere (the
/// next side the tip of a cone there): when a blend fails, this names the corner
/// (`blend_sized`).
fn side_corner(b: &Body, e: EdgeId, v: VertexId, picked: &[EdgeId]) -> Option<EdgeId> {
    let fs = b.edge_faces(e);
    let at_v = |o: EdgeId| {
        let oe = &b.edges[o.ix()];
        o != e && oe.start != oe.end
    };
    b.edges_at(v).iter().copied().filter(|&o| at_v(o)).find(|&o| {
        let ofs = b.edge_faces(o);
        let shared: Vec<FaceId> = ofs.iter().copied().filter(|f| fs.contains(f)).collect();
        if ofs.len() != 2 || shared.len() != 1 || edge_is_smooth(b, o) || picked.contains(&o) {
            return false;
        }
        let a = shared[0];
        let (Some(&g), Some(&c)) = (ofs.iter().find(|&&f| f != a), fs.iter().find(|&&f| f != a)) else { return false };
        if flat(b.surface_of(a)) && flat(b.surface_of(g)) {
            return false;
        }
        b.edges_at(v).iter().copied().filter(|&n| at_v(n) && n != o).any(|n| {
            let nf = b.edge_faces(n);
            nf.contains(&c) && nf.contains(&g) && !edge_is_smooth(b, n)
        })
    })
}

/// How far a straight edge's round runs on past its vertex `v` into a crease between two
/// earlier blends, to cut its way out through them: past the blends' own size.
fn through_crease(b: &Body, e: EdgeId, v: VertexId, picked: &[EdgeId], size: f64) -> Option<f64> {
    let o = crease_at(b, e, v, picked)?;
    // A tool that cuts runs on into open space, one that fills into the material: not where the
    // faces ahead look back at it (a cut into the wall a handle stands on), or away from it (a
    // fill). What lies there is for `end_on_walls`.
    let (ed, cr) = (&b.edges[e.ix()], &b.edges[o.ix()]);
    let out = if ed.start == v { -ed.curve.deriv(ed.t0) } else { ed.curve.deriv(ed.t1) }.normalized();
    let ahead = cr.curve.eval(if cr.start == v { cr.t0 + 0.25 * (cr.t1 - cr.t0) } else { cr.t1 - 0.25 * (cr.t1 - cr.t0) });
    let cuts = if edge_is_sharp_outside(b, e) { 1.0 } else { -1.0 };
    if b.edge_faces(o).iter().any(|&f| cuts * crate::blend_end::normal_at(b, f, ahead).dot(out) < -1e-3) {
        return None;
    }
    let mut r: f64 = 0.0;
    for f in b.edge_faces(o) {
        r = r.max(match b.surface_of(f) {
            Surface::Cylinder { radius, .. } | Surface::Sphere { radius, .. } => *radius,
            Surface::Torus { minor, .. } => *minor,
            _ => 2.0 * size,
        });
    }
    Some(2.0 * (r + size) + 1.0)
}

/// Round (fillet, radius `size`) or bevel (chamfer, setback `size` on both faces) `edges`.
/// New faces are tagged `<feature>.face`.
pub fn blend(b: &Body, edges: &[EdgeId], kind: BlendKind, size: f64, feature: &str) -> Result<Body, KernelError> {
    blend_sized(b, edges, kind, Size::constant(size), feature)
}

/// As `blend`, with a size that may vary along each chain of edges (see `Size`).
/// A result that could not be right (reaching outside the part, a new hole through it) is
/// refused; where inside and outside edges meet at a corner, they are also tried in two
/// passes (see `junction`).
pub fn blend_sized(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Result<Body, KernelError> {
    let call = || crate::capture::Call::Blend { edges: edges.to_vec(), kind, size, feature: feature.to_string() };
    crate::capture::watch(&[b], call, || {
        kept(b, edges, kind, size, feature, || {
            // Again with room not asked for where the blend is cut off (`cut_off`), if that was all
            // that stood in the way of one of its tries: last, as those that need no such leave run
            // on round a corner where this may stop short of it.
            let before = cut_offs().load(std::sync::atomic::Ordering::Relaxed);
            let mut out = crate::junction::guarded(b, edges, kind, size, feature);
            if out.is_err() && cut_offs().load(std::sync::atomic::Ordering::Relaxed) != before {
                let was = LEAVES_CUT_OFF.with(|c| c.replace(true));
                let again = crate::junction::guarded(b, edges, kind, size, feature);
                LEAVES_CUT_OFF.with(|c| c.set(was));
                out = again.or(out);
            }
            // That a face there is too narrow for it says more than that a corner is not built.
            if out.as_ref().is_err_and(|e| e.is(crate::FaultKind::SharpCurvedCorner))
                && let Err(e) = crate::blend_end::with(|| blend_sized_once(b, edges, kind, size, feature))
                && e.is(crate::FaultKind::FaceTooNarrow)
            {
                out = Err(e);
            }
            *JOINED.lock().unwrap() = Default::default();
            out.map(|o| named_as_the_part(b, o, feature))
        })
    })
}

/// `out`, the blend of `b`, with none of its faces called after what a tool was cut off with
/// (`blend_end::side_solid`): one that lies on a face the part had is that face, another the blend's.
fn named_as_the_part(b: &Body, mut out: Body, feature: &str) -> Body {
    const TOOL: &str = "end_trim";
    for i in 0..out.faces.len() {
        out.faces[i].merged.retain(|t| t.feature != TOOL);
        if out.faces[i].tag.feature != TOOL {
            continue;
        }
        let f = FaceId(i as u32);
        // Two points along each of its edges.
        let at: Vec<Vec3> = out.edges_of_face(f).iter().map(|e| &out.edges[e.ix()]).flat_map(|e| [0.3, 0.8].map(|s| e.curve.eval(e.t0 + (e.t1 - e.t0) * s))).collect();
        let lies_on = |g: &FaceId| {
            let s = b.surface_of(*g);
            at.iter().all(|&p| {
                let uv = s.project(p);
                s.eval(uv.x, uv.y).distance(p) < 1e-5
            })
        };
        let old = (0..b.faces.len()).map(|g| FaceId(g as u32)).find(|g| !at.is_empty() && lies_on(g));
        out.faces[i].tag = old.map_or_else(|| crate::Tag::new(feature, "face"), |g| b.faces[g.ix()].tag.clone());
    }
    out
}

/// A blend's fingerprint, and its result.
type Kept = (crate::memo::FaceKey, Result<Body, KernelError>);

/// `make()`, or its answer from the last few blends of exactly the same edges of the same
/// body: `fillet outside` tries all edges at once, and may come back to the same ones after
/// setting others aside. A result the time budget had a part in is not kept.
fn kept(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str, make: impl FnOnce() -> Result<Body, KernelError>) -> Result<Body, KernelError> {
    const MOST: usize = 16;
    static LAST: std::sync::Mutex<Vec<Kept>> = std::sync::Mutex::new(Vec::new());
    if crate::pair_cache::is_cold() || crate::budget::over("rounding edges (a blend)") {
        return make();
    }
    let key = blend_key(b, edges, kind, size, feature);
    if let Some((_, r)) = LAST.lock().unwrap().iter().find(|x| x.0 == key) {
        return r.clone();
    }
    let r = make();
    if !crate::budget::spent() {
        let mut last = LAST.lock().unwrap();
        if last.len() >= MOST {
            drop(last.remove(0));
        }
        last.push((key, r.clone()));
    }
    r
}

/// Feeds what `memo::body_key` leaves out of a body and a result shows: names, and the numbering
/// of loops.
fn names(b: &Body, h: &mut impl std::hash::Hasher) {
    use std::hash::Hash;
    for f in &b.faces {
        (&f.tag, &f.merged, &f.loops).hash(h);
    }
    for l in &b.loops {
        (l.face, &l.coedges).hash(h);
    }
    for s in &b.shells {
        s.faces.hash(h);
    }
}

/// `boolean_touching`, or its answer from another try of the same blend: the ways of making one
/// differ at a corner or an end, and most of the tools they cut with or add are the same.
/// Kept to what `JOINED_MOST` faces take.
fn joined(a: &Body, b: &Body, op: BoolOp, touching: &[(Surface, Surface)]) -> Result<Body, KernelError> {
    use ploceus_geom::Fingerprint;
    use std::hash::{DefaultHasher, Hash, Hasher};
    if crate::pair_cache::is_cold() || crate::budget::spent() {
        return boolean_touching(a, b, op, touching);
    }
    let named = |x: &Body, salt: u64| {
        let mut h = DefaultHasher::new();
        salt.hash(&mut h);
        names(x, &mut h);
        h.finish()
    };
    let ka = crate::memo::body_key(a, &[named(a, 1), named(a, 2)]);
    let kb = crate::memo::body_key(b, &[named(b, 1), named(b, 2)]);
    let key = crate::memo::key_of(|h| {
        [ka.0, ka.1, kb.0, kb.1, op as u64, crate::uvpoly::chords() as u64, touching.len() as u64].iter().for_each(|&x| h.write_u64(x));
        for (x, y) in touching {
            x.fingerprint(h);
            y.fingerprint(h);
        }
    });
    if let Some(r) = JOINED.lock().unwrap().0.get(&key) {
        return r.clone();
    }
    let r = boolean_touching(a, b, op, touching);
    if !crate::budget::spent() {
        let mut t = JOINED.lock().unwrap();
        let n = r.as_ref().map_or(1, |x| x.faces.len());
        if t.1 + n > JOINED_MOST {
            *t = Default::default();
        }
        t.1 += n;
        t.0.insert(key, r.clone());
    }
    r
}

const JOINED_MOST: usize = 60_000;

/// What `joined` has done for the blend being made, and the faces that is.
type Joined = (std::collections::HashMap<crate::memo::FaceKey, Result<Body, KernelError>>, usize);

static JOINED: std::sync::LazyLock<std::sync::Mutex<Joined>> = std::sync::LazyLock::new(Default::default);

/// A way of making a blend, and what came of it: with leave to be cut off, and whether having or
/// not having that leave played a part.
struct Tried {
    key: crate::memo::FaceKey,
    leave: bool,
    asked: bool,
    out: Result<Body, KernelError>,
}

const TRIED_MOST: usize = 32;
static TRIED: std::sync::Mutex<Vec<Tried>> = std::sync::Mutex::new(Vec::new());

/// With leave to be cut off: did the blend fail as `e` tells without it too?
pub(crate) fn fails_with_no_leave(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str, e: &KernelError) -> bool {
    if !leaves_cut_off() {
        return false;
    }
    let key = blend_key(b, edges, kind, size, feature);
    TRIED.lock().unwrap().iter().any(|t| t.key == key && !t.leave && t.out.as_ref().is_err_and(|w| crate::junction::same_failure(w, e)))
}

/// A fingerprint of a blend: of all that decides what it comes to but whether it is given the
/// leave of `leaves_cut_off`.
fn blend_key(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> crate::memo::FaceKey {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let named = |salt: u64| {
        let mut h = DefaultHasher::new();
        salt.hash(&mut h);
        names(b, &mut h);
        (feature, edges, kind == BlendKind::Chamfer, crate::rollball::g2(), crate::rollball::is_past(), crate::blend_end::on(), runs_out(), crate::carry::how()).hash(&mut h);
        let along = size.along.map(|(d, l, r)| [d.x, d.y, d.z, l, r].map(f64::to_bits));
        (size.start.to_bits(), size.end.to_bits(), along, crate::rollball::fit_tol().to_bits()).hash(&mut h);
        h.finish()
    };
    crate::memo::body_key(b, &[named(1), named(2)])
}

thread_local! {
    static RUNNING_OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LEAVES_CUT_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// How often `cut_off` would have let a blend through that was not given that leave, in the
    /// work this thread does for one caller: threads that help it count here too (`par`), those
    /// blending something else do not.
    static CUT_OFFS: std::cell::RefCell<CutOffs> = std::cell::RefCell::default();
}

pub(crate) type CutOffs = std::sync::Arc<std::sync::atomic::AtomicU64>;

pub(crate) fn cut_offs() -> CutOffs {
    CUT_OFFS.with(|c| c.borrow().clone())
}

pub(crate) fn set_cut_offs(n: CutOffs) {
    CUT_OFFS.with(|c| *c.borrow_mut() = n);
}

/// Need a blend not fit where a face it ends on cuts it off (`cut_off`)?
pub(crate) fn leaves_cut_off() -> bool {
    LEAVES_CUT_OFF.with(std::cell::Cell::get)
}

pub(crate) fn set_leaves_cut_off(on: bool) {
    LEAVES_CUT_OFF.with(|c| c.set(on));
}

/// While `f` runs, a blend may reach past the edge of a face beside it (`junction::guarded`
/// looks at what comes of it).
pub(crate) fn running_out<R>(f: impl FnOnce() -> R) -> R {
    let was = RUNNING_OUT.with(|c| c.replace(true));
    let r = f();
    RUNNING_OUT.with(|c| c.set(was));
    r
}

pub(crate) fn set_runs_out(on: bool) {
    RUNNING_OUT.with(|c| c.set(on));
}

pub(crate) fn runs_out() -> bool {
    RUNNING_OUT.with(std::cell::Cell::get)
}

/// `blend_sized` without the result checks. Where the blend with flat caps at its open ends
/// fails or comes out wrong, it is built again with those ends cut by the faces they run into
/// (`blend_end`).
pub(crate) fn blend_sized_raw(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Result<Body, KernelError> {
    use std::sync::atomic::Ordering::Relaxed;
    if crate::pair_cache::is_cold() || crate::budget::spent() {
        return blend_sized_tried(b, edges, kind, size, feature);
    }
    // A blend that fails is tried in all its ways again with leave to be cut off (`blend_sized`),
    // and in its passes: most of those ways never ask for the leave.
    let (key, leave) = (blend_key(b, edges, kind, size, feature), leaves_cut_off());
    if let Some(t) = TRIED.lock().unwrap().iter().find(|t| t.key == key && (t.leave == leave || !t.leave && !t.asked)) {
        if t.asked {
            cut_offs().fetch_add(1, Relaxed);
        }
        return t.out.clone();
    }
    let before = cut_offs().load(Relaxed);
    let out = blend_sized_tried(b, edges, kind, size, feature);
    if !crate::budget::spent() {
        let asked = !leave && cut_offs().load(Relaxed) != before;
        let mut tried = TRIED.lock().unwrap();
        if tried.len() >= TRIED_MOST {
            drop(tried.remove(0));
        }
        tried.push(Tried { key, leave, asked, out: out.clone() });
    }
    out
}

fn blend_sized_tried(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Result<Body, KernelError> {
    let once = || blend_sized_once(b, edges, kind, size, feature);
    // An open end that runs into a wall at its vertex needs the second whichever way the first
    // goes (unless that is hopeless): both at once, where a thread is free for it.
    let ahead = crate::par::threads() > 1 && !crate::blend_end::on() && ends_on_walls_at_vertex(b, edges, size);
    let (first, ahead) = if ahead {
        let (a, b) = crate::par::both(once, || crate::blend_end::with(once));
        (a, Some(b))
    } else {
        (once(), None)
    };
    // Ending on faces cannot widen a face/gap too narrow for the blend or loosen a corner
    // tighter than the radius, and gets no time a budget has already spent. (A tool the
    // boolean finds only touching the part along an edge may do so with its flat cap alone,
    // which an end cut by a face has not.)
    let hopeless = first.as_ref().is_err_and(|e| {
        e.is(crate::FaultKind::ZeroThickness) && e.fault.stage != crate::Stage::ZeroThickness
            || e.is(crate::FaultKind::FaceTooNarrow)
            || e.is(crate::FaultKind::TooTight)
            || e.is(crate::FaultKind::Budget)
    }) || crate::budget::over("ending blends on faces");
    if crate::blend_end::on() || hopeless {
        return first;
    }
    // Built and right by the checks, flat caps are still wrong where an open end meets a face
    // at its vertex that the cap does not lie on: a filling round stops short of a round boss
    // with a notch the checks do not see (`wrong` finds steps of cutting tools only).
    let right = first.as_ref().is_ok_and(|o| crate::junction::wrong(b, o).is_none());
    if if right { !ends_on_walls_at_vertex(b, edges, size) } else { !ends_on_walls(b, edges, size) } {
        return first;
    }
    let again = ahead.unwrap_or_else(|| crate::blend_end::with(once));
    if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
        eprintln!("  ends on faces: {}", match &again { Ok(o) => crate::junction::wrong(b, o).map_or_else(|| "right".into(), |w| w.text), Err(e) => e.message.clone() });
    }
    // Running out, only a sound result is taken (`junction::runs_out_right`): ends cut by
    // faces that leave a sliver give way to flat caps that came out right, as ends that fail
    // do. (Of outside edges only: the checks see what a flat cap leaves wrong at the end of a
    // tool that cuts, not of one that fills.)
    let cuts = || edges.iter().all(|&e| edge_is_sharp_outside(b, e));
    let unsound = |o: &Body| runs_out() && right && cuts() && crate::validate::validate(o).problems.iter().any(|p| !(crate::carry::on() && p.is_short_edge()));
    match again {
        Ok(o) if crate::junction::wrong(b, &o).is_none() && !unsound(&o) => Ok(o),
        Err(e) if first.as_ref().is_err_and(|f| bend_not_corner(b, edges, f, &e) || sunk_not_corner(b, edges, kind, size, f, &e)) => Err(e),
        Ok(_) | Err(_) => first,
    }
}

/// The vertices where one of the picked edges ends and no other goes on from it.
fn open_ends(b: &Body, picked: &[EdgeId]) -> Vec<VertexId> {
    let ends_at = |o: &EdgeId, v: VertexId| {
        let e = &b.edges[o.ix()];
        e.start != e.end && (e.start == v || e.end == v)
    };
    (0..b.vertices.len() as u32).map(VertexId).filter(|&v| picked.iter().filter(|o| ends_at(o, v)).count() == 1).collect()
}

/// Does a blend along `e` that ends on faces end buried at `v`, in what covers the edge there
/// (`carry::sunk`)? That corner is built: what stops the blend is somewhere else.
fn buried_at(b: &Body, e: EdgeId, v: VertexId, picked: &[EdgeId], kind: BlendKind, size: Size) -> bool {
    let ed = &b.edges[e.ix()];
    let at_end = ed.end == v;
    let out = if at_end { ed.curve.deriv(ed.t1) } else { -ed.curve.deriv(ed.t0) }.normalized();
    ed.start != ed.end
        && crate::carry::sinks_by(b, e, v, out, picked).is_some_and(|wall| crate::carry::sunk(b, b, e, at_end, wall, kind, size.start.max(size.end), false, &open_ends(b, picked), 0).is_some())
}

/// `first` puts a blend that fails down to the corner where one of its edges runs on under a
/// face that covers it, and `then`, which ended buried there, was stopped at another place: that
/// place is the cause. (Not where a boolean lost track: the place it names need not be the one.)
fn sunk_not_corner(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, first: &KernelError, then: &KernelError) -> bool {
    let (Some(p), Some(q)) = (first.fault.at, then.fault.at) else { return false };
    first.is(crate::FaultKind::SharpCurvedCorner)
        && !then.fault.kind.is_topology()
        && p.distance(q) > tol::LINEAR
        && edges.iter().any(|&e| {
            let ed = &b.edges[e.ix()];
            [ed.start, ed.end].into_iter().any(|v| b.vertices[v.ix()].point.distance(p) < tol::LINEAR && buried_at(b, e, v, edges, kind, size))
        })
}

/// `first` puts a blend that fails down to a corner its edges end at, and `then`, tried another
/// way past the corner, found one of the edges themselves bending tighter than the blend (two
/// bodies that all but lie flush where they meet): that is what stops it, whatever its ends do.
pub(crate) fn bend_not_corner(b: &Body, edges: &[EdgeId], first: &KernelError, then: &KernelError) -> bool {
    first.is(crate::FaultKind::SharpCurvedCorner)
        && then.is(crate::FaultKind::TooTight)
        && then.fault.number("largest").is_some()
        && then.fault.at.is_some_and(|p| {
            edges.iter().any(|&e| {
                let ed = &b.edges[e.ix()];
                let t = ed.curve.project(p);
                t > ed.t0 && t < ed.t1 && ed.curve.eval(t).distance(p) < 1e-3
            })
        })
}

/// Does some open end of `edges` (a vertex no other of them meets) run into a face its flat
/// cap would not lie on (`blend_end::walls`)? Only then can ending on faces change anything.
fn ends_on_walls(b: &Body, edges: &[EdgeId], size: Size) -> bool {
    end_walls_any(b, edges, size, |_, _| true)
}

/// As `ends_on_walls`, counting only faces at the end's own vertex that are in the way (not
/// one that carries the blend on, not a wall short of it): there a flat cap is wrong even
/// where the result passes the checks.
fn ends_on_walls_at_vertex(b: &Body, edges: &[EdgeId], size: Size) -> bool {
    end_walls_any(b, edges, size, |w, p| w.carries.is_none() && w.at.distance(p) <= 1e-9)
}

fn end_walls_any(b: &Body, edges: &[EdgeId], size: Size, counts: impl Fn(&crate::blend_end::Wall, Vec3) -> bool) -> bool {
    let s = size.start.min(size.end);
    crate::blend_end::with(|| {
        edges.iter().any(|&e| {
            let ed = &b.edges[e.ix()];
            if ed.start == ed.end {
                return false;
            }
            [(ed.start, ed.t0, -1.0), (ed.end, ed.t1, 1.0)].into_iter().any(|(v, t, sgn)| {
                let Ok(sd) = sides(b, e, t) else { return false };
                let p = b.vertices[v.ix()].point;
                // (As far as a round reaches: a bevel reaches less.)
                end_on_walls(b, v, &sd, ed.curve.deriv(t).normalized() * sgn, edges, BlendKind::Fillet, s, ed.curve.length(ed.t0, ed.t1), true).is_some_and(|w| w.walls.iter().any(|w| counts(w, p)))
            })
        })
    })
}

fn blend_sized_once(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Result<Body, KernelError> {
    let small = size.start.min(size.end);
    if !(small > tol::LINEAR) {
        return Err(KernelError::new(format!("{} size must be positive (got {} mm)", kind.name(), short(small))).hint(format!("for no {0} leave out the {0} line; a param that can be 0 needs its range to start above 0", kind.name())));
    }
    if edges.is_empty() {
        return Err(KernelError::new("no edges to blend"));
    }
    let kept = without_end_caps(b, edges);
    let edges: &[EdgeId] = &kept;
    let size = law_reach(b, edges, size, kind)?;
    // Both loops of a flat band exactly twice the size wide (a shelled box's rim): the two
    // blends meet tangent on its middle line and eat it whole (`fullband`).
    if !size.varies()
        && !(kind == BlendKind::Fillet && crate::rollball::g2())
        && let Some(out) = crate::fullband::band_whole(b, edges, kind == BlendKind::Chamfer, size.start, feature)
    {
        return Ok(out);
    }
    // Fillets on both long edges of a flat strip exactly twice their radius wide eat the
    // whole face between them: that is the strip's full round.
    if kind == BlendKind::Fillet
        && !size.varies()
        && !crate::rollball::g2()
        && let Some(out) = eaten_whole(b, edges, size.start, feature)
    {
        return Ok(out);
    }
    // Chamfers likewise, setback half the strip's width: the bevels meet in a ridge.
    if kind == BlendKind::Chamfer
        && !size.varies()
        && let Some(out) = bevelled_whole(b, edges, size.start, feature)
    {
        return Ok(out);
    }
    blend_kept(b, edges, kind, size, feature).map_err(|e| {
        if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
            eprintln!("  blend raw err: {}", e.message);
        }
        // A size that is too big where a smaller one fits stays as it is; one that fits nowhere
        // near such a corner is the corner's fault.
        if e.fault.number("largest").is_some() || e.is(crate::FaultKind::OutlineTooSmall) {
            return e;
        }
        // Failed where the outline turns a sharp corner between curved side faces: say so.
        // A failure that names somewhere else is about that place, not the corner.
        let reach = 4.0 * small + 1.0;
        let mut corners: Vec<(Vec3, EdgeId)> = Vec::new();
        for &x in edges {
            let ed = &b.edges[x.ix()];
            for v in [ed.start, ed.end] {
                // (Not where the blend ends buried in what covers the edge: that is built.)
                if let Some(o) = side_corner(b, x, v, edges)
                    && !(crate::blend_end::on() && buried_at(b, x, v, edges, kind, size))
                {
                    corners.push((b.vertices[v.ix()].point, o));
                }
            }
        }
        let side_corner_near = |at: Option<Vec3>| -> Option<KernelError> {
            let &(p, o) = corners.iter().find(|(p, _)| at.is_none_or(|q| q.distance(*p) <= reach))?;
            let faces: Vec<String> = b.edge_faces(o).iter().map(|&f| b.faces[f.ix()].tag.to_string()).collect();
            // A loft from corners to a circle: its rim is round, and only the sides below it meet
            // in a line. A corner radius is no help there.
            let ends: Vec<Vec3> = edges
                .iter()
                .map(|x| &b.edges[x.ix()])
                .flat_map(|ed| [(ed.start, ed.curve.deriv(ed.t0)), (ed.end, -ed.curve.deriv(ed.t1))])
                .filter(|(v, _)| b.vertices[v.ix()].point.distance(p) < ploceus_geom::tol::LINEAR)
                .map(|(_, d)| d.normalized())
                .collect();
            let runs_on = matches!(ends[..], [a, c] if a.dot(c) < -1.0 + 1e-4);
            Some(
                KernelError::new(format!(
                    "a {} along an outline {} is not built yet: {} at ({:.2}, {:.2}, {:.2}), where {} meet",
                    kind.name(),
                    if runs_on { "whose curved side faces meet in a crease" } else { "that turns a sharp corner between curved side faces" },
                    if runs_on { "the crease ends" } else { "the corner is" },
                    p.x,
                    p.y,
                    p.z,
                    faces.join(" and ")
                )).place(p).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTerminate, crate::FaultKind::SharpCurvedCorner)
                .faces(b, &b.edge_faces(o), "corner")
                .hint(if runs_on && kind == BlendKind::Fillet {
                    "a chamfer builds on these edges: `chamfer … 1` in place of the fillet; or leave them sharp"
                } else if runs_on {
                    "make it smaller, or leave these edges sharp"
                } else {
                    "give the outline's corners a radius (`rect(40, 40, r: 4)`) so it runs on smoothly (a point of a `polygon` or `stroke` takes one: `[34, 20, r: 4]`), then round it whole; or leave these edges sharp"
                }),
            )
        };
        // Where a boolean lost track of the topology (edges crossing, a face it could not
        // rebuild, an invalid result) is where its trace broke, which for a tool built along a
        // whole outline need not be near the corner that broke it: such a place names no
        // place, and any such corner of the outline is the cause (a mug's rim lost at its far
        // side from the handle that pokes above it).
        let at = if e.fault.kind.is_topology() { None } else { e.fault.at };
        if let Some(c) = side_corner_near(at) {
            return c;
        }
        // The other places it failed, up to the first that this would say is such a corner.
        let mut e = e;
        if let Some(k) = e.spots.iter().skip(1).position(|s| side_corner_near(Some(s.at)).is_some()) {
            e.spots.truncate(k + 1);
        }
        e
    })
}

/// Where `edges` include both long sides of a flat four-sided face exactly `r * 2` across
/// (to 1e-6 mm), the face is rounded fully (`fullround`), and the rest of `edges` are rounded
/// on the result: those that ran along an eaten face's ends become the arcs between its end
/// faces and the round. None where there is no such face, or that way does not build (the
/// ordinary blend then says why).
fn eaten_whole(b: &Body, edges: &[EdgeId], r: f64, feature: &str) -> Option<Body> {
    let mut faces: Vec<FaceId> = Vec::new();
    let mut dirs: Vec<Vec3> = Vec::new();
    let mut used: Vec<EdgeId> = Vec::new();
    for &e in edges {
        let Curve::Line { dir, .. } = b.edges[e.ix()].curve else { continue };
        for f in b.edge_faces(e) {
            if faces.contains(&f) || !matches!(b.surface_of(f), Surface::Plane { .. }) {
                continue;
            }
            let own: Vec<EdgeId> = b.edges_of_face(f);
            if own.len() != 4 || b.faces[f.ix()].loops.len() != 1 {
                continue;
            }
            let ed = &b.edges[e.ix()];
            let p = ed.curve.eval(ed.t0);
            for &o in edges {
                if o == e || !own.contains(&o) {
                    continue;
                }
                let oe = &b.edges[o.ix()];
                let Curve::Line { dir: od, .. } = oe.curve else { continue };
                if dir.cross(od).length() > 1e-9 || [oe.start, oe.end].iter().any(|v| *v == ed.start || *v == ed.end) {
                    continue;
                }
                let q = oe.curve.eval(oe.curve.project(p));
                let w = p.distance(q);
                // The narrower way across: the other two edges are at least as long.
                let short = own.iter().filter(|x| **x != e && **x != o).all(|&x| {
                    let xe = &b.edges[x.ix()];
                    xe.curve.eval(xe.t0).distance(xe.curve.eval(xe.t1)) <= w + 1e-6
                });
                // Its ends may stop on any faces: the full round runs on past an end that is
                // not one flat face square to it and is cut by the faces there (`fullround`).
                if (w - 2.0 * r).abs() <= 1e-6 && short {
                    faces.push(f);
                    dirs.push(dir);
                    used.extend([e, o]);
                }
            }
        }
    }
    if faces.is_empty() {
        return None;
    }
    // Three picked edges meeting at a corner of an eaten face (a post rounded on every edge,
    // top and uprights) need a vertex blend there (a ball's patch, as on a capsule). Full
    // rounds and mitres would leave creases where the rounds cross instead, a shape that is
    // not the limit of smaller sizes: leave those to the ordinary blend, which says why.
    for &f in &faces {
        let own: Vec<EdgeId> = b.edges_of_face(f);
        for &x in &own {
            for v in [b.edges[x.ix()].start, b.edges[x.ix()].end] {
                if edges.iter().filter(|&&y| b.edges[y.ix()].start == v || b.edges[y.ix()].end == v).count() >= 3 {
                    return None;
                }
            }
        }
    }
    // Along the edges picked: a square face is as narrow both ways.
    let along: Vec<(FaceId, Option<Vec3>)> = faces.iter().zip(&dirs).map(|(&f, &d)| (f, Some(d))).collect();
    let (mid, _) = crate::fullround::full_round_along(b, &along, feature).ok()?;
    let eaten_tags: Vec<crate::topo::Tag> = faces.iter().map(|f| b.faces[f.ix()].tag.clone()).collect();
    let rest: Vec<EdgeId> = edges.iter().copied().filter(|e| !used.contains(e)).collect();
    if rest.is_empty() {
        return Some(mid);
    }
    // Outside edges across an eaten face's ends meet the long rounds in a mitre, as they do
    // on any wider strip (the rounds cross where the upright edges stay sharp): the full
    // round, cut by the same part with only those end edges rounded. At w = 2r this is the
    // limit of the mitred result, so the size does not jump as the strip narrows to 2r.
    let (ends, rest): (Vec<EdgeId>, Vec<EdgeId>) =
        rest.into_iter().partition(|&e| b.edge_faces(e).iter().any(|f| faces.contains(f)) && edge_is_sharp_outside(b, e));
    let mid = if ends.is_empty() {
        mid
    } else {
        let across = blend_sized(b, &ends, BlendKind::Fillet, Size::constant(r), feature).ok()?;
        let out = boolean(&mid, &across, BoolOp::Intersect).ok()?;
        // Each side rounds away material the other keeps (the full round keeps the corners
        // the end rounds take, and the other way round), so the mitre is smaller than both.
        // Where it is not (rounds tangent at a single point, as on a square post), the
        // intersection was not resolved: refuse rather than return one of the two.
        let (vm, va, vo) = (crate::mass::mass_props(&mid).volume, crate::mass::mass_props(&across).volume, crate::mass::mass_props(&out).volume);
        if vo > vm.min(va) - 1e-6 * (1.0 + vm.abs()) {
            return None;
        }
        out
    };
    if rest.is_empty() {
        return Some(mid);
    }
    // Other edges across an eaten face's ends (inside corners): now between that end face
    // and the round.
    let mut next: Vec<EdgeId> = Vec::new();
    let mut others: Vec<EdgeId> = Vec::new();
    for &e in &rest {
        let fs = b.edge_faces(e);
        let eaten = fs.iter().any(|f| faces.contains(f));
        if !eaten {
            others.push(e);
            continue;
        }
        let Some(&g) = fs.iter().find(|f| !faces.contains(f)) else { continue };
        let gt = &b.faces[g.ix()].tag;
        for x in (0..mid.edges.len() as u32).map(EdgeId) {
            let xf = mid.edge_faces(x);
            let on_g = xf.iter().any(|&h| mid.faces[h.ix()].tag == *gt || mid.faces[h.ix()].merged.contains(gt));
            let on_round = xf.iter().any(|&h| mid.faces[h.ix()].tag.feature == feature && !eaten_tags.contains(&mid.faces[h.ix()].tag));
            if on_g && on_round && !next.contains(&x) && !edge_is_smooth(&mid, x) {
                next.push(x);
            }
        }
    }
    for x in follow(b, &others, &mid, feature) {
        if !next.contains(&x) {
            next.push(x);
        }
    }
    if next.is_empty() {
        return None;
    }
    blend_sized(&mid, &next, BlendKind::Fillet, Size::constant(r), feature).ok()
}

/// As `eaten_whole` for chamfers of setback `s`, when the picked edges are just the long
/// sides of such faces (exactly `2 s` across): each face bevelled from both
/// sides to a ridge along its middle. None otherwise.
fn bevelled_whole(b: &Body, edges: &[EdgeId], s: f64, feature: &str) -> Option<Body> {
    let (faces, dirs, used) = strips_across(b, edges, s);
    if faces.is_empty() {
        return None;
    }
    // The other edges may only be the outside edges across the eaten faces' ends: those
    // bevels meet the ridge in a mitre (as on any wider strip), the bevelled strip cut by
    // the same part with only its ends chamfered.
    let rest: Vec<EdgeId> = edges.iter().copied().filter(|e| !used.contains(e)).collect();
    if !rest.iter().all(|&e| b.edge_faces(e).iter().any(|f| faces.contains(f)) && edge_is_sharp_outside(b, e)) {
        return None;
    }
    let along: Vec<(FaceId, Option<Vec3>)> = faces.iter().zip(&dirs).map(|(&f, &d)| (f, Some(d))).collect();
    let (mid, _) = crate::fullround::full_chamfer_along(b, &along, feature).ok()?;
    if rest.is_empty() {
        return Some(mid);
    }
    let across = blend_sized(b, &rest, BlendKind::Chamfer, Size::constant(s), feature).ok()?;
    let out = boolean(&mid, &across, BoolOp::Intersect).ok()?;
    // Each takes material the other keeps: the mitre is smaller than both (else the
    // intersection was not resolved).
    let (vm, va, vo) = (crate::mass::mass_props(&mid).volume, crate::mass::mass_props(&across).volume, crate::mass::mass_props(&out).volume);
    (vo < vm.min(va) - 1e-6 * (1.0 + vm.abs())).then_some(out)
}

/// The flat four-sided faces with both long sides among `edges`, exactly `2 r` across, the
/// narrower way: (faces, the direction each runs, the edges used).
fn strips_across(b: &Body, edges: &[EdgeId], r: f64) -> (Vec<FaceId>, Vec<Vec3>, Vec<EdgeId>) {
    let mut faces: Vec<FaceId> = Vec::new();
    let mut dirs: Vec<Vec3> = Vec::new();
    let mut used: Vec<EdgeId> = Vec::new();
    for &e in edges {
        let Curve::Line { dir, .. } = b.edges[e.ix()].curve else { continue };
        for f in b.edge_faces(e) {
            if faces.contains(&f) || !matches!(b.surface_of(f), Surface::Plane { .. }) {
                continue;
            }
            let own: Vec<EdgeId> = b.edges_of_face(f);
            if own.len() != 4 || b.faces[f.ix()].loops.len() != 1 {
                continue;
            }
            let ed = &b.edges[e.ix()];
            let p = ed.curve.eval(ed.t0);
            for &o in edges {
                if o == e || !own.contains(&o) || faces.contains(&f) {
                    continue;
                }
                let oe = &b.edges[o.ix()];
                let Curve::Line { dir: od, .. } = oe.curve else { continue };
                if dir.cross(od).length() > 1e-9 || [oe.start, oe.end].iter().any(|v| *v == ed.start || *v == ed.end) {
                    continue;
                }
                let w = p.distance(oe.curve.eval(oe.curve.project(p)));
                let short = own.iter().filter(|x| **x != e && **x != o).all(|&x| {
                    let xe = &b.edges[x.ix()];
                    xe.curve.eval(xe.t0).distance(xe.curve.eval(xe.t1)) <= w + 1e-6
                });
                // Ends on any faces, as in `eaten_whole`.
                if (w - 2.0 * r).abs() <= 1e-6 && short {
                    faces.push(f);
                    dirs.push(dir);
                    used.extend([e, o]);
                }
            }
        }
    }
    (faces, dirs, used)
}

/// A size that follows position: how far along its direction it reaches. A fillet's size is
/// set by its ball's centre, so its reach is where the balls at the picked edges' extreme
/// points have their centres (the start size at the least, the end size at the most); a
/// chamfer's, by its edge point.
fn law_reach(b: &Body, edges: &[EdgeId], size: Size, kind: BlendKind) -> Result<Size, KernelError> {
    let Some((d, l0, h0)) = size.along.filter(|_| size.varies()) else { return Ok(size) };
    // Ends given (one law shared by several blends): keep them.
    if l0.is_finite() && h0.is_finite() {
        return Ok(size);
    }
    let Some([lo, hi]) = Size::extremes(b, edges, d) else { return Ok(size) };
    let (l, h) = (lo[0].2, hi[0].2);
    if h - l < 1e-3 {
        return Err(KernelError::new(format!(
            "a {} that grows along ({}, {}, {}) needs edges that spread along it, but these all lie level across it",
            kind.name(),
            short(d.x),
            short(d.y),
            short(d.z)
        ))
        .hint("pick a direction the edges run along (`along x` for edges spread from -x to +x), or give one size"));
    }
    // The ball's centre from the edge point: the same distance from both faces.
    let centre = |(e, t, _): (EdgeId, f64, f64), s: f64| -> Vec3 {
        let p = b.edges[e.ix()].curve.eval(t);
        if kind == BlendKind::Chamfer {
            return p;
        }
        let Ok([a, c]) = sides(b, e, t) else { return p };
        let convex = (a.inward + c.inward).dot(a.normal) < 0.0;
        let den = 1.0 + a.normal.dot(c.normal);
        if den < 1e-6 {
            return p;
        }
        let off = (a.normal + c.normal) * (s / den);
        if convex { p - off } else { p + off }
    };
    // Where edges meet at the extreme point (a corner), the ball reaching furthest in: so the
    // size there is the start (end) size for every ball at that end.
    let x0 = lo.iter().map(|&x| centre(x, size.start).dot(d)).fold(f64::NEG_INFINITY, f64::max);
    let x1 = hi.iter().map(|&x| centre(x, size.end).dot(d)).fold(f64::INFINITY, f64::min);
    if x1 - x0 < 1e-3 {
        return Ok(Size { along: Some((d, l, h)), ..size });
    }
    Ok(Size { along: Some((d, x0, x1)), ..size })
}

fn blend_kept(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Result<Body, KernelError> {
    if size.varies() {
        // Only the general blend varies its size.
        return blend_pass(b, edges, kind, size, feature);
    }
    let size = size.start;
    // A chamfer round a flat face's whole outline that turns sharp corners beside curved walls
    // (a gear's bottom edges): one ruled loft (`outline_bevel`). Where the loft cannot be built
    // (a setback narrower than the size, as between a knurl's grooves), the edge-by-edge blend
    // below may still build it, as it did before the loft existed.
    let mut closes = None;
    if kind == BlendKind::Chamfer {
        match crate::outline_bevel::bevel(b, edges, size, feature, false) {
            Some(Ok(r)) => return Ok(r),
            // (The edges one by one may still build it; where they do not, that is why.)
            Some(Err(e)) if e.is(crate::FaultKind::OutlineTooSmall) => closes = Some(e),
            Some(Err(e)) if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() => eprintln!("  outline bevel: {}", e.message),
            _ => {}
        }
    }
    // A fillet likewise, where the walls stand square to the face: one rounded band
    // (`outline_round`), each side's round meeting the next in the crease where their
    // moved outlines meet. First where two curved walls meet at a sharp corner (a gear's
    // flank and tip), which the edge-by-edge blend cannot end at; else where that fails.
    // (Where the round does not fit the outline, that is the answer: the edges one by one
    // fare no better.)
    if kind == BlendKind::Fillet && !crate::rollball::g2() && crate::outline_bevel::curved_corner(b, edges) {
        return match outline_round(b, edges, size, feature, false) {
            Some(Ok(r)) => Ok(r),
            // (Two rounds that part at a neck: each cut by itself they may still meet over it.)
            Some(Err(e)) if e.is(crate::FaultKind::OutlineTooSmall) && e.fault.number("gap").is_some() => {
                blend_edges(b, edges, kind, size, feature).ok().filter(|r| crate::check::check(r).is_valid() && change(b, edges, kind, size, r) < 2.0).ok_or(e)
            }
            Some(Err(e)) if e.is(crate::FaultKind::OutlineTooSmall) => Err(e),
            // (A hole elsewhere in the face, not picked, is no reason to refuse: left as it is.)
            _ => blend_edges(b, edges, kind, size, feature).or_else(|e| match outline_round(b, edges, size, feature, true) {
                Some(Ok(r)) if crate::check::check(&r).is_valid() && change(b, edges, kind, size, &r) < 2.0 => Ok(r),
                _ => Err(e),
            }),
        };
    }
    blend_edges(b, edges, kind, size, feature).or_else(|e| match kind {
        BlendKind::Fillet if !crate::rollball::g2() && !crate::budget::over("rounding an outline") => match outline_round(b, edges, size, feature, true) {
            Some(Ok(r)) if crate::check::check(&r).is_valid() && change(b, edges, kind, size, &r) < 2.0 => Ok(r),
            // (Where the edges one by one left nothing between two rounds, that is the reason.)
            Some(Err(r)) if r.is(crate::FaultKind::OutlineTooSmall) && !e.is(crate::FaultKind::ZeroThickness) => Err(r),
            _ => Err(e),
        },
        // The outline by itself, the holes in the face left as they are or done after.
        BlendKind::Chamfer if !crate::budget::over("bevelling an outline") => match crate::outline_bevel::bevel(b, edges, size, feature, true) {
            Some(Ok(r)) if crate::check::check(&r).is_valid() && change(b, edges, kind, size, &r) < 2.0 => Ok(r),
            _ => Err(closes.unwrap_or(e)),
        },
        _ => Err(e),
    })
}

/// The fillet as one rounded band round a flat face's whole outline (`outline_round`), if
/// it applies.
fn outline_round(b: &Body, edges: &[EdgeId], size: f64, feature: &str, any: bool) -> Option<Result<Body, KernelError>> {
    let r = crate::outline_bevel::round(b, edges, size, feature, any)?;
    if let Err(e) = &r
        && std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some()
    {
        eprintln!("  outline round: {}", e.message);
    }
    Some(r)
}

/// `blend_kept` edge by edge (a chamfer's outline bevel aside).
pub(crate) fn blend_edges(b: &Body, edges: &[EdgeId], kind: BlendKind, size: f64, feature: &str) -> Result<Body, KernelError> {
    // An edge that runs into the sharp crease where two earlier blends meet (the mitre of a
    // rounded outline): its round runs on through them (below), unless the edge is curved,
    // when the crease would stand proud at its end.
    for &e in edges {
        let ed = &b.edges[e.ix()];
        if matches!(ed.curve, Curve::Line { .. }) || ed.start == ed.end {
            continue;
        }
        for (k, v) in [ed.start, ed.end].into_iter().enumerate() {
            // Ending on the faces it runs into, the tool is cut by the crease's far face
            // (`blend_end`): the blend ends where its surface meets that face.
            if !crate::blend_end::on()
                && !crate::carry::on()
                && let Some(o) = crease_at(b, e, v, edges)
                && mitre_partner(b, e, k, v, edges, &[]).is_none()
            {
                let p = b.vertices[v.ix()].point;
                let faces: Vec<String> = b.edge_faces(o).iter().map(|&f| b.faces[f.ix()].tag.to_string()).collect();
                return Err(KernelError::new(format!(
                    "a {} along a curved edge that ends where two rounded edges meet at a sharp corner is not built yet: the corner is at ({:.2}, {:.2}, {:.2}), between {}",
                    kind.name(),
                    p.x,
                    p.y,
                    p.z,
                    faces.join(" and ")
                )).place(p).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTerminate, crate::FaultKind::NotBuilt)
                .faces(b, &b.edge_faces(o), "corner")
                .edge(b, e, "edge")
                .hint("blend in the other order: round the edges that run into the corner first (say the upright edges of a box), then the outline; or round all of them in one fillet. Where the two rounded edges are bends of two outlines that come together there: move one bend along, clear of the other"));
            }
        }
    }
    // Corners where three selected edges meet: round one edge of each corner first; the other
    // two then run on through the new round corner as one smooth chain, and a fillet of the
    // same radius round a corner of that radius is a sphere: the rolling-ball corner.
    let mut split_spots: Option<Vec<Spot>> = None;
    if kind == BlendKind::Fillet
        && let Some((first, rest)) = corner_split(b, edges, false)
    {
        let sz = Size::constant(size);
        // Where that leaves a step (a ledge flush with its wall's end: an edge of the first pass
        // and one of the second meet at some other corner), the edges that make a corner
        // together go together.
        let grouped = |out: Body| -> Body {
            if crate::junction::wrong(b, &out).is_none() {
                return out;
            }
            let again = || {
                let (one, two) = corner_split(b, edges, true).filter(|(one, _)| *one != first)?;
                let mid = blend_pass(b, &one, kind, sz, feature).ok()?;
                let next = follow(b, &two, &mid, feature);
                let done = if next.is_empty() { mid } else { blend_pass(&mid, &next, kind, sz, feature).ok()? };
                crate::junction::wrong(b, &done).is_none().then_some(done)
            };
            again().unwrap_or(out)
        };
        match blend_pass(b, &first, kind, sz, feature) {
            Ok(mid) => {
                let next = follow(b, &rest, &mid, feature);
                if next.is_empty() {
                    return Ok(grouped(mid));
                }
                match blend_pass(&mid, &next, kind, sz, feature) {
                    Ok(out) => return Ok(grouped(out)),
                    // `next` may fail on a sliver face created by `first` (e.g. `round_.start`);
                    // fall through to try blending all original `edges` together on `b`.
                    Err(e) => {
                        if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
                            eprintln!("  corners first, then the rest: {}", e.message);
                        }
                        split_spots = Some(Vec::new())
                    }
                }
            }
            // A face too narrow or a corner tighter than `size` in `b` cannot fit unsplit either.
            Err(e) if e.is(crate::FaultKind::FaceTooNarrow) || e.is(crate::FaultKind::TooTight) => return Err(e),
            Err(e) => split_spots = Some(e.spots),
        }
    }
    // The whole pass runs only where the split one fails: say where that was.
    let r = blend_pass(b, edges, kind, Size::constant(size), feature).map_err(|mut e| {
        e.split_spots = split_spots;
        e
    });
    r.map_err(|e| {
        // A picked edge ending at a corner with an unpicked sharp edge (the floor of a
        // sharp-cornered pocket): the blend has to stop on that edge's faces.
        let open_corner = edges.iter().any(|&e| {
            let ed = &b.edges[e.ix()];
            [ed.start, ed.end].iter().any(|&v| {
                b.edges_at(v).iter().any(|&o| {
                    let oe = &b.edges[o.ix()];
                    !edges.contains(&o) && oe.start != oe.end && !edge_is_smooth(b, o)
                })
            })
        });
        if open_corner && e.hint.is_none() {
            e.hint("these edges end at sharp corners whose third edge is not rounded; round those corner edges first (say the upright edges, `edges(along: z)`), then these, or all of them in one fillet")
        } else {
            e
        }
    })
}

/// `edges` without the edges of an earlier blend's end caps (the small flat faces where a
/// blend stops part way along an outline) that meet another of `edges`: a blend along the
/// outline on from there ends on that cap (see `rollball::phantom`), which takes the cap's
/// edges with it.
pub fn without_end_caps(b: &Body, edges: &[EdgeId]) -> Vec<EdgeId> {
    let cap = |e: EdgeId| b.edge_faces(e).iter().any(|&f| matches!(b.faces[f.ix()].tag.role.as_str(), "start" | "end") && flat(b.surface_of(f)));
    let ends = |e: EdgeId| {
        let ed = &b.edges[e.ix()];
        [ed.start, ed.end]
    };
    edges
        .iter()
        .copied()
        .filter(|&e| !cap(e) || !edges.iter().any(|&o| o != e && !cap(o) && ends(o).iter().any(|v| ends(e).contains(v))))
        .collect()
}

/// After blending `picked` (part of a smooth closed outline, such as a face's rim) into `new`:
/// could the rest of that outline still be blended after it, at `size`? The kernel's error
/// for the rest if it is not built yet (a blend along part of an outline ends on a small flat
/// cap; the rest has to end on that cap). Only the tools are built, not the boolean.
pub fn rest_of_outline(old: &Body, picked: &[EdgeId], new: &Body, kind: BlendKind, size: f64, feature: &str) -> Option<KernelError> {
    let call = || crate::capture::Call::RestOfOutline { picked: picked.to_vec(), kind, size, feature: feature.to_string() };
    crate::capture::watch_opt(&[old, new], call, || rest_of_outline_watched(old, picked, new, kind, size, feature))
}

fn rest_of_outline_watched(old: &Body, picked: &[EdgeId], new: &Body, kind: BlendKind, size: f64, feature: &str) -> Option<KernelError> {
    // The picked blend left end caps: it stopped part way along an outline.
    if !new.faces.iter().any(|f| f.tag.feature == feature && matches!(f.tag.role.as_str(), "start" | "end")) {
        return None;
    }
    let sharp: Vec<EdgeId> = (0..old.edges.len() as u32).map(EdgeId).filter(|&e| !edge_is_smooth(old, e)).collect();
    let sharp = without_end_caps(old, &sharp);
    let mut rest: Vec<EdgeId> = Vec::new();
    for o in crate::rollball::chains(old, &sharp) {
        let all: Vec<EdgeId> = o.segs.iter().map(|s| s.edge).collect();
        if o.closed && all.iter().any(|e| picked.contains(e)) && !all.iter().all(|e| picked.contains(e)) {
            rest.extend(all.into_iter().filter(|e| !picked.contains(e)));
        }
    }
    if rest.is_empty() {
        return None;
    }
    let on = without_end_caps(new, &follow(old, &rest, new, ""));
    for ch in crate::rollball::chains(new, &on) {
        if let Err(e) = crate::rollball::chain_tools(new, &ch, kind, Size::constant(size), "rest", [0.0, 0.0], [false; 2], [false; 2], &[])
            && e.fault.kind.is_not_built()
        {
            return Some(e);
        }
    }
    None
}

/// Split `edges` at corners where three or more of them meet and no other edge does: a first
/// set with at most one edge at each such corner (the odd one out first: the one inside edge
/// between two outside ones, or the other way round; then upright ones), and the rest.
/// `grouped`: edges that meet at any other corner stay together, or none.
fn corner_split(b: &Body, edges: &[EdgeId], grouped: bool) -> Option<(Vec<EdgeId>, Vec<EdgeId>)> {
    let mut degree: std::collections::HashMap<u32, (usize, usize)> = std::collections::HashMap::new();
    for (i, ed) in b.edges.iter().enumerate() {
        if ed.start == ed.end || edge_is_smooth(b, EdgeId(i as u32)) {
            continue;
        }
        let picked = edges.contains(&EdgeId(i as u32));
        for v in [ed.start, ed.end] {
            let d = degree.entry(v.0).or_default();
            d.0 += 1;
            d.1 += picked as usize;
        }
    }
    let corner = |v: u32| degree.get(&v).is_some_and(|&(all, picked)| picked >= 3 && picked == all);
    if !edges.iter().any(|&e| corner(b.edges[e.ix()].start.0) || corner(b.edges[e.ix()].end.0)) {
        return None;
    }
    let upright = |e: EdgeId| match b.edges[e.ix()].curve {
        Curve::Line { dir, .. } => dir.normalized().z.abs() > 0.99,
        _ => false,
    };
    let ends = |e: EdgeId| [b.edges[e.ix()].start.0, b.edges[e.ix()].end.0];
    // Rounded first, the odd one out leaves the other two running on into each other through its
    // round. Any other first leaves a step there: and which one is upright turns with the part.
    let odd = |e: EdgeId| {
        let outside = edge_is_sharp_outside(b, e);
        ends(e).into_iter().filter(|&v| corner(v) && degree[&v].0 == 3).any(|v| edges.iter().filter(|&&o| o != e && ends(o).contains(&v)).all(|&o| edge_is_sharp_outside(b, o) != outside))
    };
    let mut order: Vec<EdgeId> = edges.to_vec();
    order.sort_by_key(|&e| (!odd(e), !upright(e)));
    if grouped {
        // Edges that meet at any other corner make it together: whole groups of them go first, one
        // edge at each corner of three, where that serves every such corner.
        let mut groups: Vec<Vec<EdgeId>> = Vec::new();
        for &e in &order {
            let meets = |g: &Vec<EdgeId>| g.iter().any(|&o| ends(o).into_iter().any(|v| !corner(v) && ends(e).contains(&v)));
            let (with, apart): (Vec<_>, Vec<_>) = groups.into_iter().partition(meets);
            groups = apart;
            // (In its place in the order: where the first of them was.)
            let mut g: Vec<EdgeId> = with.into_iter().flatten().collect();
            g.push(e);
            groups.push(g);
        }
        let place = |e: EdgeId| order.iter().position(|&o| o == e);
        groups.sort_by_key(|g| g.iter().filter_map(|&e| place(e)).min());
        let mut used: Vec<u32> = Vec::new();
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for g in groups {
            let cs: Vec<u32> = g.iter().flat_map(|&e| ends(e)).filter(|&v| corner(v)).collect();
            if !cs.is_empty() && cs.iter().enumerate().all(|(i, v)| !used.contains(v) && !cs[..i].contains(v)) {
                used.extend(cs);
                first.extend(g);
            } else {
                rest.extend(g);
            }
        }
        return degree.keys().all(|&v| !corner(v) || used.contains(&v)).then_some((first, rest));
    }
    let mut used: Vec<u32> = Vec::new();
    let (mut first, mut rest) = (Vec::new(), Vec::new());
    for e in order {
        let ed = &b.edges[e.ix()];
        let cs: Vec<u32> = [ed.start.0, ed.end.0].into_iter().filter(|&v| corner(v)).collect();
        if !cs.is_empty() && cs.iter().all(|v| !used.contains(v)) {
            used.extend(cs);
            first.push(e);
        } else {
            rest.push(e);
        }
    }
    // An edge with no such corner that meets one of the first set at its other end (an arm's
    // rim, where the block it leaves has an upright edge above and below it) goes with it: the
    // two rounds make their corner together, or not at all. So does what runs on from it.
    let free = |e: EdgeId| !ends(e).into_iter().any(corner);
    loop {
        let (go, stay): (Vec<EdgeId>, Vec<EdgeId>) = rest.iter().partition(|&&e| free(e) && first.iter().any(|&f| ends(f).into_iter().any(|v| ends(e).contains(&v))));
        if go.is_empty() {
            break;
        }
        first.extend(go);
        rest = stay;
    }
    Some((first, rest))
}

/// The edges of `new` (after a first blend pass) that carry on the `rest` of the selection
/// from `old`: what is left of those edges, and the round corners the first pass made
/// between two of them, or either side of one its rounds ate whole.
pub(crate) fn follow(old: &Body, rest: &[EdgeId], new: &Body, feature: &str) -> Vec<EdgeId> {
    // Is `p` on the old edge, or (`past`) on its curve carried on past its ends?
    let on = |e: EdgeId, p: Vec3, past: bool| {
        let ed = &old.edges[e.ix()];
        let mut t = ed.curve.project(p);
        if ed.curve.is_periodic() {
            t += ((((ed.t0 + ed.t1) / 2.0) - t) / TAU).round() * TAU;
        }
        ed.curve.eval(t).distance(p) < 1e-6 && (past || (t > ed.t0 - 1e-6 && t < ed.t1 + 1e-6))
    };
    let on_old = |p: Vec3| rest.iter().any(|&e| on(e, p, false));
    // An edge of `rest` that now runs on past its old end: a round of the first pass took away
    // the corner it ended at and laid more of it bare (an arm's rim where the block it leaves
    // had its upright edge rounded). Not where it has joined up with an old edge not picked.
    let runs_on = |ed: &crate::topo::Edge| {
        let at = |s: f64| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * s);
        let ps = [0.0, 0.05, 0.25, 0.5, 0.75, 0.95, 1.0].map(at);
        matches!(ed.curve, Curve::Line { .. })
            && rest.iter().any(|&e| on(e, ps[3], false) && ps.iter().all(|&p| on(e, p, true)))
            && ps.iter().all(|&p| on_old(p) || !(0..old.edges.len() as u32).map(EdgeId).any(|o| !rest.contains(&o) && on(o, p, false)))
    };
    let sharp: Vec<EdgeId> = (0..new.edges.len() as u32).map(EdgeId).filter(|&e| !edge_is_smooth(new, e)).collect();
    let mut out: Vec<EdgeId> = sharp
        .iter()
        .copied()
        .filter(|&e| {
            let ed = &new.edges[e.ix()];
            [ed.t0, (ed.t0 + ed.t1) / 2.0, ed.t1].iter().all(|&t| on_old(ed.curve.eval(t))) || runs_on(ed)
        })
        .collect();
    let touches = |v: VertexId, set: &[EdgeId]| set.iter().any(|&e| new.edges[e.ix()].start == v || new.edges[e.ix()].end == v);
    let corners: Vec<EdgeId> = sharp
        .iter()
        .copied()
        .filter(|e| !out.contains(e))
        .filter(|&e| new.edge_faces(e).iter().any(|f| new.faces[f.ix()].tag.feature == feature))
        .filter(|&e| {
            let ed = &new.edges[e.ix()];
            let left = |v: VertexId| touches(v, &out) || on_old(new.vertices[v.ix()].point);
            left(ed.start) && left(ed.end)
        })
        .collect();
    out.extend(corners);
    out
}

/// Of `edges`, which `follow` found on `new` for a second pass: the last hairs of creases the
/// first pass made, which are no pieces of an old edge. Where one of its rounds touches a face
/// of an old edge along a line that crosses the edge, the crease between the round and the
/// edge's other face runs out along the edge to that line, and lies on it for a hair's length
/// before. (Left out, the edge's own round runs on past the line by itself: `rollball::phantom`.)
pub(crate) fn crease_ends(new: &Body, edges: &[EdgeId], feature: &str) -> Vec<EdgeId> {
    let touches = |v: VertexId, e: EdgeId| new.edges[e.ix()].start == v || new.edges[e.ix()].end == v;
    let made = |f: &FaceId| new.faces[f.ix()].tag.feature == feature;
    // Does `e` lie on the curve of `x`, carried on?
    let along = |e: EdgeId, x: EdgeId| {
        let (ed, c) = (&new.edges[e.ix()], &new.edges[x.ix()].curve);
        [ed.t0, (ed.t0 + ed.t1) / 2.0, ed.t1].iter().all(|&t| {
            let p = ed.curve.eval(t);
            c.eval(c.project(p)).distance(p) < 1e-6
        })
    };
    // Each with the edge it runs out along.
    let mut ends: Vec<(EdgeId, EdgeId)> = Vec::new();
    for &e in edges {
        let (ed, fs) = (&new.edges[e.ix()], new.edge_faces(e));
        let on = [ed.start, ed.end].into_iter().find_map(|v| {
            edges.iter().copied().find(|&x| {
                let xs = new.edge_faces(x);
                x != e
                    && touches(v, x)
                    && along(e, x)
                    && new.edges_at(v).iter().any(|&s| {
                        let gs = new.edge_faces(s);
                        s != e && s != x && edge_is_smooth(new, s) && gs.iter().any(|g| made(g) && fs.contains(g)) && gs.iter().any(|f| !fs.contains(f) && xs.contains(f))
                    })
            })
        });
        ends.extend(on.map(|x| (e, x)));
    }
    // (And what runs on from one between the same two faces.)
    while let Some(next) = edges.iter().find_map(|&e| {
        let (ed, fs) = (&new.edges[e.ix()], new.edge_faces(e));
        let from = |h: EdgeId| (touches(ed.start, h) || touches(ed.end, h)) && new.edge_faces(h).iter().all(|f| fs.contains(f));
        ends.iter().find(|&&(h, x)| e != x && from(h) && along(e, x)).filter(|_| ends.iter().all(|z| z.0 != e)).map(|&(_, x)| (e, x))
    }) {
        ends.push(next);
    }
    ends.into_iter().map(|z| z.0).collect()
}

/// Is the surface flat: a plane, or a spline whose control points all lie in one plane?
pub(crate) fn flat(s: &Surface) -> bool {
    match s {
        Surface::Plane { .. } => true,
        Surface::Spline(sp) => sp.is_flat(),
        _ => false,
    }
}

/// Is this edge one of the exact (analytic) cases: straight between two planes, or round
/// where a plane meets a cylinder square-on?
fn analytic(b: &Body, e: EdgeId) -> bool {
    let edge = &b.edges[e.ix()];
    let Ok([s1, s2]) = sides(b, e, (edge.t0 + edge.t1) / 2.0) else { return false };
    // A face of the edge giving way at its end to a face tangent to it, across a line that
    // leans along the edge (a loft's side running into a rounded corner): the ball at the end
    // may touch that next face, which only the general blend follows.
    for (v, t) in [(edge.start, edge.t0), (edge.end, edge.t1)] {
        let along = edge.curve.deriv(t).normalized();
        let leans = b.edges_at(v).iter().any(|&o| {
            let oe = &b.edges[o.ix()];
            if o == e || !edge_is_smooth(b, o) {
                return false;
            }
            let fs = b.edge_faces(o);
            if !fs.contains(&s1.face) && !fs.contains(&s2.face) {
                return false;
            }
            let d = oe.curve.deriv(if oe.start == v { oe.t0 } else { oe.t1 }).normalized();
            d.dot(along).abs() > 1e-6
        });
        if leans {
            return false;
        }
    }
    match (&edge.curve, b.surface_of(s1.face), b.surface_of(s2.face)) {
        (Curve::Line { .. }, Surface::Plane { .. }, Surface::Plane { .. }) => true,
        (Curve::Circle { frame, radius }, a, c) => round_pair(a, c, frame, *radius),
        _ => false,
    }
}

/// One pass: a tool per edge, all cut (convex edges) or added (concave) at once. Chains of
/// edges with any edge outside the exact cases get one general (rolling-ball) tool each.
fn blend_pass(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str) -> Result<Body, KernelError> {
    // (Three may well build as mitres, but creased from the corner out: not what G2 asks for.)
    if crate::rollball::g2()
        && let Some(e) = g2_corner(b, edges, kind, 2)
    {
        return Err(e);
    }
    match blend_pass_buried(b, edges, kind, size, feature, true) {
        // Where the rounds' own crease would not build, the plane halving the corner may (exact
        // where the two rounds mirror each other there).
        Err(e) if CURVED_CREASE_USED.with(|c| c.replace(false)) => {
            if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
                eprintln!("  curved creases failed ({}); halving planes instead", e.message);
            }
            // The places this pass names besides its first are ones a pass without the first
            // would fail at next only where the halving planes fail there too.
            blend_pass_buried(b, edges, kind, size, feature, false).map_err(|e2| {
                let mut e = e;
                agree(&mut e.spots, &e2.spots);
                e
            })
        }
        Err(e) if crate::rollball::g2() => Err(crease_turns(b, edges, kind).or_else(|| g2_corner(b, edges, kind, 1)).unwrap_or(e)),
        Err(e) => Err(crease_turns(b, edges, kind).unwrap_or(e)),
        r => r,
    }
}

/// A G2 fillet that failed where its edges meet in a sharp corner (a box's top outline): the
/// precise refusal. Its section leaves each face touching it to third order, and where the
/// rounds of two edges meet past a corner their surfaces and faces cannot be cut cleanly.
/// Only corners where at least `least` others meet a chain's end.
fn g2_corner(b: &Body, edges: &[EdgeId], kind: BlendKind, least: usize) -> Option<KernelError> {
    for ch in crate::rollball::chains(b, edges) {
        if ch.closed {
            continue;
        }
        let ends = [(&ch.segs[0], true), (ch.segs.last()?, false)];
        for (sg, first) in ends {
            let ed = &b.edges[sg.edge.ix()];
            let at_start = (sg.tb > sg.ta) == first;
            let v = if at_start { ed.start } else { ed.end };
            let others = edges.iter().filter(|&&o| o != sg.edge && !ch.segs.iter().any(|s| s.edge == o)).filter(|&&o| b.edges[o.ix()].start == v || b.edges[o.ix()].end == v).count();
            if others < least {
                continue;
            }
            if others >= 2 {
                let p = b.vertices[v.ix()].point;
                return Some(
                    KernelError::new(format!("a G2 {} is not built yet where three of its edges meet at a corner (a suitcase corner), near ({:.2}, {:.2}, {:.2})", kind.name(), p.x, p.y, p.z)).place(p).kind(crate::FaultKind::NotBuilt)
                        .hint("leave one of the three edges out (two G2 rounds meet at a sharp corner in a mitre: `fillet body.top.edges 3 continuity: G2` builds), or round the edges standing at the corners first (`fillet body.edges(along: z) 4`), then the G2 fillet runs round them as one loop"),
                );
            }
            if others == 1 {
                let p = b.vertices[v.ix()].point;
                return Some(
                    KernelError::new(format!("a G2 {} is not built yet where its edges meet in a sharp corner between faces that are not flat, or that the two rounds leave at different angles, near ({:.2}, {:.2}, {:.2})", kind.name(), p.x, p.y, p.z)).place(p).kind(crate::FaultKind::NotBuilt)
                        .hint("round that corner first so the edges run on smoothly into each other (fillet the edges standing at the corners, e.g. `fillet body.edges(along: z) 4`, or start from a rounded_box), then the G2 fillet runs round them as one loop"),
                );
            }
        }
    }
    None
}

/// A failed blend along a crease between two faces that the chains split at a vertex where
/// the crease runs on between the same two faces (a turning point of the crease, as where a
/// ball meets a cylinder, at which its parameter turns back): the precise refusal.
fn crease_turns(b: &Body, edges: &[EdgeId], kind: BlendKind) -> Option<KernelError> {
    for ch in crate::rollball::chains(b, edges) {
        if ch.closed {
            continue;
        }
        for (sg, first) in [(&ch.segs[0], true), (ch.segs.last()?, false)] {
            let ed = &b.edges[sg.edge.ix()];
            let v = if (sg.tb > sg.ta) == first { ed.start } else { ed.end };
            let faces = b.edge_faces(sg.edge);
            let same = edges.iter().any(|&o| {
                o != sg.edge && (b.edges[o.ix()].start == v || b.edges[o.ix()].end == v) && {
                    let of = b.edge_faces(o);
                    of.len() == 2 && faces.len() == 2 && of.iter().all(|f| faces.contains(f))
                }
            });
            if same {
                let p = b.vertices[v.ix()].point;
                let name = |f: FaceId| b.faces[f.ix()].tag.to_string();
                return Some(
                    KernelError::new(format!(
                        "a {} along the crease between {} and {} is not built yet where the crease turns back on itself, near ({:.2}, {:.2}, {:.2}) (as where a ball meets a cylinder)",
                        kind.name(),
                        name(faces[0]),
                        name(faces[1]),
                        p.x,
                        p.y,
                        p.z
                    )).place(p).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTrace, crate::FaultKind::NotBuilt)
                    .faces(b, &faces[..2], "crease")
                    .hint("a smaller size does not help here; leave this crease sharp, or place the shape so the crease runs round without turning back (a ball standing on a flat face, a cylinder standing square out of the body)"),
                );
            }
        }
    }
    None
}

/// Keep of `spots` (past its first, the error's own place) only the run that `other` names in
/// the same order.
fn agree(spots: &mut Vec<Spot>, other: &[Spot]) {
    let n = spots.iter().zip(other).take_while(|(a, o)| a.tag == o.tag).count().max(1);
    spots.truncate(n);
}

thread_local! {
    /// Set by a pass that met a corner it built with `curved_creases`.
    static CURVED_CREASE_USED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Set by a pass that ended a blend buried in the part (`carry::sunk`), and then could not
    /// join it on or had some of its flat end left showing.
    static SUNK_FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `blend_pass_with`; where an end it buried in the part (`carry::sunk`) did not join on, or
/// showed, again with that end at another place (see there). Any place inside is as good,
/// and the join that grazes an edge at one need not at the next.
fn blend_pass_buried(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str, curved_creases: bool) -> Result<Body, KernelError> {
    SUNK_FAILED.with(|c| c.set(false));
    let first = blend_pass_with(b, edges, kind, size, feature, curved_creases, 0);
    if first.is_ok() || !SUNK_FAILED.with(|c| c.replace(false)) {
        return first;
    }
    let used = CURVED_CREASE_USED.with(|c| c.get());
    for place in 1..=2 {
        let again = blend_pass_with(b, edges, kind, size, feature, curved_creases, place);
        SUNK_FAILED.with(|c| c.set(false));
        if again.is_ok() {
            return again;
        }
    }
    CURVED_CREASE_USED.with(|c| c.set(used));
    first
}

fn blend_pass_with(b: &Body, edges: &[EdgeId], kind: BlendKind, size: Size, feature: &str, curved_creases: bool, sunk_again: u8) -> Result<Body, KernelError> {
    crate::budget::guard("rounding edges (a blend pass)")?;
    CURVED_CREASE_USED.with(|c| c.set(false));
    // Each edge's tool, joined at the end (`blend_join`): cutting tools and adding ones.
    let mut cut_tools: Vec<crate::blend_join::Piece> = Vec::new();
    let mut add_tools: Vec<crate::blend_join::Piece> = Vec::new();
    let mut touching: Vec<(Surface, Surface)> = Vec::new();
    let mut exact: Vec<EdgeId> = Vec::new();
    let mut general: Vec<crate::rollball::Chain> = Vec::new();
    for ch in crate::rollball::chains(b, edges) {
        if size.varies() || crate::rollball::g2() || crate::carry::on() || ch.segs.iter().any(|s| !analytic(b, s.edge)) {
            general.push(ch);
        } else {
            exact.extend(ch.segs.iter().map(|s| s.edge));
        }
    }
    // Edges that are in no chain (a face pair the chain walk could not orient) stay exact.
    for &e in edges {
        if !exact.contains(&e) && !general.iter().any(|c| c.segs.iter().any(|s| s.edge == e)) {
            exact.push(e);
        }
    }
    let picked = edges;
    let general_edges: Vec<EdgeId> = general.iter().flat_map(|c| c.segs.iter().map(|s| s.edge)).collect();
    let edges: &[EdgeId] = &exact;
    let sz = size.start;
    // Fast-fail before building/unioning any tool solids if an exact edge lacks room for `sz`.
    for &e in edges {
        if let Err(err) = check_edge_room(b, e, kind, sz) {
            return Err(err);
        }
    }
    let mut apart: Vec<Body> = Vec::new();
    // Corners where G2 rounds meet in a mitre already taken by a tool in `cut_tools`.
    let mut g2_taken: Vec<VertexId> = Vec::new();
    // The tools of one chain, with the ends it meets others at in a G2 mitre and what they
    // only touch.
    // Also its ends where the crease goes on into a body that covers it (`carry::sinks_by`):
    // where, how far round, and whether buried there (`carry::sunk`).
    type Made = (Vec<(Body, bool, Vec<(Surface, Surface)>)>, Vec<VertexId>, Vec<(VertexId, crate::rollball::Tool)>, Vec<(Vec3, f64, bool)>);
    let open_ends = open_ends(b, picked);
    let chain = |ch: &crate::rollball::Chain| -> Result<Made, KernelError> {
        let mut g2_mitres: Vec<VertexId> = Vec::new();
        // Chain ends meeting another picked edge in a mitre: run on past the corner (where
        // the edge and faces carry on) and trim on the plane halving the corner.
        let reach = 4.0 * size.start.max(size.end) + 1.0;
        let mut ext = [0.0, 0.0];
        let mut trims: Vec<(Vec3, Vec3)> = Vec::new();
        let mut holds: Vec<(Vec3, Vec3, f64)> = Vec::new();
        let mut walls: Vec<EndWalls> = Vec::new();
        // Carried on past corners along curved edges (`carry`): the body the tools are built on,
        // and what both blends at a corner that turns in would do past it.
        let mut on_with: Option<Body> = None;
        let mut past: Vec<(VertexId, crate::rollball::Tool)> = Vec::new();
        let mut stops: Vec<(VertexId, FaceId, f64)> = Vec::new();
        // What stands in the way of a tool carried on into the open (the face, a point of it, and
        // how far the tool goes on).
        let mut stand: Vec<(FaceId, Vec3, f64)> = Vec::new();
        // Ends that go on into a body that covers their crease (where they end, how far round
        // their section reaches, and whether buried there), and which of the chain's two were
        // carried on there.
        let mut sunk: Vec<(Vec3, f64, bool)> = Vec::new();
        let mut gone_in = [false, false];
        // Its ends that run on up to a slanted face they end on.
        let mut on_to_wall = [false, false];
        if !ch.closed {
            let m = ch.segs.len();
            for (k, sg) in [(0usize, &ch.segs[0]), (1, &ch.segs[m - 1])] {
                let ed = &b.edges[sg.edge.ix()];
                let at = if k == 0 { sg.ta } else { sg.tb };
                let forward = sg.tb > sg.ta;
                let v = if (k == 1) == forward { ed.end } else { ed.start };
                // Where the edge fades out, its faces tangent at the vertex, the blend narrows to
                // the vertex and ends there: nothing to run on into or to be trimmed by, whatever
                // else comes to that vertex, and no direction to run on in.
                if crate::rollball::fades(b, sg.left, sg.right, b.vertices[v.ix()].point) {
                    continue;
                }
                let Ok(sd) = sides(b, sg.edge, at) else { continue };
                let along = ed.curve.deriv(at).normalized() * if forward { 1.0 } else { -1.0 };
                let out = if k == 0 { -along } else { along };
                let mine: Vec<EdgeId> = ch.segs.iter().map(|s| s.edge).collect();
                let others: Vec<EdgeId> = picked.iter().copied().filter(|o| !mine.contains(o)).collect();
                // (A chain of one edge, carried on at its first end already: that stays.)
                let kept = k == 1 && m == 1 && ext[0] > 0.0 && on_with.is_some();
                if crate::carry::on()
                    && let Some(c) = crate::carry::corner(b, sg.edge, v, out, picked)
                {
                    let at_end = (k == 1) == forward;
                    let big = size.start.max(size.end);
                    let short_of = || {
                        KernelError::new(format!("a {} cannot be carried on past the sharp corner at ({:.2}, {:.2}, {:.2})", kind.name(), b.vertices[v.ix()].point.x, b.vertices[v.ix()].point.y, b.vertices[v.ix()].point.z))
                            .at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTerminate, crate::FaultKind::SharpCurvedCorner)
                    };
                    let base = on_with.as_ref().unwrap_or(b);
                    if c.turns_in {
                        // (The two contacts on the face they share cross this far on: each runs
                        // beside its own edge, as far from it as that edge's faces set it back.
                        // Where the other's lies farther from its edge than this one's from its
                        // own (a wall that leaves the face at a slant beside one that stands
                        // square on it), this one has farther to go to cross it.)
                        let set_back = |opening: f64| if kind == BlendKind::Fillet { big / (opening / 2.0).dtan() } else { big };
                        let back = set_back(sd[0].inward.dot(sd[1].inward).clamp(-1.0, 1.0).dacos());
                        if c.turn > 2.6 {
                            return Err(short_of());
                        }
                        let even = back * (c.turn / 2.0).dtan();
                        let cross = match c.opens.map(set_back) {
                            Some(other) if c.turn.dsin() > 0.2 => even.max(((other - back * c.turn.dcos()) / c.turn.dsin()).min(4.0 * even + 2.0 * big)),
                            _ => even,
                        };
                        let far = [(1.4, 0.5), (1.15, 0.15)].map(|(m, more)| m * cross + more * big + 0.05);
                        // Past that crossing the other blend still takes what lies under it behind
                        // this one's wall, out to where its own contact crosses this edge's way on:
                        // the tool has to reach there, or what both take ends on its cap and a
                        // notch is left in the corner. (Farther than the crossing where the outline
                        // turns less than about a right angle.)
                        let other = c.opens.map_or(back, set_back);
                        let whole = (c.turn.dsin() > 0.2 && crate::carry::how() != crate::carry::How::Near).then(|| 1.1 * other / c.turn.dsin() + 0.05 * big + 0.02).filter(|w| *w > far[0]);
                        // (Less far where the walls do not go on that long.)
                        let (with, ahead) = whole
                            .into_iter()
                            .chain(far)
                            .find_map(|ahead| Some((crate::carry::carried(base, sg.edge, at_end, ahead + 0.01, kept)?, ahead)))
                            .ok_or_else(short_of)?;
                        on_with = Some(with);
                        ext[k] = ahead;
                        stops.push((v, c.wall, ahead));
                    } else {
                        // Where the outline all but runs on, one tool's end is inside the other
                        // however far it goes: just past where the two meet will do.
                        let slight = (c.turn < 0.1).then_some(0.3 * big + 0.05);
                        let far = [0.5, 1.0, 2.0, 4.0, 8.0].into_iter().find_map(|x| {
                            if let Some(run) = slight {
                                return Some((crate::carry::carried(base, sg.edge, at_end, run + 0.01, kept)?, run));
                            }
                            let reach = x * big + 0.5;
                            let with = crate::carry::carried(base, sg.edge, at_end, reach, kept)?;
                            crate::carry::clear(&with, sg.edge, at_end, c.wall, kind, big, reach).map(|r| (with, r))
                        });
                        let (with, run) = far.ok_or_else(short_of)?;
                        on_with = Some(with);
                        ext[k] = run;
                        // (Into the open, but for what the next edge ends on where that one is
                        // shorter than this goes on: the tool stops there.)
                        let front = |f: FaceId| {
                            let Surface::Plane { frame } = b.surface_of(f) else { return false };
                            let n = crate::blend_end::normal_at(b, f, frame.origin);
                            [ed.t0, 0.5 * (ed.t0 + ed.t1), ed.t1].iter().all(|&t| (ed.curve.eval(t) - frame.origin).dot(n) > tol::LINEAR)
                        };
                        for &o in others.iter().filter(|&&o| b.edge_faces(o).contains(&c.wall)) {
                            let oe = &b.edges[o.ix()];
                            let to = if oe.start == v { oe.end } else if oe.end == v { oe.start } else { continue };
                            if oe.curve.length(oe.t0, oe.t1).abs() > run + big {
                                continue;
                            }
                            let at = b.edges_at(to);
                            for f in at.iter().flat_map(|&x| b.edge_faces(x)).filter(|&f| !b.edge_faces(o).contains(&f) && front(f)) {
                                if !stand.iter().any(|x: &(FaceId, Vec3, f64)| x.0 == f) {
                                    stand.push((f, b.vertices[to.ix()].point, run));
                                }
                            }
                        }
                    }
                    continue;
                }
                // An end no other picked edge comes to, at a corner that sticks out: on through
                // the face there into the open, far enough to be clear of it.
                if crate::carry::leaves_out()
                    && !crate::blend_end::on()
                    && let Some(wall) = crate::carry::leaves_by(b, sg.edge, v, out, picked)
                {
                    let at_end = (k == 1) == forward;
                    let big = size.start.max(size.end);
                    let base = on_with.as_ref().unwrap_or(b);
                    let far = [0.5, 1.0, 2.0, 4.0].into_iter().find_map(|x| {
                        let reach = x * big + 0.5;
                        let with = crate::carry::carried(base, sg.edge, at_end, reach, kept)?;
                        crate::carry::clear(&with, sg.edge, at_end, wall, kind, big, reach).map(|r| (with, r))
                    });
                    if let Some((with, run)) = far {
                        on_with = Some(with);
                        ext[k] = run;
                        continue;
                    }
                }
                // An end no other picked edge comes to, where three inside creases meet: the crease
                // goes on into a third body that covers it. The fill runs on along it until its end
                // is buried there, and meets that body's face wherever the two cross.
                let mut sinks = false;
                if let Some(wall) = crate::carry::sinks_by(b, sg.edge, v, out, picked) {
                    let at_end = (k == 1) == forward;
                    let p = b.vertices[v.ix()].point;
                    let curved = !matches!(ed.curve, Curve::Line { .. } | Curve::Circle { .. }) && crease_at(b, sg.edge, v, picked).is_some();
                    let s = size.start.max(size.end);
                    if !crate::blend_end::on() {
                        // (Made another way, its flat end may not show there either.)
                        if curved {
                            sunk.push((p, crate::carry::wide_at(b, sg.edge, at_end, kind, s), false));
                        }
                    } else {
                        let base = on_with.as_ref().unwrap_or(b);
                        match crate::carry::sunk(b, base, sg.edge, at_end, wall, kind, s, kept, &open_ends, sunk_again) {
                            Some(s) => {
                                on_with = Some(s.with);
                                ext[k] = s.run;
                                gone_in[k] = true;
                                sunk.push((s.at, s.wide, true));
                                continue;
                            }
                            // (Stopped flat at the corner it would end short of that body, or proud of it.)
                            None if curved => {
                                return Err(KernelError::new(format!(
                                    "a {} that runs on into {} at ({:.2}, {:.2}, {:.2}) is not built yet where its end does not come to lie inside it",
                                    kind.name(),
                                    b.faces[wall.ix()].tag,
                                    p.x,
                                    p.y,
                                    p.z
                                ))
                                .place(p)
                                .at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTerminate, crate::FaultKind::NotBuilt)
                                .face(b, wall, "wall"));
                            }
                            // (Not on by a length no one has looked at: cut by the face, as any end on one.)
                            None => sinks = true,
                        }
                    }
                }
                if let Some((_, nb, extend)) = mitre_at(b, sg.edge, &sd, v, out, &others, |_| true) {
                    if extend {
                        ext[k] = reach;
                    }
                    trims.push((b.vertices[v.ix()].point, nb));
                    walls.extend(end_on_walls(b, v, &sd, out, &others, kind, size.start.min(size.end), ed.curve.length(sg.ta.min(sg.tb), sg.ta.max(sg.tb)), false));
                } else if let Some(nb) = (crate::rollball::g2() && !size.varies() && matches!(ed.curve, Curve::Line { .. })).then(|| g2_outline_mitre(b, &sd, v, out, &others)).flatten() {
                    // Past the corner the plane trims the whole tool away: run on only far
                    // enough that its cap lies wholly beyond the plane.
                    ext[k] = 0.25 * size.start.max(size.end) + 0.2;
                    trims.push((b.vertices[v.ix()].point, nb));
                    g2_mitres.push(v);
                } else if !sinks
                    && let Some(run) = through_crease(b, sg.edge, v, picked, size.start.max(size.end))
                {
                    ext[k] = run;
                } else if let Some(h) = corner_hold(b, &sd, v, out, &others, size, kind) {
                    holds.push(h);
                } else if let Some(w) = end_on_walls(b, v, &sd, out, &others, kind, size.start.min(size.end), ed.curve.length(sg.ta.min(sg.tb), sg.ta.max(sg.tb)), true) {
                    ext[k] = w.run_on(size.start.max(size.end));
                    walls.push(w);
                    // (Stopped flat at the end, it would leave a sliver standing against the face.)
                    on_to_wall[k] = true;
                }
                // A curve that is not a line or a circle does not go on by itself.
                if (crate::carry::on() || on_to_wall[k]) && ext[k] > 0.0 && matches!(ed.curve, Curve::Spline(_) | Curve::Section(_)) {
                    let at_end = (k == 1) == forward;
                    let base = on_with.as_ref().unwrap_or(b);
                    let gone_on = [1.0, 0.6, 0.35].into_iter().find_map(|m| Some((crate::carry::carried(base, sg.edge, at_end, m * ext[k] + 0.01, kept)?, m * ext[k])));
                    if let Some((with, run)) = gone_on {
                        on_with = Some(with);
                        ext[k] = run;
                    } else {
                        on_to_wall[k] = false;
                    }
                }
            }
        }
        // A size that varies meets itself at such a corner in a step: each run of edges
        // between corners sizes itself, and the trim leaves a flat between their ends.
        if size.varies() && !trims.is_empty() {
            let (p, _) = trims[0];
            let (what, hint) = if size.by_position() {
                (
                    "whose size follows position",
                    "give the hole's or boss's corners a radius (`pocket(…, r: 4)`), so its rim runs on smoothly; or give the edges one size".to_string(),
                )
            } else {
                (
                    "whose size changes along its edges",
                    format!(
                        "each edge between such corners would run from {0} to {1} on its own, in a step at every corner: give the corners a radius (`pocket(…, r: 4)`) and the size a direction (`{0}..{1} along x`), so it runs round the rim with no step; or give the edges one size",
                        crate::fullround::short(size.start),
                        crate::fullround::short(size.end)
                    ),
                )
            };
            return Err(KernelError::new(format!(
                "a {} {what} is not built yet where its edges meet in a corner that turns back, near ({:.2}, {:.2}, {:.2}) (the rim of a sharp-cornered hole or pocket, the foot of a sharp-cornered boss)",
                kind.name(),
                p.x,
                p.y,
                p.z
            )).place(p).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTerminate, crate::FaultKind::NotBuilt)
            .hint(hint));
        }
        let tools = crate::rollball::chain_tools(on_with.as_ref().unwrap_or(b), ch, kind, size, feature, ext, gone_in, on_to_wall, &holds)?;
        let mut made = Vec::new();
        for tool in tools {
            let mut tool = tool;
            // At a corner that turns in: the whole tool for what both do past it, and up to the
            // other wall by itself.
            for &(v, _, _) in &stops {
                past.push((v, tool.clone()));
            }
            for &(v, wall, ahead) in &stops {
                // (Up to where the other wall, carried on, has it: there both apply.)
                let w = crate::blend_end::Wall { face: wall, at: b.vertices[v.ix()].point, air: !tool.convex, tangent: false, carries: None };
                let half = crate::blend_end::side_solid(b, &w, 1.5 * ahead + 2.0 * size.start.max(size.end)).ok_or_else(|| KernelError::new(format!("a {} that runs into {} is not built yet there", kind.name(), b.faces[wall.ix()].tag)).kind(crate::FaultKind::NotBuilt))?;
                tool.body = boolean(&tool.body, &half, BoolOp::Subtract).map_err(|e| corner(e, kind))?;
            }
            for &(f, at, run) in &stand {
                let w = crate::blend_end::Wall { face: f, at, air: false, tangent: false, carries: None };
                if let Some(half) = crate::blend_end::side_solid(b, &w, 2.0 * run + 4.0 * size.start.max(size.end)) {
                    tool.body = boolean(&tool.body, &half, BoolOp::Subtract).map_err(|e| corner(e, kind))?;
                }
            }
            for &(vp, nb) in &trims {
                let x = nb.any_perpendicular().normalized();
                let hf = Frame { origin: vp, x, y: nb.cross(x), z: nb };
                let span = tool.body.bounds().map_or(1.0, |(lo, hi)| (hi - lo).length());
                let big = 4.0 * (span + reach);
                let cut = |tool: &Body, wide: f64, deep: f64| {
                    let half = extrude(&hf, &Profile::rect(wide, wide), deep, &ExtrudeNames::new("trim"))?;
                    boolean(tool, &half, BoolOp::Subtract).map_err(|e| corner(e, kind))
                };
                // Every edge of the chain is still in what is left of the tool, all along (but
                // for the corner itself).
                let big_size = size.start.max(size.end);
                let whole = |t: &Body| {
                    ch.segs.iter().all(|s| {
                        let ed = &b.edges[s.edge.ix()];
                        // (Close enough together to see a stretch no longer than the blend is wide.)
                        let len = ed.curve.length(ed.t0, ed.t1).abs();
                        let n = (2.0 * len / big_size).clamp(12.0, 400.0) as usize;
                        (1..n).map(|k| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / n as f64)).filter(|p| p.distance(vp) > 2.0 * big_size).all(|p| {
                            t.edges.iter().any(|x| crate::mesh_gap::dist_to_edge(&x.curve, x.t0, x.t1, p) <= 1e-5)
                        })
                    })
                };
                let all = cut(&tool.body, big, big)?;
                tool.body = if whole(&all) {
                    all
                } else {
                    // A chain that doubles back (round a slot's end) has edges past the plane that
                    // have nothing to do with this corner: only what is near it is cut, by a
                    // box that leaves no mark but the plane's (its other sides miss the tool).
                    let near = reach + big_size;
                    let clean = |t: &Body| !t.faces.iter().any(|f| f.tag.feature == "trim" && f.tag.role != "bottom");
                    [3.0, 2.0, 1.4, 1.0]
                        .into_iter()
                        .flat_map(|d| [3.0, 2.0, 1.4, 1.0].map(|w| (w, d)))
                        .find_map(|(w, d)| cut(&tool.body, w * near, d * near).ok().filter(|t| clean(t) && whole(t)))
                        .ok_or_else(|| corner(KernelError::new("the corner's plane cuts off another edge of the chain"), kind))?
                };
            }
            tool.body = cut_by_walls(b, tool.body, &walls, size.start.max(size.end), kind)?;
            let mut touching = end_touching(b, &walls);
            touching.extend(tool.touching.iter().cloned());
            made.push((tool.body, tool.convex, touching));
        }
        Ok((made, g2_mitres, past, sunk))
    };
    let mut past_corners: Vec<(VertexId, crate::rollball::Tool)> = Vec::new();
    let mut sunk_ends: Vec<(Vec3, f64, bool)> = Vec::new();
    for (tools, g2_mitres, past, sunk) in crate::par::try_map(&general, chain)? {
        past_corners.extend(past);
        sunk_ends.extend(sunk);
        for (body, convex, touches) in tools {
            touching.extend(touches);
            // Two cutting tools that cross where their contact lines on a common face meet
            // (the rounds of two edges into a sharp corner, run on past it) may not join; each
            // is cut from the part in turn instead.
            // Two G2 rounds mitred at one corner meet along the same crease, made twice (once
            // on each one's cut): joined, those two copies leave slivers between them. One of
            // each such pair is cut from the part on its own, after the rest.
            if convex && g2_mitres.iter().any(|v| g2_taken.contains(v)) {
                apart.push(body);
                continue;
            }
            g2_taken.extend(g2_mitres.iter().copied());
            let acc = if convex { &mut cut_tools } else { &mut add_tools };
            // (Carried on past a corner that turns, two that fill may meet along its edge alone.)
            acc.push(crate::blend_join::Piece { body, apart_ok: convex || crate::carry::on() });
        }
    }
    // Sharp corners where two round edges' cutting tools would run on into each other (the
    // outline of two overlapping cylinders): (corner, edge, which end of it, how far short of
    // the corner its own tool stops).
    type RoundCorner = (VertexId, EdgeId, usize, f64);
    let mut round_corners: Vec<RoundCorner> = Vec::new();

    let mut tool_surfaces: Vec<(EdgeId, Vec<Surface>)> = Vec::new();
    let order = chain_order(b, edges);
    // The first edge (in `order`) with a corner built with curved creases.
    let curved_at = std::sync::atomic::AtomicUsize::new(usize::MAX);
    // The tool of one edge: whether it cuts, whether it is trimmed at an end, what it only
    // touches, and its round corners.
    struct EdgeTool {
        body: Body,
        convex: bool,
        trimmed: bool,
        is_circle: bool,
        touching: Vec<(Surface, Surface)>,
        corners: Vec<RoundCorner>,
    }
    let edge_tool = |&e: &EdgeId| -> Result<EdgeTool, KernelError> {
        let mut round_corners: Vec<RoundCorner> = Vec::new();
        let curved = || {
            let at = order.iter().position(|o| *o == e).unwrap_or(0);
            curved_at.fetch_min(at, std::sync::atomic::Ordering::Relaxed);
        };
        let size = sz;
        let ed = &b.edges[e.ix()];
        // Where the next picked edge round a corner turns back across the tools' side (the
        // rim of a rectangular hole, the foot of a rectangular boss), the two tools meet in
        // a mitre: run each on past the corner and trim it on the plane halving the corner.
        let is_circle = matches!(ed.curve, Curve::Circle { .. });
        let reach = if is_circle { 1.2 * size } else { 4.0 * size + 1.0 };
        let mut ext = [0.0, 0.0];
        let mut trims: Vec<(Vec3, Vec3)> = Vec::new();
        let mut filled_corner = false;
        let mut walls: Vec<EndWalls> = Vec::new();
        if matches!(ed.curve, Curve::Line { .. } | Curve::Circle { .. }) && ed.start != ed.end {
            for (k, v) in [ed.start, ed.end].into_iter().enumerate() {
                if kind == BlendKind::Chamfer
                    && let Some(nb) = slight_bend(b, e, v, picked)
                {
                    ext[k] = reach;
                    trims.push((b.vertices[v.ix()].point, nb));
                } else if let Some((o, nb, extend)) = mitre_partner(b, e, k, v, picked, &general_edges) {
                    if curved_creases && !extend && round_meets_round(b, e, o, edges, false) {
                        // Filling rounds into a corner: each fill stands where it is the
                        // higher, so their union alone has the true (curved) crease.
                        filled_corner = true;
                        curved();
                        continue;
                    }
                    if curved_creases && extend && round_meets_round(b, e, o, edges, true) {
                        // The two rounds' true crease is not flat (a plane halving the corner
                        // leaves a sliver between them): each tool stops at the corner and
                        // what both would cut past it is added below.
                        let gap = clear_of_partner(b, e, k, o, if kind == BlendKind::Fillet { WIDE } else { 0.0 });
                        ext[k] = -gap;
                        round_corners.push((v, e, k, gap));
                        curved();
                        continue;
                    }
                    if extend {
                        ext[k] = reach;
                    }
                    trims.push((b.vertices[v.ix()].point, nb));
                    if let Ok(sd) = sides(b, e, if k == 0 { ed.t0 } else { ed.t1 }) {
                        walls.extend(end_on_walls(b, v, &sd, ed.curve.deriv(if k == 0 { ed.t0 } else { ed.t1 }).normalized() * if k == 0 { -1.0 } else { 1.0 }, picked, kind, size, ed.curve.length(ed.t0, ed.t1), false));
                    }
                } else if matches!(ed.curve, Curve::Line { .. })
                    && let Some(run) = through_crease(b, e, v, picked, size)
                {
                    ext[k] = run;
                } else if let Ok(sd) = sides(b, e, if k == 0 { ed.t0 } else { ed.t1 })
                    && let Some(w) = end_on_walls(b, v, &sd, ed.curve.deriv(if k == 0 { ed.t0 } else { ed.t1 }).normalized() * if k == 0 { -1.0 } else { 1.0 }, picked, kind, size, ed.curve.length(ed.t0, ed.t1), true)
                {
                    ext[k] = w.run_on(size);
                    walls.push(w);
                }
            }
        }
        let at_round_corner = !round_corners.is_empty();
        let trimmed = !trims.is_empty() || !walls.is_empty() || at_round_corner || filled_corner;
        let (mut tool, convex) = edge_tool_span(b, e, ext, None, trimmed, at_round_corner || filled_corner, None, kind, size, feature)?;
        for (vp, nb) in trims {
            let x = nb.any_perpendicular().normalized();
            let hf = Frame { origin: vp, x, y: nb.cross(x), z: nb };
            let (side_len, depth) = if is_circle {
                // Keep the trim box local to the corner so it never slices the far side of an arc.
                let w = 3.0 * size + 0.6;
                (w, 1.5 * size + 0.5)
            } else {
                let span = tool.bounds().map_or(1.0, |(lo, hi)| (hi - lo).length());
                let big = 4.0 * (span + reach);
                (big, big)
            };
            let half = extrude(&hf, &Profile::rect(side_len, side_len), depth, &ExtrudeNames::new("trim"))?;
            match boolean(&tool, &half, BoolOp::Subtract) {
                Ok(u) => tool = u,
                Err(_) if is_circle && !convex => return Err(corner(KernelError::new("concave curved corner trim failed"), kind)),
                Err(_) if is_circle => {}
                Err(e) => return Err(corner(e, kind)),
            }
        }
        let tool = cut_by_walls(b, tool, &walls, size, kind)?;
        let mut touching = end_touching(b, &walls);
        for (_, f) in end_touching(b, &walls) {
            for g in &tool.faces {
                if !matches!(g.tag.role.as_str(), "start" | "end") {
                    touching.push((tool.surfaces[g.surface.ix()].clone(), f.clone()));
                }
            }
        }
        Ok(EdgeTool { body: tool, convex, trimmed, is_circle, touching, corners: round_corners })
    };
    let made = crate::par::try_map(&(0..order.len()).collect::<Vec<_>>(), |&i| edge_tool(&order[i]).map_err(|e| (i, e)));
    let upto = made.as_ref().map_or_else(|e| e.0, |_| order.len());
    if curved_at.into_inner() <= upto {
        CURVED_CREASE_USED.with(|c| c.set(true));
    }
    for (&e, t) in order.iter().zip(made.map_err(|e| e.1)?) {
        let EdgeTool { body: tool, convex, trimmed, is_circle, touching: touches, corners } = t;
        touching.extend(touches);
        round_corners.extend(corners);
        // A tool run out past its faces (a fillet's margin) has faces off them, square to
        // the faces: of those only the round itself pairs up at a smooth joint.
        let plain = !trimmed || kind != BlendKind::Fillet;
        tool_surfaces.push((e, tool.faces.iter().filter(|g| if plain { !matches!(g.tag.role.as_str(), "start" | "end") } else { g.tag.role == "face" }).map(|g| tool.surfaces[g.surface.ix()].clone()).collect()));
        let acc = if convex { &mut cut_tools } else { &mut add_tools };
        acc.push(crate::blend_join::Piece { body: tool, apart_ok: convex && is_circle });
    }
    touching.extend(smooth_joints(b, &tool_surfaces));
    // Tools that only touch are cut one after the other where their two blends meet side by
    // side on a face, and nowhere else: at a corner both end at, each would leave its flat end
    // standing.
    let meet = if size.varies() { Vec::new() } else { meeting(b, picked, kind, sz) };
    let mut side_by_side = |e: &KernelError| {
        let yes = e.fault.at.is_some() && e.fault.at.iter().chain(&e.fault.also).all(|&p| meets_at(b, &meet, kind, sz, p));
        if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
            eprintln!("  tools only touch ({}, {} more): side by side on a face {yes}", e.message, e.fault.also.len());
        }
        yes
    };
    let cut = crate::blend_join::join(cut_tools, &touching, &mut apart, Some(&mut side_by_side), |e| corner(e, kind))?;
    let mut apart_adds: Vec<Body> = Vec::new();
    let add = crate::blend_join::join(add_tools, &touching, &mut apart_adds, None, |e| corner(e, kind))?;
    // At each such corner: the region both rounds would cut, carried on past it, is cut too.
    // Each round's surface keeps its own side of the crease where the two surfaces meet.
    type End = (EdgeId, usize, f64);
    let pairs: Vec<(End, End)> = round_corners
        .iter()
        .enumerate()
        .filter_map(|(i, &(v, e, k, s))| round_corners[i + 1..].iter().find(|c| c.0 == v).map(|&(_, o, ko, so)| ((e, k, s), (o, ko, so))))
        .collect();
    let corner_cut = |&((e, k, s), (o, ko, so)): &(End, End)| -> Result<Body, KernelError> {
        let common: Vec<FaceId> = b.edge_faces(e).into_iter().filter(|f| b.edge_faces(o).contains(f)).collect();
        let piece = |e: EdgeId, k: usize, gap: f64| -> Result<Body, KernelError> {
            let ed = &b.edges[e.ix()];
            // Along the edge's parameter (angle on a round edge, length on a straight one): on
            // past the corner far enough to hold the crease; back over the edge's own tool
            // (which stops `gap` short of the corner) only a hair: a long stretch of the two tools
            // sharing one round surface does not cut cleanly, nor do their ends meeting flush.
            let back = gap + 0.02;
            let (ahead, back) = match ed.curve {
                Curve::Circle { radius, .. } => (((2.0 * sz + 0.5) / radius).min(0.45 * PI), (back / radius).min(0.25 * (ed.t1 - ed.t0))),
                _ => (2.0 * sz + 0.5, back.min(0.25 * (ed.t1 - ed.t0))),
            };
            let span = if k == 1 { (ed.t1 - back, back + ahead) } else { (ed.t0 - ahead, ahead + back) };
            // Past the corner, beyond its own side face the round has nothing left to rest on:
            // there its part is air, so it cuts wherever the other round does. Run it out past
            // that face as far as it runs on past the corner.
            let side_run = 2.0 * sz + 0.5;
            let side = b.edge_faces(e).into_iter().find(|f| !common.contains(f)).map(|f| (f, side_run));
            Ok(edge_tool_span(b, e, [0.0, 0.0], Some(span), true, true, side, kind, sz, feature)?.0)
        };
        boolean(&piece(e, k, s)?, &piece(o, ko, so)?, BoolOp::Intersect).map_err(|err| corner(err, kind))
    };
    // What both rounds cut past each corner is cut from the part on its own (joined to the
    // other tools, it shares their surfaces along slivers).
    let mut corner_cuts: Vec<Body> = Vec::new();
    for r in crate::par::map(&pairs, corner_cut) {
        let both = r?;
        if !both.faces.is_empty() {
            corner_cuts.push(both);
        }
    }
    let size = sz;
    let mut out = b.clone();
    // Past a corner carried on to (`carry`), what both blends would do.
    let mut corner_adds: Vec<Body> = Vec::new();
    let mut last_cuts: Vec<Body> = Vec::new();
    while let Some((v, t)) = past_corners.pop() {
        let Some(i) = past_corners.iter().position(|x| x.0 == v) else { continue };
        let (_, u) = past_corners.swap_remove(i);
        touching.extend(t.touching.iter().chain(&u.touching).cloned());
        // (Each one's blend touches the faces it rolls on, where the other has a face too.)
        let both = boolean_touching(&t.body, &u.body, BoolOp::Intersect, &touching);
        let both = both.map_err(|e| corner(e, kind))?;
        if !both.faces.is_empty() {
            if t.convex { last_cuts.push(both) } else { corner_adds.push(both) }
        }
    }
    // Corners apart from each other join cheaply into one cut, made once on the part.
    let mut joined: Vec<Body> = Vec::new();
    for t in corner_cuts {
        match joined.last().map(|j| boolean(j, &t, BoolOp::Union)) {
            Some(Ok(u)) => *joined.last_mut().unwrap() = u,
            _ => joined.push(t),
        }
    }
    // (`last_cuts` after a tool beside them: by itself such a piece meets the open along nothing but
    // the corner's own edge.)
    let cuts = joined.into_iter().chain(apart).chain(cut).chain(last_cuts).collect();
    out = in_turn(out, cuts, BoolOp::Subtract, &touching).map_err(|e| too_big(corner(e, kind), kind, size))?;
    let adds = add.into_iter().chain(apart_adds).chain(corner_adds).collect();
    out = in_turn(out, adds, BoolOp::Union, &touching).map_err(|e| {
        SUNK_FAILED.with(|c| c.set(sunk_ends.iter().any(|s| s.2)));
        too_big(corner(e, kind), kind, size)
    })?;
    // A fill's end where its crease goes on into a body that covers it shows nowhere when it is
    // buried there (`carry::sunk`): what is left of a flat end stands in the open, short of
    // that body or out of its far side.
    for &(at, wide, buried) in &sunk_ends {
        let near = |f: FaceId| out.edges_of_face(f).iter().all(|e| [out.edges[e.ix()].start, out.edges[e.ix()].end].iter().all(|v| out.vertices[v.ix()].point.distance(at) <= 1.5 * wide + 0.1 * size));
        if let Some(f) = (0..out.faces.len() as u32).map(FaceId).find(|&f| out.faces[f.ix()].tag.feature == feature && matches!(out.faces[f.ix()].tag.role.as_str(), "start" | "end") && near(f)) {
            let (_, c) = crate::mass::face_area_centroid(&out, f);
            SUNK_FAILED.with(|x| x.set(buried));
            return Err(KernelError::new(format!("the {} would end in the open at ({:.2}, {:.2}, {:.2}), where it was to end inside what covers its edge", kind.name(), c.x, c.y, c.z))
                .place(c)
                .at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTerminate, crate::FaultKind::NotBuilt));
        }
    }
    // Blends on two edges of a face narrower than both together eat the face between them:
    // the rounds then meet in a sharp ridge instead of running into the face. Refuse that,
    // naming a point between the two edges. Every such face is named (in `spots`), in the order
    // they are met, so a caller setting them aside need not blend again to find each one.
    let edges = picked;
    let mut first: Option<KernelError> = None;
    let mut spots: Vec<Spot> = Vec::new();
    for &e in edges {
        for f in b.edge_faces(e) {
            if spots.iter().any(|s| s.face == f) {
                continue;
            }
            let tag = &b.faces[f.ix()].tag;
            if out.faces.iter().any(|g| g.tag == *tag || g.merged.contains(tag)) {
                continue;
            }
            let ed = &b.edges[e.ix()];
            let p = ed.curve.eval((ed.t0 + ed.t1) / 2.0);
            let mut best: Option<(Vec3, EdgeId)> = None;
            for &o in edges {
                if o == e || !b.edge_faces(o).contains(&f) {
                    continue;
                }
                // Only an edge across the face, not one running on from this one (a single
                // blend may use up a face exactly, like a hole wall as tall as the round).
                let oe = &b.edges[o.ix()];
                if [oe.start, oe.end].iter().any(|v| *v == ed.start || *v == ed.end) {
                    continue;
                }
                let t = oe.curve.project(p).clamp(oe.t0.min(oe.t1), oe.t0.max(oe.t1));
                let q = oe.curve.eval(t);
                if best.is_none_or(|(b, _)| b.distance(p) > q.distance(p)) {
                    best = Some((q, o));
                }
            }
            let Some((q, o)) = best else { continue };
            let m = (p + q) * 0.5;
            // How far each blend reaches into the face per mm of its size: the largest
            // size whose two reaches still leave some of the face.
            let reach = |x: EdgeId| reach_of(b, x, kind);
            let largest = reach(e).zip(reach(o)).map(|(a, c)| p.distance(q) / (a + c));
            // Exactly as wide as the two together: nothing is left, and nothing more is taken. The
            // rounds run into each other smoothly, as one round over the whole face does.
            let whole = reach(e).zip(reach(o)).map(|(a, c)| (a + c) * size);
            if whole.zip(narrowest(b, f, edges)).is_some_and(|(r, w)| (w - r).abs() <= 1e-6) {
                continue;
            }
            let message = format!("the result would have zero thickness along an edge near ({:.3}, {:.3}, {:.3})", m.x, m.y, m.z);
            if first.is_none() {
                let largest = largest.filter(|l| *l > tol::LINEAR && *l < size);
                let most = largest.map_or(String::new(), |l| format!("; the largest {} that fits there is just under {} mm", kind.name(), short(l)));
                let mut err = KernelError::new(message.clone())
                    .hint(format!("the {}s on either side of {tag} leave none of it: it is narrower than twice the {}{most}", kind.name(), kind.name()))
                    .at_stage(crate::FaultOp::of_blend(kind), crate::Stage::JunctionCheck, crate::FaultKind::ZeroThickness)
                    .face(b, f, "eaten")
                    .edge(b, e, "edge")
                    .edge(b, o, "edge")
                    .num("width", narrowest(b, f, edges).unwrap_or(p.distance(q)))
                    .num("size", size)
                    .place(m)
                    .consequence(format!("the {}s eat {tag} whole", kind.name()));
                if let Some(l) = largest {
                    err = err.num("largest", l);
                }
                first = Some(err);
            }
            spots.push(Spot { message, face: f, tag: tag.clone(), edges: [e, o], at: m });
        }
    }
    if let Some(mut err) = first {
        err.spots = spots;
        return Err(err);
    }
    Ok(out)
}

/// How far a blend reaches into each face of edge `x` per mm of its size.
fn reach_of(b: &Body, x: EdgeId, kind: BlendKind) -> Option<f64> {
    let xe = &b.edges[x.ix()];
    let [s1, s2] = sides(b, x, (xe.t0 + xe.t1) / 2.0).ok()?;
    let theta = s1.inward.dot(s2.inward).clamp(-1.0, 1.0).dacos();
    (theta > 1e-6 && theta < PI - 1e-6).then(|| if kind == BlendKind::Fillet { 1.0 / (theta / 2.0).dtan() } else { 1.0 })
}

/// The point of edge `x` nearest `p`: of its whole line or circle when `past`.
fn nearest_on(x: &crate::topo::Edge, p: Vec3, past: bool) -> Vec3 {
    let mut t = x.curve.project(p);
    if x.curve.is_periodic() {
        t += ((((x.t0 + x.t1) / 2.0) - t) / TAU).round() * TAU;
    }
    if !(past && matches!(x.curve, Curve::Line { .. } | Curve::Circle { .. })) {
        t = t.clamp(x.t0.min(x.t1), x.t0.max(x.t1));
    }
    x.curve.eval(t)
}

/// The pairs of `edges` whose blends just touch side by side on a face between them (to 1e-6
/// mm), each with the face: along a line where the face is exactly as wide as the two reach
/// together (half a wall's width each), or at a point. Not two edges that meet, nor two whose
/// blends meet on a third of `edges` (the end of a wall): nothing of the face is left for that
/// one's own blend, which has to follow theirs.
fn meeting(b: &Body, edges: &[EdgeId], kind: BlendKind, size: f64) -> Vec<(FaceId, EdgeId, EdgeId)> {
    let ends = |x: EdgeId| [b.edges[x.ix()].start, b.edges[x.ix()].end];
    // Where the blend of `x` leaves face `f`, at points along the edge: those `y`'s blend reaches too.
    let met = |x: EdgeId, y: EdgeId, f: FaceId, rx: f64, ry: f64| -> Vec<Vec3> {
        let xe = &b.edges[x.ix()];
        (0..=8)
            .map(|k| xe.t0 + (xe.t1 - xe.t0) * k as f64 / 8.0)
            .filter_map(|t| Some(xe.curve.eval(t) + inward(b, x, t, f)? * (rx * size)))
            .filter(|&p| (nearest_on(&b.edges[y.ix()], p, false).distance(p) - ry * size).abs() <= 1e-6)
            .collect()
    };
    let mut out = Vec::new();
    for (i, &e) in edges.iter().enumerate() {
        let fs = b.edge_faces(e);
        for &o in &edges[i + 1..] {
            let Some(&f) = b.edge_faces(o).iter().find(|f| fs.contains(f)) else { continue };
            if ends(e).iter().any(|v| ends(o).contains(v)) {
                continue;
            }
            let (Some(a), Some(c)) = (reach_of(b, e, kind), reach_of(b, o, kind)) else { continue };
            let ps: Vec<Vec3> = met(e, o, f, a, c).into_iter().chain(met(o, e, f, c, a)).collect();
            let on_third = |p: Vec3| edges.iter().any(|&x| x != e && x != o && nearest_on(&b.edges[x.ix()], p, false).distance(p) <= 1e-6);
            if !ps.is_empty() && !ps.iter().any(|&p| on_third(p)) {
                out.push((f, e, o));
            }
        }
    }
    out
}

/// Is `p` where the blends of one of those pairs touch: on its face (or off it by no more than
/// a tool's margin), as far from each edge as its blend reaches?
fn meets_at(b: &Body, meet: &[(FaceId, EdgeId, EdgeId)], kind: BlendKind, size: f64, p: Vec3) -> bool {
    const NEAR: f64 = 1e-4;
    meet.iter().any(|&(f, e, o)| {
        let s = b.surface_of(f);
        let uv = s.project(p);
        let q = s.eval(uv.x, uv.y);
        q.distance(p) <= WIDE + NEAR && [e, o].iter().all(|&x| reach_of(b, x, kind).is_some_and(|r| (nearest_on(&b.edges[x.ix()], q, true).distance(q) - r * size).abs() <= NEAR))
    })
}

/// `tools` with those that stand clear of each other joined: each cut reads the whole part, so a
/// few with many pieces are far quicker than many with one (the rims of a grille's holes).
fn clear_together(tools: Vec<Body>, touching: &[(Surface, Surface)]) -> Vec<Body> {
    if tools.len() < 4 {
        return tools;
    }
    type Set = (Vec<crate::blend_join::Piece>, Vec<(Vec3, Vec3)>);
    let clear = |(alo, ahi): (Vec3, Vec3), (blo, bhi): (Vec3, Vec3)| {
        let gap = (alo - bhi).max(blo - ahi);
        gap.x.max(gap.y).max(gap.z) > 1e-2
    };
    let mut sets: Vec<Set> = Vec::new();
    let mut alone: Vec<Body> = Vec::new();
    for t in tools {
        let boxes: Vec<(Vec3, Vec3)> = t.bounds().into_iter().collect();
        if boxes.is_empty() {
            alone.push(t);
            continue;
        }
        let piece = crate::blend_join::Piece { body: t, apart_ok: true };
        match sets.iter_mut().find(|s| s.1.iter().all(|&x| clear(x, boxes[0]))) {
            Some(s) => {
                s.0.push(piece);
                s.1.extend(boxes);
            }
            None => sets.push((vec![piece], boxes)),
        }
    }
    for (pieces, _) in sets {
        let mut apart = Vec::new();
        if let Ok(Some(one)) = crate::blend_join::join(pieces, touching, &mut apart, None, |e| e) {
            alone.push(one);
        }
        alone.extend(apart);
    }
    alone
}

/// `tools` cut from `b` or added to it, one after another. At a corner blends are carried on past, two
/// tools may meet along the corner's edge alone until what both do past it is done: one that fails
/// is put off until others are in.
fn in_turn(b: Body, tools: Vec<Body>, op: BoolOp, touching: &[(Surface, Surface)]) -> Result<Body, KernelError> {
    let (mut out, mut todo) = (b, if crate::carry::on() { tools } else { clear_together(tools, touching) });
    type Box3 = Option<(Vec3, Vec3)>;
    let near = |a: &Box3, b: &Box3| match (*a, *b) {
        (Some((alo, ahi)), Some((blo, bhi))) => {
            let gap = (alo - bhi).max(blo - ahi);
            gap.x.max(gap.y).max(gap.z) <= 1e-3
        }
        _ => false,
    };
    loop {
        // The tools put off, each with whether one that went in after it lies where it does:
        // only then can another try end differently.
        let mut put_off: Vec<(Body, bool, usize)> = Vec::new();
        let mut why = None;
        let boxes: Vec<Box3> = if crate::carry::on() { todo.iter().map(Body::bounds).collect() } else { vec![None; todo.len()] };
        for (k, t) in todo.into_iter().enumerate() {
            match joined(&out, &t, op, touching) {
                Ok(o) => {
                    out = o;
                    put_off.iter_mut().for_each(|(_, again, i)| *again |= near(&boxes[*i], &boxes[k]));
                }
                Err(e) if !crate::carry::on() => return Err(e),
                Err(e) => {
                    why.get_or_insert(e);
                    put_off.push((t, false, k));
                }
            }
            // One put off with nothing left to go in near it: that is the end of it already.
            if put_off.iter().any(|(_, again, i)| !again && !boxes[k + 1..].iter().any(|b| near(&boxes[*i], b)))
                && let Some(e) = why.take()
            {
                return Err(e);
            }
        }
        match why {
            None => return Ok(out),
            Some(e) if !put_off.iter().all(|x| x.1) => return Err(e),
            Some(_) => todo = put_off.into_iter().map(|x| x.0).collect(),
        }
    }
}

/// An open end's faces it runs into (`blend_end`), with a point the tool must keep: just
/// back from the end, in the corner between the edge's two faces.
struct EndWalls {
    /// The end.
    at: Vec3,
    walls: Vec<crate::blend_end::Wall>,
    keep: Option<Vec3>,
    /// How far back from the end a face the tool is cut by lies in its way (`tapers`).
    far: f64,
    /// The way on from the end.
    out: Vec3,
    /// The end, and the way from it where the blend has nothing to take (`back_over`).
    over: Option<(Vec3, Vec3)>,
    /// The blend's two faces there, its edge, and how far from the edge its strip reaches.
    sup: [FaceId; 2],
    edge: Option<EdgeId>,
    across: f64,
    /// Where a flat face lies aslant to the edge, how far back from the end, and how far on
    /// past it, the blend's two sides reach that face, per mm of its size (`aslant`).
    slant: [f64; 2],
}

/// How far back from an open end at `p`, and how far on past it, a blend's two sides (a size
/// away from the edge along each of its faces) come to the flat faces it runs into, per mm of
/// its size: `1 / tan` of the angle between the edge and the face, so a long way for a rib
/// that meets a wall at a few degrees.
fn aslant(b: &Body, p: Vec3, out: Vec3, sd: &[Side; 2], walls: &[crate::blend_end::Wall]) -> [f64; 2] {
    let mut reach = [0.0f64; 2];
    for w in walls.iter().filter(|w| w.carries.is_none() && w.at.distance(p) < 1e-9 && matches!(b.surface_of(w.face), Surface::Plane { .. })) {
        let n = crate::blend_end::normal_at(b, w.face, w.at);
        let into = out.dot(n);
        if into.abs() < 0.03 {
            continue;
        }
        for s in sd {
            let t = -s.inward.normalized().dot(n) / into;
            reach[usize::from(t > 0.0)] = reach[usize::from(t > 0.0)].max(t.abs());
        }
    }
    reach
}

impl EndWalls {
    /// How far the tool runs on past the end to reach the faces: not at all where each meets the edge
    /// tangent: there the face is in the way from the end on, and a tool run on past it would
    /// cut whatever lies beyond.
    fn run_on(&self, size: f64) -> f64 {
        if self.walls.iter().any(|w| !w.tangent && w.carries.is_none()) { (2.0 * size + 0.5).max(1.15 * size * self.slant[1]) } else { 0.0 }
    }
}

/// While blends end on faces (`blend_end::on`): where the blend along an edge ends at `v`
/// (heading `out` of its edge, between the faces of `sd`), no other picked edge meeting it
/// there, the faces it runs into whose surface its flat cap would not lie on.
/// `open`: no other picked edge meets the end; else (a mitre, or a corner the tools overlap at)
/// only the walls rising just short of the corner count, the corner's own faces being the
/// other blends'.
#[allow(clippy::too_many_arguments)]
fn end_on_walls(b: &Body, v: VertexId, sd: &[Side; 2], out: Vec3, picked: &[EdgeId], kind: BlendKind, size: f64, room: f64, open: bool) -> Option<EndWalls> {
    if !crate::blend_end::on() {
        return None;
    }
    let p = b.vertices[v.ix()].point;
    // Where the edge fades out the blend narrows to the vertex and runs into nothing.
    if crate::rollball::fades(b, sd[0].face, sd[1].face, p) {
        return None;
    }
    let alone = picked.iter().filter(|&&o| b.edges[o.ix()].start == v || b.edges[o.ix()].end == v).count();
    // The edge itself may be among `picked`.
    let mine = picked.iter().any(|&o| (b.edges[o.ix()].start == v || b.edges[o.ix()].end == v) && b.edge_faces(o).iter().all(|f| *f == sd[0].face || *f == sd[1].face));
    // Other picked edges meet here (a corner the tools overlap at): as at a mitre.
    let open = open && alone <= usize::from(mine);
    let into = (sd[0].inward + sd[1].inward) * (0.05 * size);
    // (A bevel reaches its size from the edge and no further; a round's strip may be wider.)
    let near = 2.0 * size + 0.1;
    let across = if kind == BlendKind::Chamfer { 0.999 * size } else { 0.75 * near };
    let mut walls = crate::blend_end::walls(b, v, [sd[0].face, sd[1].face], out, p + out * (0.3 * size) + into, [near, across], (sd[0].inward + sd[1].inward).dot(sd[0].normal) < 0.0);
    if !open {
        // At a mitre the corner's own faces are the mitre's: only walls short of it.
        walls.retain(|w| w.at.distance(p) > 1e-9 && w.carries.is_none());
        // (Nor a flat one past it: the plane halving the corner trims the tool first. How far the
        // tool goes on, or falls short, where it is as wide as the blend: half the turn says.)
        let trimmed: Vec<Vec3> = picked
            .iter()
            .filter_map(|&o| {
                let (ed, of) = (&b.edges[o.ix()], b.edge_faces(o));
                let here = (0..2).find(|&i| of.contains(&sd[i].face) && !of.contains(&sd[1 - i].face))?;
                let on = if ed.start == v { ed.curve.deriv(ed.t0) } else if ed.end == v { -ed.curve.deriv(ed.t1) } else { return None }.normalized();
                let half = (on.dot(out).clamp(-1.0, 1.0).dacos() / 2.0).dtan();
                let inward = sd[here].inward;
                Some(p + (inward - out * (half * on.dot(inward).signum())) * size)
            })
            .collect();
        if !trimmed.is_empty() {
            walls.retain(|w| {
                let n = crate::blend_end::normal_at(b, w.face, w.at);
                let reached = |q: Vec3| (q - w.at).dot(n) < 1e-3 * size;
                !matches!(b.surface_of(w.face), Surface::Plane { .. }) || trimmed.iter().chain(&[p]).any(|&q| reached(q))
            });
        }
    }
    // Nor is a wall of the corner at the edge's other end one this end runs into, however near
    // a short edge brings it: the picked edge it stands on meets this one there, and that
    // corner is made as a corner. (Cut by it as well, each of the two rounds stops on the
    // other's wall and what both would take is left standing between them.)
    let edge = b.edges_at(v).iter().copied().find(|&o| b.edges[o.ix()].start != b.edges[o.ix()].end && b.edge_faces(o).iter().all(|f| *f == sd[0].face || *f == sd[1].face));
    if let Some(e) = edge {
        let far = if b.edges[e.ix()].start == v { b.edges[e.ix()].end } else { b.edges[e.ix()].start };
        let theirs: Vec<FaceId> = picked.iter().filter(|&&o| o != e && (b.edges[o.ix()].start == far || b.edges[o.ix()].end == far)).flat_map(|&o| b.edge_faces(o)).collect();
        // (A wall the edge starts from at its other end and heads away from is behind this one,
        // though the edge is shorter than the blend is wide.)
        let behind: Vec<FaceId> = b.edges_at(far).iter().flat_map(|&o| b.edge_faces(o)).collect();
        walls.retain(|w| !theirs.contains(&w.face) && !(behind.contains(&w.face) && {
            // (Behind it: an arc that comes back to the face it started from ends on it.)
            let n = crate::blend_end::normal_at(b, w.face, w.at);
            n.dot(out) > 0.5 && (p - w.at).dot(n) > tol::LINEAR
        }));
    }
    if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
        eprintln!("  end at {p:?} out {out:?} between {} and {}: faces {:?}", b.faces[sd[0].face.ix()].tag, b.faces[sd[1].face.ix()].tag, walls.iter().map(|w| (b.faces[w.face.ix()].tag.to_string(), b.surface_of(w.face).kind(), w.air)).collect::<Vec<_>>());
    }
    if walls.is_empty() {
        return None;
    }
    let cos = sd[0].inward.dot(sd[1].inward).clamp(-1.0, 1.0);
    // (Back along the edge itself: where it bends, straight back from its end is beside it, and may
    // be past a face the blend runs out through.)
    let own = b.edges_at(v).iter().copied().find(|&o| b.edges[o.ix()].start != b.edges[o.ix()].end && b.edge_faces(o).iter().all(|f| *f == sd[0].face || *f == sd[1].face));
    let setback = if kind == BlendKind::Chamfer { size } else { size / (cos.dacos() / 2.0).dtan() };
    let taper = own.and_then(|e| Some((e, tapers(b, e, v, setback)?)));
    let far = taper.map_or(0.0, |(_, x)| x.1);
    let over = taper.and_then(|(e, (f, _))| back_over(b, e, v, f)).map(|n| (p, n));
    let back = (2.0 * size).max(0.5 * far).min(0.5 * room);
    let along = || {
        let e = own?;
        let ed = &b.edges[e.ix()];
        let (t, to) = if ed.start == v { (ed.t0, ed.t1) } else { (ed.t1, ed.t0) };
        let t = t + (to - t) * (back / (ed.curve.deriv(t).length() * (to - t).abs())).min(0.5);
        let [s0, s1] = sides(b, e, t).ok()?;
        Some(ed.curve.eval(t) + (s0.inward + s1.inward) * (0.05 * size))
    };
    let keep = (cos > -0.85).then(|| along().unwrap_or(p - out * back + into));
    Some(EndWalls { at: p, out, keep, far, over, slant: aslant(b, p, out, sd, &walls), sup: [sd[0].face, sd[1].face], edge: own, across, walls })
}

/// Where two picked edges run on smoothly into each other (a straight edge into a round
/// corner), their tools meet on a shared end plane and their surfaces off the face they both
/// round only touch there, tangent along it or at a point: each such pair (the boolean need
/// not find where they meet, which a near-tangent intersection may get wrong).
fn smooth_joints(b: &Body, tools: &[(EdgeId, Vec<Surface>)]) -> Vec<(Surface, Surface)> {
    let mut out: Vec<(Surface, Surface)> = Vec::new();
    for (i, (e, se)) in tools.iter().enumerate() {
        for (o, so) in &tools[i + 1..] {
            let (ee, oe) = (&b.edges[e.ix()], &b.edges[o.ix()]);
            for (v, te) in [(ee.start, ee.t0), (ee.end, ee.t1)] {
                let to = if oe.start == v {
                    oe.t0
                } else if oe.end == v {
                    oe.t1
                } else {
                    continue;
                };
                if ee.start == ee.end || oe.start == oe.end || ee.curve.deriv(te).normalized().cross(oe.curve.deriv(to).normalized()).length() > 1e-9 {
                    continue;
                }
                let (fe, fo) = (b.edge_faces(*e), b.edge_faces(*o));
                if !fe.iter().any(|f| fo.contains(f)) {
                    continue;
                }
                // Not a face both lie on (the face they round together): the other's contact
                // line on it is found by the boolean as usual.
                let shared = |x: &Surface| se.iter().any(|y| y.same_domain(x, 1e-6)) && so.iter().any(|y| y.same_domain(x, 1e-6));
                for a in se.iter().filter(|a| !shared(a)) {
                    for c in so.iter().filter(|c| !shared(c)) {
                        if !a.same_domain(c, 1e-6) {
                            out.push((a.clone(), c.clone()));
                        }
                    }
                }
            }
        }
    }
    out
}

/// The surface pairs that only touch along a tool's end (`blend_end::Wall::carries`).
fn end_touching(b: &Body, ends: &[EndWalls]) -> Vec<(Surface, Surface)> {
    ends.iter().flat_map(|e| &e.walls).filter_map(|w| w.carries.map(|g| (b.surface_of(g).clone(), b.surface_of(w.face).clone()))).collect()
}

/// `tool` cut by the faces its open ends run into, within `half` of each end; refused where
/// such a cut is not built or would take the tool's end itself away.
fn cut_by_walls(b: &Body, tool: Body, ends: &[EndWalls], size: f64, kind: BlendKind) -> Result<Body, KernelError> {
    let first = cut_by_walls_within(b, tool.clone(), ends, size, kind, 1.0)?;
    // A curved wall carried on past its end can bend back over the edge a way on, and what is cut
    // away behind it there takes a bite out of the edge itself: then no further than need be.
    // (Asked just inside the blend beside the edge, a twentieth of its size in.)
    let on = crate::blend_end::inside;
    let along: Vec<Vec3> = ends
        .iter()
        .filter_map(|e| Some((e.at, e.edge?)))
        .flat_map(|(at, e)| {
            let (ed, fs) = (&b.edges[e.ix()], b.edge_faces(e));
            let side = if edge_is_sharp_outside(b, e) { -0.05 * size } else { 0.05 * size };
            let n = (2.0 * ed.curve.length(ed.t0, ed.t1).abs() / size).clamp(12.0, 400.0) as usize;
            let room = 2.0 * (4.0 * size + 1.0);
            (1..n).map(move |k| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / n as f64)).filter(move |p| (2.0 * size..room).contains(&p.distance(at))).map(move |p| {
                let way = fs.iter().fold(Vec3::ZERO, |s, &f| s + crate::blend_end::normal_at(b, f, p));
                p + way.try_normalized().unwrap_or(Vec3::ZERO) * side
            })
        })
        .filter(|&p| !on(&first, p) && on(&tool, p))
        .collect();
    if along.is_empty() {
        return Ok(first);
    }
    let closer = [0.75, 0.5].into_iter().filter_map(|f| cut_by_walls_within(b, tool.clone(), ends, size, kind, f).ok()).find(|t| along.iter().all(|&p| on(t, p)));
    Ok(closer.unwrap_or(first))
}

/// [`cut_by_walls`], what is cut away behind each wall reaching `share` as far as usual.
fn cut_by_walls_within(b: &Body, tool: Body, ends: &[EndWalls], size: f64, kind: BlendKind, share: f64) -> Result<Body, KernelError> {
    if ends.is_empty() {
        return Ok(tool);
    }
    // Room round each end for the tool's run-on and its width.
    let half = 4.0 * size + 1.0;
    let keep: Vec<Vec3> = ends.iter().filter_map(|e| e.keep).filter(|&k| crate::blend_end::inside(&tool, k)).collect();
    let mut tool = tool;
    // (First: a round's face cut out of a tool that reaches back over where it begins would pinch it.)
    for (p, n) in ends.iter().filter_map(|e| e.over) {
        let x = n.any_perpendicular().normalized();
        let f = ploceus_geom::Frame { origin: p, x, y: n.cross(x), z: n };
        let h = crate::extrude::extrude(&f, &crate::Profile::rect(2.0 * half, 2.0 * half), half, &crate::extrude::ExtrudeNames::new("end_trim"));
        tool = boolean(&tool, &h.map_err(|e| corner(e, kind))?, BoolOp::Subtract).map_err(|e| corner(e, kind))?;
    }
    for end in ends {
        let half = (share * half).max(1.3 * end.far + size).max(1.25 * size * end.slant[0].max(end.slant[1]) + 0.1);
        // (Each wall with how far round its point its side is cut away.)
        let mut walls: Vec<(crate::blend_end::Wall, f64)> = end.walls.iter().filter(|w| w.carries.is_none()).map(|&w| (w, half)).collect();
        // A wall in the way that ends under the blend's strip, within what is cut away behind
        // it: the face that takes over there is in the way too, though it rise further from the
        // end than walls are looked for. (Cut away as far round as the wall it is found from.)
        let under = |q: Vec3| end.edge.is_none_or(|e| crate::mesh_gap::dist_to_edge(&b.edges[e.ix()].curve, b.edges[e.ix()].t0, b.edges[e.ix()].t1, q) <= end.across + tol::LINEAR);
        for i in 0..walls.len() {
            let from = walls[i].0;
            if from.air {
                continue;
            }
            for n in crate::blend_end::joined(b, end.sup, &from, half, under) {
                if !walls.iter().any(|(w, _)| w.face == n.face) && !end.walls.iter().any(|w| w.face == n.face) {
                    walls.push((n, half + n.at.distance(from.at)));
                }
            }
        }
        walls.sort_by(|a, c| a.0.at.distance(end.at).total_cmp(&c.0.at.distance(end.at)));
        let in_the_way = |f: FaceId| walls.iter().any(|(o, _)| o.face == f && !o.air);
        let flat = |f: FaceId| matches!(b.surface_of(f), Surface::Plane { .. });
        // What is cut away, with the walls each cut is behind.
        let mut cuts: Vec<(Vec<&crate::blend_end::Wall>, Body)> = Vec::new();
        for (w, reach) in &walls {
            let not_built = || KernelError::new(format!("a {} that runs into {} is not built yet there", kind.name(), b.faces[w.face.ix()].tag)).kind(crate::FaultKind::NotBuilt);
            let mut h = crate::blend_end::side_solid(b, w, *reach).ok_or_else(not_built)?;
            // A round smaller than the tool runs on (a slab's rounded rim under a post's upright
            // edge): what comes out behind it is cut away with it.
            if let Surface::Cylinder { frame, radius } = b.surface_of(w.face)
                && !w.air
                && b.faces[w.face.ix()].sense
                && let on = end.out - frame.z * end.out.dot(frame.z)
                && on.length() > 0.5
                && end.run_on(size) > 1.8 * radius * on.normalized().dot(crate::blend_end::normal_at(b, w.face, w.at)).abs() / on.length()
            {
                let z = on.normalized();
                let o = frame.origin + frame.z * (w.at - frame.origin).dot(frame.z);
                let behind = crate::extrude::extrude(&Frame { origin: o, x: frame.z, y: z.cross(frame.z), z }, &crate::Profile::rect(2.0 * reach, 2.0 * radius), end.run_on(size) + radius, &crate::extrude::ExtrudeNames::new("end_trim"));
                h = behind.and_then(|x| boolean(&h, &x, BoolOp::Union)).unwrap_or(h);
            }
            // The space past a line (along `dir`, through `at`) on the side `into`.
            let past = |dir: Vec3, into: Vec3, at: Vec3| crate::extrude::extrude(&Frame { origin: at, x: dir.normalized(), y: into.cross(dir.normalized()), z: into }, &crate::Profile::rect(4.0 * half, 4.0 * half), 4.0 * half, &crate::extrude::ExtrudeNames::new("end_trim")).map_err(|e| corner(e, kind));
            // Where one wall runs on smoothly into the next under the strip, the surface of one
            // of the two, run on past the line between them, leaves the part (a flat side past
            // the round corner it runs into). A flat one bounds the whole of what is in the
            // way, and the other only its own side of the line: the two make one cut (`round`),
            // behind the flat one and, on its own side, behind the other. Else the one that
            // leaves is in the way only up to the line (`stops`).
            let (mut stops, mut round): (Vec<EdgeId>, Vec<EdgeId>) = (Vec::new(), Vec::new());
            for (e, n, j) in crate::blend_end::joints(b, end.sup, w.face) {
                let Curve::Line { dir, .. } = b.edges[e.ix()].curve else { continue };
                if w.air || !under(j) || !edge_is_smooth(b, e) {
                    continue;
                }
                let Some(into) = inward(b, e, (b.edges[e.ix()].t0 + b.edges[e.ix()].t1) / 2.0, n).and_then(|n| n.try_normalized()) else { continue };
                if crate::blend_end::leaves_past(b, w.face, e, n, j, 0.1 * half) {
                    if flat(w.face) && in_the_way(n) {
                        round.push(e);
                    } else {
                        h = boolean(&h, &past(dir, into, j)?, BoolOp::Subtract).map_err(|e| corner(e, kind))?;
                        stops.push(e);
                    }
                } else if flat(n) && in_the_way(n) && crate::blend_end::leaves_past(b, n, e, w.face, j, 0.1 * half) {
                    h = boolean(&h, &past(dir, into, j)?, BoolOp::Union).map_err(|e| corner(e, kind))?;
                    round.push(e);
                }
            }
            // Sides of one thing in the way, this one further off: past the outside edge between
            // two of them it is only where it is behind both, so all that meet at such edges
            // make one cut, behind them all; and where one runs on smoothly into the next, each
            // is in the way on its own side of the line between them.
            let mut one: Option<usize> = None;
            let mut i = 0;
            while i < cuts.len() {
                let mut corner_with = false;
                for o in cuts[i].0.iter().filter(|o| w.air == o.air && w.at.distance(end.at) > 1e-9) {
                    if round.iter().any(|&e| b.edge_faces(e).contains(&o.face)) {
                        corner_with = true;
                        break;
                    }
                    let Some(e) = b.edges_of_face(w.face).into_iter().find(|&e| b.edge_faces(e).contains(&o.face)) else { continue };
                    if edge_is_smooth(b, e) {
                        let Curve::Line { dir, .. } = b.edges[e.ix()].curve else { continue };
                        let q = b.edges[e.ix()].curve.eval(b.edges[e.ix()].curve.project(end.at));
                        // (Stopped there already; or the other is the one that leaves the part
                        // past the line, and this one runs on behind it.)
                        if one.is_some() || stops.contains(&e) || !w.air && crate::blend_end::leaves_past(b, o.face, e, w.face, q, 0.1 * half) {
                            continue;
                        }
                        let Some(n) = inward(b, e, (b.edges[e.ix()].t0 + b.edges[e.ix()].t1) / 2.0, o.face).and_then(|n| n.try_normalized()) else { continue };
                        h = boolean(&h, &past(dir, n, q)?, BoolOp::Subtract).map_err(|e| corner(e, kind))?;
                    } else if !w.air && edge_is_sharp_outside(b, e) {
                        corner_with = true;
                        break;
                    }
                }
                match (corner_with, one) {
                    (false, _) => i += 1,
                    (true, None) => {
                        cuts[i].1 = boolean(&cuts[i].1, &h, BoolOp::Intersect).map_err(|e| corner(e, kind))?;
                        cuts[i].0.push(w);
                        one = Some(i);
                        i += 1;
                    }
                    // (It joins two cuts made apart: they are one.)
                    (true, Some(first)) => {
                        let (group, other) = cuts.remove(i);
                        cuts[first].1 = boolean(&cuts[first].1, &other, BoolOp::Intersect).map_err(|e| corner(e, kind))?;
                        cuts[first].0.extend(group);
                    }
                }
            }
            if one.is_none() {
                cuts.push((vec![w], h));
            }
        }
        for (_, h) in cuts {
            tool = boolean(&tool, &h, BoolOp::Subtract).map_err(|e| corner(e, kind))?;
        }
    }
    if ends.iter().all(|e| e.walls.iter().all(|w| w.carries.is_some())) {
        return Ok(tool);
    }
    if keep.iter().any(|&k| !crate::blend_end::inside(&tool, k)) {
        return Err(KernelError::new(format!("a {} cut by the faces it runs into would stop short of its end", kind.name())));
    }
    Ok(tool)
}

/// `edges` reordered so that, where possible, each one shares a vertex with one before it.
/// Tools of neighbouring edges share an end face and merge cleanly; tools of edges that are
/// not neighbours may touch at just a point (two straight edges either side of a round
/// corner of the same radius), which a union cannot build on its own.
fn chain_order(b: &Body, edges: &[EdgeId]) -> Vec<EdgeId> {
    let ends = |e: EdgeId| {
        let ed = &b.edges[e.ix()];
        [ed.start, ed.end]
    };
    let touches = |a: EdgeId, e: EdgeId| ends(a).iter().any(|v| ends(e).contains(v));
    let mut left: Vec<EdgeId> = edges.to_vec();
    let mut out: Vec<EdgeId> = Vec::new();
    while !left.is_empty() {
        // Walk on from the last edge; else from any edge already in; else start a new chain,
        // on a round edge if there is one: round corners between straight edges then come in
        // before the second straight edge of their corner.
        let pick = out
            .last()
            .and_then(|&l| left.iter().position(|&e| touches(l, e)))
            .or_else(|| left.iter().position(|&e| out.iter().any(|&o| touches(o, e))))
            .or_else(|| left.iter().position(|&e| !matches!(b.edges[e.ix()].curve, Curve::Line { .. })))
            .unwrap_or(0);
        out.push(left.remove(pick));
    }
    out
}

/// Return all analytic edges in `edges` that do not have enough room for a constant `kind` of
/// `size`, without building or unioning any tool solids.
pub fn edges_without_room(b: &Body, edges: &[EdgeId], kind: BlendKind, size: f64) -> Vec<EdgeId> {
    if !(size > tol::LINEAR) {
        return Vec::new();
    }
    edges.iter().copied().filter(|&e| check_edge_room(b, e, kind, size).is_err()).collect()
}

/// Check `fits()` for one analytic edge (matches `edge_tool` for `Line` and `Circle`).
/// Non-analytic edges and degenerate angles return `Ok(())` so normal handling reports them.
fn check_edge_room(b: &Body, e: EdgeId, kind: BlendKind, size: f64) -> Result<(), KernelError> {
    let edge = &b.edges[e.ix()];
    let Ok([s1, s2]) = sides(b, e, (edge.t0 + edge.t1) / 2.0) else { return Ok(()) };
    match (edge.curve.clone(), b.surface_of(s1.face), b.surface_of(s2.face)) {
        (Curve::Line { .. }, Surface::Plane { .. }, Surface::Plane { .. }) => {
            let theta = s1.inward.dot(s2.inward).clamp(-1.0, 1.0).dacos();
            if theta > PI - 1e-6 || theta < 1e-6 {
                return Ok(());
            }
            fits(b, e, kind, size, theta, None)
        }
        (Curve::Circle { frame: cf, radius }, a, c) if round_pair(a, c, &cf, radius) => {
            let tm = (edge.t0 + edge.t1) / 2.0;
            let radial = cf.x * tm.dcos() + cf.y * tm.dsin();
            let to2 = |d: Vec3| v2(d.dot(radial), d.dot(cf.z)).normalized();
            let (a2, b2) = (to2(s1.inward), to2(s2.inward));
            let theta = a2.dot(b2).clamp(-1.0, 1.0).dacos();
            if theta > PI - 1e-6 || theta < 1e-6 {
                return Ok(());
            }
            let flat = if matches!(b.surface_of(s1.face), Surface::Plane { .. }) { (s1.face, a2) } else { (s2.face, b2) };
            let room = if flat.1.x < -0.5 { Some((flat.0, radius)) } else { None };
            fits(b, e, kind, size, theta, room)
        }
        _ => Ok(()),
    }
}

/// Where a blend along `e` ends at `v` on a face that rises beside one of the edge's own two (a
/// boss standing flush out of a plate's rounded edge: its side is no height at all where it
/// comes out, and grows from there), with blends ending on faces: that one of the two, and how
/// far from `v` it is narrower than `setback`. The blend is cut by the rising face along there, so
/// it need not fit. (None where it is narrower all along: then the blend is too big for it.)
pub(crate) fn tapers(b: &Body, e: EdgeId, v: VertexId, setback: f64) -> Option<(FaceId, f64)> {
    let ed = &b.edges[e.ix()];
    if !crate::blend_end::on() || ed.start == ed.end {
        return None;
    }
    let away = |x: &crate::topo::Edge| (if x.start == v { x.curve.deriv(x.t0) } else { -x.curve.deriv(x.t1) }).normalized();
    let sup = b.edge_faces(e);
    let p = b.vertices[v.ix()].point;
    let ld = away(ed);
    b.edges_at(v).iter().find_map(|&x| {
        let xe = &b.edges[x.ix()];
        let fs = b.edge_faces(x);
        if x == e || xe.start == xe.end || fs.len() != 2 || fs.iter().filter(|f| sup.contains(f)).count() != 1 || away(xe).dot(ld) < 0.9999 {
            return None;
        }
        let f = *fs.iter().find(|f| sup.contains(f))?;
        let (t0, t1) = if xe.start == v { (xe.t0, xe.t1) } else { (xe.t1, xe.t0) };
        let at = |k: usize| xe.curve.eval(t0 + (t1 - t0) * k as f64 / 256.0);
        let far = (1..=256).map(at).find(|&q| ed.curve.eval(ed.curve.project(q)).distance(q) >= setback - tol::LINEAR)?;
        Some((f, far.distance(p)))
    })
}

/// Where the edge's face that a blend ends on (`tapers`) runs on smoothly out of the edge's other
/// face along a straight line that leans to the edge, and the blend's strip there reaches back over
/// that line: the way over it (from `v`), where the blend has nothing to take.
fn back_over(b: &Body, e: EdgeId, v: VertexId, f: FaceId) -> Option<Vec3> {
    let ed = &b.edges[e.ix()];
    let own = *b.edge_faces(e).iter().find(|&&g| g != f)?;
    let ld = if ed.start == v { ed.curve.deriv(ed.t0) } else { -ed.curve.deriv(ed.t1) }.normalized();
    let to = inward(b, e, if ed.start == v { ed.t0 } else { ed.t1 }, own)?;
    b.edges_at(v).iter().find_map(|&x| {
        let Curve::Line { dir, .. } = b.edges[x.ix()].curve else { return None };
        let fs = b.edge_faces(x);
        if x == e || !fs.contains(&own) || fs.contains(&f) || !edge_is_smooth(b, x) {
            return None;
        }
        let n = ld - dir * ld.dot(dir) / dir.dot(dir);
        let n = n.try_normalized()?;
        (n.dot(to) < -1e-6 && n.dot(ld) > 1e-3).then_some(-n)
    })
}

/// Does `p`, where a blend of `size` along `e` would touch a face beside it, lie past a face the
/// blend ends on (`blend_end`)? The blend is cut by that face there, so it need not fit: under a
/// handle whose side does not meet the wall it stands on squarely, the strip along the wall reaches
/// out past that side at one of its two edges.
fn cut_off_there(b: &Body, e: EdgeId, kind: BlendKind, size: f64, p: Vec3) -> bool {
    let ed = &b.edges[e.ix()];
    if !crate::blend_end::on() || ed.start == ed.end {
        return false;
    }
    let half = 4.0 * size + 1.0;
    [(ed.start, ed.t0, -1.0), (ed.end, ed.t1, 1.0)].into_iter().filter(|&(v, ..)| b.vertices[v.ix()].point.distance(p) < 0.9 * half).any(|(v, t, sign)| {
        let Ok(sd) = sides(b, e, t) else { return false };
        let (at, out) = (b.vertices[v.ix()].point, ed.curve.deriv(t).normalized() * sign);
        let into = sd[0].inward + sd[1].inward;
        let across = if kind == BlendKind::Chamfer { 0.999 * size } else { 1.5 * size + 0.075 };
        let walls = crate::blend_end::walls(b, v, [sd[0].face, sd[1].face], out, at + out * (0.3 * size) + into * (0.05 * size), [2.0 * size + 0.1, across], into.dot(sd[0].normal) < 0.0);
        // (Not a face that rises beside the edge: how far that one is in the way, `tapers` tells.)
        let own = b.edge_faces(e);
        let beside = |f: FaceId| b.edges_at(v).iter().any(|&x| {
            let (xe, fs) = (&b.edges[x.ix()], b.edge_faces(x));
            let way = if xe.start == v { xe.curve.deriv(xe.t0) } else { -xe.curve.deriv(xe.t1) };
            x != e && fs.contains(&f) && fs.iter().any(|g| own.contains(g)) && way.normalized().dot(-out) > 0.9999
        });
        walls.iter().filter(|w| w.carries.is_none() && w.at.distance(p) < 0.9 * half && !beside(w.face)).any(|w| {
            let s = b.surface_of(w.face);
            let uv = s.project(p);
            let n = s.normal(uv.x, uv.y) * if b.faces[w.face.ix()].sense { 1.0 } else { -1.0 };
            let past = (p - s.eval(uv.x, uv.y)).dot(n);
            if w.air { past > 0.0 } else { past < 0.0 }
        })
    })
}

/// Is `p`, where a blend of `size` along `e` would touch a face beside it, just past the end of
/// that face, over a sharp outside edge there that leans to `e` (the rim of a top that starts to
/// slope down, over a wall that is not square to the crease)? The part is lower there than the
/// face carried on: the blend takes nothing of it that the one along the next edge does not.
fn past_outer_crease(b: &Body, e: EdgeId, size: f64, p: Vec3) -> bool {
    let ed = &b.edges[e.ix()];
    let own = b.edge_faces(e);
    ed.start != ed.end
        && [ed.start, ed.end].into_iter().filter(|v| b.vertices[v.ix()].point.distance(p) < 2.0 * size).any(|v| {
            b.edges_at(v).iter().any(|&x| {
                let fs = b.edge_faces(x);
                x != e && fs.len() == 2 && fs.iter().filter(|f| own.contains(f)).count() == 1 && edge_is_sharp_outside(b, x) && fs.iter().filter(|f| !own.contains(f)).any(|&g| {
                    let s = b.surface_of(g);
                    let uv = s.project(p);
                    let n = s.normal(uv.x, uv.y) * if b.faces[g.ix()].sense { 1.0 } else { -1.0 };
                    let over = (p - s.eval(uv.x, uv.y)).dot(n);
                    over > 0.0 && over < size && crate::rollball::on_face(b, g, s.eval(uv.x, uv.y), 1e-6)
                })
            })
        })
}

/// `cut_off_there`, once a blend has that leave (`blend_sized`).
pub(crate) fn cut_off(b: &Body, e: EdgeId, kind: BlendKind, size: f64, p: Vec3) -> bool {
    let there = cut_off_there(b, e, kind, size, p) || past_outer_crease(b, e, size, p);
    if there && !leaves_cut_off() {
        cut_offs().fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    there && leaves_cut_off()
}

/// Does a blend of `size` fit beside the edge? Its setback (how far the blend reaches into
/// each face, square to the edge) must stay on both faces all along the edge. `axis_room` is,
/// for a round edge, how far its flat face may run toward the axis before crossing it.
fn fits(b: &Body, e: EdgeId, kind: BlendKind, size: f64, theta: f64, axis_room: Option<(FaceId, f64)>) -> Result<(), KernelError> {
    let setback = match kind {
        BlendKind::Fillet => size / (theta / 2.0).dtan(),
        BlendKind::Chamfer => size,
    };
    let largest = |room: f64| match kind {
        BlendKind::Fillet => room * (theta / 2.0).dtan(),
        BlendKind::Chamfer => room,
    };
    let ed = &b.edges[e.ix()];
    let mut polys: Vec<(FaceId, FacePoly)> = Vec::new();
    let mut worst: Option<(f64, FaceId)> = None;
    let ends = [ed.start, ed.end].map(|v| (b.vertices[v.ix()].point, tapers(b, e, v, setback)));
    for k in 1..8 {
        let t = ed.t0 + (ed.t1 - ed.t0) * k as f64 / 8.0;
        let p = ed.curve.eval(t);
        for s in sides(b, e, t)? {
            if ends.iter().any(|(v, x)| x.is_some_and(|(f, far)| f == s.face && v.distance(p) < far)) {
                continue;
            }
            if !polys.iter().any(|(f, _)| *f == s.face) {
                let loops = face_loops(b, s.face);
                polys.push((s.face, FacePoly::new(&loops, b.surface_of(s.face))));
            }
            let fp = &polys.iter().find(|(f, _)| *f == s.face).unwrap().1;
            let surf = b.surface_of(s.face);
            let on = |d: f64| point_on_face(surf, fp, p + s.inward * d, 1e-6);
            let mut room = setback;
            if let Some((f, r)) = axis_room
                && f == s.face
            {
                room = room.min(r);
            }
            // Walk in; the face ends between the last point on it and the first off it.
            const STEPS: usize = 16;
            let mut exit = None;
            for j in 1..=STEPS {
                let d = setback * j as f64 / STEPS as f64;
                if !on(d) {
                    let (mut lo, mut hi) = (setback * (j - 1) as f64 / STEPS as f64, d);
                    for _ in 0..30 {
                        let m = (lo + hi) / 2.0;
                        if on(m) { lo = m } else { hi = m }
                    }
                    exit = Some(lo);
                    break;
                }
            }
            let room = exit.map_or(room, |x| room.min(x));
            if room < setback - tol::LINEAR && worst.is_none_or(|(w, _)| room < w) {
                worst = Some((room, s.face));
            }
        }
    }
    if let Some((room, f)) = worst
        && (!runs_out() || axis_room.is_some_and(|(af, r)| af == f && (room - r).abs() <= 1e-9 * (1.0 + r)))
    {
        let [s1, s2] = sides(b, e, (ed.t0 + ed.t1) / 2.0)?;
        let other = if s1.face == f { s2.face } else { s1.face };
        if let Some((af, r)) = axis_room
            && af == f
            && (room - r).abs() <= 1e-9 * (1.0 + r)
        {
            // Round the inside of a corner tighter than the blend: no room to turn.
            return Err(KernelError::new(format!(
                "a {} of {} mm does not fit on the edge between {} and {}: the edge turns round a corner of radius {} mm, tighter than the {} (a corner rounded by {} mm or more, or left sharp, takes it)",
                kind.name(),
                short(size),
                b.faces[f.ix()].tag,
                b.faces[other.ix()].tag,
                short(r),
                kind.name(),
                short(size)
            )).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendSize, crate::FaultKind::TooTight)
            .face(b, f, "narrow")
            .face(b, other, "other")
            .edge(b, e, "edge")
            .num("size", size)
            .num("radius", r)
            .num("largest", largest(room))
            .hint(format!("the largest {} that fits there is just under {} mm (round the corner more first, or use a smaller {})", kind.name(), short(largest(room)), kind.name())));
        }
        return Err(KernelError::new(format!(
            "a {} of {} mm does not fit on the edge between {} and {}: {} is only {} mm wide there",
            kind.name(),
            short(size),
            b.faces[f.ix()].tag,
            b.faces[other.ix()].tag,
            b.faces[f.ix()].tag,
            short(room)
        )).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendSize, crate::FaultKind::FaceTooNarrow)
        .face(b, f, "narrow")
        .face(b, other, "other")
        .edge(b, e, "edge")
        .num("size", size)
        .num("width", room)
        .num("largest", largest(room))
        .hint(format!("the largest {} that fits there is just under {} mm", kind.name(), short(largest(room)))));
    }
    Ok(())
}

/// A size as refusals write it: two decimals at most, trailing zeros dropped.
pub fn short(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Is the edge smooth, its two faces tangent along it (a seam, or where a flat side runs into
/// a rounded corner)? Such an edge has no corner to round or bevel.
pub fn edge_is_smooth(b: &Body, e: EdgeId) -> bool {
    let ed = &b.edges[e.ix()];
    match sides(b, e, (ed.t0 + ed.t1) / 2.0) {
        Ok([s1, s2]) => s1.normal.dot(s2.normal) > 1.0 - 1e-6,
        Err(_) => true,
    }
}

/// Is the edge a cusp: its two faces tangent back to back along it, with a gap between them
/// that closes to nothing at the edge (a block standing on the flat where a round begins,
/// overhanging the round)? No ball of any size touches both faces there.
pub(crate) fn edge_is_cusp(b: &Body, e: EdgeId) -> bool {
    let ed = &b.edges[e.ix()];
    match sides(b, e, (ed.t0 + ed.t1) / 2.0) {
        Ok([s1, s2]) => s1.normal.dot(s2.normal) < -1.0 + 1e-6,
        Err(_) => false,
    }
}

/// The narrowest the face `f` is between two of the blended `edges` that bound it and do not
/// share a vertex (a rib's top between its two long edges, not its length between its ends):
/// the width a failure record gives for a face the blends eat whole.
fn narrowest(b: &Body, f: FaceId, edges: &[EdgeId]) -> Option<f64> {
    let on: Vec<EdgeId> = edges.iter().copied().filter(|&x| b.edge_faces(x).contains(&f)).collect();
    let mut best: Option<f64> = None;
    for &x in &on {
        let xe = &b.edges[x.ix()];
        let p = xe.curve.eval((xe.t0 + xe.t1) / 2.0);
        for &o in &on {
            let oe = &b.edges[o.ix()];
            if o == x || [oe.start, oe.end].iter().any(|v| *v == xe.start || *v == xe.end) {
                continue;
            }
            let t = oe.curve.project(p).clamp(oe.t0.min(oe.t1), oe.t0.max(oe.t1));
            let d = oe.curve.eval(t).distance(p);
            if best.is_none_or(|w| d < w) {
                best = Some(d);
            }
        }
    }
    best
}

/// Round blends that meet at a sharp corner need the kernel's general intersector: say so
/// plainly, with the way around it.
fn corner(e: KernelError, kind: BlendKind) -> KernelError {
    if !e.is(crate::FaultKind::CannotIntersect) {
        return e;
    }
    // The two faces the intersector could not follow (the record keeps them).
    let tags: Vec<String> = ["a", "b"].iter().filter_map(|r| e.fault.entity(r)).filter_map(|x| x.tag.as_ref()).map(|t| t.to_string()).collect();
    let which = if tags.len() == 2 { format!(" (where {} meets {})", tags[0], tags[1]) } else { String::new() };
    let mut fault = e.fault;
    fault.kind = crate::FaultKind::NotBuilt;
    fault.consequence = Some("the intersector could not follow the faces' crossing".into());
    KernelError { fault, ..KernelError::new(format!("{}s that meet at a sharp corner, or run into an earlier round blend there, are not built yet{which}", kind.name())) }.hint(
        "round the corner's other edges first so these edges meet smoothly (fillet the upright edges there, or start from a rounded_box), then fillet the top or bottom outline as one loop; or leave out the edges at that corner",
    )
}

fn too_big(e: KernelError, kind: BlendKind, size: f64) -> KernelError {
    if e.hint.is_some() {
        return e;
    }
    e.hint(format!("a {} of {size} mm may be too big for these edges; try a smaller size", kind.name()))
}

/// Is this a sharp outside edge (the material between its faces less than a half turn)?
/// False for inside (concave) edges and for smooth ones.
pub fn edge_is_sharp_outside(b: &Body, e: EdgeId) -> bool {
    let ed = &b.edges[e.ix()];
    match sides(b, e, (ed.t0 + ed.t1) / 2.0) {
        Ok([s1, s2]) => s1.normal.dot(s2.normal) < 1.0 - 1e-6 && (s1.inward + s2.inward).dot(s1.normal) < -1e-9,
        Err(_) => false,
    }
}

/// The most the part's surface turns over an edge that sticks out, at its ends and middle
/// (radians): near 0 where its two faces all but run on into each other.
pub fn outside_turn(b: &Body, e: EdgeId) -> Option<f64> {
    let ed = &b.edges[e.ix()];
    edge_is_sharp_outside(b, e).then(|| [0.02, 0.5, 0.98].map(|f| ed.t0 + (ed.t1 - ed.t0) * f)).and_then(|ts| {
        ts.into_iter().try_fold(0.0f64, |most, t| sides(b, e, t).ok().map(|[x, y]| most.max(x.normal.dot(y.normal).clamp(-1.0, 1.0).dacos())))
    })
}

/// How much `out` differs from `b`, to what a blend of these edges changes where nothing is in
/// its way (`section_volume`): over about 2 it is not that blend, near 0 it is hardly one.
pub(crate) fn change(b: &Body, edges: &[EdgeId], kind: BlendKind, size: f64, out: &Body) -> f64 {
    let whole: f64 = edges.iter().map(|&e| section_volume(b, e, kind, size)).sum();
    (crate::mass::mass_props(out).volume - crate::mass::mass_props(b).volume).abs() / whole.max(1e-300)
}

/// Is `out` as much less or more than `b` as a blend of these edges may leave it? Of outside
/// edges alone, or inside ones, a `change` from 0.2 to 2. With both in one blend what is taken
/// off and what is filled in may all but cancel (a boss standing across a rim: its two ends
/// cut, its foot filled), which is no sign that nothing came of it: there, less by a fifth of
/// to twice what the outside edges take off where nothing is in their way (`section_volume`),
/// more by as much of what the inside ones fill in.
pub(crate) fn changes_as_much(b: &Body, edges: &[EdgeId], kind: BlendKind, size: f64, out: &Body) -> bool {
    let (mut cut, mut fill) = (0.0, 0.0);
    for &e in edges {
        *if edge_is_sharp_outside(b, e) { &mut cut } else { &mut fill } += section_volume(b, e, kind, size);
    }
    if !(cut > 0.0 && fill > 0.0) {
        return (0.2..2.0).contains(&change(b, edges, kind, size, out));
    }
    let more = crate::mass::mass_props(out).volume - crate::mass::mass_props(b).volume;
    more > 0.2 * fill - 2.0 * cut && more < 2.0 * fill - 0.2 * cut
}

/// About how much a blend of `size` takes off (or fills in) along the edge: its cross-section
/// between the faces' tangent planes, times the edge's length.
pub(crate) fn section_volume(b: &Body, e: EdgeId, kind: BlendKind, size: f64) -> f64 {
    const N: usize = 16;
    let ed = &b.edges[e.ix()];
    let at = |k: f64| ed.t0 + (ed.t1 - ed.t0) * k / N as f64;
    (0..N)
        .filter_map(|k| {
            let [s1, s2] = sides(b, e, at(k as f64 + 0.5)).ok()?;
            let a = s1.normal.dot(s2.normal).clamp(-1.0, 1.0).dacos();
            let area = match kind {
                BlendKind::Fillet => (a / 2.0).dtan() - a / 2.0,
                BlendKind::Chamfer => a.dsin() / 2.0,
            };
            Some(area * size * size * ed.curve.eval(at(k as f64)).distance(ed.curve.eval(at(k as f64 + 1.0))))
        })
        .sum()
}

/// The two faces of an edge, each with its outward normal at the edge and the direction
/// that leads from the edge into the face.
pub(crate) struct Side {
    face: FaceId,
    normal: Vec3,
    inward: Vec3,
}

/// Into face `f` from its edge `e` at the parameter `at`, square to the edge.
pub(crate) fn inward(b: &Body, e: EdgeId, at: f64, f: FaceId) -> Option<Vec3> {
    sides(b, e, at).ok()?.into_iter().find(|s| s.face == f).map(|s| s.inward)
}

fn sides(b: &Body, e: EdgeId, at: f64) -> Result<[Side; 2], KernelError> {
    let uses: Vec<_> = b.coedges_on(e).iter().map(|c| c.ix()).collect();
    if uses.len() != 2 {
        return Err(KernelError::new(format!("edge {} is not between two faces", e.ix())));
    }
    let edge = &b.edges[e.ix()];
    let p = edge.curve.eval(at);
    let d = edge.curve.deriv(at).normalized();
    let mut out = Vec::new();
    for c in uses {
        let ce = &b.coedges[c];
        let face = b.loops[ce.loop_.ix()].face;
        let s = b.surface_of(face);
        let uv = s.project(p);
        let n = s.normal(uv.x, uv.y) * if b.faces[face.ix()].sense { 1.0 } else { -1.0 };
        // The face lies to the left of its coedges, seen from outside.
        let along = if ce.forward { d } else { -d };
        out.push(Side { face, normal: n, inward: n.cross(along).normalized() });
    }
    let b2 = out.pop().unwrap();
    let a = out.pop().unwrap();
    Ok([a, b2])
}

/// The tool for one edge; a straight edge's tool runs on `ext` past its start and end.
/// A tool for edge `e`; a round edge's tool is revolved over `span` (start angle, sweep) about its
/// axis in place of the edge's own arc carried on by `ext`. `wide`: run out past the faces
/// by 0.1 mm whatever the size (where two rounds' tools are cut and joined at a corner, a
/// thinner run-out leaves the joined tool's faces too small to place). `side`: a face of the
/// edge to run out past by a given (smaller) margin instead.
#[allow(clippy::too_many_arguments)]
fn edge_tool_span(b: &Body, e: EdgeId, ext: [f64; 2], span: Option<(f64, f64)>, trimmed: bool, wide: bool, side: Option<(FaceId, f64)>, kind: BlendKind, size: f64, feature: &str) -> Result<(Body, bool), KernelError> {
    let edge = &b.edges[e.ix()];
    let [s1, s2] = sides(b, e, (edge.t0 + edge.t1) / 2.0)?;
    let tag = |f: FaceId| b.faces[f.ix()].tag.to_string();
    let not_built = || {
        KernelError::new(format!(
            "{} between {} ({}) and {} ({}) is not built yet",
            kind.name(),
            tag(s1.face),
            b.surface_of(s1.face).kind(),
            tag(s2.face),
            b.surface_of(s2.face).kind()
        )).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTrace, crate::FaultKind::NotBuilt)
        .face(b, s1.face, "side")
        .face(b, s2.face, "side")
        .edge(b, e, "edge")
        .hint("fillets and chamfers work on straight edges between flat faces, and on round edges where a flat face meets a round one square-on")
    };
    match (edge.curve.clone(), b.surface_of(s1.face), b.surface_of(s2.face)) {
        (Curve::Line { dir, .. }, Surface::Plane { .. }, Surface::Plane { .. }) => {
            let p0 = edge.curve.eval(edge.t0);
            let len = edge.t1 - edge.t0;
            let d = dir.normalized();
            let convex = (s1.inward + s2.inward).dot(s1.normal) < 0.0;
            let cos = s1.inward.dot(s2.inward).clamp(-1.0, 1.0);
            let theta = cos.dacos(); // opening of the wedge between the faces
            if theta > PI - 1e-6 || theta < 1e-6 {
                return Err(KernelError::new(format!("the faces at edge {} are flat to each other; there is no corner to {}", e.ix(), kind.name())));
            }
            fits(b, e, kind, size, theta, None)?;
            // Section frame: x into face 1, z along the edge.
            let frame = Frame { origin: p0, x: s1.inward, y: d.cross(s1.inward), z: d };
            let t2 = v2(s2.inward.dot(frame.x), s2.inward.dot(frame.y));
            let margin = if kind != BlendKind::Fillet || !trimmed { 0.0 } else if wide { WIDE } else { (0.1 * size).min(0.1) };
            let m = |f: FaceId| match side {
                Some((sf, sm)) if sf == f && margin > 0.0 => sm,
                _ => margin,
            };
            let profile = corner_profile(kind, size, theta, t2, (m(s1.face), m(s2.face)))?;
            let (t_start, run) = span.unwrap_or((edge.t0 - ext[0], len + ext[0] + ext[1]));
            let frame = Frame { origin: edge.curve.eval(t_start), ..frame };
            let tool = extrude(&frame, &profile, run, &ExtrudeNames { feature, top: "end", bottom: "start" })?;
            Ok((tool, convex))
        }
        (Curve::Circle { frame: cf, radius }, a, c) if round_pair(a, c, &cf, radius) => {
            // Work in the meridian half-plane (rho, h) about the circle's axis: the edge is
            // the point (radius, 0); revolve the corner profile over the edge's arc.
            let tm = (edge.t0 + edge.t1) / 2.0;
            let radial = cf.x * tm.dcos() + cf.y * tm.dsin();
            let to2 = |d: Vec3| v2(d.dot(radial), d.dot(cf.z)).normalized();
            let (a2, b2) = (to2(s1.inward), to2(s2.inward));
            let convex = (s1.inward + s2.inward).dot(s1.normal) < 0.0;
            let theta = a2.dot(b2).clamp(-1.0, 1.0).dacos();
            if theta > PI - 1e-6 || theta < 1e-6 {
                return Err(KernelError::new(format!("the faces at edge {} are flat to each other; there is no corner to {}", e.ix(), kind.name())));
            }
            // A flat face running toward the axis must not cross it.
            let flat = if matches!(b.surface_of(s1.face), Surface::Plane { .. }) { (s1.face, a2) } else { (s2.face, b2) };
            let room = if flat.1.x < -0.5 { Some((flat.0, radius)) } else { None };
            fits(b, e, kind, size, theta, room)?;
            // A chamfer as big as the disc it rims eats the disc whole: the end becomes a
            // pointed cone. The corner's triangle would end on the axis at a single point,
            // which a revolve refuses; the tool is run out over the disc to the axis instead
            // (along it above the disc), so it reaches the apex along a line.
            if kind == BlendKind::Chamfer
                && room.is_some()
                && (size - radius).abs() <= 1e-9
                && (edge.t1 - edge.t0 - TAU).abs() <= 1e-9
                && span.is_none()
            {
                let (f2, g2) = if flat.0 == s1.face { (a2, b2) } else { (b2, a2) };
                let corner = v2(radius, 0.0);
                let apex = corner + f2 * radius;
                let foot = corner + g2 * size;
                let (out, up) = (v2(1.0, 0.0), g2 * -1.0);
                let m = (0.25 * size).clamp(0.05, 1.0);
                let mut pts = vec![v2(0.0, apex.y), foot, foot + out * m, corner + (out + up) * m, v2(0.0, apex.y) + up * m];
                let area: f64 = (0..pts.len()).map(|i| pts[i].x * pts[(i + 1) % pts.len()].y - pts[(i + 1) % pts.len()].x * pts[i].y).sum();
                if area < 0.0 {
                    pts.reverse();
                }
                let segs = (0..pts.len()).map(|i| Seg::Line { a: pts[i], b: pts[(i + 1) % pts.len()], role: "face".into() }).collect();
                let profile = Profile { outer: ProfileLoop { segs }, holes: vec![] };
                let frame = Frame { origin: cf.origin, x: cf.x, y: cf.z.cross(cf.x), z: cf.z };
                let tool = revolve(&frame, &profile, TAU, &RevolveNames { feature, start: "start", end: "end" })?;
                return Ok((tool, convex));
            }
            let x = a2;
            let y = v2(-a2.y, a2.x);
            let local = v2(b2.dot(x), b2.dot(y));
            let margin = if kind != BlendKind::Fillet || !trimmed { 0.0 } else if wide { WIDE } else { (0.1 * size).min(0.1) };
            let m = |f: FaceId| match side {
                Some((sf, sm)) if sf == f && margin > 0.0 => sm,
                _ => margin,
            };
            let corner = corner_profile(kind, size, theta, local, (m(s1.face), m(s2.face)))?;
            let rot = a2.y.datan2(a2.x);
            let place = |p: Vec2| v2(radius, 0.0) + x * p.x + y * p.y;
            let segs = corner
                .outer
                .segs
                .iter()
                .map(|sg| match sg {
                    Seg::Line { a, b: bb, role } => Seg::Line { a: place(*a), b: place(*bb), role: role.clone() },
                    Seg::Arc { c, r, a0, sweep, role } => Seg::Arc { c: place(*c), r: *r, a0: a0 + rot, sweep: *sweep, role: role.clone() },
                    s @ Seg::Spline { .. } => s.mapped(place),
                })
                .collect();
            let profile = Profile { outer: ProfileLoop { segs }, holes: vec![] };
            let (d0, d1) = if radius > tol::LINEAR {
                let cap = (TAU - 1e-4 - (edge.t1 - edge.t0)).max(0.0);
                let a0 = (ext[0] / radius).min(0.45 * PI).min(cap * 0.5);
                let a1 = (ext[1] / radius).min(0.45 * PI).min(cap - a0);
                (a0, a1)
            } else {
                (0.0, 0.0)
            };
            let (t_start, sweep) = span.unwrap_or((edge.t0 - d0, (edge.t1 - edge.t0) + d0 + d1));
            let x0 = cf.x * t_start.dcos() + cf.y * t_start.dsin();
            let frame = Frame { origin: cf.origin, x: x0, y: cf.z.cross(x0), z: cf.z };
            let tool = revolve(&frame, &profile, sweep, &RevolveNames { feature, start: "start", end: "end" })?;
            Ok((tool, convex))
        }
        _ => Err(not_built()),
    }
}

/// Where straight edge `e` ends at `v` and one other picked straight edge goes on from there
/// with hardly a bend, between flat faces, one of them shared: the plane halving the bend,
/// facing on along the edges. Each stopping square at the corner, their bevels would overlap or
/// stand apart by a wedge too thin to cut cleanly: both run on past it and stop on that plane.
fn slight_bend(b: &Body, e: EdgeId, v: VertexId, picked: &[EdgeId]) -> Option<Vec3> {
    let away = |x: EdgeId| {
        let ed = &b.edges[x.ix()];
        let Curve::Line { dir, .. } = ed.curve else { return None };
        b.edge_faces(x).iter().all(|&f| matches!(b.surface_of(f), Surface::Plane { .. })).then_some(if ed.start == v { dir } else { -dir }.normalized())
    };
    let mut here = picked.iter().copied().filter(|&o| o != e && (b.edges[o.ix()].start == v || b.edges[o.ix()].end == v));
    let (Some(o), None) = (here.next(), here.next()) else { return None };
    let (of, ef) = (b.edge_faces(o), b.edge_faces(e));
    if ef.iter().filter(|f| of.contains(f)).count() != 1 {
        return None;
    }
    let (back, on) = (away(e)?, away(o)?);
    let bend = back.cross(on).length();
    (back.dot(on) < 0.0 && bend > 1e-9 && bend < 0.02).then(|| (on - back).normalized())
}

/// If straight edge `e` ends (end `k`: 0 start, 1 end) at `v` on a corner where another
/// picked straight edge `o` turns back across the region the tools live in (or, for inside
/// edges, turns in): `o`, the normal of the half-space to trim `e`'s tool with, and whether
/// the tool must first run on past the corner. Partners in `lax` (edges with a general
/// blend) may be any curve between any faces.
fn mitre_partner(b: &Body, e: EdgeId, k: usize, v: VertexId, picked: &[EdgeId], lax: &[EdgeId]) -> Option<(EdgeId, Vec3, bool)> {
    let ed = &b.edges[e.ix()];
    let at = if k == 0 { ed.t0 } else { ed.t1 };
    let [s1, s2] = sides(b, e, at).ok()?;
    let (sa, sb) = (b.surface_of(s1.face), b.surface_of(s2.face));
    let is_line_pair = matches!((ed.curve.clone(), sa, sb), (Curve::Line { .. }, Surface::Plane { .. }, Surface::Plane { .. }));
    let is_round = matches!(&ed.curve, Curve::Circle { frame: cf, radius } if round_pair(sa, sb, cf, *radius));
    if !is_line_pair && !is_round {
        return None;
    }
    let dir = ed.curve.deriv(at).normalized();
    let out = if k == 0 { -dir } else { dir };
    mitre_at(b, e, &[s1, s2], v, out, picked, |o| {
        lax.contains(&o) || matches!(b.edges[o.ix()].curve, Curve::Circle { .. })
    })
}

/// At a corner `v` where a blend along `e` (between the faces of `sd`) ends, heading `out`
/// of its edge: the picked edge it meets in a mitre, the trim plane's normal, and whether
/// the tool runs on past the corner (see `mitre_partner`). `any(o)`: partner `o` may be any
/// curve between any faces, not only a straight edge with a flat face beyond.
fn mitre_at(b: &Body, e: EdgeId, sd: &[Side; 2], v: VertexId, out: Vec3, picked: &[EdgeId], any: impl Fn(EdgeId) -> bool) -> Option<(EdgeId, Vec3, bool)> {
    let [s1, s2] = sd;
    let convex = (s1.inward + s2.inward).dot(s1.normal) < 0.0;
    let faces = [s1.face, s2.face];
    let normals = [s1.normal, s2.normal];
    for &o in picked {
        let oe = &b.edges[o.ix()];
        if o == e || !(oe.start == v || oe.end == v) || oe.start == oe.end || !(any(o) || matches!(oe.curve, Curve::Line { .. })) {
            continue;
        }
        let of = b.edge_faces(o);
        if of.len() != 2 {
            continue;
        }
        let common: Vec<usize> = (0..2).filter(|&i| of.contains(&faces[i])).collect();
        if common.len() != 1 {
            continue;
        }
        let Some(&f) = of.iter().find(|&&f| f != faces[common[0]]) else { continue };
        let s = b.surface_of(f);
        if !any(o) && !matches!(s, Surface::Plane { .. }) {
            continue;
        }
        let p = b.vertices[v.ix()].point;
        let uv = s.project(p);
        let n_f = s.normal(uv.x, uv.y) * if b.faces[f.ix()].sense { 1.0 } else { -1.0 };
        // Beyond the corner lies material (convex edges) or open space (concave edges).
        let turns_back = if convex { n_f.dot(out) < -1e-6 } else { n_f.dot(out) > 1e-6 };
        let turns_in = !convex && n_f.dot(out) < -1e-6;
        let n_so = normals[1 - common[0]];
        // Turning back: run on past the corner and trim. Inside edges meeting at an inside
        // corner (a sharp pocket's floor): the tools already overlap; trim each to its half.
        let nb = if convex || turns_in { n_so - n_f } else { n_f - n_so };
        if (turns_back || turns_in) && nb.length() > 1e-9 {
            return Some((o, nb.normalized(), turns_back));
        }
    }
    None
}

/// A G2 fillet's chain ending at `v`, a sharp outside corner where another picked edge
/// runs on round it over a face the two share and the corner's third edge stays sharp (a
/// box's top outline): the plane halving the corner between the two side faces, facing the
/// other edge's side. The two rounds there are mirror images in that plane, so each is run on
/// past the corner and cut on it, and the two meet in the plane exactly (a mitre). Their
/// caps on each other's side faces would touch those faces to third order along their
/// contact lines, which no boolean cuts cleanly.
fn g2_outline_mitre(b: &Body, sd: &[Side; 2], v: VertexId, out: Vec3, others: &[EdgeId]) -> Option<Vec3> {
    let [s1, s2] = sd;
    if (s1.inward + s2.inward).dot(s1.normal) >= 0.0 {
        return None;
    }
    let faces = [s1.face, s2.face];
    let normals = [s1.normal, s2.normal];
    let p = b.vertices[v.ix()].point;
    for &o in others {
        let oe = &b.edges[o.ix()];
        if oe.start != v && oe.end != v || oe.start == oe.end {
            continue;
        }
        let of = b.edge_faces(o);
        if of.len() != 2 {
            continue;
        }
        let common: Vec<usize> = (0..2).filter(|&i| of.contains(&faces[i])).collect();
        if common.len() != 1 {
            continue;
        }
        let Some(&f) = of.iter().find(|&&f| f != faces[common[0]]) else { continue };
        let s = b.surface_of(f);
        let uv = s.project(p);
        let n_f = s.normal(uv.x, uv.y) * if b.faces[f.ix()].sense { 1.0 } else { -1.0 };
        let n_so = normals[1 - common[0]];
        // The other edge's side face carries on outward past the corner, square-ish to this
        // edge (not turning back over it, which `mitre_at` handles).
        if n_f.dot(out) <= 1e-6 {
            continue;
        }
        // Mirror images only between flat faces, along straight edges, with the two rounds
        // turning through the same angle (else the rounds do not meet in the plane).
        let n_c = normals[common[0]];
        let flat = |f: FaceId| matches!(b.surface_of(f), Surface::Plane { .. });
        let straight = |e: EdgeId| matches!(b.edges[e.ix()].curve, Curve::Line { .. });
        if !(flat(f) && flat(faces[0]) && flat(faces[1]) && straight(o)) || (n_f.dot(n_c) - n_so.dot(n_c)).abs() > 1e-9 {
            continue;
        }
        let nb = n_f - n_so;
        if nb.length() > 1e-9 {
            return Some(nb.normalized());
        }
    }
    None
}

/// Where a fillet whose size follows position ends at `v`, a sharp outside corner where it
/// meets another picked edge (heading `out` of its edge; the box's top corners): the ball
/// touching this edge's two faces and the other edge's third face, whose size is the size
/// at its centre. The blends meeting there keep that size past it (see `chain_tools`), so
/// they end alike, in the mitre of two equal rounds.
#[allow(clippy::too_many_arguments)]
fn corner_hold(b: &Body, sd: &[Side; 2], v: VertexId, out: Vec3, others: &[EdgeId], size: Size, kind: BlendKind) -> Option<(Vec3, Vec3, f64)> {
    if kind != BlendKind::Fillet || !size.by_position() {
        return None;
    }
    let [s1, s2] = sd;
    if (s1.inward + s2.inward).dot(s1.normal) >= 0.0 {
        return None;
    }
    let p = b.vertices[v.ix()].point;
    let third = others.iter().find_map(|&o| {
        let oe = &b.edges[o.ix()];
        if oe.start != v && oe.end != v {
            return None;
        }
        b.edge_faces(o).into_iter().find(|&f| f != s1.face && f != s2.face)
    })?;
    let sf = b.surface_of(third);
    let uv = sf.project(p);
    let n3 = sf.normal(uv.x, uv.y) * if b.faces[third.ix()].sense { 1.0 } else { -1.0 };
    let (n1, n2) = (s1.normal, s2.normal);
    // The centre lies a ball's size behind each face's plane: c = p - r w, n_i . w = 1.
    let det = n1.dot(n2.cross(n3));
    if det.abs() < 1e-6 {
        return None;
    }
    let w = (n2.cross(n3) + n3.cross(n1) + n1.cross(n2)) * (1.0 / det);
    let mut r = size.at_point(p);
    for _ in 0..60 {
        let r2 = size.at_point(p - w * r);
        if (r2 - r).abs() < 1e-14 * (1.0 + r) {
            break;
        }
        r = r2;
    }
    Some((p - w * r, out, r))
}

/// A flat face across a circle's axis and a round face about that axis (either order).
fn round_pair(a: &Surface, b: &Surface, cf: &Frame, radius: f64) -> bool {
    let flat = |s: &Surface| matches!(*s, Surface::Plane { frame } if frame.z.cross(cf.z).length() < 1e-9);
    let round = |s: &Surface| match *s {
        Surface::Cylinder { frame, radius: r } => {
            let off = cf.origin - frame.origin;
            frame.z.cross(cf.z).length() < 1e-9 && (off - frame.z * off.dot(frame.z)).length() < 1e-6 && (r - radius).abs() < 1e-6
        }
        _ => false,
    };
    (flat(a) && round(b)) || (round(a) && flat(b))
}

/// A fillet tool's run-out past its faces where it is `wide` (see `edge_tool_span`).
const WIDE: f64 = 0.1;

/// How far short of corner `k` (0 start, 1 end) edge `e`'s tool must stop for its run-out
/// `margin` past its side face (the face it does not share with `o`) to stay clear of the
/// material behind `o`'s side face. Where those faces meet wider than square (a small round
/// ear on a big disc), the side faces' normals lean toward each other and a run-out carried
/// right up to the corner would dig a thin wedge out of the other wall: wrong there, and a
/// sliver the boolean cannot place. The corner's own cut covers the stretch left.
fn clear_of_partner(b: &Body, e: EdgeId, k: usize, o: EdgeId, margin: f64) -> f64 {
    let ed = &b.edges[e.ix()];
    let (fe, fo) = (b.edge_faces(e), b.edge_faces(o));
    let (Some(&side), Some(&other)) = (fe.iter().find(|f| !fo.contains(f)), fo.iter().find(|f| !fe.contains(f))) else { return 0.0 };
    if margin <= 0.0 || ed.start == ed.end {
        return 0.0;
    }
    let out = |f: FaceId, p: Vec3| {
        let s = b.surface_of(f);
        let uv = s.project(p);
        (s.eval(uv.x, uv.y), s.normal(uv.x, uv.y) * if b.faces[f.ix()].sense { 1.0 } else { -1.0 })
    };
    // Per millimetre along the edge, in its parameter.
    let rate = match ed.curve {
        Curve::Circle { radius, .. } if radius > tol::LINEAR => 1.0 / radius,
        _ => 1.0,
    };
    let len = (ed.t1 - ed.t0).abs() / rate;
    // Does the run-out's outer rim, `d` mm back from the corner, lie behind the other wall?
    let digs = |d: f64| {
        let t = if k == 1 { ed.t1 - d * rate } else { ed.t0 + d * rate };
        let p = ed.curve.eval(t);
        let (_, n) = out(side, p);
        let q = p + n * margin;
        let (foot, m) = out(other, q);
        (q - foot).dot(m) < 0.0
    };
    if !digs(1e-9) {
        return 0.0;
    }
    // At most a fifth of the edge: the corner's cut reaches back a quarter.
    let most = 0.2 * len;
    let (mut lo, mut hi) = (0.0, most);
    if digs(hi) {
        return most;
    }
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        if digs(mid) { lo = mid } else { hi = mid }
    }
    // Clear of the other wall by as much again, so the tool's end does not graze it.
    (2.0 * hi).min(most)
}

/// Do `e` and picked edge `o` meet at a corner where their cutting tools run on into each
/// other, at least one of them round (square between a flat face and a cylinder), the other
/// round or straight between flat faces, both cutting (`convex`) or both filling? There the
/// rounds' crease is curved.
fn round_meets_round(b: &Body, e: EdgeId, o: EdgeId, picked: &[EdgeId], convex: bool) -> bool {
    // Some(true) round, Some(false) straight, None neither (or not cutting).
    let cut_kind = |x: EdgeId| -> Option<bool> {
        let ed = &b.edges[x.ix()];
        if ed.start == ed.end {
            return None;
        }
        let [s1, s2] = sides(b, x, (ed.t0 + ed.t1) / 2.0).ok()?;
        if ((s1.inward + s2.inward).dot(s1.normal) < 0.0) != convex {
            return None;
        }
        let (a, c) = (b.surface_of(s1.face), b.surface_of(s2.face));
        match &ed.curve {
            Curve::Circle { frame, radius } if round_pair(a, c, frame, *radius) => Some(true),
            Curve::Line { .. } if matches!((a, c), (Surface::Plane { .. }, Surface::Plane { .. })) => Some(false),
            _ => None,
        }
    };
    picked.contains(&o) && matches!((cut_kind(e), cut_kind(o)), (Some(x), Some(y)) if x || y)
}

/// The corner region in the section plane: from the edge (origin) along face 1 (+x) and
/// face 2 (direction `t2`), closed by the blend. The wedge opening is `theta` < pi.
fn corner_profile(kind: BlendKind, size: f64, theta: f64, t2: Vec2, margin: (f64, f64)) -> Result<Profile, KernelError> {
    let x = v2(1.0, 0.0);
    let line = |a: Vec2, b: Vec2, role: &str| Seg::Line { a, b, role: role.into() };
    let segs = match kind {
        BlendKind::Chamfer => {
            let (a, c) = (x * size, t2 * size);
            vec![line(v2(0.0, 0.0), a, "tool1"), line(a, c, "face"), line(c, v2(0.0, 0.0), "tool2")]
        }
        BlendKind::Fillet => {
            let setback = size / (theta / 2.0).dtan();
            let bis = (x + t2).normalized();
            let c = bis * (size / (theta / 2.0).dsin());
            let (p1, p2) = (x * setback, t2 * setback);
            let a1 = (p1.y - c.y).datan2(p1.x - c.x);
            let a2 = (p2.y - c.y).datan2(p2.x - c.x);
            // The arc that bulges toward the edge: its middle points along -bis from the center.
            let mut sweep = (a2 - a1).rem_euclid(TAU);
            let mid = a1 + sweep / 2.0;
            if v2(mid.dcos(), mid.dsin()).dot(bis) > 0.0 {
                sweep -= TAU;
            }
            let (m1, m2) = margin;
            if m1 > 0.0 && m2 > 0.0 {
                // Run out past both faces by their margins, so the arc ends square to the
                // tool's sides instead of tangent to them.
                let o1 = v2(0.0, -t2.y.signum());
                let mut o2 = v2(-t2.y, t2.x);
                if o2.dot(x) > 0.0 {
                    o2 = -o2;
                }
                let (a, bb) = (p1 + o1 * m1, p2 + o2 * m2);
                // Corner: o1*m1 + s*x = o2*m2 + u*t2.
                let rhs = o2 * m2 - o1 * m1;
                let det = x.x * (-t2.y) - x.y * (-t2.x);
                let sx = (rhs.x * (-t2.y) - rhs.y * (-t2.x)) / det;
                let corner = o1 * m1 + x * sx;
                vec![
                    line(corner, a, "tool1"),
                    line(a, p1, "tool1"),
                    Seg::Arc { c, r: size, a0: a1, sweep, role: "face".into() },
                    line(p2, bb, "tool2"),
                    line(bb, corner, "tool2"),
                ]
            } else {
                vec![
                    line(v2(0.0, 0.0), p1, "tool1"),
                    Seg::Arc { c, r: size, a0: a1, sweep, role: "face".into() },
                    line(p2, v2(0.0, 0.0), "tool2"),
                ]
            }
        }
    };
    let _ = v3;
    Ok(Profile { outer: ProfileLoop { segs }, holes: vec![] })
}
