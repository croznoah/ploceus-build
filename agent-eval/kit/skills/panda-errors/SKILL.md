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
| E0520 | the geometry kernel could not build it | follow the hint. If it says the case is not built yet (crossing round features such as cross-drilled holes), leave that feature out and tell the user: reordering does not help |
| W0510 | feature does not change the part | a cut that misses, or an add inside the body: check `on`, `at` and the depth |
| W0511 | added shape is not connected | it floats: place it on a face of the part |
| E09xx | warning: written correctly but not built yet | tell the user; the part is built without it |

# Not built yet

Accepted but skipped with an E09xx warning: `fillet`, `chamfer`, and the clauses `repeat`, `mirror`, `align`, `joint`, `nut`. Not in the language yet: threads, sketches, revolve, loft, shell, draft, placing on curved or slanted faces, assemblies. Build what you can and tell the user what is missing.
