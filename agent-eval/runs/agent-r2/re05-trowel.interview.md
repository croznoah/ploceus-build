# re05-trowel

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**
- **Thin wall at the rim (W0530).** `r: 14` on the hollow's polygon also rounded its two upper corners, which curled the rim inward. The message gave the place and faces but not the cause. It could add: "`r:` rounds all 4 corners of `hollow`; this wall is at the round of point 1."
- **Rim fillet (E0904, then E0700).** E0904 suggested `edges(face, feature)`, which I was already using. What worked was moving the fillet before `grip`, then before `bevel`. It should say: "try this fillet before `grip`". E0700 suggested a smaller radius (0.35 in the render output), but 1 mm worked once reordered.
- **Failed strength check (0.909).** The check line gave the blade peak at (95.7, 13.9, 6.9) and said to deepen the trowel there. The governing layer tension was at (-90.5, 0, 21.9), on the clamped hole's rim, and only the detailed note said so. The check should name that place and say: "this is at the edge of `fixed trowel.hang`; the support may be the cause."
- **Strength check skipped.** The rounded rim made the mesh too big. The skip suggested a chamfer, but the chamfer failed with E0904, which said "a fillet runs on across here". The two messages sent me in a circle.

**2. What would have shown it**
- The right view showed the curled rim clearly.
- No view I used showed the strength problem. A stress render marking the governing point and the supports would have.

**3. Other confusing things**
- "the point (104, 0, 1.8) is 1.8 mm from the nearest part": the point was inside the trowel. It should say so.
- The printer note says "material PLA" (assumed), though the part is PETG.
- The push-free lift case printed "buckling factor 271391085350307200". It should be left out.
- I found no guidance on how much `flat:` an oval needs to print without supports. I worked it out as about 19% of the height.
- I only read parts of the docs, so some answers may be there. I guessed how a loft's axes turn with `along +x`.

**4. What I couldn't do**
- Hold only part of a smooth handle, like a hand does. `fixed` takes whole faces, so I cut the handle in a scratch copy.
- Keep a live strength check with the rounded rim. The delivered file has only a comment with the results, from a copy without that rounding.

**5. The most useful single change**

Let `fixed` and `load` take a region of a face, such as `fixed trowel.grip x -90..-30`, and let strength checks ignore small cosmetic rounds, saying so. That would have kept the strength check in the design.
