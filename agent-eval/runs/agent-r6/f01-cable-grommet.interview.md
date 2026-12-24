# f01-cable-grommet

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **There was one real problem: W0751.** My first cap seat was a flat ledge, which overhangs by 2.2 mm when the sleeve prints upside down. The message was correct and gave the face, size and area.
     - Its fix, "chamfer the edge under it at 45 degrees", was less clear. A chamfer on the sleeve alone would have left the cap's flat underside with little to sit on. I replaced the ledge with a cone and gave the cap a matching taper.
     - It could say: "if another part rests on this face, make both faces 45° cones".
     - "`recess.floor` faces +z" next to "a flat underside" also takes a second read. "Faces up in use, down on the bed" would be plainer.
   - **The safety factor was hard to interpret.** It went from 94.6 to 14.6 when I changed the seat and the `rests` face. The first value came from beam bending, and the second from FEA with a push-only support. The digest doesn't say that the two aren't directly comparable.

2. **Would a view have shown it?** The W0751 line did. The normal section showed the ledge but didn't mark it as an overhang. A section drawn in print orientation with unsupported faces coloured would have.

3. **Confusing or noisy output**
   - N0102 says "stands on the table (z -21)", but the grommet hangs in a desk by its flange.
   - N0303 reports that the reference desk and cable fall. That is noise for `reference` parts.
   - The load summary describes the full conical seat as "facing -z tilted 4.6° toward -x". That looks like an average skewed by the slot. "45° cone, facing down and outward" would be clearer.

4. **What I couldn't write:** Nothing blocked me. I would have liked one line that makes a matching 45° seat on two parts with a given clearance. I worked out the cap's 0.3 mm drop by hand. I didn't look for such a feature in the docs, so it may exist.

5. **Most useful single change:** Add a short "drop-in lid on a support-free seat" recipe to the quick reference, and have W0751 point to it. It would have saved my only redesign.
