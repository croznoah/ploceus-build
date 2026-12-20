//! Display meshing at view-dependent quality.
//!
//! A picture only needs triangles whose error is under a fraction of a pixel. A part that is
//! far away or small on screen (a thumbnail, a preview, one part of a big assembly) gets a
//! coarse mesh; a zoomed-in view gets a finer one than the default. Export and the checks do
//! not use this: they mesh at their own fixed, exact tolerances ([`EXPORT`] and the checks'
//! own parameters), whatever is on screen.

use crate::mesh::{Mesh, MeshParams, tessellate};
use crate::topo::Body;

/// Export meshing (STL / 3MF), independent of any view.
pub const EXPORT: MeshParams = MeshParams { chord_tol: 0.005, max_angle: 0.1 };

/// The finest a display mesh goes (a view zoomed far in): the drawing's precision.
pub const FINEST_CHORD: f64 = 0.002;
/// The coarsest: beyond this a part is a few pixels across and its shape is its box.
pub const COARSEST_CHORD: f64 = 2.0;
/// Chord error as a share of a pixel: under half a pixel nothing shows, and the renderer
/// supersamples, so a quarter of an output pixel is half a drawn one.
pub const PIXEL_SHARE: f64 = 0.5;

/// Mesh parameters for a view where one (drawn) pixel is `pixel_mm` millimetres across.
///
/// The chord error is half a pixel. The angle per segment loosens with it, 0.15 rad at a
/// 0.02 mm chord (the old fixed display mesh), from 0.1 rad on close-ups to at most 0.5 rad:
/// a full circle always has at least 13 segments, so no hole or boss ever collapses.
pub fn params_for_pixel(pixel_mm: f64) -> MeshParams {
    let pixel_mm = if pixel_mm.is_finite() && pixel_mm > 0.0 { pixel_mm } else { 0.04 };
    let chord_tol = (PIXEL_SHARE * pixel_mm).clamp(FINEST_CHORD, COARSEST_CHORD);
    let max_angle = (0.15 * (chord_tol / 0.02).sqrt()).clamp(0.1, 0.5);
    MeshParams { chord_tol, max_angle }
}

/// The size of a pixel when `span_mm` of the model fills `pixels` pixels.
pub fn pixel_mm(span_mm: f64, pixels: f64) -> f64 {
    span_mm.max(1e-6) / pixels.max(1.0)
}

/// A mesh for display at the given pixel size.
pub fn display_mesh(body: &Body, pixel_mm: f64) -> Mesh {
    tessellate(body, &params_for_pixel(pixel_mm))
}

/// Preview quality for a body shown whole in a square of `pixels` (a thumbnail, a part
/// list, a fitted view): its bounding box diagonal fills the square.
pub fn preview_params(body: &Body, pixels: f64) -> MeshParams {
    let span = body.bounds().map_or(1.0, |(lo, hi)| (hi - lo).length());
    params_for_pixel(pixel_mm(span, pixels))
}
