# e-shelf

## Problems

A reviewer found these problems:
- judge: M4 countersinks are cut on the wall-side face (+y) of the back plate; the screw heads sit on the front face (-y), so they would stick out instead of sitting flush

## Answer

1. **What I assumed.** I kept the holes on `back.side(+y)` because the original holes were already there. I read "flush with the back" as "countersink the face the holes start on" and never worked out which way the shelf faces. The ledge sticks out toward -y, so the wall is on the +y side. Screws go in from the front (-y), so the heads belong on the -y face and the countersink should be cut there. I put it on the wall side, so the heads would sit proud on the front. I didn't consider the alternative. I also may have misread "the back": the user probably meant the back plate, not its rear face.

2. **Did I see it?** No. The digest said `on back.side(+y)`, but I never checked that against which side the heads sit on. I asked for a `--section x=20` render but never opened `look.png`, so I never saw which face the countersink opened on. Looking at that section, or doing the check of walking through a screw going in, would have shown it.

3. **What was confusing or missing.**
   - The skill says "A countersink or counterbore is cut on the face the hole is placed on", which is accurate but doesn't say that this is the head side.
   - The digest line `M4 through shelf.holes x2 go into nothing in the design (as screws into a wall should)` treats the wall as absent. It gives no hint about which side the head is on.
   - The original `through wall` on `+y` quietly suggests `+y` is the screw's entry face, which is backwards for this part.
   - Nothing tells you which face of a part is the mounting face.

4. **Most helpful change.** Have the digest state head orientation for every countersunk or counterbored hole, for example `screw head on back.side(+y), shank exits -y, head sits 0 mm proud`. A `reference` wall or mounting-face marker would let the build warn when the head faces the wall.
