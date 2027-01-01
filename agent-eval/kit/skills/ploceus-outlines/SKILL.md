---
name: ploceus-outlines
description: Custom 2D outlines in Ploceus - `polygon([x, y], ...)` with rounded corners, `stroke([x, y], ..., w: 5)` for a bent strip of one width (hooks, clips, S and U shapes), extruded into prisms or cut as pockets, side outlines (stands, wedges, ramps, brackets drawn from the side), and `revolve(...)` for turned parts (shafts, knobs, pulleys, grooves), and constrained sketches (`sketch name { … }`: points placed by lengths, angles, horizontal/vertical instead of computed coordinates). Load when no built-in shape fits, or for anything round in profile.
---

# Outlines

`polygon(p1, p2, …, h: )` is a prism with any straight-sided outline. Each point is `[x, y]`; write `[x, y, r: 3]` (or `[x, y, 3]`) to round that corner, or `r:` to round every corner. Two radii need the side between them at least as long as both together (at square corners), so tie them to a size that changes: `r: min(3, wall/2)`. Rounding a sharp tip that is the outermost point pulls the overall size in: `check width(part)` shows it.

```
// An L-shaped bracket, 20 mm long, inside corner rounded 3 mm, outside corners 1 mm.
bracket = polygon([0, 0], [40, 0], [40, 5], [5, 5, 3], [5, 30], [0, 30], h: 20, r: 1)
```

- A handle or a paddle with a round end is one run over the tip, its lowest points on each side inside the run: `polygon([-6, 0], [-6, 40], spline([-9, 60], [0, 90], [9, 60]), [6, 40], [6, 0], h: 5)`. Two runs with a rounded corner between them do not build (E0341): make them one run through that point.
- A star: `let far(i) = if i % 2 == 0 then 20 else 9`, then `polygon([for i in 0..9: [far(i)*cos(36*i + 90), far(i)*sin(36*i + 90)]], r: 1, h: 5)`.
- Points are in the placement face's own x and y (for the first feature: part x and y), and `h:` grows along the face normal like any shape. For `cut`, give `depth:` or use `through`.
- Coordinates can be expressions: `[cos(30) * 20, sin(30) * 20]` (trig functions take degrees; also `tan`, `asin`, `acos`, `atan`, `atan2(y, x)`, `sqrt`, `abs`, `min`, `max`). For a curve from a formula write `[for i in 0..8: [i * 5, 3 * sin(i * 45)]]` (9 points: both ends included).
- The outline must not cross itself, and each corner radius must fit on its two segments. Points can go either way round. A list works too: `polygon(pts, h: 5)` with `let pts = [[0, 0], [10, 0], [0, 10]]`.
- The same outline twice, or its pocket: `let key = polygon(…)` without a height, then `key(h: 5)`, and `cut key(grow: 0.3, depth: 5)` for the pocket it drops into with 0.3 mm all round (straight, round and spline sides). On the top of the feature the same outline made (`well = cut pot(grow: -wall, depth: 10) on body.top`) it lines up with it by itself.
- Name a point to name its faces: `polygon([0, 0], toe: [40, 0], [40, 8], …)` makes the side from it `side(toe)` (and a rounded corner there `round(toe)`): the name is that of the side that starts at the point, not of the one that ends there. A named face stays the same face when points are added before it later; `side(i)` numbers still work. A sketch's points are named already (`body.side(b)` is the side from its point `b`).
- Faces: `top`, `bottom`, and `side(i)`, the face swept by the segment from point i to point i + 1 (counted from 1; the last segment closes back to point 1). A flat side that is the only one looking its way also goes by that way, `side(-y)`: use that, it needs no counting. A rounded corner at point i is `round(i)`. A `side(i)` face takes features like any side face: a shape's first size runs along it, its second up, `h` out of it (`add box(6, 2, h: 1) on body.side(2)` on the segment from [40, 0] to [40, 10] lands at x 40..41, y 2..8).


## A line of one width: `stroke`

`stroke(p1, p2, …, w: )` is the outline of a line `w` wide through the points, which are its middle. For hooks, clips, S and U shapes, bent-strip brackets and winding channels: give the middle line, not both sides.

```
s_hook = stroke([14, 16], [14, 0], [-10, 0], [-10, 32], [16, 32], [16, 62], [-12, 62], [-12, 46], w: 6, r: 12, h: 10, round: true)
```

