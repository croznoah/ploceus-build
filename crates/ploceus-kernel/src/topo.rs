//! B-rep topology: Body → Shell → Face → Loop → Coedge → Edge → Vertex.
//!
//! Entities live in flat arenas indexed by small ids, so iteration order is deterministic
//! (same input, same topology, same names: caching and naming depend on it).
//! Every coedge carries a pcurve: the exact image of its edge in the face's (u, v) space.

use ploceus_geom::math::Math;
use crate::arena::{Arena, Under};
use ploceus_geom::{Curve, PCurve, Surface, Vec3};
use std::fmt;
use std::sync::{Mutex, OnceLock};

macro_rules! id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u32);
        impl $name {
            #[inline]
            pub fn ix(self) -> usize {
                self.0 as usize
            }
        }
    };
}
id!(VertexId);
id!(EdgeId);
id!(CoedgeId);
id!(LoopId);
id!(FaceId);
id!(ShellId);
id!(SurfId);

/// Where a face came from: the history record names and selectors resolve against.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tag {
    /// Feature that created the face, e.g. "posts".
    pub feature: String,
    /// What the face is to that feature, e.g. "top", "side(+x)", "bore".
    pub role: String,
    /// Pattern instance (0 when the feature is not patterned).
    pub instance: u32,
}

impl Tag {
    pub fn new(feature: &str, role: &str) -> Tag {
        Tag {
            feature: feature.to_string(),
            role: role.to_string(),
            instance: 0,
        }
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.feature, self.role)?;
        if self.instance > 0 {
            write!(f, "[{}]", self.instance)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Vertex {
    pub point: Vec3,
    /// Local tolerance (grows only when an intersection is approximate).
    pub tol: f64,
}

#[derive(Clone, Debug)]
pub struct Edge {
    pub curve: Curve,
    /// Parameter range, t0 < t1. `start` is at t0, `end` at t1 (equal for closed edges).
    pub t0: f64,
    pub t1: f64,
    pub start: VertexId,
    pub end: VertexId,
    pub tol: f64,
}

#[derive(Clone, Debug)]
pub struct Coedge {
    pub edge: EdgeId,
    /// True if this use runs from the edge's start to its end.
    pub forward: bool,
    /// The edge in this face's parameter space, as a function of the edge parameter t.
    pub pcurve: PCurve,
    pub loop_: LoopId,
}

#[derive(Clone, Debug)]
pub struct Loop {
    pub face: FaceId,
    /// In traversal order. Counter-clockwise about the face's outward normal for the outer loop,
    /// clockwise for holes.
    pub coedges: Vec<CoedgeId>,
}

#[derive(Clone, Debug)]
pub struct Face {
    pub surface: SurfId,
    /// True if the outward normal is the surface's natural normal.
    pub sense: bool,
    /// Outer loop first, then holes.
    pub loops: Vec<LoopId>,
    pub shell: ShellId,
    pub tag: Tag,
    /// Names of faces merged into this one (coplanar faces joined by a boolean).
    pub merged: Vec<Tag>,
}

/// Loops, each as points in order (curves by short straight pieces).
pub type Rings = std::sync::Arc<Vec<Vec<Vec3>>>;

/// What a flat or a straight round face went round before another level with it became one with it: its name says that much of
/// the face, and no more.
#[derive(Clone, Debug)]
pub struct Made {
    pub tag: Tag,
    /// Its outer loop and its holes.
    pub rings: Rings,
    /// The same of what was left of the face it is in each time that had been cut and another became one with it: what filled the
    /// cut again is not it.
    pub left: Vec<Rings>,
}

#[derive(Clone, Debug, Default)]
pub struct Shell {
    pub faces: Vec<FaceId>,
}

/// A solid (or several disjoint solids) bounded by closed, oriented shells.
#[derive(Clone, Debug, Default)]
pub struct Body {
    /// Surfaces are shared between faces: faces built "on" another face reference the same
    /// surface, so the kernel knows they are coplanar by identity, not by an epsilon test.
    pub surfaces: Arena<Surface>,
    pub vertices: Arena<Vertex>,
    /// (With the edges at each vertex, and the edges' box.)
    pub edges: Arena<Edge, (Under<EdgeId>, OnceLock<Option<Box3>>)>,
    /// (With the coedges on each edge.)
    pub coedges: Arena<Coedge, Under<CoedgeId>>,
    pub loops: Arena<Loop>,
    pub faces: Arena<Face>,
    pub shells: Arena<Shell>,
    /// Of every flat face that is one with others now, what it was. A name in [`Face::merged`] that is not here is another
    /// name of the same face, or one whose outline was lost as the body was bent.
    pub made: Vec<Made>,
    /// The body's box, and the content it was worked out for. (Public so that code hashing a
    /// body can name every field: this one says nothing the others do not.)
    #[doc(hidden)]
    pub boxed: Boxed,
}

/// A box, by its lowest and highest corners.
type Box3 = (Vec3, Vec3);

/// Bounds and fingerprint, each with the stamps of the arenas it depends on.
#[doc(hidden)]
#[derive(Default)]
pub struct Boxed(
    Mutex<Option<([u64; 6], Option<Box3>)>>,
    pub(crate) Mutex<Option<([u64; 6], crate::memo::FaceKey)>>,
);

// Keep the original debug representation. A tessellation must not change
// the description of a body by filling in a fingerprint with process-local IDs.
impl std::fmt::Debug for Boxed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Boxed").field(&self.0).finish()
    }
}

