# n02-curtain-weight

## Problems

A reviewer passed the design.

## Answer

One correction to my reply first. I said the arm stretches about 0.5% with a thick hem, but that check pushes 1.2 mm at the lip's tip, not at the pinch line where the hem sits. My 10 mm test slice, pushed at the pinch line, gave 0.66%. That is still under 2%, but it is the figure I should have quoted.

**1. Problems**
- **Skipped bend checks:** both `flex_strain` checks "did not finish within its budget (5.0 s...)". With `fine: true`, the arm check gave only an estimate and the latch check was still skipped. The arm check finished once I removed the latch check, so they may share time, but no message says so. It should say that, and suggest a smaller test piece. The latch was only checked as a simplified strip, outside the saved design.
- **W0577 (locked together):** it named only `nut1`, though all three nuts are held the same way. I accepted it for each nut and got W0591 for `nut2` and `nut3`. It should say "nut1 (also nut2, nut3): one accept covers all".
- **W0751 (support):** its fix says both "not tried in time, so build it to check" and "built and checked: the slope prints without support". Only one can be true.
- **My own slip:** I left in a placeholder, `part nut_ref[1]`. E0101 explained it well.

**2. What would have shown them**
- The `loads` block did list the push at z 24.6, above the pinch line at about 17.5. I missed it.
- Nothing in the digest gives the pinch gap. Rounding the bend widened it by about 0.13 mm, which I corrected by hand and never measured. The section view shows the shape, not the number.

**3. Other confusing points**
- The digest says pushing the arm 1.2 mm takes 7.524 N, but the full solve says 9.38 N. The first should be marked as a quick estimate.
- One note says a part loaded across its layers is "about half as strong", while the strain result says "PETG takes 2%". The shortened output doesn't show whether that 2% allows for layers, which matters for the latch.

**4. What I couldn't do**
- I found no way to check the gap between two features of one part, or whether a clip's friction holds its weight. I estimated the grip by hand.

**5. Most useful single change**
- Add a clip check: given the hem thickness and friction, it would report the resting gap, pinch force, holding margin and strain at the pinch line. It should solve only the bending arm, so it finishes in time.
