# d06-tool-rail

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the message or doc should have said**
   - **`%` (E0003):** the fix was "remove it", which would leave a broken expression. It should say there is no remainder operator and suggest listing the values: `for i, y in [a, b, a, b]`.
   - **Unnamed feature in a part's `for` loop (E0101):** the message was correct. The quick reference should show `name = add polygon(…) at [for x in …]` for repeated ribs.
   - **`through shelf` (E0503):** this was my guess, and the message was clear.
   - **`rail.shelf.side(+z)` (E0641):** I copied the pattern from the quick reference's `load 2 kg on bracket.arm.side(+z)`. The fix suggested `side(-y)`, the front face, which builds but loads the wrong direction. It should have suggested `.top`.
   - **Face ownership (E0641):** `shelf.top` was "cut away, or it ran out of the part", and later so was `plate.side(+y)`. Both faces had merged flush into another feature. It should say "this face is now part of `rail.plate.top`".
   - **Pliers "locked together" (W0577):** they looked free to lift straight out. Raising the ghost 0.3 mm cleared it, so I suspect the 0.03 mm gap, but I didn't prove that. It should name the blocking faces and the gap.
   - **`rests` on the wall:** the strength check ran out of time and was skipped, so I removed the wall contact. The message should suggest a workaround.
   - **Safety factor:** the check reported 5.64 from the 3 kg case, while the 100 N case gave 12.9. The two were judged by different stresses, and neither had settled. A plain "pass" hides that.

2. **Would a view or line have shown it?**
   - The x=78 section showed the doubled chamfer, and N0604 measured it.
   - The N0600 notes exposed the odd safety factors, but only when I asked for them.
   - A picture coloured by face owner would have shown the merged faces. A stress picture would have helped too.

3. **Other confusing points**
   - `rim = chamfer shelf.top.edges` also chamfered the hole edges. The reference hints at this ("skips holes"), but I missed it.
   - W0755 said "the fit binds" about a handle that only overhangs the edge.
   - N0604 recommends printing on `-x` without mentioning what supports that would need.
   - I mostly guessed syntax and only grepped one topic doc, so some of these errors are mine.

4. **What I couldn't write or do**
   - A remainder operator for alternating rows.
   - Wall contact that solves within the time limit.
   - A load on "the upper surface", whichever feature owns it.

5. **Most helpful single change:** make face names survive merging, so `shelf.top` still works when another feature shares that surface. If that's too hard, have the error name the new owner.