impl Clone for Boxed {
    fn clone(&self) -> Boxed {
        Boxed(Mutex::new(*self.0.lock().unwrap()), Mutex::new(*self.1.lock().unwrap()))
    }
}

/// Whether two planes are one, whichever way each looks, or two cylinders.
fn level(a: &Surface, b: &Surface) -> bool {
    match (a, b) {
        (Surface::Plane { frame: a }, Surface::Plane { frame: b }) => {
            let s = a.z.dot(b.z);
            s.abs() > 1.0 - 1e-9 && (a.z.dot(a.origin) - b.z.dot(b.origin) * s.signum()).abs() < 1e-5
        }
        (Surface::Cylinder { frame: a, radius: r }, Surface::Cylinder { frame: b, radius: q }) => {
            let d = b.origin - a.origin;
            a.z.dot(b.z).abs() > 1.0 - 1e-9 && (r - q).abs() < 1e-5 && (d - a.z * d.dot(a.z)).length() < 1e-5
        }
        _ => false,
    }
}

impl Made {
    /// Whether it lies in this plane or on this cylinder.
    pub fn lies_on(&self, s: &Surface) -> bool {
        let off = |q: Vec3| match s {
            Surface::Plane { frame } => frame.z.dot(q - frame.origin),
            Surface::Cylinder { frame, radius } => { let d = q - frame.origin; (d - frame.z * d.dot(frame.z)).length() - radius }
            _ => f64::INFINITY,
        };
        self.rings.iter().flatten().all(|q| off(*q).abs() < 1e-4)
    }
}

impl Body {
    /// The body moved rigidly: `p` (orthonormal, right-handed) takes its coordinates to world.
    pub fn placed(&self, p: &ploceus_geom::Frame) -> Body {
        let mut b = self.clone();
        let m = &mut ploceus_geom::Moving::new(*p);
        for s in &mut b.surfaces {
            *s = s.placed_with(m);
        }
        for v in &mut b.vertices {
            v.point = p.to_world(v.point);
        }
        for e in &mut b.edges {
            e.curve = e.curve.placed_with(m);
        }
        for c in &mut b.coedges {
            c.pcurve = c.pcurve.placed_with(m);
        }
        b.move_made(|q| p.to_world(q));
        b
    }

    fn move_made(&mut self, to: impl Fn(Vec3) -> Vec3) {
        for m in &mut self.made {
            for r in std::iter::once(&mut m.rings).chain(&mut m.left) {
                *r = std::sync::Arc::new(r.iter().map(|r| r.iter().map(|q| to(*q)).collect()).collect());
            }
        }
    }

    /// Change names wherever this body has them: of its faces, of what is one with them, and of what each was.
    pub fn rename(&mut self, name: impl Fn(&mut Tag)) {
        self.faces.iter_mut().flat_map(|f| std::iter::once(&mut f.tag).chain(&mut f.merged)).for_each(&name);
        self.made.iter_mut().for_each(|m| name(&mut m.tag));
    }

