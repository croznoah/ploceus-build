//! Ploceus's B-rep kernel.
//!
//! Solids are exact: faces lie on planes, cylinders, cones, spheres and tori (NURBS later),
//! bounded by exact edge curves. Meshes are produced only for display and export.

pub mod compound;
pub mod deform;
pub mod display;
pub mod fit;
pub mod font;
pub mod gearing;
pub mod polyhedron;
pub mod read;
pub mod shell_law;
pub mod step;
mod step_fit;
pub mod step_heal;
pub mod step_read;
pub mod stl;
pub mod text;
pub mod threemf;
pub mod times;

// The crates below this one (`ploceus-solids` says how it is split): all of it by its old name here,
// and what others may use of it.
use ploceus_blends::*;
pub use ploceus_blends::{arena, blend, boolean, budget, capture, check, draft, dump, extrude, fault, fullround, intersect, lab, march, mass, mesh, near, offset, pair_cache, par, profile, query, revolve, rollball, snapshot, spine, splines, sweep, thread_memo, topo, touch, uvpoly, validate};
pub use ploceus_blends::{KernelError, Spot, BlendKind, Body, BoolOp, CheckReport, Contact, EdgeId, Entity, ExtrudeNames, FaceId, FacePlace, Fault, FaultKind, FaultOp, FullRound, MassProps, Mesh, MeshParams, Path, Profile, ProfileLoop, Rays, RevolveNames, RoundPlace, Seg, Size, Stage, SweepNames, Tag, Topology, as_splines, blend_sized, body_volume, boolean_operand, boolean_strict, boolean_touching, circle_loop, contacts, edge_is_sharp_outside, edge_is_smooth, extrude_drafted, extrude_tilted_caps, face_area_centroid, face_place, feature_boolean, full_round, goes_round, hollows, loft, loft_along, mass_and_topology, mass_props, offset_faces, polygon, polygon_smooth, ray_hits, rest_of_outline, round_place, shell, shell_from, shell_varied, shell_volumes, tessellate, tessellate_clean, tessellate_faces, tessellate_for_analysis, tessellate_for_contact, tidy, topology, validate_mesh, without_end_caps};
