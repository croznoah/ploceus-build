//! What reshapes a solid: blends, offsets and shells, drafts, sweeps. (`ploceus-solids` says how the
//! kernel is split.)

pub use ploceus_solids::*;

pub mod blend;
pub mod blend_end;
pub mod blend_join;
pub mod capture;
pub mod carry;
pub mod draft;
pub mod fullband;
pub mod fullround;
pub mod glue;
pub mod junction;
pub mod lab;
pub mod loftfit;
pub mod offset;
pub mod outline_bevel;
pub mod outline_round;
pub mod revolve;
pub mod rollball;
pub mod snapshot;
pub mod spine;
pub mod sweep;

#[cfg(test)]
mod built;

pub use blend::{blend, blend_sized, edge_is_sharp_outside, edge_is_smooth, rest_of_outline, without_end_caps};
pub use draft::{extrude_drafted, extrude_tilted_caps};
pub use fullround::{FullRound, full_round};
pub use offset::{offset_faces, shell, shell_from, shell_varied};
pub use revolve::{RevolveNames, revolve};
pub use sweep::{Path, SweepNames, loft, sweep};
pub use spine::loft_along;
