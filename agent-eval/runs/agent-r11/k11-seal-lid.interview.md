# k11-seal-lid

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the tool said**
   - **Large O-rings are missing.** The catalogue's AS568 list stops at 257 ("004 … 257 (165 sizes)"), and my search of the metric list for 140–179 mm sizes printed nothing. I used 259 from memory, so its size wasn't checked against a source, and it isn't in the bill of materials. The search only said "the catalogue has nothing for `160x3.5 o ring`". It should name the nearest sizes and say that larger standard ones exist.
   - **There is no seal guidance.** My search of the docs for o-ring, gasket and watertight found only `water_held`, which is about standing water. Squeeze, stretch, groove fill and corner radius came from my own knowledge, as did the 1.5 N/mm ring force, which is an estimate.
   - **The lid strength check was skipped.** The message was "its walls are thin for its size… thicker walls would". The lid is a plain 5 mm plate, so that advice didn't help. The plate model that later answered the deflection check could have been offered straight away. I also widened the load strips and used `ignore:` and `fine: true` in the same edit, so I can't say which one helped.
   - **The safety factor for the lid may not cover the seal load.** The passing line reports 8.64 "in case sunk", and nothing says the seal case was left out. It should say "case seal: not solved". My reply didn't mention this either.
   - **Checks changed between builds.** Two base checks passed, then were skipped because "the time a build has for longer runs went on the other cases", then all 13 passed on the next run.

2. **Would a view or line have shown it?**
   - My `plate.top.edges` chamfer also cut the screw holes. The hardware note hinted at it: "the head's seat 0.5 mm below it". A plain "chamfer also cut 10 hole edges" would be clearer.
   - The section views showed the groove, ring and nuts well. No view or line shows whether the lid stays pressed on the ring between screws.
   - Nothing in the digest says whether it floats. I worked that out by hand.

3. **Other confusing points**
   - W0549 asked for a charging socket on a phone inside a sealed box. I accepted it with a reason.
   - "stretch is 0.009 mm" is wrong, because it is a ratio with no unit.

4. **What I couldn't write**
   - A squeezed ring as a seal, with its force and leak path checked. I drew it as a reference part already squashed.
   - A load along the groove line. I used four rectangular strips, which leave out the corners.
   - A check that the box floats.

5. **Single most useful change:** add an O-ring seal feature. Given the cavity and cord, it would choose a real ring size, cut the groove, add the ring to the parts list, and check squeeze, stretch, fill and lid gap between screws.
