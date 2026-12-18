//! The Panda design language.
//!
//! One named feature per line, placement by relationship ("on this face"), units in the
//! type of every number, and diagnostics that say what to change.
// Diagnostics are the error type everywhere; they are built rarely and returned by value.
#![allow(clippy::result_large_err)]

pub mod ast;
pub mod diag;
pub mod lexer;
pub mod parser;
pub mod resolve;
pub mod units;

pub use diag::{Diag, Severity, Span};

/// Parse and statically check a source file. Errors from both stages are returned together.
pub fn check(src: &str) -> (ast::File, Vec<Diag>) {
    let (file, mut diags) = parser::parse(src);
    if diags.is_empty() {
        diags.extend(resolve::resolve(&file));
    }
    (file, diags)
}
