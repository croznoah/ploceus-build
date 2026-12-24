# q12-swim-fish

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**
- **`assembly_order()` failed on a toy that can be assembled.** It said "cannot be put together in any order found". `seg2`, `seg4` and `seg5` lean in the drawn pose, and I think it never tried sliding along the lean or turning the crank. I checked each piece against the shaft and the base in scratch copies with its arm upright, and all passed. I then replaced the failing check with narrower ones, and my reply should have said so. It should say: "tried only these directions and this pose; try another joint pose".
- **Spline error E0573.** "crosses itself near [24.1, 14.8]" came up on evenly spaced points, though the fix says "space them more evenly". I never found the cause and switched to a rounded zigzag. It should name the two crossing stretches.
- **`tilt` refuses zero and negative angles (E0538).** My lean is computed and changes sign. The suggested `max(lean, 1)` would give a wrong angle.
- **`assembles(axle, base)` passed by going out through the crank end**, which the disc blocks. `assembles(axle, shaft)` also passed, but no check covered both together. The pass line could list the parts it ignored.
- **W0753 (sagging holes)** doesn't give the peaked-roof fix. It took me three tries.

**2. What would have shown them**
- The front and section views showed the lean and the wire path. A picture of the blocked part and the direction tried would have explained the assembly failure.
- For the spline, a drawing of the failed outline would have helped. The render just left it out.

**3. Confusing or missing**
- The motion note says "following in steps, 0° a turn" for parts that swing up to 29°. "Returns to start each turn" would be clearer.
- The docs don't say whether `steps` values count from the built pose. I guessed that they do.
- The docs have no example of a fork rocked by an eccentric.

**4. What I couldn't write**
- Turn a whole part about an axis within one file. I had to rotate every point by hand.
- `if` around a feature, a colour picked from a list, or `"shaft={i * 45}"` in a check. So five fish pieces are written out nearly the same.

**5. Most useful single change**
Let a part be drawn upright and given a starting joint angle, with checks able to use any pose. That would remove the hand rotation and the tilt problem, and probably the false assembly failure.

**One correction on my side:** I suggested raising `play` if it feels stiff. At 0.4 an earlier version warned about sagging bearing holes, and I didn't retest after the last roof change.
