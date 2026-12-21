//! B-rep topology: Body → Shell → Face → Loop → Coedge → Edge → Vertex.
//!
//! Entities live in flat arenas indexed by small ids, so iteration order is deterministic
//! (same input, same topology, same names: caching and naming depend on it).
//! Every coedge carries a pcurve: the exact image of its edge in the face's (u, v) space.

use ploceus_geom::{Curve, PCurve, Surface, Vec3};
use std::fmt;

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

#[derive(Clone, Debug, Default)]
pub struct Shell {
    pub faces: Vec<FaceId>,
}

/// A solid (or several disjoint solids) bounded by closed, oriented shells.
#[derive(Clone, Debug, Default)]
pub struct Body {
    /// Surfaces are shared between faces: faces built "on" another face reference the same
    /// surface, so the kernel knows they are coplanar by identity, not by an epsilon test.
    pub surfaces: Vec<Surface>,
    pub vertices: Vec<Vertex>,
    pub edges: Vec<Edge>,
    pub coedges: Vec<Coedge>,
    pub loops: Vec<Loop>,
    pub faces: Vec<Face>,
    pub shells: Vec<Shell>,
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
        b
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
        self.coedges
            .iter()
            .enumerate()
            .filter(|(_, c)| c.edge == e)
            .map(|(i, _)| self.face_of_coedge(CoedgeId(i as u32)))
            .collect()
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

    /// Exact axis-aligned bounds (exact for faces on planes, cylinders and cones, whose extremes lie on their edges).
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let mut acc: Option<(Vec3, Vec3)> = None;
        let mut grow = |lo: Vec3, hi: Vec3| {
            acc = Some(match acc {
                None => (lo, hi),
                Some((a, b)) => (a.min(lo), b.max(hi)),
            });
        };
        for e in &self.edges {
            let (lo, hi) = e.curve.bounds(e.t0, e.t1);
            grow(lo, hi);
        }
        for v in &self.vertices {
            grow(v.point, v.point);
        }
        // Spheres, tori and spline faces bulge between their edges.
        for i in 0..self.faces.len() {
            if let Some((lo, hi)) = self.bulge_bounds(FaceId(i as u32)) {
                grow(lo, hi);
            }
        }
        acc
    }

    /// Where a face reaches past its edges: a sphere's or torus's extreme points in each axis
    /// direction that lie on the face, a spline face's sampled box. None for faces whose
    /// extremes lie on their edges (planes, cylinders, cones) or that reach no further.
    pub fn bulge_bounds(&self, f: FaceId) -> Option<(Vec3, Vec3)> {
        let s = self.surface_of(f).clone();
        let axes = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z];
        let cands: Vec<Vec3> = match s {
            Surface::Sphere { frame, radius } => axes.iter().map(|&d| frame.origin + d * radius).collect(),
            Surface::Torus { frame, major, minor } => axes
                .iter()
                .filter_map(|&d| {
                    let dz = d.dot(frame.z);
                    let perp = d - frame.z * dz;
                    let radial = perp.try_normalized()?;
                    let v = dz.atan2(perp.length());
                    Some(frame.origin + radial * (major + minor * v.cos()) + frame.z * (minor * v.sin()))
                })
                .collect(),
            Surface::Spline(_) => return self.spline_face_bounds(f),
            _ => return None,
        };
        let loops = crate::uvpoly::face_loops(self, f);
        let poly = crate::uvpoly::FacePoly::new(&loops, &s);
        let mut acc: Option<(Vec3, Vec3)> = None;
        for p in cands {
            if crate::uvpoly::point_on_face(&s, &poly, p, 1e-6) {
                acc = Some(acc.map_or((p, p), |(a, b)| (a.min(p), b.max(p))));
            }
        }
        acc
    }

    /// A spline face's box, from samples a few to a knot span inside it (its edges alone
    /// miss where it bulges between them). None for other surfaces.
    pub fn spline_face_bounds(&self, f: FaceId) -> Option<(Vec3, Vec3)> {
        if !matches!(self.surface_of(f), Surface::Spline(_)) {
            return None;
        }
        // Remembered by the face's content (see `memo`): every feature boxes the whole body.
        static MEMO: crate::memo::FaceMemo<Option<(Vec3, Vec3)>> = crate::memo::FaceMemo::new(100_000);
        MEMO.get(self, f, || self.sample_spline_face_bounds(f))
    }

    fn sample_spline_face_bounds(&self, f: FaceId) -> Option<(Vec3, Vec3)> {
        let s = self.surface_of(f).clone();
        let Surface::Spline(sp) = &s else { return None };
        let loops = crate::uvpoly::face_loops(self, f);
        let poly = crate::uvpoly::FacePoly::new(&loops, &s);
        let n = |k: usize| (8 * k).clamp(8, 64);
        let (nu, nv) = (n(sp.breaks(true, poly.umin, poly.umax).len() + 1), n(sp.breaks(false, poly.vmin, poly.vmax).len() + 1));
        let mut acc: Option<(Vec3, Vec3)> = None;
        let mut uvs = Vec::new();
        for a in 0..=nu {
            for b in 0..=nv {
                let uv = ploceus_geom::v2(poly.umin + (poly.umax - poly.umin) * a as f64 / nu as f64, poly.vmin + (poly.vmax - poly.vmin) * b as f64 / nv as f64);
                if poly.contains(uv) {
                    let p = sp.eval(uv.x, uv.y);
                    acc = Some(acc.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))));
                    uvs.push(uv);
                }
            }
        }
        // The crests between the samples (see `bulge`).
        for (lo, hi) in crate::bulge::crests(&s, &uvs, |uv| poly.contains(uv)) {
            acc = acc.map(|(a, z)| (a.min(lo), z.max(hi)));
        }
        acc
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
