//! B-rep topology: Body → Shell → Face → Loop → Coedge → Edge → Vertex.
//!
//! Entities live in flat arenas indexed by small ids, so iteration order is deterministic
//! (same input, same topology, same names: caching and naming depend on it).
//! Every coedge carries a pcurve: the exact image of its edge in the face's (u, v) space.

use panda_geom::{Curve, PCurve, Surface, Vec3};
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
    pub fn placed(&self, p: &panda_geom::Frame) -> Body {
        let mut b = self.clone();
        for s in &mut b.surfaces {
            *s = s.placed(p);
        }
        for v in &mut b.vertices {
            v.point = p.to_world(v.point);
        }
        for e in &mut b.edges {
            e.curve = e.curve.placed(p);
        }
        for c in &mut b.coedges {
            c.pcurve = c.pcurve.placed(p);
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
            tol: panda_geom::tol::LINEAR,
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
            tol: panda_geom::tol::LINEAR,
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
        // Spheres and tori bulge between their edges: add their extreme points in each axis
        // direction that lie on the face.
        for (i, f) in self.faces.iter().enumerate() {
            let s = *self.surface_of(FaceId(i as u32));
            let cands: Vec<Vec3> = match s {
                Surface::Sphere { frame, radius } => {
                    [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z].iter().map(|&d| frame.origin + d * radius).collect()
                }
                Surface::Torus { frame, major, minor } => [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z]
                    .iter()
                    .filter_map(|&d| {
                        let dz = d.dot(frame.z);
                        let perp = d - frame.z * dz;
                        let radial = perp.try_normalized()?;
                        let v = dz.atan2(perp.length());
                        Some(frame.origin + radial * (major + minor * v.cos()) + frame.z * (minor * v.sin()))
                    })
                    .collect(),
                _ => continue,
            };
            let _ = f;
            let loops = crate::uvpoly::face_loops(self, FaceId(i as u32));
            let poly = crate::uvpoly::FacePoly::new(&loops, &s);
            for p in cands {
                if crate::uvpoly::point_on_face(&s, &poly, p, 1e-6) {
                    grow(p, p);
                }
            }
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
