# robust 1.2.0, forked for Ploceus

Upstream: https://github.com/georust/robust (MIT OR Apache-2.0), the Rust port of Shewchuk's
adaptive predicates that `spade` (the mesher's Delaunay triangulation) calls.

One change: `incircle`. When the first floating-point filter cannot tell the sign, upstream
goes through three more adaptive stages on floating-point expansions; here the determinant is
first worked out exactly in integers (`src/exact.rs`), which is some twenty times faster on
the cases a CAD mesh is full of (four corners of a grid cell, points sampled on one circle).
Only when the coordinates span too many binary digits for that (more than 124 between the
largest and the smallest unit) does it fall back to upstream's stages, unchanged.

What the caller sees:

- The sign of the result is the exact sign, as upstream's is. `spade` reads nothing else.
- Past the first filter the value is -1, 0 or 1 where upstream gave an estimate of the
  determinant with that sign. (Two upstream tests compared such estimates; here they compare signs.)

The package is a member of the workspace, so `scripts/check full` runs its tests.
`src/tests.rs` keeps upstream's in-circle fixtures and adds comparisons of the integer path with
upstream's stages on grids, circles and random points. `orient2d`, `orient3d` and `insphere`
are upstream's code, untouched; their fixture files are not copied here.
