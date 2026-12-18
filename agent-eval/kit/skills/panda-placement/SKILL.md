---
name: panda-placement
description: How to place Panda features - on faces, at points (coordinates, corners, lists, other features), through / through wall / up_to, side faces, and features with several copies. Load before placing anything off-centre, on a side face, or more than once.
---

# Placement

`name = [add|cut] shape(...) on <face> at <points> [through | through wall | up_to <face>]`

## on: which face

- Without `on`, the shape stands on z = 0, centred on the origin (used for the first feature).
- `on body.top` places the shape on that face, centred on it. `add` grows out of the face; `cut` goes into it.
- `on leg.side(+y, -y)` places a copy on each face listed.
- Faces must be flat. Round faces (`post.side`, `hole.bore`) cannot be placed on.

### Directions on a face

The shape's own x and y lie in the face:
- On a top or bottom face, the shape's x is the part's x. `box(20, 10)` on `body.top` is 20 along x and 10 along y.
- On a side face, the shape's x is horizontal and its y points up. `slot(10, 5)` on `body.side(-x)` is 10 wide and 5 tall.

## at: where on the face

- `at {x: 10, y: -5}` is in part coordinates. Coordinates you leave out are the face centre's, and the point is then moved onto the face. On `body.top`, give x and y. On `body.side(-x)`, give y and/or z.
- `at [{x: -12}, {x: 12}]` (or `at {x: -12}, {x: 12}`) makes one copy per point.
- `at row(6, 20)` gives 6 points 20 mm apart along the face's x, centred on the face. `at grid(5, 2, 10, 8)` gives 5 x 2 points, 10 mm apart along x and 8 mm along y. To move a row or grid off-centre, place the feature on a face of the right part, or use a list.
- `at corners(w, d)` gives 4 points: the corners of a w x d rectangle centred on the face, in the face's directions. Keep reusable point sets in a `let`: `let holes = corners(34, 24)`.
- `at posts` gives one point per copy of the feature `posts`, so the new feature lines up with each post.
- `at win.corners(inset: 1.5)` gives the corners of that feature's footprint (its floor or bottom), moved in by the inset.
- `at boss.center` gives the centre of a feature.

## How deep or tall

- `cut ... through`: through the whole part, from this face inwards.
- `cut ... through wall`: through the wall under the face only, stopping at the next surface. Use it for holes in an enclosure wall that must not hit the far side.
- `cut hole(d: 3, depth: 5)`: a fixed depth from the face.
- `add cylinder(d: 4) on base.top up_to lid_seat.top`: tall enough to reach the plane of another face.

## Several copies

A feature placed at several points or on several faces has several copies. Its face names cover all of them: `pilots = cut hole(M2 tap, depth: 5) on posts.top` drills every post. Its digest line ends in `x4`.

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
