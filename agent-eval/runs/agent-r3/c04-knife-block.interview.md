# c04-knife-block

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should have said**
   - **Knives through the drawer front:** in the first three builds, the long handles ran about 5 mm into my drawer mock-up. Nothing warned me. I suspect overlaps between two `reference` parts are skipped on purpose, but the digest doesn't say so. It should say: "knife1 overlaps drawer by 5 mm (both reference, not counted)".
   - **`let` order:** I used `block_l` above the line that defines it. E0206 said "unknown name `block_l`" and "did you mean `block_h` (tried: it builds)?". That fix would have built with the wrong size. It should say: "`block_l` is defined further down; move this line below it".
   - **Strength check:** with `rests` and a downward load, W0640 told me to add `fixed`. I did, and FEA was then skipped for needing "about 569,142 tetrahedra". I removed the load and the check because the load seemed trivial, but I should have told you strength was unproven. The first message should say how to model something that just stands on a surface.
   - **Overlap with the cradles:** W0520 named only `knife1`, though all five handles had the same flat bottom and the same cradle. If it groups repeats, it should say "and 4 more like it".
   - **Dovetail gap:** this was my mistake. I widened the socket sideways by 0.25 mm, which left less across the slanted sides. The `gap` check caught it, but printed "0.15 mm" as failing ">= 0.15". It needs another decimal.

2. **What would have shown them**
   - The side section at `x=-72` showed the handle in the drawer front. I missed it in two builds and caught it on the third. The part ranges showed it too: knife to y -130.4, drawer from y -137.
   - The default bottom view of the block was almost solid black, so the hollows were invisible. The z section and the studio style showed them.

3. **Other confusing things**
   - W0755 offered a fix marked "tried: as written it does not build here, so adapt it". A plain `chamfer edges(body.bottom) 0.4` before the rest's other features weren't involved did work.
   - W0755 also treated a loose example knife as a fit that "binds".
   - The digest was "over the budget of 8000", so the gap notes were cut short.
   - The instructions ask for strength lines on "every part that carries weight", but also say to skip them "where nothing pushes". A drawer tray falls between the two.

4. **What I couldn't write**
   - I found no way to say "this stands on a floor and is pressed down" and get a strength answer.
   - I wanted to grow a dovetail outline by an even clearance. I worked it out by hand and didn't search the docs for an offset, so it may exist.

5. **Most useful single change:** report overlaps between reference parts as a note. Mock-ups are there to prove the fit, so a silent collision between them defeats their purpose.
