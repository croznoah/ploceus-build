//! Simulated checks: strength, heat, water and movement. (`ploceus-parts` says how the evaluator is
//! split.)
#![allow(clippy::result_large_err)]

pub use ploceus_checks::*;

pub mod physics;
pub mod sim;
pub mod studies;
pub mod welds;
