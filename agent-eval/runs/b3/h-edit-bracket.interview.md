# h-edit-bracket

## Problems

A reviewer passed the design.

## Answer

1. **What I assumed**
   - **Gusset placement:** I assumed an M5 head is about 9–10 mm across and moved the gussets outward to clear it. That figure came from memory, not from the docs or a measurement.
     - I didn't consider modelling a screw head to test it.
     - I also didn't consider moving the base holes, or putting the gussets somewhere else.
   - **Stiffening:** I assumed two 3 mm gussets were enough to stop the bending. I didn't consider thickening the base and wall inward, which would not have made the part bigger. I also didn't consider a fillet on the inner corner. I never estimated how stiff the part was, so "sturdier" rests on judgement, not on a number.
   - **Gusset position:** the gussets end 0.5 mm from the edge of the base. I didn't weigh that against your 2 mm rule. The rule is about holes, so it doesn't strictly apply, but it's a thin margin.

2. **Whether I saw it**
   - **Second change:** I did not render it, so I never saw the gusset-to-hole spacing or the 0.5 mm margin in a picture.
   - **First change:** I rendered one iso view and no section. The digest only gave the extents, and nothing in it flagged anything.
   - **What would have helped:** a render after every change, and a top view with the grid.
   - **Screw clearance:** a check that the screwdriver and head path is clear of other features would have shown this directly. The digest notes only say what each screw meets within 40 mm.

3. **Confusing parts**
   - **Digest volumes:** the volume after each feature line is the running total for the part. `gus_r … 9,210 mm³` reads like the gusset's own volume, and I had to work out that it wasn't.
   - **Screw notes:** `meet nothing in the design within 40 mm` appears for every wall-mount screw. It reads like a warning but is expected here, so it adds noise.
   - **Missing:** I found no way to put a screw-head or driver envelope on a hole, and no stiffness or load check.

4. **Most useful change**
   - Have `hole(M5 clearance)` report the head and driver clearance (for example, a head diameter of 8.5 mm) and warn when another feature falls inside it. That would have replaced my guessed head size with a checked one.