- `r:` is the bend radius at the middle of the line, for every bend; `[x, y, r]` sets one. A U-turn is two square bends with `r:` half the distance between the legs. `round: true` (or `round: start`, `round: end` for one of them) puts half a disc round each end point: the shape reaches `w`/2 past it, so an eye for a pin is a hole at the end point.
- `arc([x, y], r: 5, from: -90, to: 90)` among the points is a stretch of a circle by its centre: degrees from the outline's +x, anticlockwise where `to` is the larger, clockwise where it is the smaller. The outline runs straight to where it starts and on from where it ends, so a ring open at one side is two of them: `polygon(arc([0, 0], r: 12, from: 30, to: 330), arc([0, 0], r: 9.5, from: 330, to: 30), h: 8)`. It counts as one point, and its face is `round(i)`, or `round(seat)` where it is named (`seat: arc(…)`).
- `arc([x, y], r:, from:, to:)` among the points, as in a `polygon`, for a clip, a loop or an open ring: one line, one width, and `r:` is to the middle of it (half the bore plus `w/2`). `clip = stroke([16, -22], bore: arc([0, 0], r: 12.8, from: -40, to: 220), [-16, -22], w: 2.6, h: 20, round: true)` holds a 23 mm bar: the line runs straight to where the arc starts and on from where it ends. A named arc's hollow side is `round(bore)`. Not together with a `spline`.
- `spline([x, y], …)` between two points runs through them smoothly (ends stay square then). Its first and last faces are `side(start)` and `side(end)`; a named point (`tip: [30, 0]`) names the bend there.
- Its faces go by the way they look where only one does (`side(-x)`). By number, walking from the first of its n points to the last: `side(1)` … `side(n-1)` are the right-hand side of each leg, `side(end)`, then back up the left: `side(n+1)` is the left of the last leg, `side(2n-1)` the left of the first, and `side(start)`. So the L `stroke([0, 0], [0, 40], [60, 40], w: 3)` has the inside of its upright at `side(1)` (facing +x) and the top of its arm at `side(4)`. A side named by direction, `side(-y)`, works when only one faces that way. The `loads` block says which way each loaded or held face looks: check it there.
- It goes wherever `polygon` does: `along -y` to draw it from the side, `cut stroke(…, w: 4, depth: 2) on lid.top` for a groove.

## Shapes drawn from the side

Many objects are easiest to draw as seen from the side and then made as wide as they are: stands, wedges, ramps, brackets, hooks, door stops, steps. Draw the side outline with `polygon` and place it `along` a level direction. The outline's second coordinate is always up (+z), whichever way it runs:

- `along +x` or `along -x`: points are (y, z), as in the right view; the shape runs that way from the `at` point.
- `along +y` or `along -y`: points are (x, z), as in the front view.
- `along +z` or `along -z`: points are (x, y), as seen from above.
- The same for `add` and `cut`, and `spin` or `tilt` turns the outline from there.
- Points are measured from the `at` point: with `at {x: 0, y: -22, z: 34}`, the point [-60, 0] is at x -60, z 34.

```
param width = 80
part rib material PETG {
  // Seen from the right: (y, z). A T-shaped section, run 80 along -x.
  body = polygon([-20, 0], [20, 0], [20, 5], [3, 5], [3, 40], [-3, 40], [-3, 5], [-20, 5], h: width) at {x: width/2, y: 0, z: 0} along -x
}
```

Its far end is `top` and its start `bottom`; its long faces are `side(i)` in point order, and a flat one that is the only face pointing its way also goes by that direction (`side(-y)`). Check the outline in the right or front view.

# Constrained sketches

When the corners of an outline follow from lengths and angles rather than known coordinates, write a `sketch` at the top level and let the solver place the points. Give every point a rough starting position (it also picks which solution you mean), pin one with `fixed`, and add constraints:

```
param width = 60

sketch side {
  a = point(0, 0, fixed)
  b = point(60, 0)
  c = point(60, 20)
  d = point(40, 40)
  e = point(0, 40)
  horizontal(a, b)
  length(a, b, width)        // a param works
  vertical(b, c)
  length(b, c, 20)
  vertical(e, a)
  length(e, a, 40)
  horizontal(d, e)
  angle(c, d, 135)           // the line c to d points 135 degrees from +x
  outline(a, b, c, round(d, 5), e)
}
part bracket material al6061 {
  body = polygon(side, h: 4)
}
```

