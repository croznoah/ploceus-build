# n06-oring-lid

## Problems

A reviewer passed the design.

## Answer

**1. Problems I hit**
- **O-ring drawn in the wrong place.** I wrote `hardware 68x3 o ring x1 at body.groove`. The render showed a round ring at the bottom of the case, sticking out through the walls. The digest only said "1x 68x3 o ring at `body.groove`", with no warning. It should say something like: "drawn round, 68 mm inside; `body.groove` is a rounded rectangle, so it does not lie in it". I removed the line and drew the pressed ring by hand, so the O-ring is no longer in the list of parts to buy.
- **Pressure on two parts (E0641).** "one `pressure` line loads one part" was clear, and its fix worked. The params doc shows only a one-part example and could state the rule.
- **Lid strength check skipped.** With `fixed lid.screws`, the check needed "about 147,932 tetrahedra". The message suggested a larger radius or a chamfer, which doesn't suit screw holes. It should suggest what worked: hold small patches under the screw heads with `within`, and `ignore:` the holes.
- **Body not held.** `safety_factor(body)` said "nothing loads `body`". The real cause was the failed pressure line, and the message could have pointed there.

**2. What would have shown them**
- The first iso view and the sections showed the O-ring fault at once; no digest line did.
- The digest showed the other problems.

**3. Other confusing or missing things**
- My search of the docs for "seal", "gasket" and "o-ring" found no guidance on groove depth, squeeze, stretch or fill. I used general knowledge.
- "stretch is 0.014 mm" is wrong: it is a ratio with no unit.
- `water_held` is about water standing on a part. Nothing says plainly that no check covers leaks from outside.
- The list of what was "Not checked" doesn't mention leaks or porous prints.

**4. What I wanted to write but couldn't, or found no way to**
- An O-ring that follows a groove and is counted as bought.
- A load along the ring's line, in N per mm. I used four rectangles, which leave out the corners, and the 3 N per mm was my own estimate.
- "Held under these screw heads" in one line. It took ten `fixed … within` lines with typed coordinates, which won't follow if the params change.

**5. The one change that would help most**
A built-in O-ring groove, such as `cut oring_groove(68x3, …)`. It would size the groove, place and list the ring, report squeeze, stretch and fill, and put the ring's push on the lid.
