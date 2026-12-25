---
name: ploceus-edges
description: Fillets and chamfers in Ploceus - selecting edges by the faces they bound (`body.top.edges`, `body.edges(along: z)`, `edges(plate.top, holes)`), sizes, what is built, and the faces they create. Load before rounding or bevelling any edge.
---

# Fillets and chamfers

```
round = fillet body.edges(along: z) 3        // the vertical edges, radius 3
lip   = chamfer body.top.edges 0.5           // every edge around the top face
csk   = chamfer edges(plate.top, holes) 0.5  // where the plate's top meets the holes
```

## Rounding a whole part

```
soft = fillet outside 2      // last line of the part
```

`outside` is every sharp convex edge of the part except hole rims. The kernel finds an order that builds (corners before outlines), and where a wall is thinner than two rounds it rounds that outline smaller (the digest says `12 where there is less room at 0.5`). Edges it cannot round at all, or whose round would leave a fin, stay sharp and are listed in W0524 with where and why, longest first (`--detail W0524` lists every one): read the longest before accepting it. Use it whenever the request is about the feel of the part ("round it off", "no sharp edges", "softer"); select edges yourself, below, only when particular edges must be rounded and others kept sharp. Put it after everything else: features added after it bring new sharp edges.

A modelled thread (`thread(…, real: true)`) keeps its edges as modelled: the digest says `9 thread edges left as modelled`. The line keeps to a time budget (5 s; `PLOCEUS_ROUND_BUDGET_S` sets another): on a slow part it rounds the plain edges first, then the rest group by group, and lists the edges it did not reach in W0524 as `not tried in the time budget`. Those are not refused: round them in a line of their own after it.

A fillet line is `name = fillet <edges> <radius>`; a chamfer line is `name = chamfer <edges> <size>` (equal setback on both faces). Each is its own feature line, after the features that made the edges. Convex edges lose material, inside (concave) edges gain it.

## Selecting edges

Edges are chosen by the faces they bound, using face names (see `ploceus-shapes`):