Constraints: `horizontal(a, b)`, `vertical(a, b)`, `length(a, b, 40)`, `dx(a, b, 25)` / `dy(a, b, 25)` (b is that far from a along x / y), `angle(a, b, 30)`, `parallel(a, b, c, d)`, `perpendicular(a, b, c, d)`, `equal(a, b, c, d)` (same length), `midpoint(m, a, b)`, `on_line(p, a, b)`, `symmetric(a, b)` (mirror images across the y axis; `about: x` for the x axis), `fix(a)` or `fix(a, 10, 20)`. `outline(…)` lists the points in order round the shape; `round(p, r)` rounds that corner.

The digest prints the solved points and says whether the sketch is fully constrained. If not (W0590), it names the points that can still move: their starting positions decide, so add a constraint or check them. E0595 names constraints that contradict each other. The sketch name is used like a list of points: `polygon(side, h: 4)`, `pocket` outlines, `revolve(side, …)`.

# Revolve

`revolve(polygon(…))` turns an outline about the placement normal: x is the distance from the axis (x >= 0), y the height. Turned part of the way (`angle: 180`), its two flat ends are `start` and `end`. Points on the axis (x = 0) close the solid there; a slanted side may end on the axis (a pointed tip). Between two points on the axis, run the outline along it: a single corner touching the axis would pinch the solid to a point (refused).

```
// A stepped shaft: d20 for 20 mm, a 4 mm taper, then d12 to 40 mm.
shaft  = revolve(polygon([0, 0], [10, 0], [10, 20], [6, 24], [6, 40], [0, 40]))
center = cut hole(d: 3, depth: 6) on shaft.top              // the flat top end, also side(5)
groove = cut revolve(polygon([3, 0], [4.5, 0], [4.5, 1], [3, 1])) on shaft.side(5)   // a ring groove 1 mm deep
```

- Faces are `side(i)` and `round(i)` as for polygon, one per segment (segments on the axis make no face). The flat end at the very top is also `top`, the one at the very bottom `bottom`. Look other faces up in the digest or the error fix line, which lists them.
- A thin-walled turned part (funnel, bottle, cup): revolve the solid outline, then `shell body.top 1.5` (or `shell body.top, body.bottom 1.5` open at both ends): the walls are measured square to every face, which is hard to get right by hand in the outline.
- `add revolve(…) on <face>` turns about the face's normal through the placement point; `cut revolve(…)` measures y into the part (y = 0 is the face, y = 2 is 2 mm deep).
- `angle: 90` turns only part way, counter-clockwise about the axis; the two end faces are `start` and `end`. `start: -90` begins the turn 90 degrees earlier. Where the turn begins (at `start: 0`) depends on the axis:

| axis (`along` or face normal) | turn begins toward | and goes toward |
|---|---|---|
| +z | +x | +y |
| -z | +x | -y |
| +y | +x | -z |
| -y | +x | +z |
| +x | +y | +z |
| -x | +y | -z |

- A ring or bent bar is a revolved circle away from the axis: `revolve(circle(d: 12) at [19, 0])` is a 12 mm round bar bent round a 19 mm radius (its middle at `[radius, height]`). A C-shaped mug handle on the +x side, ends joining the wall:

```
body   = cylinder(d: 80, h: 95)
walls  = shell body.top 3
handle = add revolve(circle(d: 12) at [19, 0], angle: 180, start: -90) at {x: 38.5, y: 0, z: 50} along -y
```

  Put the ring's centre in the middle of the wall (here radius 38.5 in a wall from 37 to 40) so its flat ends sit inside the wall; add the handle after `shell`, or the shell hollows the handle too.
- Smooth sides: `revolve(spline([10, 0], [20, -3], [24, 6], [15, 12]))`, or a polygon with a smooth run (`polygon([0, 0], [20, 0], spline([28, 25], [16, 50]), [12, 70], [0, 70])`, see `ploceus-freeform`). Smooth parts must stay off the axis; close the outline on the axis with straight lines.
- An arc in an outline is a rounded corner: write the point where the straight sides before and after it would meet, with the radius. A cup with a round bottom that prints without support (a flat foot, a 45 degree cone, the arc, a straight collar):

```
body   = revolve(polygon([0, 0], [6, 0], [19, 13, r: 19], [19, 26], [0, 26]))
hollow = shell body.top 2
```

- Not yet: a smooth (spline) side that touches the axis (end it on a short straight side), holes in outlines. For a ball end or a rounded cap, close the outline with an arc to the axis (`arc([0, 40], r: 10, from: 0, to: 90)`), or end it flat and add `dome(d: …)` or `sphere(d: …)` on that end face (see `ploceus-shapes`).
