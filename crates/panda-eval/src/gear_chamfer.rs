//! `gear(…, chamfer: 0.4)`: a gear with its bottom outline chamfered for the first layer (the
//! elephant foot that makes printed meshing gears bind at the bed). The kernel builds the
//! bevelled band and the gear above it whole and joins them on their common outline
//! (`gearing::chamfered`), which is far cheaper than chamfering the teeth edge by edge.

use crate::Fail;
use crate::expr::{Args, R};
use panda_lang::Diag;
use panda_lang::diag::Span;
use panda_lang::units::trim;

/// The `chamfer:` of a helical or plain gear of module `m` and face width `h`: 0 when absent.
/// Refused when it would eat a tooth's tip land or the whole face width.
pub(crate) fn arg(a: &mut Args, m: f64, h: f64, s: Span) -> R<f64> {
    let Some(c) = a.len("chamfer", None)? else { return Ok(0.0) };
    let most = (0.3 * m).min(0.45 * h);
    if !(c > 0.0) || c > most + 1e-9 {
        return Err(Fail::D(
            Diag::error("E0680", format!("a gear's `chamfer` runs round its bottom outline: it must be more than 0 and at most {} mm here (a third of the module, under half the face width), got {} mm", trim(most), trim(c)), s)
                .fix(format!("`chamfer: {}` (two or three layers is enough for the elephant foot)", trim(0.4f64.min(most)))),
        ));
    }
    Ok(c)
}

