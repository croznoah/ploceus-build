# c02-hose-clip

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Lips offset from the arm ends.** I took `round: true` to add caps beyond the end points. In fact the rounded end stops at the point. The outlines doc only says "`round: true` rounds both ends". It should say: "the round lies inside the line's length; to centre it on a point, extend the line by w/2."
- **Fillet failed with E0904.** I wrote `fillet edges(ring, base) 2` after the lips. The message blamed a corner at `lip_r`, far from the joint I meant, and suggested "`edges(face, feature)`". It should list the edges selected and suggest `edges(ring.side, base.side(-y))`.
- **Slits at the root.** `edges(ring, base.side(-y))` built with 0 warnings but left thin slits in the base. The digest only said "fillet 2 on 6 edges (4 along `base`, 2 along `ring`...)". This deserved a warning: "4 of these edges lie on the flat end faces; did you mean `ring.side`?"
- **Strength check skipped twice.** The first skip blamed small facets at `head.side` and `screw.countersink`, the second blamed `root.end`. The second was a useful clue to the slits, but it read as a meshing limit, not bad geometry. I fixed the fillet and added `fine: true` in one edit, so I can't say which one made it run.
- **Snap-in load.** I found no documented way to say "open the arms by 1.25 mm". I guessed forces and compared deflections. The final 32 N gives 1.05 mm at the lip, less than a rigid hose needs.

**2. What would have shown them**
- The top view and the z=10 section showed both the lip offset and the slits. The lip's x range in the digest (9.25 instead of 8.5) also showed the offset, but only if you worked out the expected value.
- No picture showed the weak back. The FEA line did, with the peak's position.

**3. Other confusing points**
- "safety factor at most 44999987876984" is meaningless and should be left out.
- The yield used changed from 30.7 to 45 MPa between builds as the peak moved. "in the peak's direction" hints at why, but it was easy to miss.
- One failure advised printing on its side with `print: -x`, while N0604 said the load paths run "the strong way". N0604 seems to cover only the path to `clip.bore`, and should say so.

**4. What I wanted to write**
- An outline with true arcs, so the whole C could be one profile. I found no arc in the outlines doc.
- A prescribed displacement, or a snap-in check for a round object pushed into a clip. `snap_strain` is described only for `snap_hook`.

**5. Most helpful single change**
Add a snap-in check for C-clips, such as `check snaps_in(hose, clip)`. It would push the reference part through the mouth and report arm opening, force and strain. That would replace my guessed load, the least certain part of this design.
