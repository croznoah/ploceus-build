# n-fidget

## Problems

A reviewer found these problems:
- judge: Ring starts at z=2.4 while the hub sits on the bed, so the whole ring and all three lobes are printed on air; the claim 'prints flat with no supports' is false; Ring's underside over the bottom flange (0.4 mm gap) and the top flange's underside over the ring (0.5 mm gap) are flat overhangs that can't be supported and will sag and fuse, so the ring likely won't spin after printing; Print-in-place f

## Answer

1. **What I assumed**
   - **Ring floating:** I treated the model as "the assembly" and only worried about clearances. I never asked whether the assembled position was also a printable one. The ring starts at z=2.4 and the lobes reach r=36, well past the 26 mm bottom flange. Nothing is under them, so they are printed on air. I wrote "prints flat, no supports" in my own comments and reply without checking it. I did not consider the alternative of a layout that rests on the bed, such as a ring that starts at z=0, or 45° conical faces.
   - **Flat gaps:** I took "0.3+ mm gap, so it prints in place" as sufficient. I did not consider that a flat 0.4–0.5 mm gap under a flat surface is a bridge over nothing. The ring's underside over the bottom flange and the top flange's underside over the ring will sag and fuse. Real print-in-place bearings use sloped or conical interfaces for this reason. I wasn't careful here, and my claim was unverified.
   - **Cut-off point:** the review text you gave me is cut off after "Print-in-place f…", so I can't answer for whatever problem followed it.

2. **Did I see it?** Not in a way I acted on. The front view clearly showed the ring starting above z=0 with the lobes hanging in the air, and the digest listed `z 2.4..8.4`. I read that as assembly geometry, not bed contact. Nothing in the output pointed at it. The `checked:` note says "overhangs and supports (the slicer's job)" is not checked, and I let that stand as if it were fine. A view or note saying "ring: 100% of its footprint unsupported, lowest point z=2.4, nothing below" would have stopped me.

3. **Confusing or missing**
   - W0577 ends with "or, if they are printed together already assembled (print in place), keep every gap between them at least 0.3 mm". That reads as the whole recipe for print-in-place. It doesn't mention overhang geometry or sloped faces.
   - "Not checked: … overhangs and supports (the slicer's job)" is honest. But the task said "print in one go", and the tools gave me no way to test that.
   - The `gap` check is measured on faceted circles. I got 0.28 mm against a 0.3 mm nominal, which I only fixed by trial.
   - Nothing says which way up a print-in-place design should be placed, or whether parts are expected to rest on z=0.

4. **Single change:** add a printability check or digest note for the assembled design as one print, for example `check printable(hub, ring)`. It would report the lowest z of each part, any part not touching the bed, and any unsupported overhang area steeper than about 45° (including bridges over a gap smaller than 1 mm). It could pair with a docs recipe for print-in-place bearings that uses conical faces.
