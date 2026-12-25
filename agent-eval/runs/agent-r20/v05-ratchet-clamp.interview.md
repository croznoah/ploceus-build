# v05-ratchet-clamp

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the message should have said**
   - **Self-driving frame:** I wrote `rotor … on carriage` and `carriage … follows rotor`. That circular frame was accepted. W0570 later said `lever` runs into `carriage` by 47,654 mm³, which is the lever's whole volume, and named `carriage.lifter`, `carriage.plate`. `plate` belongs to the lever. It should say: "carriage is driven by a part it carries; make the carriage the frame". The docs need a "carriage rolling on a rack" example.
   - **Failed chamfer:** the second E0520 on `lever.soft` said "the outline touches the axis at a single point… keep that corner off the axis". That is advice for a revolve. It should name the edge that failed.
   - **Rotor strength:** the check was skipped ("148,319 tetrahedra… 5 s fine budget"). `ignore: [wheel]` didn't help, so I tested one tooth in a scratch file. The design itself has no rotor strength check. The message could suggest that one-tooth test.
   - **`steps` on a slide:** E0575 says "angles over one turn", but my driver was a slide in mm. It should say steps need a turning driver.

2. **What would have shown them**
   - The y=-20 section showed the springs pointing out of their pockets; no digest line did. I removed their `at`, so the springs are no longer drawn or checked in place.
   - The W0570 volume and wrong feature names were the clue to the circular frame. The `mechanism:` note looked normal.

3. **Confusing or missing**
   - `rack`: "teeth toward +y" doesn't say where they point after `along -y`. I drew the teeth by hand, so `check meshes` was never run on this pair.
   - W0752's bridge went from 16.1 to 29.2 mm after I cut a relief, without showing where. I accepted it on my own reading, not on a measured span.
   - W0599 called my scratch copy "a figure" because of names like `teeth`, `eye` and `tail`.
   - "[more: --detail …]" often cut off the part I needed.

4. **What I couldn't write**
   - A pawl that both clicks over the teeth and has a thumb release as a second input.
   - A spring fitted at its compressed length, with its force.
   - A check of release force, or of clamp force per newton on the lever. Both figures I gave are hand estimates.

5. **Most useful single change:** support ratchet mechanisms as a whole: a frame that rolls on a rack, a pawl with both click and release, and fitted springs. The build would then report travel per squeeze, slip-back, and hand and release forces.
