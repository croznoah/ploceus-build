# z02-napkin-ring

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Wrong face name (E0514), the only build error.** I wrote `body.side` on a `tube`, but its outer face is `outside`. The quick reference mentions "a cylinder's `.side`" and says nothing about tubes. The wrapped-text example I found in `ploceus-sculpt` also uses `body.side`. I only searched the docs and didn't open the full shapes table, so it may be listed there. The quick reference should say: "a tube's faces are `outside`, `bore`, `top`, `bottom`". The error itself was excellent: it named the right face and said "tried: it builds".
   - **Row too long for the bed.** My first spacing made the row about 226 mm, over a 220 mm bed. I worked that out myself. `fits_bed(ring[1], …)` passed because it checks one part, and nothing mentioned the set. A note could say: "all parts as laid out: 226 x 46 mm, wider than the 220 mm bed".

2. **What would have shown them**
   - The face name: no view was needed, the error was enough.
   - The row: the digest gives each part's x range (-113 to 113 across the set), but no overall size. One "whole design" line would have shown it.

3. **Other confusing points**
   - I guessed that `angle: -90` is the front. The example I saw only had `angle: 0`. The digest shortened the position to "at …", so I confirmed it from the y range and the render.
   - "min_wall(ring1) is 2.982 mm" for a 3 mm wall, measured at the rounded edge, is unexplained.
   - `render` repeated the build error, then printed long "Form (advisory)" text for each view. It covered rings 1 to 3 and left out ring 4 without saying so.
   - In the front studio render, the letters have low contrast. I also think there are faint darker patches near the sides of some rings. I didn't look into them or mention them earlier, and I don't know whether they are shading artefacts.

4. **What I couldn't do:** nothing was blocked. I didn't find a way to check that a whole set fits the bed together, but I didn't search for one.

5. **Most useful single change:** let `.side` work as another name for a tube's `outside`, as it does for a cylinder. That would have avoided the only failed build.
