# x-split-edit

## Problems

A reviewer found these problems:
- 2 parts, want 4..4
- judge: 12 mm cable hole centred at z=6.8 reaches down to z=0.8; its lower part (z 0.8–4) is closed off by the -x mounting tab on the same face, leaving about 8.8 mm clear, so a 12 mm cable or plug cannot pass; cable hole cuts below the floor level into the base-edge fillet, leaving a messy, thin edge at the bottom of the -x wall; could not build, render or probe (Bash not allowed); review based on source

## Answer

1. **What I assumed**
   - **Parts count ("2 parts, want 4..4"):** I can't tell what was measured. The build reported 4 parts: box, lid, board and room_wall. Only 2 of them are printed. If the reviewer counted printed parts, or wanted something else in its own file, I didn't ask what "parts" meant.
   - **Tab blocking the hole and thin bottom edge:** I took "12 mm round hole centred on the board's height" literally. That gave z = 6.8 and a hole reaching down to z = 0.8. I did think about moving or shrinking the hole. I kept your numbers and reported the conflict instead of fixing it. In hindsight I should have asked or picked a workable position. The hole also reaches below the floor top and into the base rounding. I didn't weigh that until the warning appeared.

2. **Did I see it?**
   - Yes, partly. The digest listed `z 0.8..12.8` for the hole and `z 0..4` for the tab. The side render showed the tab under the hole. Warning W0530 reported the 0.8 mm wall.
   - I noticed all of it but treated it as something to mention, not something to fix. Nothing flagged that a 12 mm cable can't pass a 8.8 mm clear opening.

3. **Confusing or missing**
   - `through wall` on a hole cut both walls and a sliver of the floor. The digest said `[x -37.5..37.5]`, but nothing said "this also cut the opposite wall". I only found it with a probe.
   - The box file doesn't include the board, so "centred on the board's height" became a hard-coded `+ 0.8`, which is fragile.
   - The `cable_e` chamfer failed with E0904 once the slot overlapped the new hole. The message was clear, but nothing warned that the new hole overlaps the old slot.
   - I couldn't tell what "parts" the requirement counted.

4. **One change that would have helped most**
   - A warning when a cut's opening is partly covered by another feature of the same part, something like "cable_hole opening is 27% blocked by tab_l". It would have made the clash a problem I had to resolve before reporting.
