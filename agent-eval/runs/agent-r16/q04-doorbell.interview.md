# q04-doorbell

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Countersink on the wrong side.** I put `hole(M4 countersunk)` on `body.side(1)`, the wall face, so the screw heads faced the wall. That was my mistake: the shapes doc says "A countersink or counterbore is cut on the face the hole is placed on." The build still ended "0 errors, 0 warnings". N0200 did hint at it: "first bite into `doorbell` 8.205 mm below the hole's face". It could say: "these screws are driven from the face that `rests` on the wall; put the hole on the opposite face".
   - **W0527 on a sunk screw head.** "only 0.28 mm of material is left around screw hole `wall_holes` (to the part's edge or another hole)". As I read the section, that 0.28 mm is the ledge between the countersink and its own coaxial head pocket. With a 9.4 mm pocket, equal to the countersink, it still warned, at 0.75 mm. I didn't trace what it measured there. The fix text ("a larger pad or boss, or move the hole") doesn't fit this case. It should ignore a coaxial pocket the hole starts from, or name the feature it measured to. I accepted the warning.

2. **Would a view have shown it?** Yes for the countersink. The `--section z=14` top view showed it plainly, and so did the digest line "screw heads on the +y side, screws pointing -y". For W0527, the zoomed section showed the ledge.

3. **Other confusing things**
   - The `wall_holes` digest line said where the heads were, but nothing marked it as suspicious.
   - `--section z=14` with the default four views gave two nearly useless panels (front and right). I had to ask for `--view top`.
   - The doorbell reference has no screws of its own, and I didn't model any. So nothing checked that a real screw fits the 10 mm blind hole; I could only say so in the reply.

4. **What I couldn't write directly**
   I knew of no single feature for "countersunk hole, head sunk to this depth below a slanted face, axis square to another face". I used a pocket plus a hole on `head.opening`. I didn't search the docs for one, so it may exist.

5. **Single most useful change**
   Warn when a screw's head side lies against the wall or a `rests` face. That was the one real design error here, and the build passed it clean.
