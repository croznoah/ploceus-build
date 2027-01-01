//! The Ploceus design language.
//!
//! One named feature per line, placement by relationship ("on this face"), units in the
//! type of every number, and diagnostics that say what to change.
// Diagnostics are the error type everywhere; they are built rarely and returned by value.
#![allow(clippy::result_large_err)]

pub mod ast;
pub mod diag;
pub mod filament;
pub mod lexer;
pub mod parser;
pub mod function;
mod repeat;
pub mod resolve;
pub mod scope;
pub mod units;

pub use diag::{Diag, BUT_THEN, NOTHING_WORKS, clears, Severity, Span, fix_label};

/// Parse and statically check a source file. Errors from both stages are returned together.
pub fn check(src: &str) -> (ast::File, Vec<Diag>) {
    check_with(src, 0, &resolve::Outside::default())
}

/// Parse and check a file whose spans start at `base`, with the names its `use` and
/// `include` lines bring in.
pub fn check_with(src: &str, base: u32, outside: &resolve::Outside) -> (ast::File, Vec<Diag>) {
    let (file, mut diags) = parser::parse_at(src, base);
    if diags.is_empty() {
        diags.extend(resolve::resolve_with(&file, outside));
    }
    (file, diags)
}
