//! `gear(…, chamfer: 0.4)`: a gear with its bottom outline chamfered for the first layer (the
//! elephant foot that makes printed meshing gears bind at the bed). The kernel builds the
//! bevelled band and the gear above it whole and joins them on their common outline
//! (`gearing::chamfered`), which is far cheaper than chamfering the teeth edge by edge.

use crate::Fail;
use crate::expr::{Args, R};
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::units::trim;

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

/// The `chamfer:` to offer a gear whose digest line is `summary` (its module read from it) and
/// whose feature stands `height` tall: `want` (two layers, 0.4 mm), cut down to what `arg`
/// takes for that gear, so the offered line builds.
pub(crate) fn fitting(r: &crate::FeatureReport, want: f64) -> f64 {
    let m = r.summary.split_whitespace().find_map(|w| w.strip_prefix('m').and_then(|x| x.trim_end_matches(',').parse::<f64>().ok())).unwrap_or(f64::INFINITY);
    let h = r.extent.map_or(f64::INFINITY, |(lo, hi)| hi.z - lo.z);
    // (Few teeth, thinned for play, have a root too narrow for the full bevel.)
    let few = r.summary.split_once(" teeth").and_then(|x| x.0.rsplit(' ').next()?.parse::<u32>().ok()).is_some_and(|z| z < 12);
    let most = ((if few { 0.2 } else { 0.3 }) * m).min(0.45 * h);
    let c = want.min(most);
    // Down to a tenth (or a hundredth for very fine gears), never up past the limit.
    let c = if c >= 0.1 { (c * 10.0 + 1e-9).floor() / 10.0 } else { (c * 100.0 + 1e-9).floor() / 100.0 };
    c.max(0.01)
}
