---
name: panda-freeform
description: Free-form shapes in Panda - `sweep(outline, along: path)` for handles, tubes, rails, springs and bent wire; `loft(...)` for shapes that blend from one outline to another (square to round, tapering towers, vases); smooth closed `spline([x, y], ...)` outlines; `draft` on added or cut shapes (tapered sides for moulds and bosses); `thread(M8, ...)` screw threads. Load when a shape curves along a path, changes outline along its height, has organic outlines, or needs a thread or draft.
---

# Outlines

Sweeps and lofts take flat outlines. Any flat shape written without a height is one:

- `circle(d: 6)` (a round outline; `circle(6, d: 40)` with a count is still 6 points on a circle)
- `rect(10, 4)`, `rect(10, 4, r: 1)` (rounded corners)
- `slot(20, 6)`, `hex(af: 10)`, `polygon([0, 0], [8, 0], [0, 5])`, `box(10, 4)`
- `spline([0, 0], [30, -4], [42, 12], [25, 30], [5, 22])`: a smooth closed outline through the points (3 or more, in order round it; it must not cross itself).

A `spline` outline with `h:` is a shape like any other: `blob = spline([0, 0], [30, -4], [42, 12], [25, 30], h: 8)`, `cut spline(…, depth: 3) on body.top`. It cannot be revolved. Its edges round like any other (`fillet body.top.edges 2`, `fillet outside 1.5`; see `panda-edges`).

# Sweep

`sweep(outline, along: path)` runs the outline along a path. The path starts at the feature's spot (on the face it is placed on, or the part origin) and its coordinates are in that face's frame: x and y across the face, z straight out of it (into the part for a cut). The outline stands square to the path; its x is the face's x where the path leaves the face straight out.

Paths:
- `path([0, 0, 0], [0, 0, 20], [30, 0, 20], r: 6)`: straight runs with every corner rounded at radius 6 (exact arcs). `[x, y, z, r]` gives one corner its own radius. Corners must be rounded, and each radius must be larger than the outline's reach from its middle.
- `spline([0, 0, 0], [10, 5, 10], [25, 0, 18])`: a smooth path through 3D points (all points [x, y, z]).
- `arc(r: 20, angle: 90)`: a quarter circle, leaving the face straight out and bending toward +x.
- `helix(d: 16, pitch: 5, turns: 4)`: a spring round the feature's axis (start at +x, right hand).

```
part mug {
  body   = cylinder(d: 80, h: 95)
  cavity = cut cylinder(d: 72, depth: 90) on body.top
  handle = add sweep(rect(12, 8, r: 3), along: path([0, 0, 0], [0, 0, 25], [0, 60, 25], [0, 60, 0], r: 12))
             on body.side at {angle: 90, z: 20}
}
part spring {
  coil = sweep(circle(d: 2), along: helix(d: 16, pitch: 5, turns: 6))
}
```

Faces: `name.bottom` (the start), `name.top` (the end: place things on it, `knob = add cylinder(d: 6, h: 4) on handle.top`), and the sides named after the outline's own sides (`name.side` for a circle; `side(+x)` and so on for a rect, as drawn in the outline). Errors: a path bending tighter than the outline reaches (E0520 "bends tighter"): use larger radii or a smaller outline.

# Loft

`loft(outline1, outline2, …, h: 30)` blends from each outline to the next, spread evenly over the height; `at: [0, 10, 30]` gives a height per outline instead. Two outlines join with straight (ruled) sides; three or more with a smooth curve through them (`ruled: true` keeps straight sides between each pair). The outlines are centred on the feature's spot, each parallel to the face.

Outlines must match side for side: the same number of straight and curved sides in the same order (two rects, two hexes), or a circle against anything (the circle is split to match). `rect(40, 40, r: 4)` to `circle(d: 30)` works; a hex to a rect does not (E0520 says why).

```
base  = loft(rect(40, 40, r: 4), circle(d: 30), h: 25)                     // square foot to round neck
vase  = loft(circle(d: 50), circle(d: 70), circle(d: 30), at: [0, 60, 140])  // smooth bulge
neck  = add loft(circle(d: 30), circle(d: 24), h: 10) on base.top
```

Faces: `name.bottom` (first outline), `name.top` (last), and the sides named after the first outline's sides. With `ruled` sides, each pair of outlines is its own band of faces (the loft creases at each outline). Sides that are really cylinders, cones or planes (between equal or coaxial circles, between parallel straight sides) are built as those.

Hollow: `shell` does not work on curved loft sides yet. Cut a smaller loft inside instead, with outlines inset by the wall and the same kind of outline at each height as the outside, so the sides match. On a cut, `at:` gives depths from the face, so the cavity's outlines run from the opening down:

```
body   = loft(rect(40, 40, r: 8), circle(d: 24), h: 50)
cavity = cut loft(circle(d: 20), rect(36, 36, r: 6), at: [0, 48]) on body.top   // 2 mm walls and floor
```

For a tapered box or cylinder, use `draft` (below), which can be shelled.

# Draft

`draft <angle>` after a box, cylinder, slot, hex, polygon or rounded box tilts its sides inward going away from the face, by that angle: added shapes get narrower towards their top, cuts narrower towards their floor (so a moulded part releases). The outline you write is the size at the face. Flat sides stay flat and round sides become cones, so later features stand on their faces as usual.

```
boss = add box(20, 15, h: 12) on base.top draft 3
well = cut cylinder(d: 8, depth: 6) on base.top at {x: -20} draft 5
```

0 to 30 degrees (moulds use 1 to 5). Corners where a straight side meets a curved one must be tangent (rounded corners are); a draft too steep for the height (a side shrinking to nothing) is an error.

# Threads

`thread(M8, l: 12)` (added: an external thread) or `cut thread(M6, depth: 10)` (a tapped hole). Sizes M2 to M20 with coarse pitch; `M8x1` for a fine pitch; `thread(d: 8, pitch: 1.25, l: 12)` for any other.

By default a thread is **cosmetic**: added, it is a plain cylinder at the major diameter; cut, it is a tap-drill hole at the minor diameter. The digest says `thread M8 (cosmetic: no helix)`: nothing screws onto it as built. Choose by how the thread will come to exist:

- **Cosmetic**: the thread is made after printing or machining (a tap or die cuts it, or a self-tapping screw forms it in plastic). A hole for a metal screw is the usual case.
- **`real: true`**: the printed part itself must screw onto or into another part: a bottle neck and its cap, a printed nut and bolt, a jar lid. This models the helical ISO thread (60-degree flanks, right hand). It takes a few seconds to build, and later features on that part take a little longer, so add it near the end. Cutting through it afterwards works (`mouth = cut cylinder(d: 14, depth: 40) on neck.top`).

Say in your answer which kind you chose and why.

```
stud  = add thread(M8, l: 20) on base.top                 // cosmetic: 8 mm rod
tap   = cut thread(M5, depth: 8) on base.bottom            // 4.2 mm tap drill
screw = add thread(M10, l: 25, real: true) on head.top     // printed thread
```

# Not built yet

Revolving a spline outline; fillets or chamfers on some edges along loft and sweep sides (the outline of a loft from a rounded `rect` to a `circle`, where a swept handle joins a body: see `panda-edges`); lofts between outlines that do not match side for side (other than circles); drafts on outlines with sharp corners between a straight and a curved side, on spline outlines, or on shapes placed `along` a direction.
