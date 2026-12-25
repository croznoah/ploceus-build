# ee04-ukulele-stand

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Rounded corner beside a spline (E0341):** this was my miss, as the quick reference says those corners "take no radius". The message was clear. The two follow-on errors, "unknown shape or function `panel`", were misleading and should say "`panel` failed above".
   - **Ukulele started inside the panel (E0541):** "model it a little above where it lands" gives no distance. It should say how far to raise it.
   - **Tipping of a two-part stand:** `tip_angle([panel_a, panel_b], …)` was skipped with "give a part, or part.feature". It should say that the first argument can't be a list, and how to test a stand made of several parts.
   - **Slot joint strength:** the fix was "spread the load over more screws or a larger washer", but there are no screws. After I deepened the joint, the result fell from 1.9 to 1.12 with no explanation. I don't know if that was real or a mesh effect.
   - **My 20 N load:** it was unrealistic. `fixed` feet can't slide or tip, and nothing warned me that the load exceeded what a free-standing object could resist.

2. **What would have shown them**
   - The `--look` picture showed the ukulele overlap only faintly, but W0520 gave its exact extent.
   - No view I used showed the tipping or load problems. A digest line such as "slides at X N, tips at Y N" would have.
   - A stress picture of the slot might have explained the 1.12. I didn't look for one.

3. **Confusing or missing**
   - "FEA was not needed" was doubtful. On the same load case, the reduced model gave `panel_a` 4.1 before the deepening, and FEA gave 2.52 after it. The final 8.1 is also from the reduced model.
   - The face list (`side(1)`, `round(10)`…) gives no positions, so I counted outline points by hand.
   - I found no complete example of two crossed sheets with slots in the sheet doc.
   - Nothing told me how to read "fold flat" alongside "slot together". I chose a stand that comes apart.

4. **What I couldn't do**
   - Run a tipping check on both panels together. My scratch workaround of joining them first failed with E0520, and I had to shift one panel slightly.
   - I also wanted to name outline edges, such as "arm" or "foot", and use those names in loads.

5. **Most helpful change:** let `tip_angle` take a group of parts, and have it report the sideways force that slides or tips the group. That would have avoided the workaround and exposed my bad load.

One gap of my own: I exported the DXFs, but my quick check of their contents found no shapes it recognised. I didn't follow that up or tell you, so open them before cutting.
