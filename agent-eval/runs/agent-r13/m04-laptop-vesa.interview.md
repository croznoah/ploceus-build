# m04-laptop-vesa

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **Wrong screw side:** I cut the VESA holes on `body.bottom`, so the screw heads went underneath, into the arm plate. W0521 ("cross a 4 mm gap before they reach `laptop`") and W0581 ("6 mm too long") treated the laptop as the thing being screwed into. They should say: "heads are on the -z side, inside `arm_plate`; cut the holes on `body.top` to turn the screws over".
   - **Bend radius:** I used a radius equal to the sheet thickness. The sheet doc says "about `t`; 2 to 3 times `t` for hard aluminium", without saying which grades are hard. W0766 gave the right radius (3 mm), but also suggested "a softer grade (5052 for aluminium)" when the part was already 5052.
   - **Load list:** `load 2 kg on pad1…, pad2…` is refused, though `fixed` accepts a list. The E0101 message was clear.
   - **Strength of the full tray:** the solver never finished. The digest advised `fine: true` on one check; I did that and the build ran out of memory. It should estimate memory first and suggest a half model.

2. **What would have shown them**
   - The section render through a screw showed the wrong side at once. A digest line such as "heads at z -2..0, inside `arm_plate`" would have too.
   - The makeable check caught the bend. The skipped checks were clearly marked.

3. **Confusing or missing**
   - "The machine was not busy" appeared beside "load 9 on 8 cores".
   - The notes said the screw "bites into nothing in the design" while nuts were listed. I hadn't placed them, so the message could suggest that.
   - `M4 locknut` isn't in the catalogue, and `ploceus hardware vesa` finds nothing.
   - The docs I read didn't say how to model a bolted, washer-clamped joint. It matters: on the half tray, holding the bores gave a safety factor of 1.18, and clamping washer-sized patches gave 2.6. That pass rests on my choice of support, and the saved file still has `fixed tray.vesa_holes`, with the clamped result only in a comment.

4. **What I couldn't do**
   - Write one load shared over several faces.
   - Declare a symmetric half for the solver. I built a cut copy in `/tmp`, so the saved design can't reproduce that result.
   - Say "clamped by this screw and washer" in one line.

5. **Most useful change:** a shell-element solver for `made: sheet` parts, with bolted supports taken from the `hardware` lines. A thin folded tray is a basic sheet metal part, and its strength checks should run in the saved file.
