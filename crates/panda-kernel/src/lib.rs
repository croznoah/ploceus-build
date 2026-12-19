//! Panda's B-rep kernel.
//!
//! Solids are exact: faces lie on planes, cylinders, cones, spheres and tori (NURBS later),
//! bounded by exact edge curves. Meshes are produced only for display and export.

pub mod blend;
pub mod boolean;
pub mod check;
pub mod draft;
pub mod extrude;
pub mod fit;
pub mod font;
pub mod fullround;
pub mod intersect;
pub mod march;
pub mod mass;
mod memo;
pub mod mesh;
pub mod offset;
pub mod par;
pub mod profile;
pub mod query;
pub mod revolve;
pub mod rollball;
pub mod splines;
pub mod step;
pub mod step_read;
pub mod stl;
pub mod sweep;
pub mod text;
pub mod threemf;
pub mod topo;
pub mod uvpoly;

pub use blend::{BlendKind, blend, blend_sized, edge_is_sharp_outside, edge_is_smooth, rest_of_outline, without_end_caps};
pub use rollball::Size;
pub use boolean::{BoolOp, boolean, boolean_touching};
pub use check::{CheckReport, check};
pub use draft::extrude_drafted;
pub use fullround::{FullRound, full_round};
pub use extrude::{ExtrudeNames, extrude};
pub use mass::{MassProps, Topology, face_area_centroid, mass_and_topology, mass_props, shell_volumes, topology};
pub use mesh::{Mesh, MeshParams, tessellate};
pub use offset::{offset_faces, shell};
pub use profile::{Profile, ProfileLoop, Seg, circle_loop, polygon, polygon_smooth};
pub use query::{FacePlace, RoundPlace, face_place, ray_hits, round_place};
pub use revolve::{RevolveNames, revolve};
pub use splines::as_splines;
pub use sweep::{Path, SweepNames, loft, sweep};
pub use topo::{Body, EdgeId, FaceId, Tag};

/// A kernel operation that could not be done, with what to change.
#[derive(Clone, Debug, PartialEq)]
pub struct KernelError {
    pub message: String,
    pub hint: Option<String>,
}

impl KernelError {
    pub fn new(message: impl Into<String>) -> Self {
        KernelError {
            message: message.into(),
            hint: None,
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
