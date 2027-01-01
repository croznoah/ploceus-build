---
name: ploceus-freeform
description: Free-form shapes in Ploceus - `sweep(outline, along: path)` for handles, tubes, rails, springs and bent wire; `loft(...)` for shapes that blend from one outline to another (square to round, tapering towers, vases); smooth closed `spline([x, y], ...)` outlines; `draft` on added or cut shapes (tapered sides for moulds and bosses); `thread(M8, ...)` screw threads. Load when a shape curves along a path, changes outline along its height, has organic outlines, or needs a thread or draft.
---

# Outlines

Sweeps and lofts take flat outlines. Any flat shape written without a height is one:

- `circle(d: 6)` (a round outline; `circle(6, d: 40)` with a count is still 6 points on a circle)
- `ellipse(30, 22)`, an oval; `ellipse(30, 22, flat: 4)` with its lowest 4 mm cut off level (a grip that lies on the bed while it prints). Three or more in a `loft` make a handle that swells and tapers: `loft(ellipse(20, 14), ellipse(30, 22), ellipse(26, 18), ellipse(12, 10), at: [0, 40, 90, 110])`
- `rect(10, 4)`, `rect(10, 4, r: 1)` (rounded corners)
- `slot(20, 6)`, `hex(af: 10)`, `polygon([0, 0], [8, 0], [0, 5])`, `box(10, 4)`
- `spline([0, 0], [30, -4], [42, 12], [25, 30], [5, 22])`: a smooth closed outline through the points (3 or more, in order round it; it must not cross itself).

A `spline` outline with `h:` is a shape like any other: `blob = spline([0, 0], [30, -4], [42, 12], [25, 30], h: 8)`, `cut spline(…, depth: 3) on body.top`. It can be revolved (`revolve(spline(…))`, kept off the axis: x > 0 all round) and drafted. Its edges round like any other (`fillet body.top.edges 2`, `fillet outside 1.5`; see `ploceus-edges`).

For straights that flow into curves (a teardrop, a pear, a spoon rest) use a `polygon` with large corner radii, `[x, y, r: 60]`: each arc leaves its sides smoothly, so a fillet runs all the way round. A spline meets a straight side at whatever angle its points give, and a crease of a degree or two there stops fillets and leaves slivers.

Part smooth, part straight: inside a `polygon`, `spline([x, y], …)` with one or more points is a smooth run through them, from the point before to the point after, which stay sharp corners: `polygon([0, 0], [20, 0], spline([28, 25], [16, 50]), [12, 70], [0, 70])` is a vase side with a straight base and top. The run is one face, `side(i)` from the corner it starts at (here `side(2)`). Corners next to a run cannot be rounded. It extrudes, cuts, drafts and revolves like any polygon (for a revolve, keep the run off the axis).

# Sweep

`sweep(outline, along: path)` runs the outline along a path. The path starts at the feature's spot (on the face it is placed on, or the part origin) and its coordinates are in that face's frame: x and y across the face, z straight out of it (into the part for a cut). The outline stands square to the path; its x is the face's x where the path leaves the face straight out. On a level path its x lies level, to the left of the way the path goes, and its y points up: `ellipse(38, 14)` along a wing is 38 wide and 14 thick, `ellipse(14, 38)` a fin on edge (the same for `loft(…, along: …)`).

Paths:
- `path([0, 0, 0], [0, 0, 20], [30, 0, 20], r: 6)`: straight runs with every corner rounded at radius 6 (exact arcs). `[x, y, z, r]` gives one corner its own radius. Corners must be rounded, and each radius must be larger than the outline's reach from its middle.
- `spline([0, 0, 0], [10, 5, 10], [25, 0, 18])`: a smooth path through 3D points (all points [x, y, z]).
- `arc(r: 20, angle: 90)`: a quarter circle, leaving the face straight out and bending toward +x.
- `helix(d: 16, pitch: 5, turns: 4)`: a spring round the feature's axis (start at +x, right hand). The outline's +x points away from the axis and its +y **down** the axis: a rib that leans up is drawn leaning down.

