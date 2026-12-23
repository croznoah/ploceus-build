# c09-microscope

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
- **E0329, `collar.ears` and `collar.slit`.** I wrote `box(x:, y:, z:) … spin 45`. The message was clear and its fix worked. The gap is in the instructions: "`box(x:, y:, z:)` sets world-axis dimensions on any face" doesn't say it can't be spun. Add: "with `spin` or `tilt`, use `box(w, d, h:)`".
- **W0520, bolt head against its pocket.** My mistake: I cut 7.4 mm square pockets for a 7 mm hex head and forgot the 8.08 mm corners. The message gave the overlap box and suggested `spin`, which was enough. It listed only `bolt2` on the first build and `bolt3` on the next, after I fixed `bolt2`. I didn't check whether `bolt3` was hidden the first time or not reported.
- **W0755, elephant foot.** This looked wrong for my case. The jaw foot and collar flange lie flat under the tray, and it said "the flare closes the gap there, so the fit binds". A sideways flare doesn't bind two flat faces that slide on each other. Its fix, "move `jaw` about 0.29 mm further off", would separate parts that are meant to touch. I accepted it for the tray. It came back on the collar at three of the four shifted positions, and I didn't mention that in my reply.
- **W0510, `ear_hole` does not change the part.** This only followed from the failed ears. It could say "because `ears` failed".
- **Deflection check.** I first wrote `<= 2 mm` on a clamp that has to flex, then reversed it to `>= 0.5 mm`. That was my thinking error, but I know of no check that asks "does this clamp close on the 34 mm tube?", so grip is unproven.

2. **Would a view have shown it?** The digest caught the errors and the bolt overlap. A zoomed top view of a pocket with its bolt should show the corner clash, but I didn't render one. No view or line I saw shows whether the clamp grips.

3. **Other confusion**
- "hardware: 3x M4x16 hex head screw (not placed: add `at part.holes`…)" appeared although I had modelled the bolts as reference parts. I didn't try placing them on slots, so I don't know if that works.
- The digest ran over its 8000 budget, and long check lines were cut off.

4. **What I couldn't write**
- A spun box sized by axis.
- I also didn't find a direct way to say "this bolt sits where these two slots cross" or "test these positions of an adjustable joint". I used shift parameters and a shell loop with `sed`. `ploceus sweep` may do this, but I didn't read its docs.

5. **Most useful single change:** a check for split clamps: given the tube, the bolt and its force, does the bore close and hold? For this part, that is the main function I couldn't prove.
