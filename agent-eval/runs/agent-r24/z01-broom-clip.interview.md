# z01-broom-clip

## Problems

A reviewer passed the design.

## Answer

1. Problems, in order:
- **`side(end)` on a stroke.** I wrote `clip.lip_r.side(end)` because the quick reference says "Its end faces are `side(start)`, `side(end)`". With `round: true` there is no such face, and I got E0641. The error was good: it listed the real faces. The reference should add: "with `round: true` the ends are `round(n)`". The suggested `side(1)` was a flank, not the end, and the list doesn't say which `round(n)` is which end.
- **W0755 (elephant foot).** The first message said to chamfer the bottom edges, "not tried in time". I did a version of that, wider than suggested. The next message said a chamfer "does not clear it". It also said to widen the gap, although I had already accepted the overlap as a deliberate grip. It should stay quiet, or say "accept this", where the W0520 overlap is accepted.
- **Strain jumped from 1.5% to 6.85%.** This came after the 0.5 mm chamfer, along with a thinner arm and tighter bore. I took it for a mesh artefact at the lip junction, but never proved it. The message only said "make the bending arm longer or thinner, or round its root". It should say if the peak sits on a tiny face or sharp corner, as the safety factor note does ("a spike at a sharp inside corner").
- **`neck` fillet.** I asked for `edges(ring.side, lip_r)` and got 8 edges, 6 of them on the flat end outlines. I don't know why. The digest reported it, but not as a warning.

2. For the fillet, yes: the digest line "fillet 2 on 8 edges (6 along `plate`…)" and the zoomed top view both showed it. For the strain, the digest gave the peak's coordinates, but I never rendered a stress picture or looked for one. The face names were in the error itself.

3. Other confusing points:
- `flex_strain` was skipped in one build ("did not finish within its budget"), then the render command right after reported 6 checks passing. A skip that a rerun clears should say so.
- The flex result gives two forces: "85.2 N" in the check and "74.282 N" under loads. The difference isn't explained there.

4. I wanted to check grip: how hard the sprung arms hold the handle, and what weight it carries before slipping. I didn't find a check for that, though I didn't search the docs thoroughly. The 1.5 kg I gave you was a hand estimate. I also wanted to push the handle in and read the insertion force. Instead I moved one arm sideways, and the 60 N limit was my own choice.

5. A snap-fit check that takes the clip and the round bar, and reports insertion force, strain and holding force. It would replace my hand-made load and estimate, and could treat the intended overlap as intended.
