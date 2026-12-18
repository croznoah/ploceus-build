# m-two-boxes

## Problems

A reviewer found these problems:
- judge: Lid counterbores are deeper than the 2.4 mm lids (M3: 6.5 mm wide x 3.3 mm deep; M2.5: 5.5 mm wide x 2.8 mm deep), so the wide part goes through both lids and screw heads have no seat to clamp the lid

## Answer

1. **What I assumed.** I picked `hole(M3 counterbore)` because it is the standard socket-head screw hole, and I never compared its fixed depth with the lid thickness. I had the counterbore table in front of me (M3 is 6.5 x 3.3, M2.5 is 5.5 x 2.8). I also had `lid_t = 2.4` in my own params. I assumed the tool would warn if the head recess did not fit, and I did not think about the alternative. A 2.4 mm lid can't hold a 3.3 mm recess. The right fix was a plain clearance hole or a countersunk hole, or a thicker lid with a custom `cbore_depth`.

2. **Did I see it?** No. The digest line read `hole d3.4 (M3 counterbore d6.5x3.3) on plate.top through x4`, and the lid is `z 16.4..18.8`. The numbers were there, but I never put them next to each other. The renders show the lid top from above and in a section, and a 6.5 mm recess in a 2.4 mm plate looks like a plain hole at that scale. A warning such as "counterbore depth 3.3 ≥ plate thickness 2.4: no seat left" would have caught it. A seat-thickness figure in the digest line would also have shown it.

3. **What was confusing or missing.** The skill text only gives the counterbore sizes as fixed values: "counterbore d x depth | … M3 6.5x3.3". It never says the depth is not scaled to the part. The digest says "screw heads on the +z side, screws pointing -z", which sounds like a confirmed check, though it only restates the hole's direction. The screw note ("first bite into box 2.4 mm below…") covers the thread side only. Nothing checks the head side.

4. **Single most useful change.** Add a check on counterbore and countersink holes. The build should warn or error when `cbore_depth` (or the countersink depth) is greater than or equal to the thickness of the material it is cut into, or when less than about 1 mm is left under the head. It would also help if the digest showed the remaining seat thickness on those hole lines.