```
part mug material porcelain {
  body   = cylinder(d: 80, h: 95)
  cavity = cut cylinder(d: 72, depth: 90) on body.top
  handle = add sweep(rect(12, 8, r: 3), along: path([0, 0, 0], [0, 0, 25], [0, 60, 25], [0, 60, 0], r: 12))
             on body.side at {angle: 90, z: 20}
}
part spring material PETG {
  coil = sweep(circle(d: 2), along: helix(d: 16, pitch: 5, turns: 6)) at {x: 70, y: 0, z: 0}
}
check water_held(mug) >= 350 ml     // what it holds as it stands, every cut and handle included
```

Faces: `name.bottom` (the start), `name.top` (the end: place things on it, `knob = add cylinder(d: 6, h: 4) on handle.top`), and the sides named after the outline's own sides (`name.side` for a circle; `side(+x)` and so on for a rect, as drawn in the outline). Errors: a path bending tighter than the outline reaches (E0520 "bends tighter"): use larger radii or a smaller outline.

# Loft

`loft(outline1, outline2, …, h: 30)` blends from each outline to the next, spread evenly over the height; `at: [0, 10, 30]` gives a height per outline instead. Two outlines join with straight (ruled) sides; three or more with a smooth curve through them (`ruled: true` keeps straight sides between each pair). The curve swells past two equal outlines in a row, to turn into the next ones: a straight stretch is two lofts, or `ruled: true`; the digest line says by how much. Each outline is parallel to the face. To lean a support or shift a grip, specify local origins instead of heights, e.g. `loft(rect(36,24,r: 6),rect(24,16,r: 5),at: [[0,0,0],[0,12,50]])`. The top shifts 12 along local y and rises 50. Give one triple per outline with increasing z. Use `ruled: true` if smooth interpolation would overshoot.

The same bar both ways: 16 high and 28 deep, running along x. `loft(ellipse(28, 16), …) … along +x` takes `[y, z]`, so depth first. `sweep(ellipse(16, 28), along: path([0, 0, -40], [0, 0, 0], [60, 0, 0], r: 16))` starts upright, where the outline is `[x, y]`, and what was x turns up with the bend: height first.

Along a path (a spine): `loft(circle(d: 20), rect(12, 12), along: path([0, 0, 0], [0, 0, 40], [40, 0, 40], r: 20))` stands each outline square to the path and bends with it, the outline changing with distance along it (a horn, a curved grip, a duct from round to square round a corner). `at: [0, 30, 71.4]` gives each outline's distance along the path (mm), or its share of the path from 0 to 1 (`at: [0, 0.3, 1]`, which keeps its places when a param changes the path); the digest line says how long the path is; without `at` they spread over its whole length. `h:` does not apply (E0575). The path's corners must be rounded wider than the outlines reach, as for a sweep.

A guide rail: `loft(circle(d: 30), rect(20, 20, r: 4), h: 60, rail: path([15, 0, 0], [18, 0, 25], [10, 0, 60], smooth: true))` scales the outline at every height (about its middle, evenly) so that it reaches the rail: the rail is a line on the side, shaping a bottle's shoulder or a handle's bulge between the outlines. Draw the rail from the first outline to the last, beside the middle all the way (E0520 says where it does not reach). Works with `along` too; with heights, `at` takes numbers only.

