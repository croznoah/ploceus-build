---
name: panda-edges
description: Fillets and chamfers in Panda - selecting edges by the faces they bound (`body.top.edges`, `body.edges(along: z)`, `edges(plate.top, holes)`), sizes, what is built, and the faces they create. Load before rounding or bevelling any edge.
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

`outside` is every sharp convex edge of the part except hole rims. The kernel finds an order that builds (corners before outlines), and where a wall is thinner than two rounds it rounds that outline smaller (the digest says `12 where there is less room at 0.5`). Edges it cannot round at all stay sharp and are listed in W0524 with where and why. Use it whenever the request is about the feel of the part ("round it off", "no sharp edges", "softer"); select edges yourself, below, only when particular edges must be rounded and others kept sharp. Put it after everything else: features added after it bring new sharp edges.

A fillet line is `name = fillet <edges> <radius>`; a chamfer line is `name = chamfer <edges> <size>` (equal setback on both faces). Each is its own feature line, after the features that made the edges. Convex edges lose material, inside (concave) edges gain it.

## Selecting edges

Edges are chosen by the faces they bound, using face names (see `panda-shapes`):

| selector | edges |
|---|---|
| `body.top.edges` | all around the face `body.top`, including the rims of holes and slots cut into it |
| `edges(body.top, body)` | the outline of `body.top` only: where it meets `body`'s own faces, not the holes |
| `cavity.floor.edges` | around a pocket's floor (inside edges: filleting them adds material) |
| `body.edges` | every edge of every face `body` made, including where those faces meet other features (a block added on `body` adds edges along `body`'s face; the digest's breakdown `(8 along body, 2 along dock)` shows them). To leave those out, name the faces: `edges(dock.top, dock)` |
| `body.edges(along: z)` | only straight edges parallel to z (also `x`, `y`); works on a face too: `body.side(+x).edges(along: y)` |
| `edges(a, b)` | where a face of `a` meets a face of `b`; each of `a`, `b` is a feature (all its faces), a face, or a list of them: `edges(plate.top, holes)`, `edges(body.top, body.side(-y))`, `edges(body.top, [body, corners])` |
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
- Different sizes in turn: `fillet body.top.edges(along: x) 4` then `fillet body.top.edges(along: y) 2` builds; a later round runs on into the earlier ones. A fillet bigger than the corner it runs round (vertical edges rounded 2, then the top loop 5) is refused with the largest size that fits.

## Sizes that vary along the edges

`lo..hi` instead of one size runs the size from `lo` to `hi` along the edges, evenly by length:

```
ramp  = fillet body.top.edges(along: x) 1..4     // radius 1 at the -x end, 4 at the +x end
bevel = chamfer body.top.edges(along: y) 0.5..2  // 0.5 at -y, 2 at +y
```

`lo` is at the end toward -x (or -y, -z: along whichever axis the edges run furthest); write `4..1` for the other way. Each chain of edges that runs on smoothly varies from `lo` to `hi` over its whole length; edges meeting at a sharp corner are separate chains, each varying on its own. A closed loop (a hole's rim, a cylinder's top, a rounded outline) has no start or end, so it takes one size (E0520 says so); select part of it instead. `fillet outside` also takes one size.

## Not built yet

- Some edges along the sides of a `loft` or `sweep`, where the ball would have to touch a side face beyond its own end: the bottom and top outlines of a loft from a rounded `rect` to a `circle`, and where a swept handle joins a body. E0904 or E0520 names the edge; `fillet outside` leaves these sharp and lists them in W0524. Leave them sharp and tell the user; a loft between matching outlines (`circle` to `circle`) rounds fine.
- One fillet along an edge that turns from outside (convex) to inside (concave) part way along: round the two parts in two features.

## Rounding a part made of several blocks

Round last, as in any CAD tool. Build the blocks sharp (`box`, not `rounded_box`), join and cut them, then round the joined part's outside edges in one fillet: `round = fillet [body.edges, ledge.edges] 1.5`. Two blocks that were rounded separately and then joined flush leave a notch where their rounded corners meet. Where a wall between two cuts is thin, keep the radius under half its thickness, or round only the outer edges (`body.side(-y).edges`, `body.top.edges(along: x)` and so on). Render the result: sharp edges that were missed show up as hard lines in the iso view.

## Size limits

A blend must fit beside its edge. Too big gives an error naming the edge and the largest size that fits: `a fillet of 30 mm does not fit ... the largest fillet that fits there is just under 5 mm`. Use a smaller size; do not remove the feature.

## Faces a blend makes

The new faces are `name.face` (for example `round.face`). Their edges can be selected again: `chamfer round.face.edges 0.2`. Other features keep their face names.

## Checking you got them all

After a part has fillets or chamfers, the build lists the outside edges still sharp where they run into a round: `sharp outside edges running into the rounds on box: 2 (2 along z [x -84.8, y -27.4, z 39..89] …)`. Edges you meant to round that appear there were missed by your selection; add them (by the faces they lie between: `edges(body.side(-y), body.side(+x))`), or round the upright edges first and the outline after.
