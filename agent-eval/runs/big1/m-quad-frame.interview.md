# m-quad-frame

## Problems

A reviewer found these problems:
- judge: Motor pads (d26) leave only ~0.5 mm of material between three of the four M2 holes on the 16 mm square and the pad edge; they would crack under screw load or in a crash; M2 screw heads (~3.8 mm) would hang past the pad edge with almost nothing to press against; pads should be ~30 mm

## Answer

1. **Assumption behind the problem.** I worked out that the 16 mm square puts the holes 11.3 mm from the pad centre. I then wrote "pad d ≈ 22.6 + 5 = 28" in my notes and picked 26 anyway, to save weight. That leaves 13 − 11.3 − 1.2 = 0.5 mm of material between a hole and the pad edge. I did not check this against the system prompt's rule of at least 2 mm of material around a hole, and I did not consider a larger pad against it. My closing line, "so M2 holes keep material around them", was wrong. I wrote it without checking.

2. **Whether I saw it.** No. The top view shows the holes crowding the pad rim, but I only checked that they existed and were in the right places. The digest lists each hole's bounding box (x 43.83..62.23 against the pad's x 40.03..66.03). Because the holes sit on the diagonal, that box hides the real radial margin. I never ran a probe or did the arithmetic. A reported "closest hole-to-edge distance" would have made the problem obvious.

3. **Confusing or missing.**
   - The digest has no check on hole-to-edge distance. The prompt tells me to keep 2 mm of material, but nothing in the build checks it.
   - The screw notes say "go into nothing in the design (as screws into a wall should)". They read as reassurance and give no hint about pad margins or head seating.
   - "checked: the solids are valid and closed" can read as a general pass, although it only covers validity.

4. **Single most useful change.** A built-in warning for a hole whose rim, or whose screw head, lies closer than about 2 mm to the edge of its own face. It would use the actual outline, not the bounding box, and the head diameter should come from the screw size (M2 → about 3.8 mm).
