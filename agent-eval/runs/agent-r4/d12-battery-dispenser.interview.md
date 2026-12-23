# d12-battery-dispenser

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**

- **FEA skips came and went.** This cost me the most builds. Similar bodies gave a number, then "did not finish within its budget", then "FEA would need about 94,293 tetrahedra… more than mesh and solve in the 20 s fine budget", although a 112,509-tet run had finished in about 6 s. The advice also moved each time (`taps`, `root`, `plate.round(4)`, `mount.countersink`, `boss`). It should list all the costly features at once, with a ready-to-paste `ignore:` list.
- **My load case was wrong, and nothing hinted at it.** I put 110 N on the stop without the opposite force at the pivot. The docs should have an example for a mechanism's housing: stop force plus pivot reaction. Better, the tool could work out joint reactions from a load on the lever.
- **I left out the wall to get FEA to run, and the margin became misleading.** It was 1.66 without `rests` and 12.8 with it. For `mounted on wall` with no `rests`, the build should say "the wall behind is not modelled".
- **`ignore: [taps]`** follows the docs (`ignore: [heads, label]`), but gave "unknown name `taps`". The fix suggested `min` for `pin` and `drive` for `driver`. It should say "write `body.taps`".
- **"the 1.1 mm wall pushed at (20.8, -23.6, 24.5)"** appeared to be the pivot pin, not a wall. The resulting "at most 1.24" was misleading.
- **Named point:** I wrote `front:` before the fifth point and got "no face `side(front)` left… cut away". `side(5)` worked, so the name seemed to be lost, not the face. I don't know why.
- **Merged faces:** `body.back.side(+y)` and `body.stops.bottom` had merged into other features' faces. The message said "cut away" and suggested `side(-y)`, the opposite side. It should name the feature that now owns the face.
- **Spring winding:** the catalogue doesn't give the hand. It should have a "wound: left/right" line.

**2. Would a view or digest line have shown it?**

- The load mistake: yes. The `loads add up to` line showed 110 N where only 30 N should reach the wall. I missed it, and a warning would have helped.
- The screw boss touching the back wall along a line: only the failed chamfer (E0520) exposed it. The digest said it "touches `back`"; it should say "touches only along a line".
- The rotor overlapping its stop: W0520 and W0570 showed this well.
- The spring hand: no view could show it.

**3. Other confusing things**

- A skipped check still ends with "0 errors, 0 warnings; 5 checks pass; 1 check NOT RUN" and exit code 0. That is easy to mistake for success.
- "worked out once the loads are read" is unclear when the build was in fact stopped by a time limit.
- `lands` has no documented way to start from a posed joint, though other checks take `pose:`.

**4. What I wanted but couldn't do, or found no way to do**

- `check lands(aa, in: hand, pose: "rotor=80")`. I rotated the rotor's points in Python in a scratch file instead.
- Simulate the full cycle: spring return, stack friction, next battery dropping in. I only estimated these by hand, so jamming is untested.
- Place an outline at an angle in its own frame. I wrote the sine and cosine out for the lever. `spin` may do this, but I didn't try it.
- Show the catalogue spring wound to its fitted angle. I drew my own stand-in.

**5. The single most helpful change**

Make strength checks on housings dependable: load the lever, let the joints and stops carry the forces into the body, include the wall automatically, and simplify small details without being asked. Most of my later builds went on this, not on the design.
