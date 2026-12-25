# t13-steel-lever-arm

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **A side-load test that never ran.** I put `include "../design.weave"` in a scratch file and added a sideways `loadcase`. All four strength checks were skipped with "nothing holds `lever` where it is loaded: add the faces it is held by". The design does have `fixed lever.pivot`, but `include` doesn't bring it across. My instructions did say "write its loads again", and I missed that. The message should say: "`fixed` and `load` lines in the included file are not taken over; write them again here". I didn't fix or rerun the test, and only told the user that sideways force was unchecked.
   - **No pattern for a lever on a pin.** `fixed` on a bore also stops it turning, so the pivot alone would carry the moment and the rod would do nothing. I worked out the rod force by hand and applied it as a load. In the parts of the docs I searched, I found no example of this. I read `params` only through a keyword search, so there may be one.
   - **Load slightly short of the end.** I put the 500 N at 176 mm to clear the rounded corner, so the model used 2,200 N on the rod. My reply gave 2,250 N, worked out by hand for 180 mm, and didn't mention the difference. It changes the stress by about 2-3%.

2. **Would a view or digest line have shown them?**
   - The skipped checks did show the first one.
   - The `loads` block showed the 176 mm and 2,200 N. It gives only the sum of the loads ("add up to 1700 N toward +y"). The force and moment at the support would have confirmed directly that the pivot takes almost no moment.
   - No render would have helped with any of these.

3. **Other unclear points**
   - The structural note gives a peak of 56.8 MPa, then 84.8 MPa under the point load "set by its element size, not by the part". That is honest, but takes a careful read to see which figure counts.
   - The drawing gives calculated tangent points such as 71.02, -17.27 and 175.6. The corner positions I wrote (65 and -4) would be easier to read and check.

4. **What I couldn't write**
   - I knew of no way to write "pinned here, free to turn" or "held by a rod in this direction", with the build finding the forces. I didn't search all the docs for one.

5. **Most useful single change**
   - Add a pinned support, for example `pinned lever.pivot`, plus a rod support that holds in one direction, and print the reaction forces in the digest. Levers, pedals and cranks would then need no hand statics.
