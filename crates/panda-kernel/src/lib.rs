//! Panda's B-rep kernel.
//!
//! Solids are exact: faces lie on planes, cylinders, cones, spheres and tori (NURBS later),
//! bounded by exact edge curves. Meshes are produced only for display and export.

pub mod blend;
mod blend_end;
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
pub mod check;
pub mod compound;
pub mod deform;
pub mod display;
pub mod draft;
pub mod dump;
pub mod extrude;
pub mod fit;
pub mod font;
pub mod fullround;
pub mod gearing;
mod junction;
pub mod intersect;
pub mod march;
pub mod mass;
mod memo;
pub mod mesh;
mod mesh_gap;
pub mod near;
mod near_snap;
pub mod offset;
pub mod pair_cache;
pub mod par;
pub mod polyhedron;
pub mod profile;
pub mod query;
pub mod revolve;
pub mod rollball;
mod ruling;
pub mod splines;
mod section_track;
mod snap;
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
pub mod topo;
pub mod touch;
pub mod uvpoly;
pub mod validate;

pub use blend::{BlendKind, blend, blend_sized, edge_is_sharp_outside, edge_is_smooth, rest_of_outline, without_end_caps};
pub use rollball::Size;
pub use boolean::{BoolOp, Contact, boolean, boolean_operand, boolean_strict, boolean_touching, contacts, feature_boolean};
pub use check::{CheckReport, check};
pub use validate::{validate, validate_mesh};
pub use draft::{extrude_drafted, extrude_tilted_caps};
pub use fullround::{FullRound, full_round};
pub use extrude::{ExtrudeNames, extrude};
pub use mass::{MassProps, Topology, face_area_centroid, mass_and_topology, mass_props, shell_volumes, topology};
pub use mesh::{Mesh, MeshParams, tessellate, tessellate_for_analysis};
pub use offset::{offset_faces, shell, shell_varied};
pub use profile::{Profile, ProfileLoop, Seg, circle_loop, polygon, polygon_smooth};
pub use query::{FacePlace, RoundPlace, face_place, ray_hits, round_place};
pub use revolve::{RevolveNames, revolve};
pub use splines::as_splines;
pub use sweep::{Path, SweepNames, loft, sweep};
pub use spine::loft_along;
pub use topo::{Body, EdgeId, FaceId, Tag};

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
}

impl KernelError {
    pub fn new(message: impl Into<String>) -> Self {
        KernelError {
            message: message.into(),
            hint: None,
            spots: Vec::new(),
            split_spots: None,
        }
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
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
