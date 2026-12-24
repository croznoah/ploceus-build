# i17-weld-bench-leg

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **The full frame could not be weld-checked.** This cost the most time.
  - The first skip said "for a run of up to 20 s (cached once done), put `fine: true`". With `fine: true` I got "about 188,363 small pieces to solve, at most 60,000". The first message should give the count and say that `fine: true` won't help.
  - The sims doc introduces welds without a size limit. It should say that a normal tube frame is too big, and show how to check one joint.
- **"Ask it of a plain stand-in … without the small rounds" didn't help.** Square corners only cut the count from 188,363 to 168,282. The message should say what drives the count (here probably 3 mm walls over metres of tube) and suggest a cut-out joint.
- **W0645 didn't name the cause.** "12 mm of its 40 mm has no room for a 3 mm bead" was correct, but it should add "rounded tube corner" or "faces are flush: this needs a groove weld".
- **`assembly_safety` 0.975 was hard to interpret.** Its fix was "spread the load over more screws or a larger washer", and it mentioned "glue", on a welded joint. It should say that only two narrow strips connect and the flush sides are open.
- **The daily fatigue check was skipped without a useful cause.** It solved once I removed a load using `within`. I suspect that load made the mesh too large, but I didn't prove it.

**2. Would a view or digest line have shown it?**
- The `welds` list helped: "28 mm long" on a 40 mm tube showed the missing weld length.
- N0110 also showed the two contact strips, but I only understood them after the failed check.
- No view I used drew the beads. A render with welded edges coloured and unwelded ones marked would have shown it at once.
- An element estimate for each check in the digest would have shown the size problem on the first build.

**3. Other confusing or missing things**
- W0740 recommended checks "(tried: it builds)" that could not be solved at this size.
- Tubes were reported as "machined", with notes about cutters not reaching the bore. That is noise for bought tube.
- `ploceus hardware square tube 40x40` found nothing, and `ploceus search weld` found no example.

**4. What I wanted but could not do**
- Solve the frame as beams, with pinned feet, and pass the joint forces to the weld check. I did this in Python, so those numbers are typed into `joint_check.weave` and don't follow the design's parameters. The Python script isn't saved with the design.
- Write a groove weld along flush, rounded tube sides. Modelling the filler as solid made the mesh too large. My tube-stress figure therefore comes from a square-cornered copy, which is an approximation.
- Declare a stock tube section and its cut length.

**5. The single most useful change**
Add a beam-frame solver for welded tube that feeds each joint's forces into `weld_safety` and `weld_fatigue` automatically. It would have answered the user's question in the design file itself, without the Python model or the two extra files.
