# f14-differential

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Pinion rubbing the crown wheel's disc (W0570).**
     - With the disc at 76 mm, `check meshes` failed usefully: "`pinion.g` against `cage.back`". I cut it to 73 mm by guess, and that was my error.
     - At 73 mm `meshes` passed, W0520 was silent, and my 45° and 90° test sweeps finished without W0570. The 90° one said "moves freely, hits nothing". My mesh test found the tips 0.34 mm into the disc at every angle.
     - These should say "`pinion` cuts 0.34 mm into `cage.back`", or state what they ignore: "contacts under … not reported".
   - **Unfinished builds.** The message said only "running when it stopped: moving `pinion` through its range". It should add "in contact so far: `cage`/`pinion`, at …" or "no contact up to 30°". I wrongly blamed the cover screws and the CPU limit.
   - **Crank pinion trapping the cage.** `assembly_order` was right, but said "finds no way out past the rest" for most parts. It should name the blocker: "`cage` going up hits `pinion`".

2. **What would have shown it**
   - A section at z=66 zoomed on the mesh (x=-20, y=-36) probably would have. My wider one didn't make it obvious.
   - The N0110 gaps note may have had a cage-to-pinion line, but I cut off its output before that.

3. **Confusing or missing**
   - "`blade[3]` names one" led me to write `part planet[1]` outside a loop (E0101). Say that it only refers to parts made in a `for`.
   - `--stl` writes parts in print pose. I didn't see that in the CLI help, and it made my first clash test meaningless.
   - Posed `gap` checks were skipped as "(simulated after the build)", so they were no help when the sweep timed out.

4. **What I couldn't do**
   - Check one pair of parts at chosen angles without the full sweep.
   - Export the assembly as placed, or posed, as STL.
   - Show both cases, wheel held and wheels free, in one file. The docs say one input must move everything.

5. **Most helpful change:** test for overlap at the built pose and a few angles before the long sweep, and always print the result with parts, depth and place, even when the build stops early.