| selector | edges |
|---|---|
| `body.top.edges` | all around the face `body.top`, including the rims of holes and slots cut into it |
| `edges(body.top, body)` | the outline of `body.top` only: where it meets `body`'s own faces, not the holes |
| `cavity.floor.edges` | around a pocket's floor (inside edges: filleting them adds material) |
| `body.edges` | every edge of every face `body` made, including where those faces meet other features (a block added on `body` adds edges along `body`'s face; the digest's breakdown `(8 along body, 2 along dock)` shows them). To leave those out, name the faces: `edges(dock.top, dock)` |
| `body.edges(along: z)` | only straight edges parallel to z (also `x`, `y`); works on a face too: `body.side(+x).edges(along: y)` |
| `edges(a, b)` | where a face of `a` meets a face of `b`; each of `a`, `b` is a feature (all its faces), a face, or a list of them: `edges(plate.top, holes)`, `edges(body.top, body.side(-y))`, `edges(body.top, pocket, slot)` (where the first meets any of the others), `edges(body.top, [body, corners])` |
| `holes.opening.edges` | the rim of a cut where it meets the face it was cut into (the hole's mouth) |
| `boss.bottom.edges` | the base of an added feature, where it stands on the part (filleting it adds material) |
| `[sel1, sel2]` | both sets |

Edges where two faces meet smoothly (a flat side running into a rounded corner) are skipped automatically, so `rounded.top.edges` is the whole outline loop. The digest reports how many edges were found: `fillet 2 on 8 edges`. Check that count.

The digest says which features the chosen edges run along: `fillet 1 on 9 edges (8 along body, 1 along mount)` means the rim of the hole `mount` was rounded too. If that is not what you meant, select with `edges(face, feature)`, or round before cutting the holes.

Faces made by a fillet belong to the fillet feature, not to `body`. So after `vert = fillet body.edges(along: z) 5`, the outer edge of the top face is `edges(body.top, [body, vert])`: where the top meets the box's sides or the rounded corners.

## What is built

- Any sharp edge between two faces, whatever the faces are: flat, cylinders, cones, domes and spheres, tori, revolves, spline outlines, smooth lofts and sweeps. Straight edges between flat faces and round edges where a flat face meets a round one square-on are exact (cylinders, tori); other edges get a rolling-ball round that touches both faces all along (a cone's rim, a dome's foot, a pipe joining a pipe, the curved side of a `spline` outline).
- Several edges at once: a whole outline, with mitred corners where neighbouring edges meet at a sharp corner, as in any CAD tool. This covers a box's top outline (`fillet body.top.edges 2`), the rim of a rectangular hole or cutout (`fillet slot.opening.edges 1`), the foot of a rectangular boss (`fillet boss.bottom.edges 2`) and the floor of a sharp-cornered pocket or shell (`fillet cavity.floor.edges 1`). Edges that meet smoothly are fine too.
- Every edge of a corner at once: `fillet body.edges 3` on a box rounds all 12 edges and makes each corner a ball (a soap-bar shape). This works wherever three edges meet and all three are in the fillet.
- Rounded vertical corners and a rounded top: round the vertical edges first (or start from `rounded_box`), then the top loop; the top fillet may be as big as the corner radius (equal sizes give ball corners):

```
body  = box(40, 30, h: 20)
vert  = fillet body.edges(along: z) 4
top   = fillet body.top.edges 4
```

- The other order works too, but the corner is not smooth: rounding the top loop first and the vertical edges after runs each vertical round up through the crease where two top rounds meet. Round the vertical edges first for a smooth corner.
- Different sizes in turn: `fillet body.top.edges(along: x) 4` then `fillet body.top.edges(along: y) 2` builds; a later round runs on into the earlier ones. A chamfer bigger than the corner it runs round (vertical edges rounded 2, then the top loop 5) is refused with the largest size that fits.
- A fillet exactly half as big as a strip is wide (`fillet rib.top.edges 2` on a 4 mm rib) eats the face between its two long edges: that is built as the strip's full round, and the rounds across its ends mitre into it as on a wider strip. On a narrower strip the error says so and gives the `fillet <face> full` line that builds. The strip may end on a round body, a cone or a slanted face (a rib's top against a cylinder): the full round ends on it.
- Chamfers the same: half the strip's width bevels it to a ridge (all round a rib's top: a hip roof), half a square post's width to a point, and a chamfer as big as a cylinder end's radius to a pointed cone. A post rounded on every edge (top and uprights) at half its width is refused (`outside` rounds it smaller and says so); round it a hair smaller.
- Rounds crossing earlier rounds: a groove or slot cut across a rounded edge has a rim that runs over the round; `fillet edges(groove, [body, round]) 0.5` rounds it all the way round. A boss on a plate with `fillet [plate.edges, boss.edges] 1` (outside edges and the boss's foot together) builds too.
- Not built yet: corners where three bars cross with every edge rounded (six rounded edges at an inside corner). The error (E0904) names the corner and says which edges to leave out for the rest to build; a fillet is never built as a solid that reaches outside the part, comes apart, or gains a hole.

## Sizes that vary along the edges

`lo..hi` instead of one size runs the size from `lo` to `hi` along the edges, evenly by length:

```
ramp  = fillet body.top.edges(along: x) 1..4     // radius 1 at the -x end, 4 at the +x end
bevel = chamfer body.top.edges(along: y) 0.5..2  // 0.5 at -y, 2 at +y
```

`lo` is at the end toward -x (or -y, -z: along whichever axis the edges run furthest); write `4..1` for the other way. Each chain of edges that runs on smoothly varies from `lo` to `hi` over its whole length; edges meeting at a sharp corner are separate chains, each varying on its own. Where they meet in a corner that turns back (the rim of a sharp-cornered hole or pocket, the foot of a sharp-cornered boss) that would leave a step at every corner, so it is refused (E0904): round the corners and use `along`. A closed loop (a hole's rim, a cylinder's top, a rounded outline) has no start or end, so plain `lo..hi` refuses it (E0520): use `along` (below). `fillet outside` takes one size.

### Sizes that follow position: `along`

`lo..hi along x` sets the size by where the round is, not by how far along its edge: `lo` at the picked edges' lowest x, `hi` at their highest, in a straight line between. It works on any set of edges, closed loops included, and is the way to taper a whole outline:

```
rim  = fillet body.top.edges 1..4 along x        // the whole top rim: 1 mm at -x, 4 mm at +x, smooth all the way round
soft = fillet outside 1                          // then the rest of the part
```

- Edges that meet get the same size where they meet, so there are no steps: round corners, sharp corners and the slanted lines on loft sides alike. At a sharp corner (a box's top outline) the two rounds meet in an even mitre.
- Directions: `along x`, `along -y`, `along z`, or a vector `along [1, 1, 0]`. `4..1 along -x` is the same as `1..4 along x`.
- The size grows across the edges picked in this feature, so pick the whole outline in one fillet; two fillets with the same `along` over different edges spread their sizes differently. To share one law between features, name it: `let taper = law(1, 3, along: x)` runs from 1 at the lowest x of the part's first shape to 3 at its highest, the same span for every feature even after more is added (the digest shows it), (or `from: -40, to: 40`, positions along x), whatever edges use it, so `a = fillet … taper` and `b = fillet … taper` agree where they meet.
- Pick edges that spread along the direction: `along z` on a level top outline is refused (E0520). `along` needs a range (`1 along x` is refused, E0530).
- Not built yet (E0904): the rim of a sharp-cornered hole or pocket, or the foot of a sharp-cornered boss, where the edges meet in a corner that turns back. Give those corners a radius (`pocket(inset: 10, depth: 8, r: 6)`), or one size.

## Smooth blends: `continuity: G2` and `blend a to b`

A plain fillet is a rolling-ball round: tangent to both faces, but its curvature jumps where it meets them (a line shows in a reflection). `continuity: G2` makes it curvature-continuous: its section leaves each face bending exactly as that face bends across it (a flat face: not at all), so the faces run on into the round. It takes a little less material than the round of the same size (on a square edge: r²/10 of section against 0.21 r²).

```
corners = fillet body.edges(along: z) 5
soft  = fillet body.top.edges 3 continuity: G2   // after `corners`: one smooth loop; on a sharp box: mitred corners
neck_in = blend head to neck 4                   // where `head` meets `neck`: G2 unless `continuity: G1`
```

On a sharp box's top outline the G2 rounds of two edges meet at each corner in a mitre (a crease in the plane halving the corner), as G1 rounds do; round the upright corners first for one smooth loop. Not built yet (E0904): three G2 rounds meeting at one corner (all twelve edges of a box), or a sharp corner between curved faces; the refusal says when the G1 round builds.

`blend a to b <size>` fills the crease where two features meet (a head on a neck, a handle growing out of a body): the fillet of `edges(a, b)`, G2 by default, its section changing along the intersection as the two surfaces do. Ranges work as for fillets (`blend a to b 2..4`). The digest says `blend G2 4 where `head` meets `neck`, on 3 edges`. Refused with E0551: features that do not meet in a sharp edge, a feature blended into itself, `continuity` other than G1/G2, or on a chamfer or a shape. A G2 blend that cannot be built says whether the G1 one builds there.

## Full rounds: `full`

`fillet <face> full` replaces a whole flat face with the round that touches it and both sides across it: a rib's top becomes a half round, a slot's flat end a round end. The radius comes from the width (half of it where the sides are square to the face; a drafted rib's sides give the circle touching all three), so there is no size to give.

```
rib  = add box(50, 4, h: 10) on body.top
soft = fillet rib.top full                       // half round, radius 2, along the rib
slot = cut box(30, 8, h: 5) on body.top
ends = fillet [slot.side(+x), slot.side(-x)] full // round ends, radius 4
```

- Pick the face, not its edges (`rib.top`, not `rib.top.edges`). Copies (`at row(3, 12)`) are all rounded.
- The face must be flat with four straight sides, between two flat sides that run along it. It is rounded across its narrower width; if that fails (the sides there do not close round it) the other way is tried.
- Refused (E0544): a chamfer, `along`, a face with more or fewer than four sides (`body.top` with a rib on it), sides that do not reach the round's radius past the face (a 40 mm wide top on 10 mm deep sides), and a face whose two sides go opposite ways (a rib's side, between its top and the floor). For those, fillet the edges.
- The digest gives the radius: `fillet full, radius 2, on 1 face`. The new faces are `<name>.face`.

## Lofts and sweeps

Fillets roll round the outlines of lofts and sweeps, across the slanted lines where a flat side meets a rounded corner: `fillet outside` on `loft(rect(110, 80, r: 12), rect(100, 70, r: 34), h: 25)` or on `loft(rect(40, 40, r: 4), circle(d: 30), h: 25)` rounds every outline edge, and `fillet edges(handle, body) 3` rounds the root of a handle swept from `rect(12, 8, r: 3)`.

Part of an outline, then the rest:

- A fillet along part of such an outline (`taper = fillet edges(body.top, [body.side(-y), body.side(+y)]) 1..4`: the straight middles of the long sides only) stops in a small flat cap where the outline runs on. The digest says how much it covers: `fillet 1..4 on 2 edges (32 mm each, part of the `body.top` outline: 294 mm round)`. If the user meant the whole long side, rounded corners included, that is not it.
- A later fillet of the rest (`fillet body.top.edges 1`, or `fillet outside 1`) runs on to those caps. Where the sizes match (the taper's 1 mm end against a 1 mm round) the two meet with no step and the cap is gone. Where they differ (the taper's 4 mm end against 1 mm) the cap stays as a visible step: warning W0533 (`rest` meets `taper` in a visible step at 2 ends), and the digest notes it. A step is a defect, not a style: to taper an outline with no step, replace both with one fillet whose size follows position, `fillet body.top.edges 1..4 along x` (above); or give the rest the size it meets.
- The order does not matter: rounding the corners first and the long sides after gives the same part.
- A chamfer along part of such an outline is refused (E0904, `the rest of the outline could not be bevelled after it`): chamfers do not run round these outlines. Use a fillet.

## Not built yet

Each of these gives E0904 or E0520 naming the edge; `fillet outside` leaves them sharp and lists them in W0524. Use the workaround, or leave them sharp and tell the user.

- A loft or sweep outline with sharp corners where its sides are curved, in some cases (E0904: `an outline that turns a sharp corner between curved side faces`, naming the corner). Built: the square end of `loft(rect(40, 40), circle(d: 30), h: 25)` picked on its own (`fillet body.bottom.edges 2`): the rounds meet in a mitre at each corner and the creases up the sides stay sharp. Not built: `fillet outside` on such a loft (it rounds the square outline, and leaves the creases and the top sharp, W0524); an outline whose corner is the tip of a cone-shaped side (`loft(rect(60, 40), rect(40, 30, r: 10), h: 25)` at its bottom corners); a smooth outline crossing such creases (the top of that loft); a handle swept from a plain `rect(12, 8)`. Pick the sharp-cornered outline on its own, or give the outline's corners a radius: `rect(40, 40, r: 4)` (on a convex outline at least twice the fillet), `rect(12, 8, r: 1)`. Sharp corners between flat sides, as in `loft(rect(40, 40), rect(30, 30), h: 20)`, round fine.
- The edge where one band of a `ruled` loft through three or more outlines meets the next (the crease at the middle outline). Its top and bottom outlines round fine.
- The top and bottom outlines of a smooth loft through three or more outlines that include a `circle` (`loft(rect(40, 40, r: 4), rect(36, 36, r: 6), circle(d: 30), h: 25)`): its sides crease slightly where they meet. Add `ruled: true`. Smooth lofts between rects only round fine.
- A gear's bottom edges: `chamfer edges(g.bottom, g) 0.4` builds (slowly on a helical gear), but give the gear `chamfer: 0.4` instead: exact, fast, and it prints without support. A spur gear's top or bottom outline takes a fillet (`fillet g.top.edges 0.4`); a helical gear's does not (E0904): use its `chamfer:`.
- Chamfers along some of these loft and sweep outlines (E0904): use a fillet, or build a tapered box as `rounded_box(110, 80, h: 25, r: 12) draft 11`, whose edges take chamfers and fillets.
- One fillet along an edge that turns from outside (convex) to inside (concave) part way along: round the two parts in two features.
- Edges that end where they run into a loft or sweep side (a tab's top edges against a lofted body): E0904. Where they run into a flat, round or cone face (a rib against a cylinder, a chamfer ending in a hole's bore, a ledge into a rounded corner) the round is built, cut by that face.

## Rounding a part made of several blocks

Round last, as in any CAD tool. Build the blocks sharp (`box`, not `rounded_box`), join and cut them, then round the joined part's outside edges in one fillet: `round = fillet [body.edges, ledge.edges] 1.5`. Two blocks that were rounded separately and then joined flush leave a notch where their rounded corners meet. Where a wall between two cuts is thin, keep the radius under half its thickness, or round only the outer edges (`body.side(-y).edges`, `body.top.edges(along: x)` and so on). Render the result: sharp edges that were missed show up as hard lines in the iso view.

## Size limits

A blend must fit beside its edge. Too big gives an error naming the edge and the largest size that fits: `a fillet of 30 mm does not fit ... the largest fillet that fits there is just under 5 mm`. Use a smaller size; do not remove the feature.

## Faces a blend makes

The new faces are `name.face` (for example `round.face`). Their edges can be selected again: `chamfer round.face.edges 0.2`. Other features keep their face names.

## Checking you got them all

After a part has fillets or chamfers, the build lists the outside edges still sharp where they run into a round: `sharp outside edges running into the rounds on box: 2 (2 along z [x -84.8, y -27.4, z 39..89] …)`. Edges you meant to round that appear there were missed by your selection; add them (by the faces they lie between: `edges(body.side(-y), body.side(+x))`), or round the upright edges first and the outline after.