    /// Carry what its faces were over to a shape it was bent into: `b` before that. (The straight ones by short pieces too. What
    /// is not on one face any more is let go.)
    pub(crate) fn bend_made(&mut self, b: &Body, to: impl Fn(Vec3) -> Vec3) {
        const PIECES: usize = 8;
        let bent = |r: &Rings| -> Rings {
            let ring = |r: &Vec<Vec3>| (0..r.len()).flat_map(|i| { let (p, q) = (r[i], r[(i + 1) % r.len()]); (0..PIECES).map(move |k| p + (q - p) * (k as f64 / PIECES as f64)) }).map(&to).collect();
            std::sync::Arc::new(r.iter().map(ring).collect())
        };
        let made: Vec<Made> = b.made.iter().map(|m| Made { tag: m.tag.clone(), rings: bent(&m.rings), left: m.left.iter().map(bent).collect() }).collect();
        // (All that goes by a name or none of it: where some is told, a face without any has none.)
        let lost: Vec<Tag> = made.iter().filter(|m| !self.faces.iter().any(|f| (f.tag == m.tag || f.merged.contains(&m.tag)) && m.lies_on(&self.surfaces[f.surface.ix()]))).map(|m| m.tag.clone()).collect();
        self.made = made.into_iter().filter(|m| !lost.contains(&m.tag)).collect();
    }

    /// The outline of a face, as [`Made::rings`] has it.
    fn rings(&self, f: &Face) -> Vec<Vec<Vec3>> {
        const PIECES: usize = 48;
        let ring = |l: &LoopId| {
            let mut out = Vec::new();
            for c in &self.loops[l.ix()].coedges {
                let c = &self.coedges[c.ix()];
                let e = &self.edges[c.edge.ix()];
                let n = if matches!(e.curve, Curve::Line { .. }) { 1 } else { PIECES };
                out.extend((0..n).map(|k| {
                    let s = k as f64 / n as f64;
                    e.curve.eval(if c.forward { e.t0 + (e.t1 - e.t0) * s } else { e.t1 + (e.t0 - e.t1) * s })
                }));
            }
            out
        };
        f.loops.iter().map(ring).collect()
    }

    /// Note what the faces of `a` and `b` that are one with others in this body were (it was made of those two).
    pub(crate) fn note_made(&mut self, a: &Body, b: &Body) {
        let mut made: Vec<Made> = Vec::new();
        for of in [a, b] {
            let mut had = of.made.clone();
            let mut seen: Vec<(&Tag, &Surface)> = Vec::new();
            for f in &self.faces {
                // (One that goes by several names by itself, or was one with others before, is as it was.)
                let as_it_was = || a.faces.iter().chain(&b.faces).any(|g| g.tag == f.tag && g.merged == f.merged);
                let s = &self.surfaces[f.surface.ix()];
                if f.merged.is_empty() || !matches!(s, Surface::Plane { .. } | Surface::Cylinder { .. }) || as_it_was() {
                    continue;
                }
                for t in std::iter::once(&f.tag).chain(&f.merged) {
                    if seen.iter().any(|x| x.0 == t && level(x.1, s)) {
                        continue;
                    }
                    seen.push((t, s));
                    let was = of.faces.iter().filter(|g| (g.tag == *t || g.merged.contains(t)) && level(&of.surfaces[g.surface.ix()], s)).map(|g| of.rings(g));
                    if !of.made.iter().any(|m| m.tag == *t && m.lies_on(s)) {
                        made.extend(was.map(|r| Made { tag: t.clone(), rings: std::sync::Arc::new(r), left: Vec::new() }));
                    } else if let Surface::Plane { frame } = s {
                        let left: Rings = std::sync::Arc::new(was.flatten().collect());
                        for m in had.iter_mut().filter(|m| m.tag == *t && m.lies_on(s) && ploceus_geom::outline::runs_into(&left, &m.rings, frame.z)) {
                            m.left.push(left.clone());
                        }
                    } else {
                        // (Of a round face each piece that is left goes by itself, as one ring of all its edges.)
                        let left: Rings = std::sync::Arc::new(was.map(|r| r.concat()).collect());
                        for m in had.iter_mut().filter(|m| m.tag == *t && m.lies_on(s) && m.left.last().is_none_or(|l| *l != left)) {
                            m.left.push(left.clone());
                        }
                    }
                }
            }
            made.append(&mut had);
        }
        made.retain(|m| self.faces.iter().any(|f| !f.merged.is_empty() && (f.tag == m.tag || f.merged.contains(&m.tag))));
        self.made = made;
    }

