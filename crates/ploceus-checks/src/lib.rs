//! Checks on built parts: how they move, fit, print and are made. (`ploceus-parts` says how the
//! evaluator is split.)
#![allow(clippy::result_large_err)]

pub use ploceus_parts::*;

pub mod ahead;
pub mod asked;
pub mod boltstack;
pub mod cache;
pub mod captive;
pub mod checks;
pub mod drive;
pub mod expr;
pub mod facing;
pub mod guide;
pub mod hardware;
pub mod holewall;
pub mod hollows;
pub mod hover;
pub mod kin;
pub mod loads;
pub mod loops;
pub mod making;
pub mod mat;
pub mod mate;
pub mod material;
pub mod mech;
pub mod model;
pub mod motion;
pub mod order;
pub mod plan;
pub mod precision;
pub mod printer;
pub mod printing;
pub mod progress;
pub mod removal;
pub mod reports;
pub mod rigid;
pub mod seals;
pub mod seat;
pub mod simulated;
pub mod snaps;
pub mod stackup;
pub mod swept;

pub use model::Model;
