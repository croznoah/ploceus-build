---
name: panda-errors
description: How to read the panda build digest, what each diagnostic code means and how to fix it, and which features are not built yet. Load when a build reports an error or warning you do not immediately understand.
---

# Reading the digest

```
built in 64 ms, 2 parts, 1 error, 0 warnings
part box (PETG): 50 x 40 x 18 mm, 9,683.4 mm³, 40 faces
  body    rounded_box 50x40x18 r3          35,860.9 mm³     <- part volume after this feature
  posts   cylinder d6 h4 on cavity.floor x4   9,831.1 mm³   <- x4: four copies
  cable   slot 10x5                         FAILED (see problems)
  lid_cut box 20x10                         skipped (needs cable)
problems
error[E0514] box.cable: `body` has no face `sid(-x)`
  --> design.panda:9:30
   = fix: did you mean `body.side(-x)`?
```

- The build keeps going past a failed feature, so one build shows every problem. Fix them all in one edit.
- A feature marked `skipped` uses a failed one. Fix the failed feature first.
- Each problem gives its line and column, and usually a `fix:` line. Apply the fix unless it contradicts the request.
- Check that the volume changes on every feature line. If a cut leaves the volume unchanged, it missed the part.

# Codes

| code | meaning | usual fix |
|---|---|---|
| E01xx | syntax: unexpected token, unmatched bracket | one feature per line; continuation lines indented deeper |
| E0201 | a name is defined twice | rename one |
| E0203 | first feature has `add`/`cut` | drop the keyword on the first feature |
| E0204 | a later feature has no `add`/`cut`/`intersect` | add the keyword |
| E0206 | unknown name | use the suggested name; define it with `param`/`let` first |
| E03xx | a wrong value: unknown or missing argument, wrong type, negative size, radius too big, a count that is not a whole number | follow the fix line; see `panda-shapes` for arguments |
| E0401 | param outside its range | change the value or widen the range |
| E0505 | `pocket` without `on` | pockets are cut into a face |
| E0507 | cut without depth | add `depth:`, `through` or `through wall` |
| E0509 | add without height | add `h:` or `up_to <face>` |
| E0508 | `up_to` face is below the start | pick a face above |
| E0513 | face of another part | place features on faces of their own part |
| E0514 | the feature has no face with that name | use the suggested name; see `panda-shapes` for face names |
| E0515 | that face no longer exists | a later feature cut it away; or it is an added feature's `bottom`, the face it stands on, which is inside the part (use its `top`, or the face it was placed on) |
| E0516 | curved face | place on a flat face |
| E0517 | `at` got something that is not points | `{x: .., y: ..}`, `[..]`, `corners(w, d)` or a feature |
| E0519 | `through wall` found no wall | use `through` or a depth |
| E0520 | the geometry kernel could not build it | follow the hint. If it says the case is not built yet, leave that feature out and tell the user: reordering does not help. "zero thickness": a cut stops exactly on another surface; make it a little shorter, or longer so it breaks through |
| E0534 | `pocket` on a round face | cut a `box` or `slot` instead |
| E0535 | `angle` on a flat face, or a bad key in a round-face `at` | `angle` is only for round faces; use x, y, z |
| E0536 | the spot is past the end of the round face | the hint gives the face's range along its axis |
| E0538 | `tilt` without `toward`, a direction straight out of the face, or an angle outside 0–75 | `tilt 30 toward +x`, with the direction along the face |
| E0539 | `spin` is not an angle, or used on a pocket | `spin 45` turns the feature about its own axis, counter-clockwise seen from outside the face |
| E0906 | warning: tilted countersink, counterbore, cone, revolve or pocket | not built yet: tilt a plain hole or shape instead, or tell the user |
| E0540 | `along` with `on`, `through wall` or a pocket, or not a direction | `along` places freely: drop `on` and give `at {x, y, z}` |
| E0541 | `shell` given something other than faces of the part | `shell body.top 2` (open faces, then the wall thickness), or `shell 2` for a closed hollow |
| E0329 | a `gear` that cannot be made (fewer than 6 teeth, module too big, pressure angle outside 5–35deg) | more teeth or a smaller module |
| E0537 | the round-face spot gives no direction (a point on the axis), or both `angle` and across-axis coordinates | give one of them |
| E0514 / E0532 in a fillet or chamfer | the edge selector names a missing face, or matches no sharp edges | see `panda-edges`; `body.top.edges`, `body.edges(along: z)`, `edges(a, b)` |
| E0520 "does not fit" | a fillet or chamfer is bigger than the face beside the edge, or than the corner it runs round | use a size under the largest one the hint gives |
| E0543 | `fillet outside` (or `chamfer outside`) given a size range `lo..hi` | give one size, or pick the edges to vary along: `fillet body.top.edges(along: x) 1..4` |
| W0510 | feature does not change the part | a cut that misses, or an add inside the body: check `on`, `at` and the depth |
| W0511 | added shape is not connected | it floats: place it on a face of the part |
| W0512 | an `at` coordinate is off the face the feature is placed on, so it was dropped | on a face give only the coordinates across it; to start away from a face, leave out `on` and give x, y and z |
| W0513 | a feature after the first has no `on`, `at` or `along`, so it stands at the origin | place it: `on face at …`, or `at {x, y, z}` (check a placement did not end up inside a `//` comment) |
| W0514 | some copies of a cut (one per point or face) cut nothing: they are in the air | move those points onto the body or drop them |
| W0515 | copies of a feature land exactly on other copies: points you write are used on every face the feature is placed on | leave out `at` to put one in the middle of each face, or write a feature per face |
| W0522 | the part itself stands straight out from a screw hole, so no screwdriver reaches it | move the hole, or cut an access hole in front of it |
| W0523 | a pocket breaks out through a side: its face's outline taken straight down leaves the body where the sides lean in | hollow a tapered or domed body with `shell <open face> <wall>`; or a larger inset or shallower depth |
| W0520 | two parts fill the same space (where and how much is given) | parts are placed where they are assembled: move one, add clearance, or `spin` a gear half a tooth |
| W0521 | screws joining parts cross an air gap before they reach material to thread into | a post or boss under each hole, reaching the other part, with a tap hole |
| W0530 | a wall thinner than 0.8 mm (two lines of a 0.4 mm nozzle) between two opposite faces, with where and which faces | thicken it to 1.2 mm or more; often a hole or pocket placed too close to an outside face or too deep for the floor under it |
| W0531 | threads on two parts share an axis but will not screw together: different pitches, or one modelled and one cosmetic | same pitch on both; `real: true` on both when both are printed |
| W0532 | mating threads with the wrong clearance: internal smaller than external, too tight to print (under 0.3 mm on the diameter), or so loose the flanks barely overlap | for printed threads make the internal one 0.4 to 0.8 mm larger in diameter |
| E0570–E0576 | a `sweep`, `loft`, `spline`, `path`, `helix` or `thread` given the wrong things (a 3D point where a 2D one goes, a path that is not one, too few outlines or points, a sharp path corner, an unknown thread size) | follow the fix line; see `panda-freeform` |
| E0577 | `draft` not an angle, or outside 0–30 degrees | `draft 3` |
| E0907 | warning: `draft` on a shape that cannot take one yet (a revolve, sphere, hole, component, sweep; or placed `along`) | leave out the draft, or build the shape as a loft |
| E09xx | warning: written correctly but not built yet | tell the user; the part is built without it |

# Not built yet

Accepted but skipped with an E09xx warning: a fillet along some edges of loft and sweep sides (E0904: the outline of a loft from a rounded `rect` to a `circle`, where a swept handle joins a body; see `panda-edges`), a curved edge that runs into the crease between two earlier fillets (E0904: blend in the other order), cones with a pointed tip (E0905), and the clauses `repeat`, `mirror`, `align`, `joint`, `nut`. Not in the language yet: sketch constraints, revolving a spline outline, tilted countersinks, counterbores and cones, placing on spheres or tori, assemblies. Sweeps, lofts, splines, drafts and threads are in `panda-freeform`. Build what you can and tell the user what is missing.
