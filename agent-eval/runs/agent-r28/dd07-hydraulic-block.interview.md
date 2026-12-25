# dd07-hydraulic-block

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Fine-pitch thread:** `cut thread(M20x1.5, …)` failed with "expected a name after `.`, found `5`". The docs offer "`M8x1` for a fine pitch" but don't say that a decimal pitch fails. The message should say: "write `thread(d: 20, pitch: 1.5, depth: …)`".
   - **My workaround left a dead parameter.** The model cuts 18.38 mm, and `cav_drill` (18.5) now feeds only the wall checks. My reply gave 18.5 and implied that changing it resizes the cavity, which was wrong.
   - **Drawing:** the G3/8 and G1/4 ports came out as "CBORE Ø15.3 x 17 DEEP", with no thread callout. It should say "G3/8, full thread 12". I put the threads in the title instead.
   - **Wall check:** `min_wall` failed on a harmless 1 mm ledge with the same oil on both sides. The message gave the location clearly, but I found no way to exclude one spot, so I replaced the check with sums.

2. **What showed them**
   - The drawing PNG showed the missing port threads. The build gave no warning, though the digest knew "Pipe thread, BSP G3/8x12".
   - The section at x=-24 showed the ledge.
   - The digest's `v_port` line showed 18.38 mm (z 14.81..33.19), but nothing said that `cav_drill` no longer shapes the part.

3. **Also confusing or missing**
   - `ploceus hardware M20x1.5` returned a socket head screw with "pitch 2.5" and "length 1.5 mm". It read the pitch as a length.
   - The section at x=24 had thin stray lines across solid steel, at the positions of the valve cavity's steps. They look like a drawing fault.
   - The safety factor was 15 against a limit of 4, yet the line said "the quick one could not answer" without saying why.
   - The catalogue has no cartridge cavities, and the BSP entries gave no spotface sizes. I used spotface sizes from memory and should have told you.

4. **What I could not write**
   - I found no check that P reaches A, that T reaches B, or that the two circuits stay separate with enough steel between them. I judged this from sections and sums.
   - I found no way to add my own note to the drawing, such as "deburr intersections".

5. **Single best change:** make threads full features everywhere. Accept `M20x1.5` and `G3/8` in `thread(…)`, and print the callout and full thread depth on the drawing.
