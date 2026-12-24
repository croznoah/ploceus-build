# i01-drawer-divider

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - There were no build errors, only two warnings on the first build.
   - **W0630 (bed size):** it says the part "does not fit the 220 x 220 x 250 mm bed Ploceus assumed (no printer given), whichever way it is turned". It doesn't say if diagonals were tried, or what the smallest suitable bed is. I worked out by hand that it takes about 240 × 240 mm at 45°, and didn't check that with the tool. It should say: "needs at least 240 × 240 mm, turned 45°".
   - **W0755 (elephant foot):** this was clear, and its suggested fix worked as written. I had left the chamfer out, and the quick reference doesn't mention elephant foot for slots that fit together.

2. **Would a view or digest line have shown them?**
   - The digest showed both. The renders showed neither, as there is no view of the part on the print bed. One with the bed outline would have made the size problem obvious.

3. **Confusing or missing**
   - **N0111:** "sharp outside edges running into the rounds on `divider`: 10" is unclear. The part has no rounds, only a chamfer, and the note doesn't say whether to act.
   - **N0305:** "tips over if tilted 1.2 deg" is true of one loose sheet, but it ignores the crossing piece that holds it up.
   - **N0110:** it gives only the closest gap, 0.15 mm. It doesn't give the clearance at the slot bottoms, which decides whether the edges sit flush.

4. **What I couldn't write**
   - I didn't find a way to say "the same part again, turned over and rotated 90°", so I wrote the crossing piece by hand as a second part. It lacks the chamfer, so it isn't an exact copy. I didn't search the full docs, so a way may exist.

5. **Most useful single change**
   - Add a way to place another copy of a part, flipped and rotated, that follows the original and is included in the fit checks. If one already exists, put it in the quick reference.
