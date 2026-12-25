---
name: ploceus-placement
description: How to place Ploceus features - on faces, at points (coordinates, bolt circles, corners, lists, other features), through / through wall / up_to, side faces, and features with several copies. Load before placing anything off-centre, on a side face, or more than once.
---

# Placement

`name = [add|cut] shape(...) on <face> at <points> [spin <angle>] [tilt <angle> toward <direction>] [through | through wall | up_to <face>]`, or freely: `name = [add|cut] shape(...) at {x, y, z} along <direction> [through]`

## on: which face

- Without `on`, the shape stands on z = 0, centred on the origin (used for the first feature), or at the point `at {x, y, z}` gives, growing up +z. Use this to put a part where it belongs in the assembly (a lid at the height of its box top).
- `on body.top` places the shape on that face, centred on it. `add` grows out of the face; `cut` goes into it.
- `on leg.side(+y, -y)` places a copy on each face listed.
- Round faces (the side of a cylinder or cone, a hole's `bore`) take features too: see "Round faces" below.

### Directions on a face

The shape's own x and y lie in the face:
- `side(+z)`, `side(-y)`… also names the one flat face of any shape that looks that way (`box.side(+z)` is its `top`).
- On a top or bottom face, the shape's x is the part's x. `box(20, 10)` on `body.top` is 20 along x and 10 along y.
- A shape's first size runs along the face, its second across it, and `h`/`depth` straight out of (or into) the face. On a top or bottom face that is x, y, z. On a side face the first size is horizontal along the face, the second points up, and `h` sticks out sideways:

  | feature | lands at (from the digest) |
  |---|---|
  | `add box(10, 4, h: 2) on body.top at {x: 10, y: 10}` | x 5..15, y 8..12, z 40..42 |
  | `add box(10, 4, h: 2) on body.side(+x) at {y: 10, z: 30}` | x 20..22, y 5..15, z 28..32 |
  | `add box(10, 4, h: 2) on body.side(-y) at {x: 10, z: 30}` | x 5..15, y -22..-20, z 28..32 |

  `slot(10, 5)` on `body.side(-x)` is 10 wide and 5 tall. On a bottom face the shape is seen from below: its x is world +x and its y is world −y (so a D-hole's flat, or a polygon's point [0, 5], lands on the −y side); `spin 180` turns it round. Every feature's line in the digest ends with where it landed, `[x …, y …, z …]`: read it after each build to confirm the sizes went the way you meant.
- `at` on a face takes part coordinates; give only the ones across the face (on `side(+x)`: y and z). A point must be on the face: a cut whose point is off the face's edge has nothing behind it (E0519, W0510).
- `on [a.top, b.top]` places the feature on each face in the list.
- A feature's face names follow how it was placed: a block added on `body.side(-y)` has its `top` facing −y and its upper face is `side(+z)`. When in doubt, name a face by the way it faces in the world: `ledge.facing(+z)` (also `-z`, `±x`, `±y`). It works anywhere a face does (`on ledge.facing(+z)`, `ledge.facing(-y).edges`), and if no face points that way the error lists which way each one does. The digest adds `(facing -y)` to a feature placed on a face whose name does not say its direction.

## at: where on the face

- `at {x: 10, y: -5}` is in part coordinates. Coordinates you leave out are the face centre's, and the point is then moved onto the face. On `body.top`, give x and y. On `body.side(-x)`, give y and/or z.
- `at [{x: -12}, {x: 12}]` (or `at {x: -12}, {x: 12}`) makes one copy per point.
- `at row(6, 20)` gives 6 points 20 mm apart along the face's x, centred on the face. `at grid(5, 2, 10, 8)` gives 5 x 2 points, 10 mm apart along x and 8 mm along y. To move a row or grid off-centre, add a coordinate (`at grid(4, 6, 10, 8) + {x: 5}`, part coordinates; `- {y: 3}`), put its middle at a point (`grid(…, center: {x: 12})`), or measure it from a face (`grid(…, from: body.side(-x) - 5)`, rows across).
- `at row(3, 10, from: body.side(-x) - 5)` measures the row from another face: the first point 5 mm into the part from that side, the rest going on away from it (`+ 3.5` is out of the face: `from: post.top + 3.5` starts 3.5 above the post's top, up the wall). `up_to lid.bottom - 0.5` stops 0.5 short of a face the same way.
- `at circle(6, d: 40)` gives 6 points evenly around a 40 mm circle centred on the face (a bolt circle), the first on +x; `start: 30` turns the first to 30°. `z: 12` puts them at a height (`row`, `grid`, `corners` and `hexgrid` too).
- `at corners(w, d)` gives 4 points: the corners of a w x d rectangle centred on the face, in the face's directions. Keep reusable point sets in a `let`: `let holes = corners(34, 24)`.
- `at posts` gives one point per copy of the feature `posts`, so the new feature lines up with each post. The points the posts were made with do the same (`posts … at pts`, then `cut hole(…) on posts.top at pts`).
- A set's middle elsewhere than the face's: `corners(58, 49, center: {x: -10})` (also `row`, `grid`).
- `at win.corners(inset: 1.5)` gives the corners of that feature's footprint (its floor or bottom), moved in by the inset.
- `at boss.center` gives the centre of a feature.
- `repeat 6 around z` turns the whole feature about an axis, 6 in all: `tooth = add polygon([12, -3], [20, 0], [12, 3], h: 10) at {x: 0, y: 0, z: 0} repeat 6 around z`. The axis is `x`, `y` or `z` through 0, 0, 0 (of the whole design, not the part's middle), a round face's own (`repeat 4 around hub.side`), or the one through a point (`repeat 4 around {x: 40, y: 0}`: upright there). Use it for spokes, teeth, slots and any shape placed freely; `tooth[2]` is the second copy.

## How deep or tall

- `cut ... through`: through the whole part, from this face inwards.
- `cut ... through wall`: through the wall under the face only, stopping at the next surface. Use it for holes in an enclosure wall that must not hit the far side.
- `cut hole(d: 3, depth: 5)`: a fixed depth from the face.
- `add cylinder(d: 4) on base.top up_to lid_seat.top`: tall enough to reach the plane of another face.

## Round faces

`on shaft.side` stands the feature on the round surface, facing straight out from the axis (into the axis for a `cut`). The shape's y runs along the axis, its x around it.

- `at {angle: 90, z: 12}`: `angle` turns around the axis, in degrees; the coordinate along the axis (z for an upright cylinder) sets the height. Angle 0 points along +x, and 90 along +y, for an upright cylinder; for one lying along x, 0 points along +y and 90 along +z; along y, 0 points along +x and 90 along -z.
- `at {x: -20, z: 12}`: instead of an angle, give part coordinates across the axis; the feature faces from the axis towards that point (here -x).
- Without `at`: angle 0, half way along the face.
- `at around(4, z: 5)`: 4 copies evenly around the face, at z = 5 (`start: 45` turns the first one). Lists work too: `at [{angle: 0, z: 5}, {angle: 180, z: 15}]`.
- Depth is measured from the surface along the feature's axis. `through wall` stops at the bore of a tube; `through` goes right through.
- An added shape sinks into the surface so it meets it all round; its height counts from the surface.

```
hub   = cylinder(d: 20, h: 25)
bore  = cut hole(d: 8) on hub.top through
grub  = cut hole(M4 tap) on hub.side at {angle: 90, z: 18} through wall   // set screw into the bore
pins  = cut hole(d: 3, depth: 4) on hub.side at around(3, z: 6)
cross = cut hole(d: 3) on bore.bore at {angle: 0, z: 12} through          // from inside the bore outwards
```

A hole across a block from a flat side face meets a vertical hole fine: cross-drilled holes are built.

## Spheres and tori

`on ball.side` stands a feature on a sphere facing straight out from its centre (into it for a `cut`); on a torus, straight out from the middle of its tube. A bar bent round (`revolve(polygon([13, -6, 6], [25, -6, 6], [25, 6, 6], [13, 6, 6]))`) is four quarter tubes, `round(1)` to `round(4)` (here `round(2)` the outer bottom, `round(3)` the outer top); place on the one you want. The shape's x runs round the axis, its y up the surface.

- Sphere: `at {angle: 45, lat: 30}`: `angle` round the part's z axis from +x (as on an upright cylinder), `lat` up from the equator (90 the top, -90 the bottom). `at {x: 20, y: 0, z: 20}` faces from the centre toward that point; `at {z: 25}` alone is the spot at that height on the angle-0 side.
- Torus: `at {angle: 90, tube: 30}`: `angle` round its axis as for a cylinder, `tube` round the tube (0 the outside, 90 toward the axis's + end, 180 the inside).
- Without `at`: a whole sphere's top, the middle of a part-way face (a dome's crown, a quarter tube's middle). A spot off a part-way face is refused (E0536 gives the face's range).
- `at around(6, lat: -20)` (or `tube:`) spaces copies round the axis. An added shape sinks into the surface so it meets it all round.

```
ball  = sphere(d: 40)
vent  = cut hole(d: 3, depth: 8) on ball.side at {angle: 45, lat: 30}
ring  = cut hole(d: 2, depth: 3) on ball.side at around(6, lat: -20)
top   = add dome(d: 30) on base.top
pin   = cut hole(d: 3, depth: 5) on top.side                                 // the dome's crown
```

## Free-form faces

Smooth faces (a revolved `spline`, a smooth loft's or sweep's side, a fillet's `face`) take features too: eyes, ears and handles on organic bodies. The feature stands square to the surface at its spot (into it for a `cut`), its y up the face along the feature's axis, its x round it; an added shape sinks so it meets the surface all round.

- `at {angle: 30, z: 45}`: `angle` round the feature's own axis (as on a cylinder: 0 toward +x for an upright revolve or loft), at that height.
- `at {z: 45}`: the spot at that height on the angle-0 side; `at {x: 8, z: 40}`: where the line along the third coordinate meets the face (the outer meeting); `at {x: -10, y: -30, z: 10}`: the nearest point of the face to that point.
- Without `at`: the middle of the face (half way up, angle 0, where it is not covered).
- A spot off the face is refused (E0536 gives the face's extent).

```
body = revolve(polygon([0, 0], [20, 0], spline([28, 25], [16, 50]), [12, 70], [0, 70]))
eyes = add sphere(d: 8) on body.side(2) at {angle: -20, z: 45}, {angle: 20, z: 45}
ear  = add cone(d1: 10, d2: 2, h: 8) on body.side(2) at {angle: 0, z: 60}
```

## Turned features

`spin 30` turns a feature about its own axis by 30 degrees, counter-clockwise seen from outside the face (for a free feature, looking back down its `along` direction). Use it for a slot or box at an angle across a face, a hexagon turned flat-to-flat, or a gear turned half a tooth to mesh.

## Tilted features

`tilt 30 toward +x` leans the feature's axis 30 degrees away from straight out of the face. Its far end moves towards the direction: a `cut` drills in heading towards +x, an `add` leans its top towards +x. The direction is one of +x, -x, +y, -y, +z, -z and must lie along the face (not straight out of it). Something standing in a tilted slot leans the opposite way to the cut's `toward`: `cut slot(…) on base.top tilt 15 toward -y` makes a slot whose bottom runs toward -y, so a phone or plate set in it leans back toward +y. Check the lean in the right or front view.

- The feature pivots about its point on the face (where `at` puts it): that point stays put and the far end swings towards the direction. Depth and height are measured along the tilted axis from that point; the shape still meets the face all round.
- Up to 75 degrees. Works for plain holes, cylinders, boxes, slots, rounded boxes and polygons, on flat or round faces. A cone or revolve placed by coordinates leans too; on a face, and for countersinks, counterbores and pockets, use `at {x: …, y: …, z: …} along [0.5, 0, 1]` instead. `tilt 0` is no lean, a minus leans the other way.
- Features leaning different ways are separate lines, one per direction.

```
drain = cut hole(d: 4) on body.top at {x: 10} tilt 30 toward +x through      // angled drain
pens  = cut hole(d: 12, depth: 30) on block.top at {x: 15} tilt 15 toward +x  // leans outwards
strut = add cylinder(d: 6, h: 25) on base.top at {x: -20} tilt 20 toward +x  // raked post
```

## Free placement: `along`

Without `on`, a feature stands at `at {x, y, z}` (z = 0 if left out), growing up +z; a `cut` there removes the shape standing at that point (with `through`, everything above and below it). To put a shape anywhere, lying any way, give its start point with all three coordinates and the direction its axis runs: `at {x: …, y: …, z: …} along +x`. The shape grows from that point along the direction (a `cut` digs that way too), centred on the axis line.

```
knuckles = add cylinder(d: 6, h: 8) at [{x: -20, y: 9.5, z: 3}, {x: -4, y: 9.5, z: 3}] along +x  // hinge knuckles lying along x
pin      = cut hole(d: 2.2) at {y: 9.5, z: 3} along +x through     // through everything on that line
bar      = add cylinder(d: 12, h: 96) at {x: -48, z: 19} along +x  // a handle bar from post to post
rod      = cylinder(d: 10, h: 100) along +y                        // a first feature lying down: from the origin along +y
```

- Directions: +x, -x, +y, -y, +z, -z, any vector (`along [1, 0, 1]`, `along {x: 1, y: 1}`), or a flat face, out of it (`along body.side(+x)`). For a box, `h` runs along the direction; with `along ±x` its `w` is along y and `d` along z. Along a slanting way an outline's x lies level: `along [0, 0.1, 1]` turns it to -x, `along [0, -0.1, 1]` to +x. To lean a thing a little and keep its axes as they are, use `tilt 6 toward +y`.
- `along outward` (or `inward`) points each copy away from (toward) the middle of all of them: `spokes = add cylinder(d: 4, h: 12) at circle(6, d: 16, centre: {z: 5}) along outward` (`centre:` puts the circle round that point; without it, round the origin at z 0). On a face, `spin outward` turns each copy so its length runs radially (slots round a disc).
- `through` cuts the whole line, both ways from the point; or give `depth:`. Not with `on`, `through wall` or `pocket`.
- Use it when no face of the part is where the feature starts. When there is one, `on` is shorter and its names stay valid.

## One part standing on another

A part's first feature can go on a face of a part written above it: `part phone reference { ph = box(75, 9, h: 150) on stand.slot.floor }` stands the phone on the slot's floor, leaning with it; `part lid material PETG { plate = box(60, 40, h: 2) on box.body.top }` sits the lid on the box. Any face works, including a polygon's sloped side: a phone leaning on a stand's back rest is `ph = box(75, 9, h: 150) on stand.body.side(3)`. Its later features go on its own faces. The digest says which way the face points, and the gaps note confirms the contact (`stand touches phone over …`).

## At another feature

`at board.holes` puts a copy at each copy of `holes`: on a face square to their axis (a lid over the board) at their axis, on any other face (a side wall) at their centre, so `cut box(16, 17, depth: 3) on body.side(+x) at board.usb` is an opening centred on the connector.

## Several copies

A feature placed at several points or on several faces has several copies. Its face names cover all of them: `pilots = cut hole(M2 tap, depth: 5) on posts.top` drills every post. Its digest line ends in `x4`.

One copy is picked by its number, counted from 1 in the order its places were written: `posts[2].top`, `sockets[1].floor`, `at posts[3]`, `fillet posts[1].top.edges 1`. The digest names copies the same way (`ears.side(-z)[2]`). Use this to put something on one copy (a knob on one post, a module in one socket of a tray), not to copy its position as numbers.

On several faces at once, each point goes on the face it lies within: `on ears.side(+z) at [{x: -40}, {x: 40}]` on two ears makes one hole on each, and `on tabs.top at tabs` one per tab. If any point lies within none of the faces, every point is used on every face (`at {x: 5}` on two faces makes two copies). For one copy in the middle of each face, leave out `at`.

## Examples

L bracket: a base and a leg flush with the base's +y edge.

```
base = box(40, 20, h: 3)
leg  = add box(40, 3, h: 22) on base.top at {y: 8.5}          // 20/2 - 3/2 = 8.5
bh   = cut hole(M4 clearance) on base.top at [{x: -12, y: -3}, {x: 12, y: -3}] through
lh   = cut hole(M4 clearance) on leg.side(-y) at {z: 15} through wall
```

A boss with a tapped hole on top, and a cable hole low in a side wall:

```
boss  = add cylinder(d: 10, h: 6) on base.top at {x: 20, y: 0}
pilot = cut hole(M3 tap, depth: 8) on boss.top
cable = cut hole(d: 6) on body.side(+y) at {x: -10, z: 8} through wall
```

Posts on the floor of a pocket, then pilot holes in every post:

```
cavity = cut pocket(inset: 2, depth: 16) on body.top
posts  = add cylinder(d: 6, h: 4) on cavity.floor at corners(34, 24)
pilots = cut hole(M2 tap, depth: 5) on posts.top
```