    /// The body's mirror image in a plane: a valid solid, every loop reversed so it still runs
    /// counter-clockwise about the outward normal. Names (tags) are kept.
    pub fn mirrored(&self, m: &ploceus_geom::frame::Mirror) -> Body {
        let mut b = self.clone();
        let mut cu = Vec::with_capacity(b.surfaces.len());
        for s in &mut b.surfaces {
            let (ms, c) = s.mirrored(m);
            *s = ms;
            cu.push(c);
        }
        for v in &mut b.vertices {
            v.point = m.point(v.point);
        }
        let mut rev = Vec::with_capacity(b.edges.len());
        for e in &mut b.edges {
            let (c, r) = e.curve.mirrored(m);
            e.curve = c;
            if r {
                let (t0, t1) = (std::f64::consts::PI - e.t1, std::f64::consts::PI - e.t0);
                e.t0 = t0;
                e.t1 = t1;
                std::mem::swap(&mut e.start, &mut e.end);
            }
            rev.push(r);
        }
        for i in 0..b.coedges.len() {
            let face = b.loops[b.coedges[i].loop_.0 as usize].face;
            let c = cu[b.faces[face.0 as usize].surface.0 as usize];
            let r = rev[b.coedges[i].edge.0 as usize];
            let co = &mut b.coedges[i];
            co.pcurve = co.pcurve.mirrored(m, c, r);
            co.forward = co.forward == r;
        }
        for l in &mut b.loops {
            l.coedges.reverse();
        }
        b.move_made(|q| m.point(q));
        b
    }

    pub fn add_surface(&mut self, s: Surface) -> SurfId {
        self.surfaces.push(s);
        SurfId(self.surfaces.len() as u32 - 1)
    }
    pub fn add_vertex(&mut self, point: Vec3) -> VertexId {
        self.vertices.push(Vertex {
            point,
            tol: ploceus_geom::tol::LINEAR,
        });
        VertexId(self.vertices.len() as u32 - 1)
    }
    pub fn add_edge(
        &mut self,
        curve: Curve,
        t0: f64,
        t1: f64,
        start: VertexId,
        end: VertexId,
    ) -> EdgeId {
        debug_assert!(t0 < t1, "edge parameter range must increase");
        self.edges.push(Edge {
            curve,
            t0,
            t1,
            start,
            end,
            tol: ploceus_geom::tol::LINEAR,
        });
        EdgeId(self.edges.len() as u32 - 1)
    }
    pub fn add_shell(&mut self) -> ShellId {
        self.shells.push(Shell::default());
        ShellId(self.shells.len() as u32 - 1)
    }

    /// Add a face from loops of (edge, forward, pcurve) uses. The first loop is the outer one.
    pub fn add_face(
        &mut self,
        shell: ShellId,
        surface: SurfId,
        sense: bool,
        tag: Tag,
        loops: Vec<Vec<(EdgeId, bool, PCurve)>>,
    ) -> FaceId {
        let face = FaceId(self.faces.len() as u32);
        let mut loop_ids = Vec::with_capacity(loops.len());
        for uses in loops {
            let lid = LoopId(self.loops.len() as u32);
            let mut coedges = Vec::with_capacity(uses.len());
            for (edge, forward, pcurve) in uses {
                self.coedges.push(Coedge {
                    edge,
                    forward,
                    pcurve,
                    loop_: lid,
                });
                coedges.push(CoedgeId(self.coedges.len() as u32 - 1));
            }
            self.loops.push(Loop { face, coedges });
            loop_ids.push(lid);
        }
        self.faces.push(Face {
            surface,
            sense,
            loops: loop_ids,
            shell,
            tag,
            merged: Vec::new(),
        });
        self.shells[shell.ix()].faces.push(face);
        face
    }

    // ---- navigation ----

