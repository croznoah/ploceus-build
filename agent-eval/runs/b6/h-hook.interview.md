# h-hook

## Problems

A reviewer passed the design.

## Answer

Looking back, I verified less than I said I had.

**1. Problems and what led to them**
- **Countersink side.** I assumed `on body.side(+y)` puts the countersink on the room side, where the screw head goes. The skill says a countersink is cut on the face the hole is placed on, so the assumption is probably right. I never confirmed it. I didn't consider the alternative, because the skill text seemed to settle it.
- **Arm strength and print orientation.** I wrote "walls ≥ 8 mm for load" and "flat back" as if they settled strength. A 55 mm cantilever with a sharp inside corner at the plate is the weak point. If it is printed lying on its back, the layers run parallel to the plate. The load then pulls the layers apart at the arm's root, which is the weakest direction. Printing on its side, or adding a fillet or gusset, would be sounder. I thought of "square corners" only as a styling choice, not as a strength risk.
- **Lip height and strap fit.** I picked 22 mm for the lip without modelling a strap or a backpack, even though my own workflow says to model what the design holds. I judged the strap size to be common knowledge and skipped the reference part.

**2. Did I see them?**
No. I rendered only the right view, which is a plain silhouette. It shows neither the screw holes nor the countersink side. I did not run a `--section` or a `ploceus probe`. A section at x=0 would have shown the countersink side. A strap reference part would have shown the lip fit.

**3. Confusing or missing**
- The digest says `hole d4.5 (M4 countersunk, d9.4) … y -4..4`. It does not say which face the countersink opens on.
- The `checked:` note says "Not checked: … strength, printability, whether it does its job". That is honest, but I let it slide into writing strength claims myself.
- The brief doesn't push for a wall or strap reference part when the object hangs a load.

**4. One change**
The digest should state which face each countersink or counterbore opens on, for example "head side: +y (room side)". The render should also default to a view that shows holes, or the workflow should require one `--section` before replying.
