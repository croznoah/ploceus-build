# x03-shim-ring

## Problems

A reviewer passed the design.

## Answer

1. **Problems:** there were none that cost a rebuild. The only build gave 0 errors and 0 warnings. I made one slip before building: I wrote `parallelism 0.02 to ring.body.bottom`, then changed it to a datum letter. The docs do explain this, so that was my mistake.

2. **Would a view have shown it?** Not applicable to that slip. However, my section render was too small to show the point that matters most, the ring sitting 0.1 mm below each blade face. I didn't zoom in; I relied on the z ranges in the digest and the `height(ring)` check. `--at … --zoom` would probably have shown it.

3. **Confusing or missing:**
   - **Turning:** the digest describes a lathe part as if it were milled: "held 2 ways up, cut from +z, -z" and "1 hole a drill makes". A 25.4 mm bore to H7 would be bored or reamed. It should say "can be turned" for a round part.
   - **Drawing:** the bore chamfer is labelled "CSK Ø25.8 x 90° BOTH ENDS". It is correct, but "0.2 x 45°" would be clearer, as on the outside.
   - **Fits:** the digest lists each tolerance, but not the resulting play between parts. It only says "`ring` touches `blade`", which is the nominal size.
   - **Wall:** `min_wall(ring)` reported the 2 mm thickness. That is correct, but it doesn't tell me the 2.3 mm radial wall.
   - **Laser or turned:** in what I read, the nearest help was "sheet ±0.13" under W0773. I used general knowledge for the laser accuracy in my reply.

4. **What I couldn't do:** nothing blocked me. I would have liked to give the blade bore and arbor their own tolerances and see the minimum and maximum play. The docs say to "tolerance both sides of a fit when you model both", and mention `stackup`. I tried neither, so this may already be possible.

5. **Most useful change:** print a fit line in the digest where a toleranced shaft sits in a hole, such as "ring in blade: 0 to 0.034 mm play (H7/h6)". If one side has no tolerance, say so.