    pub fn surface_of(&self, f: FaceId) -> &Surface {
        &self.surfaces[self.faces[f.ix()].surface.ix()]
    }
    pub fn face_of_coedge(&self, c: CoedgeId) -> FaceId {
        self.loops[self.coedges[c.ix()].loop_.ix()].face
    }
    /// Start vertex of a coedge in its traversal direction.
    pub fn coedge_start(&self, c: CoedgeId) -> VertexId {
        let ce = &self.coedges[c.ix()];
        let e = &self.edges[ce.edge.ix()];
        if ce.forward { e.start } else { e.end }
    }
    pub fn coedge_end(&self, c: CoedgeId) -> VertexId {
        let ce = &self.coedges[c.ix()];
        let e = &self.edges[ce.edge.ix()];
        if ce.forward { e.end } else { e.start }
    }
    /// Edge parameter range in traversal order (from, to).
    pub fn coedge_range(&self, c: CoedgeId) -> (f64, f64) {
        let ce = &self.coedges[c.ix()];
        let e = &self.edges[ce.edge.ix()];
        if ce.forward {
            (e.t0, e.t1)
        } else {
            (e.t1, e.t0)
        }
    }
    /// The coedges using each edge.
    pub fn edge_uses(&self) -> Vec<Vec<CoedgeId>> {
        let mut uses = vec![Vec::new(); self.edges.len()];
        for (i, c) in self.coedges.iter().enumerate() {
            uses[c.edge.ix()].push(CoedgeId(i as u32));
        }
        uses
    }
    /// Faces on either side of an edge (two entries for a manifold edge; the same face twice for a seam).
    pub fn edge_faces(&self, e: EdgeId) -> Vec<FaceId> {
        self.coedges_on(e).iter().map(|&c| self.face_of_coedge(c)).collect()
    }
    /// The coedges using an edge, in the order they are stored.
    pub fn coedges_on(&self, e: EdgeId) -> &[CoedgeId] {
        let uses = self.coedges.derived(|cs| Under::new(|| cs.iter().enumerate().map(|(i, c)| (c.edge.ix(), CoedgeId(i as u32)))));
        uses.of(e.ix())
    }
    /// The edges that start or end at a vertex, in the order they are stored (a closed edge once).
    pub fn edges_at(&self, v: VertexId) -> &[EdgeId] {
        self.edge_facts().0.of(v.ix())
    }
    fn edge_facts(&self) -> &(Under<EdgeId>, OnceLock<Option<Box3>>) {
        self.edges.derived(|es| {
            let ends = || {
                es.iter().enumerate().flat_map(|(i, e)| {
                    let again = (e.end != e.start).then_some((e.end.ix(), EdgeId(i as u32)));
                    std::iter::once((e.start.ix(), EdgeId(i as u32))).chain(again)
                })
            };
            (Under::new(ends), OnceLock::new())
        })
    }
    /// The edges round a face, in the order they are stored, each once.
    pub fn edges_of_face(&self, f: FaceId) -> Vec<EdgeId> {
        let mut out: Vec<EdgeId> = self.faces[f.ix()].loops.iter().flat_map(|l| &self.loops[l.ix()].coedges).map(|c| self.coedges[c.ix()].edge).collect();
        out.sort_unstable();
        out.dedup();
        out
    }
    /// The unit outward normal of a face at parameters (u, v).
    pub fn face_normal(&self, f: FaceId, u: f64, v: f64) -> Vec3 {
        let n = self.surface_of(f).normal(u, v);
        if self.faces[f.ix()].sense { n } else { -n }
    }

    /// Does a face carry this name, directly or through a merge?
    pub fn has_tag(&self, t: &Tag) -> bool {
        self.faces
            .iter()
            .any(|f| &f.tag == t || f.merged.contains(t))
    }