Outlines with the same number of straight and curved sides in the same order (two rects, two hexes) join side for side; a circle against anything is split to match. Otherwise (a `rect` to a `hex`, 5 points to 7, a `slot` to a `hex`) sides are matched by direction from the middle: each corner pairs with the nearest-facing corner of the other outline, without twisting, and sides are split where the other outline has a corner. `rect(40, 40)` to `hex(af: 30)` gives straight bands, flat where the sides are parallel. This needs each outline to be visible all round from its middle (an L or U shape is not; E0520 says so: draw them with the same number of points instead). Spline outlines take part like any other: a `spline` loop to a `rect` or a `circle`, splines through different numbers of points, a polygon with a smooth run to a square (the run is split where the other outline's corners fall).

```
base  = loft(rect(40, 40, r: 4), circle(d: 30), h: 25)                     // square foot to round neck
vase  = loft(circle(d: 50), circle(d: 70), circle(d: 30), at: [0, 60, 140])  // smooth bulge
neck  = add loft(circle(d: 30), circle(d: 24), h: 10) on base.top
```

Rounding: give outline corners a radius (`rect(40, 40, r: 4)`, not `rect(40, 40)`) when the other outline is a `circle`, and use `ruled: true` with a `circle` among three or more outlines; then `fillet outside` rounds every outline. A swept handle's root rounds the same way when its outline has rounded corners (`rect(12, 8, r: 3)`). To taper the rounding round an outline, give one fillet a size that follows position: `fillet body.top.edges 1..4 along x` (`ploceus-edges`, Sizes that follow position); rounding part of an outline at one size and the rest at another leaves a step (W0533).

Faces: `name.bottom` (first outline), `name.top` (last), and the sides named after the first outline's sides (split sides keep their name, as several faces). With `ruled` sides, each pair of outlines is its own band of faces (the loft creases at each outline). Sides that are really cylinders, cones or planes (between equal or coaxial circles, between parallel straight sides) are built as those.

Hollow: `shell` works on loft and sweep sides too, with walls that follow the curves: `walls = shell body.top 2` (a lofted bottle or vase), `walls = shell tube.bottom, tube.top 1.5` (a swept tube open at both ends). The walls must be thinner than the tightest curve of the sides (the error says where it bends tighter, and how tight).

For a tapered box or cylinder, use `draft` (below), which can be shelled.

# Draft

`draft <angle>` after a box, cylinder, slot, hex, polygon, rounded box or `spline` outline tilts its sides inward going away from the face, by that angle: added shapes get narrower towards their top, cuts narrower towards their floor (so a moulded part releases). The outline you write is the size at the face. Flat sides stay flat and round sides become cones, so later features stand on their faces as usual; spline sides stay one smooth face. A shape placed `along` a direction narrows towards its far end, as on a face.

```
boss = add box(20, 15, h: 12) on base.top draft 3
well = cut cylinder(d: 8, depth: 6) on base.top at {x: -20} draft 5
```

0 to 30 degrees (moulds use 1 to 5). Sharp corners stay sharp, straight or curved sides alike (`polygon([0, 0], [20, 0], [20, 10, 10], [0, 10], h: 12) draft 3`). A draft too steep for the height (a side shrinking to nothing, a tight bend of a spline closing up) is an error.

# Threads

`thread(M8, l: 12)` (added: an external thread) or `cut thread(M6, depth: 10)` (a tapped hole). Sizes M2 to M20 with coarse pitch; `M8x1`, `M20x1.5` for a fine pitch; `thread(d: 8, pitch: 1.25, l: 12)` for any other.

By default a thread is **cosmetic**: added, it is a plain cylinder at the major diameter; cut, it is a tap-drill hole at the minor diameter. The digest says `thread M8 (cosmetic: no helix)`: nothing screws onto it as built. Choose by how the thread will come to exist:

- **Cosmetic**: the thread is made after printing or machining (a tap or die cuts it, or a self-tapping screw forms it in plastic). A hole for a metal screw is the usual case.
- **`real: true`**: the printed part itself must screw onto or into another part: a bottle neck and its cap, a printed nut and bolt, a jar lid. This models the helical ISO thread (60-degree flanks, right hand). It takes a few seconds to build, and later features on that part take a little longer, so add it near the end. Cutting through it afterwards works (`mouth = cut cylinder(d: 14, depth: 40) on neck.top`).

A groove cut by `cut thread` fades out over its last turn: right through a part, give it a `depth:` at least a pitch more than the part is thick, or the screw runs into what is left there.

Two modelled threads mesh only when they are turned to match. Write `mates:` in the one lower down in the file: `spindle = add thread(d: 12, pitch: 1.75, l: 40, real: true, mates: base.nut) on journal.top`. The build turns it to run down the middle of the other's groove, and keeps it there when sizes change; do not search for a `spin` angle by hand. Same axis, same pitch, one added and one cut.

Say in your answer which kind you chose and why.

```
stud  = add thread(M8, l: 20) on base.top                 // cosmetic: 8 mm rod
tap   = cut thread(M5, depth: 8) on base.bottom            // 4.2 mm tap drill
screw = add thread(M10, l: 25, real: true) on head.top     // printed thread
```

# Not built yet

Fillets on some loft and sweep outlines (sharp outline corners where the sides are curved, the crease at a `ruled` loft's middle outline, a smooth loft with a `circle` among three or more outlines) and some chamfers along them: `ploceus-edges` gives the way round each; revolving a smooth (spline) side that touches the axis; lofts between outlines whose sides cannot be matched by direction (L or U shapes against a different number of sides).
