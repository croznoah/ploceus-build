//! Panda's B-rep kernel.
//!
//! Solids are exact: faces lie on planes, cylinders, cones, spheres and tori (NURBS later),
//! bounded by exact edge curves. Meshes are produced only for display and export.

pub mod boolean;
pub mod check;
pub mod extrude;
pub mod intersect;
pub mod mass;
pub mod mesh;
pub mod profile;
pub mod query;
pub mod stl;
pub mod topo;
pub mod uvpoly;

pub use boolean::{BoolOp, boolean};
pub use check::{CheckReport, check};
pub use extrude::{ExtrudeNames, extrude};
pub use mass::{MassProps, face_area_centroid, mass_props};
pub use query::{FacePlace, face_place, ray_hits};
pub use mesh::{Mesh, MeshParams, tessellate};
pub use profile::{Profile, ProfileLoop, Seg};
pub use topo::{Body, FaceId, Tag};

/// A kernel operation that could not be done, with what to change.
#[derive(Clone, Debug, PartialEq)]
pub struct KernelError {
    pub message: String,
    pub hint: Option<String>,
}

impl KernelError {
    pub fn new(message: impl Into<String>) -> Self {
        KernelError { message: message.into(), hint: None }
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
