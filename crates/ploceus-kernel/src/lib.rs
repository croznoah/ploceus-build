//! Ploceus's B-rep kernel.
//!
//! Solids are exact: faces lie on planes, cylinders, cones, spheres and tori (NURBS later),
//! bounded by exact edge curves. Meshes are produced only for display and export.

mod apart;
pub mod arena;
pub mod blend;
mod blend_end;
mod carry;
mod blend_join;
pub mod boolean;
mod bulge;
mod outline_bevel;
mod outline_round;
mod glue;
pub mod shell_law;
mod loftfit;
pub mod spine;
pub mod budget;
pub mod capture;
pub mod lab;
pub mod check;
pub mod compound;
pub mod deform;
pub mod display;
pub mod draft;
pub mod dump;
pub mod extrude;
pub mod fault;
pub mod fit;
pub mod font;
mod fullband;
pub mod fullround;
pub mod gearing;
mod junction;
pub mod intersect;
pub mod march;
pub mod mass;
mod memo;
pub mod mesh;
mod mesh_gap;
mod mesh_tidy;
pub mod near;
mod near_snap;
pub mod offset;
pub mod pair_cache;
pub mod par;
pub mod polyhedron;
pub mod profile;
pub mod query;
pub mod read;
pub mod revolve;
mod rim_touch;
pub mod rollball;
mod ruling;
pub mod splines;
mod section_track;
mod snap;
pub mod snapshot;
mod straight_tube;
mod straighten;
pub mod step;
pub mod step_read;
mod step_fit;
pub mod step_heal;
pub mod stl;
pub mod sweep;
pub mod text;
pub mod threemf;
pub mod thread_memo;
pub mod times;
pub mod topo;
pub mod touch;
mod tri_pairs;
pub mod uvpoly;
pub mod validate;

pub use blend::{BlendKind, blend, blend_sized, edge_is_sharp_outside, edge_is_smooth, outside_turn, rest_of_outline, without_end_caps};
pub use rollball::Size;
pub use boolean::{BoolOp, Contact, boolean, boolean_operand, boolean_strict, boolean_touching, contacts, feature_boolean};
pub use check::{CheckReport, check};
pub use validate::{validate, validate_mesh};
pub use draft::{extrude_drafted, extrude_tilted_caps};
pub use fullround::{FullRound, full_round};
pub use extrude::{ExtrudeNames, extrude};
pub use mass::{MassProps, Topology, body_volume, face_area_centroid, hollows, mass_and_topology, mass_props, shell_volumes, topology};
pub use mesh_tidy::tidy;
pub use mesh::{Mesh, MeshParams, tessellate, tessellate_clean, tessellate_faces, tessellate_for_analysis, tessellate_for_contact};
pub use offset::{offset_faces, shell, shell_from, shell_varied};
pub use profile::{Profile, ProfileLoop, Seg, circle_loop, polygon, polygon_smooth};
pub use query::{FacePlace, Rays, RoundPlace, face_place, goes_round, ray_hits, round_place};
pub use revolve::{RevolveNames, revolve};
pub use splines::as_splines;
pub use sweep::{Path, SweepNames, loft, sweep, sweep_in_pieces};
pub use spine::loft_along;
pub use topo::{Body, EdgeId, FaceId, Tag};
pub use fault::{Entity, Fault, Kind as FaultKind, Op as FaultOp, Stage};

/// A kernel operation that could not be done, with what to change.
#[derive(Clone, Debug, PartialEq)]
pub struct KernelError {
    pub message: String,
    pub hint: Option<String>,
    /// Where one blend pass found the same kind of failure at several places: each place, in
    /// the order a pass checks them (the first is this error's own message). A caller that sets
    /// a place aside can set the next ones aside too instead of blending again to find each.
    pub spots: Vec<Spot>,
    /// Where `spots` come from a pass tried only because a first, split attempt failed: that
    /// attempt's places, on the same body (empty: it failed some other way). The same blend
    /// without the places set aside meets the next of `spots` only while one of these still fails.
    pub split_spots: Option<Vec<Spot>>,
    /// What went wrong, as data (`fault`): the operation, the stage that found it, the kind
    /// of failure, the faces and numbers involved. Callers decide on this, never on `message`.
    pub fault: Fault,
}

/// One place a blend failed: its message (as `KernelError::message` would say it), the face the
/// blends ate (and its tag, which names it in other bodies too), and the two blended edges
/// either side of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub message: String,
    pub face: FaceId,
    pub tag: Tag,
    pub edges: [EdgeId; 2],
    /// Where (the middle of the zero-thickness edge).
    pub at: ploceus_geom::Vec3,
}

impl KernelError {
    pub fn new(message: impl Into<String>) -> Self {
        KernelError {
            message: message.into(),
            hint: None,
            spots: Vec::new(),
            split_spots: None,
            fault: Fault::default(),
        }
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    /// The operation that found the failure (kept when already set by a deeper layer).
    pub fn op(mut self, op: FaultOp) -> Self {
        if self.fault.op == FaultOp::Unknown {
            self.fault.op = op;
        }
        self
    }
    /// The stage that found it (kept when already set).
    pub fn stage(mut self, stage: Stage) -> Self {
        if self.fault.stage == Stage::Unknown {
            self.fault.stage = stage;
        }
        self
    }
    /// What kind of failure it is.
    pub fn kind(mut self, kind: FaultKind) -> Self {
        self.fault.kind = kind;
        self
    }
    /// Op, stage and kind at once.
    pub fn at_stage(self, op: FaultOp, stage: Stage, kind: FaultKind) -> Self {
        self.op(op).stage(stage).kind(kind)
    }
    pub fn entity(mut self, e: Entity) -> Self {
        self.fault.entities.push(e);
        self
    }
    /// Face `f` of `b` as an entity with role `role`.
    pub fn face(self, b: &Body, f: FaceId, role: &str) -> Self {
        let e = fault::face_entity(b, f, role);
        self.entity(e)
    }
    /// Faces `fs` of `b` as entities with role `role`.
    pub fn faces(mut self, b: &Body, fs: &[FaceId], role: &str) -> Self {
        for &f in fs {
            self = self.face(b, f, role);
        }
        self
    }
    /// Edge `e` of `b` as an entity with role `role`.
    pub fn edge(self, b: &Body, e: EdgeId, role: &str) -> Self {
        let x = fault::edge_entity(b, e, role);
        self.entity(x)
    }
    pub fn num(mut self, name: &'static str, v: f64) -> Self {
        self.fault.numbers.push((name, v));
        self
    }
    pub fn place(mut self, p: ploceus_geom::Vec3) -> Self {
        self.fault.at = Some(p);
        self
    }
    pub fn consequence(mut self, c: impl Into<String>) -> Self {
        self.fault.consequence = Some(c.into());
        self
    }
    /// Found inside operation `op` (an outer layer passing the failure on).
    pub fn within(mut self, op: FaultOp) -> Self {
        if self.fault.op == FaultOp::Unknown {
            self.fault.op = op;
        } else if self.fault.op != op && self.fault.within.last() != Some(&op) {
            self.fault.within.push(op);
        }
        self
    }
    /// The same failure told in other words (the record is kept).
    pub fn reworded(mut self, message: impl Into<String>) -> Self {
        self.message = message.into();
        self
    }
    /// The kind of failure.
    pub fn is(&self, k: FaultKind) -> bool {
        self.fault.kind == k
    }
}

impl std::fmt::Display for KernelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(h) = &self.hint {
            write!(f, " (fix: {h})")?;
        }
        Ok(())
    }
}

impl std::error::Error for KernelError {}
