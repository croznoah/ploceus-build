//! Recorded operations as they happen ([`ploceus_solids::capture`]), and run again.

pub use ploceus_solids::capture::*;
use crate::KernelError;
use crate::topo::Body;

/// A recorded call, run again.
pub trait RunAgain {
    /// The operation run again on `bodies` (in [`Call::operand_names`] order): its error, or
    /// `None` when it now succeeds.
    fn replay(&self, bodies: &[Body]) -> Option<KernelError>;
}

impl RunAgain for Call {
    fn replay(&self, bodies: &[Body]) -> Option<KernelError> {
        let b = |k: usize| &bodies[k];
        match self {
            Call::Boolean { op } => crate::boolean(b(0), b(1), *op).err(),
            Call::FeatureBoolean { op } => crate::feature_boolean(b(0), b(1), *op).err(),
            Call::Blend { edges, kind, size, feature } => crate::blend_sized(b(0), edges, *kind, *size, feature).err(),
            Call::Shell { thickness, open, thick, feature } => crate::shell_varied(b(0), *thickness, open, thick, feature).err(),
            Call::RestOfOutline { picked, kind, size, feature } => crate::rest_of_outline(b(0), picked, b(1), *kind, *size, feature),
        }
    }
}
