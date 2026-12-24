# h12-toy-crane

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Snap pins reported as locked together (W0577).** Every split pin got this warning. It says "They can only be printed together, already assembled", which is wrong for a pin with a slot and barbs. Its fix, "a separate pin pushed in from the end", is what I had. I accepted it for all of them, so no whole-assembly check proves the pins go in. It should say: "blocked by a 0.9 mm barb on a split end; if it is meant to snap, check it with `flex_strain`". The docs I read had no split-pin example.
- **A timed-out build looks like a real result.** It printed "so far: 0 errors, 13 warnings", with `soft` and `accept` apparently not applied yet. It even told me to add `soft` to a boom that already had it. The first line should say: "STOPPED EARLY: `soft` and `accept` not applied, ignore these warnings".
- **Bend checks on whole parts.** The boom and drum were skipped with "mesh would need about 67479 tetrahedra (cap 30000)" or "did not finish within its budget", and the message suggested `fine: true`. With that on several checks, the build ran out of time. It should warn about the total time, or mesh only the bending arm. I tested cut-out arms in scratch files instead, the boom's at 5 mm wide rather than 19. The design file only has hand formulas for the arms and the turntable pin, which had no completed simulation.
- **`assembles(..., pose: "boom=60")`.** The result quoted the same blocking points as without the pose, so the pose seems to have been ignored without a message. It should apply it or refuse it. I proved the boom goes in with a rotated scratch copy, and that check is not in the design file.
- **`fixed ba.lug within …`.** This also seemed to clamp the neighbouring arm, giving 39.8% strain. It should list which features it holds.

**2. What would have shown them**
- The y=0 section showed the click arms and the turntable pin well.
- The drum's round bore, which would have let the crank spin freely, had no warning. I noticed it when rereading the code. A digest line such as "`drum` is `with crank`, but nothing stops it turning on the shaft" would have caught it.
- A close-up of a pin partly pushed in, with the overlap coloured, would have helped with W0577.

**3. Other confusing points**
- `wheel[i][j]` failed with "is for a part made in a `for`", though it was in one. It should say that two indexes are not allowed.
- `sx` "is defined twice" appeared for `let`s in two separate `for` blocks. The quick reference should say that names are shared across loops.
- The digest shortens long warnings, so I often had to filter the output or ask for detail.

**4. What I could not write**
- A ready-made snap pin with its matching hole.
- A string that runs from drum to boom tip to hook and winds up. The hook therefore floats, and winding is not simulated.
- A check against the small-parts cylinder. I compared dimensions by hand, and the boom pin is a close call at 58.6 mm long against 57.1 mm.

**5. The one change that would help most**
Add a built-in split snap pin with its hole, which W0577 recognises and which reports insertion force, strain and holding force. This design uses that joint five times, and it caused most of the warnings and workarounds.