    pub fn faces_tagged<'a>(
        &'a self,
        feature: &'a str,
        role: Option<&'a str>,
    ) -> impl Iterator<Item = FaceId> + 'a {
        self.faces.iter().enumerate().filter_map(move |(i, f)| {
            (f.tag.feature == feature && role.is_none_or(|r| f.tag.role == r))
                .then_some(FaceId(i as u32))
        })
    }

    // Both bounds and the mesh fingerprint read these six lists (shell
    // membership is read from faces). A clone has the same stamps until edited.
    pub(crate) fn geometry_stamps(&self) -> [u64; 6] {
        [self.surfaces.stamp(), self.vertices.stamp(), self.edges.stamp(), self.coedges.stamp(), self.loops.stamp(), self.faces.stamp()]
    }

    /// Exact axis-aligned bounds (exact for faces on planes, cylinders and cones, whose extremes lie on their edges).
    /// Kept until the body changes: every feature and every check of a finished design asks.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let of = self.geometry_stamps();
        let kept = *self.boxed.0.lock().unwrap();
        if let Some((_, b)) = kept.filter(|k| k.0 == of && !crate::pair_cache::is_cold()) {
            return b;
        }
        let b = self.work_out_bounds();
        *self.boxed.0.lock().unwrap() = Some((of, b));
        b
    }

    fn work_out_bounds(&self) -> Option<Box3> {
        let mut acc: Option<Box3> = None;
        let mut grow = |lo: Vec3, hi: Vec3| {
            acc = Some(match acc {
                None => (lo, hi),
                Some((a, b)) => (a.min(lo), b.max(hi)),
            });
        };
        if let Some((lo, hi)) = *self.edge_facts().1.get_or_init(|| self.edges.iter().map(edge_box).reduce(|(a, b), (lo, hi)| (a.min(lo), b.max(hi)))) {
            grow(lo, hi);
        }
        for v in &self.vertices {
            grow(v.point, v.point);
        }
        // Spheres, tori and spline faces bulge between their edges.
        for (lo, hi) in self.all_bulge_bounds().into_iter().flatten() {
            grow(lo, hi);
        }
        acc
    }

    /// `bulge_bounds` of every face, in their order: each follows from its face alone, so
    /// those of the faces that can bulge are worked out together.
    fn all_bulge_bounds(&self) -> Vec<Option<Box3>> {
        let round: Vec<usize> = (0..self.faces.len()).filter(|&i| matches!(self.surface_of(FaceId(i as u32)), Surface::Sphere { .. } | Surface::Torus { .. } | Surface::Spline(_))).collect();
        let mut out = vec![None; self.faces.len()];
        if round.len() < 2 {
            for &i in &round {
                out[i] = self.bulge_bounds(FaceId(i as u32));
            }
        } else {
            for (&i, b) in round.iter().zip(crate::par::map(&round, |&i| self.bulge_bounds(FaceId(i as u32)))) {
                out[i] = b;
            }
        }
        out
    }

    /// Exact axis-aligned bounds of each face (computing every edge's box once).
    pub fn all_face_bounds(&self) -> Vec<Option<Box3>> {
        let edge_boxes: Vec<Box3> = self.edges.iter().map(edge_box).collect();
        let bulges = self.all_bulge_bounds();
        let mut out = Vec::with_capacity(self.faces.len());
        for (i, face) in self.faces.iter().enumerate() {
            let mut acc: Option<Box3> = None;
            let mut grow = |lo: Vec3, hi: Vec3| {
                acc = Some(match acc {
                    None => (lo, hi),
                    Some((a, b)) => (a.min(lo), b.max(hi)),
                });
            };
            for &l in &face.loops {
                for &c in &self.loops[l.ix()].coedges {
                    let (lo, hi) = edge_boxes[self.coedges[c.ix()].edge.ix()];
                    grow(lo, hi);
                }
            }
            if let Some((lo, hi)) = bulges[i] {
                grow(lo, hi);
            }
            out.push(acc);
        }
        out
    }

    /// Where a face reaches past its edges: a sphere's or torus's extreme points in each axis
    /// direction that lie on the face, a spline face's sampled box. None for faces whose
    /// extremes lie on their edges (planes, cylinders, cones) or that reach no further.
    /// Remembered by the face's content (see `memo`): every feature boxes the whole body.
    pub fn bulge_bounds(&self, f: FaceId) -> Option<Box3> {
        static MEMO: crate::memo::FaceMemo<Option<Box3>> = crate::memo::FaceMemo::new(100_000);
        match self.surface_of(f) {
            Surface::Sphere { .. } | Surface::Torus { .. } => MEMO.get(self, f, || self.round_face_bounds(f)),
            Surface::Spline(_) => MEMO.get(self, f, || self.sample_spline_face_bounds(f)),
            _ => None,
        }
    }

    fn round_face_bounds(&self, f: FaceId) -> Option<Box3> {
        let s = self.surface_of(f);
        let axes = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z];
        let cands: Vec<Vec3> = match *s {
            Surface::Sphere { frame, radius } => axes.iter().map(|&d| frame.origin + d * radius).collect(),
            Surface::Torus { frame, major, minor } => axes
                .iter()
                .filter_map(|&d| {
                    let dz = d.dot(frame.z);
                    let perp = d - frame.z * dz;
                    let radial = perp.try_normalized()?;
                    let v = dz.datan2(perp.length());
                    Some(frame.origin + radial * (major + minor * v.dcos()) + frame.z * (minor * v.dsin()))
                })
                .collect(),
            _ => return None,
        };
        let loops = crate::uvpoly::face_loops(self, f);
        let poly = crate::uvpoly::FacePoly::new(&loops, s);
        let mut acc: Option<Box3> = None;
        for p in cands {
            if crate::uvpoly::point_on_face(s, &poly, p, 1e-6) {
                acc = Some(acc.map_or((p, p), |(a, b)| (a.min(p), b.max(p))));
            }
        }
        acc
    }

    /// A spline face's box, from samples a few to a knot span inside it (its edges alone
    /// miss where it bulges between them).
    fn sample_spline_face_bounds(&self, f: FaceId) -> Option<Box3> {
        let s = self.surface_of(f);
        let Surface::Spline(sp) = s else { return None };
        let loops = crate::uvpoly::face_loops(self, f);
        let poly = crate::uvpoly::FacePoly::new(&loops, s);
        let n = |k: usize| (8 * k).clamp(8, 64);
        let (nu, nv) = (n(sp.breaks(true, poly.umin, poly.umax).len() + 1), n(sp.breaks(false, poly.vmin, poly.vmax).len() + 1));
        let rows: Vec<crate::uvpoly::Row> = (0..=nv).map(|b| poly.row(poly.vmin + (poly.vmax - poly.vmin) * b as f64 / nv as f64)).collect();
        let mut acc: Option<Box3> = None;
        let mut on = Vec::new();
        for a in 0..=nu {
            let u = poly.umin + (poly.umax - poly.umin) * a as f64 / nu as f64;
            for row in &rows {
                if row.contains(u) {
                    let uv = ploceus_geom::v2(u, row.v);
                    let p = sp.eval(uv.x, uv.y);
                    acc = Some(acc.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))));
                    on.push((uv, p));
                }
            }
        }
        if on.is_empty() {
            return acc;
        }
        // The crests between the samples (see `bulge`).
        for (lo, hi) in crate::bulge::crests_from(s, &on, |uv| poly.contains(uv)) {
            acc = acc.map(|(a, z)| (a.min(lo), z.max(hi)));
        }
        // The outline is walked by chords, and a spot between a chord and its curve is off the face:
        // one that would reach past the face's edges is asked of the curves themselves.
        let (lo, hi) = acc?;
        let edges = self.faces[f.ix()].loops.iter().flat_map(|l| &self.loops[l.ix()].coedges).map(|c| edge_box(&self.edges[self.coedges[c.ix()].edge.ix()]));
        let Some((elo, ehi)) = edges.reduce(|(a, b), (c, d)| (a.min(c), b.max(d))) else { return acc };
        const HAIR: f64 = 1e-6;
        let past = |p: Vec3| (0..3).any(|k| p[k] > ehi[k] + HAIR || p[k] < elo[k] - HAIR);
        if !past(lo) && !past(hi) {
            return acc;
        }
        let cache = crate::uvpoly::contain_cache(&loops);
        let on_face = |uv: ploceus_geom::Vec2| crate::uvpoly::loops_contain_cached(&loops, &cache, uv) != Some(false);
        // (Far from the outline the chords tell as well.)
        let width = (poly.umax - poly.umin).min(poly.vmax - poly.vmin);
        let inside = |uv: ploceus_geom::Vec2| poly.contains(uv) && (poly.boundary_distance(uv) > 0.02 * width || on_face(uv));
        let on: Vec<_> = on.into_iter().filter(|(uv, p)| !past(*p) || inside(*uv)).collect();
        let sure = on.iter().map(|x| (x.1, x.1)).chain(crate::bulge::crests_from(s, &on, inside));
        sure.reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
    }

    pub fn counts(&self) -> (usize, usize, usize, usize, usize) {
        (
            self.vertices.len(),
            self.edges.len(),
            self.faces.len(),
            self.loops.len(),
            self.shells.len(),
        )
    }
}

/// An edge's box. Where a cylinder or cone meets another surface it takes hundreds of root
/// solves, so it is remembered by the curve and its range (see `memo`): a cut leaves most
/// edges as they were.
pub(crate) fn edge_box(e: &Edge) -> Box3 {
    static MEMO: crate::memo::FaceMemo<Box3> = crate::memo::FaceMemo::new(100_000);
    if !matches!(e.curve, Curve::Section(_)) {
        return e.curve.bounds(e.t0, e.t1);
    }
    MEMO.get_at(crate::memo::curve_key(&e.curve, e.t0, e.t1), || e.curve.bounds(e.t0, e.t1))
}
