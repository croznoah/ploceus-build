# p14-lamp-steps

## Problems

A reviewer passed the design.

## Answer

1. **Problems and messages**
   - **12 waves:** the loft's first and last outlines came out as plain circles, with no warning. I only got E0520 ("walls (1.6 mm) are thicker than half of a wall"), and later E0598 and zero thickness, all blaming the hollow. It should say "`skin`: end outline built as a circle, not your 72-point spline". My guess, not confirmed, is that a circle test samples points that all fall on wave crests. Nine waves avoided it.
   - **Strength:** FEA could not solve the wavy shade, or even a plain full-height tube stand-in. The advice to use "a box or tube" therefore didn't work, and I had to split out the spokes.
   - **False safety factor of 54:** `fixed spoke.root.bottom` also held the bar, because their undersides had merged. That was my mistake, but a warning like "this face also covers `bar`" would help.
   - **Reversed grip screws:** I put the hardware on the counterbore. W0584 blamed the nut pocket. It should say "the head is on the wrong side; put `at` on the clearance hole".
   - **Small shade at the origin:** I left out its `at`. W0510 explained that well.

2. **What showed them**
   - The iso and bottom renders showed the round ends, and the x=0 section showed the screws. The digest's feature line still said "spline outline through 72 points".
   - The fixed area in the `loads` block might have exposed the false 54, but I had filtered that block out.

3. **Other confusing points**
   - E0514 suggested `bell.side(1)`, the bottom face, when I needed `side(3)`. It should list the sides with their positions.
   - W0685 suggested M3x30 while saying it causes another warning. Seating the head 1 mm deeper fixed it.
   - The quick reference shows `height 35 mm` after a load, but doesn't say it is only for weights, not forces (E0640).
   - One build ran out of time at "what holds the moving parts", though nothing moves.

4. **What I couldn't do**
   - Get the air temperature in an open shade: `air_rise` skipped it. The shade temperature also uses room air, so I added the warm-air rise by hand.
   - Limit a param to a list of values (`in [9, 15]`).
   - I found no way to place a second copy of a part in the same file, so I duplicated the cap and jaw code. I didn't read the full docs on this.

5. **Most helpful change:** check each loft's end outlines against what was written, and report any mismatch on the loft itself. That was the most misleading failure.
