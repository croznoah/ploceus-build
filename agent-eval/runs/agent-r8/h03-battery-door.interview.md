# h03-battery-door

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **W0577 on a snap fit.** The fix says to open the cut or split the part, and "If it bends its way in (a zip tie, a strap, a cable), say so: `part … reference soft`". Here the printed cover is what bends, so none of that fitted, and I used `accept`. It should say: "If this is a snap fit, add a `flex_strain` load for the arm, then accept W0577 with the reason."
   - **`flex_strain` stopped answering.** It passed at first (1.71%). After I changed only the tabs, it was skipped: "did not finish within its budget (5.0 s, stopped with 0% of the load on)". Its advice to add `fine: true` was right.
   - **The next build was unclear.** It showed `skip … ((simulated after the build))`, with no value in my filtered output. An identical rebuild gave 1.68%. I don't know if my `grep` hid something. It should say "result pending: build again" or print the final value in that line.
   - **Tabs touching the slot.** This was my modelling mistake. N0110 reported it clearly: "`remote` touches `cover` in 2 places".

2. **What showed them**
   - N0110 and the y=9 section showed the tab contact.
   - No view or line showed whether the cover can tilt in. I only estimated that by hand and should have told the user so.

3. **Other confusing points**
   - N0604 correctly flagged the tab undersides, but it is a note unless `print: auto` or a `printer` block is present. That is easy to overlook.
   - The quick reference lists `snap_hook`, but doesn't mention a U-shaped latch with a fingernail release. I only searched parts of the docs, so an example may exist.

4. **What I couldn't do, or found no way to do**
   - Test the whole motion: tabs in, tilt, hook bends past the catch, then release. I didn't try an `assembly` hinge, because I expected the rigid hook to collide.
   - Check that a fingernail fits the release gap.

5. **Most useful single change**
   - Add a snap-cover check that tilts the part in about its tabs, lets the named latch bend, and reports collisions, strain and release room. It should also settle W0577 when it passes.
