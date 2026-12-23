# e04-pen-cup

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the tools should have said**
   - **Bark outline crossed itself (E0341).** This was my formula error. The message named points 79 and 81 of the outline, which helped, but not their coordinates or how far they overlapped. "Point 79 is at 326.1°, point 81 at 325.4°" would have let me fix the wander directly.
   - **Strength check skipped.** With the load lines in, FEA refused the full bark ("would need about 688,694 tetrahedra"), and that build took 19 s against about 4 s afterwards. I tested a smooth-trunk copy and took the load lines out, so the delivered file has no strength check. I had cut the message off at 500 characters, so it may have offered a fix I missed. The docs should show how to test a textured part.
   - **Thin lips between the rim rings.** These were my sizes. The `min_wall` message gave both faces and the location, and needs no change.

2. **Would a view have shown it?**
   - An outline drawing with the crossing marked would have shown the first problem. The failed trunk was simply missing from my renders.
   - The digest did show the skipped check and the thin lips.

3. **Confusing or noisy**
   - "needs support under 31 faces (91.9 mm²)" was mostly 2 mm bark cracks. It should separate short bridges from real overhangs.
   - "holds 384.87 ml in 116 basin(s)" is noise for a pencil cup.
   - "3 holes or loops through" doesn't say where. I guess they are the gaps behind the mushroom stems, but I didn't check.

4. **What I couldn't write**
   - The texture docs offer only `knurl`, `dimples` and `bumps`, so I built the bark as an eight-outline loft.
   - I found no user-defined functions or random numbers in the parts I read, so the same long formula appears 16 times and is hard to edit.
   - I wanted red caps on a one-piece body, but only saw colour per part. I didn't search further.
   - I looked for a way to build once with a changed param and didn't find one. `ploceus sweep` was there, but I didn't run it, so the param ranges are untested.

5. **Most useful single change**
   - Add an organic texture, such as `bark(pitch:, depth:, wander:, seed:)`, that the strength solver can treat as a smooth surface at its thinnest wall. That would remove the repeated formula, the crossing risk and the skipped check.
