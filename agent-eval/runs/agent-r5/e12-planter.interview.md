# e12-planter

## Problems

A reviewer passed the design.

## Answer

1. **Problems and their messages**
   - **Leaking spout (first build):** my window cut went through the spout's outer wall. The build said "0 errors, 0 warnings", and only my own `water_held` check failed, at 100 ml. It gave the pool's extent but not the leak. It should say "leaks at (x, y, z), through `window`".
   - **Face names:** I guessed `pot.body.side(+x)` and `pot.soil.floor` on revolves, and both failed (E0641). The second error usefully listed the faces. The first only offered "did you mean `pot.body.side(2)` (not tried in time...)", but I needed `side(4)`. It should list every face with its position and direction.
   - **Strength:** `safety_factor` was skipped on both parts because meshing exceeded "the 5 s fine budget". I removed the loads and checks and used a hand estimate, so strength is unproven. The message should offer a workable simplification or a longer run.
   - **Lip fillet on the hex spout (E0904):** the fix says "give the outline's corners a radius", but that corner already had one. It should say that this kind of loft can't be filleted there. I dropped the fillet.
   - **Pot not seated:** it sat slightly above its seat. N0300 and N0110 showed this, but only as notes.

2. **What would have shown them**
   - **Leak:** the x=0 section showed it clearly. "2 holes or loops through" was a hint in the digest, but easy to miss.
   - **Seat gap:** the 0.35 mm line in N0110 showed it.
   - **Face names:** a render with faces labelled would have helped. I didn't look for one in the docs.

3. **Other confusing things**
   - N0702 said the hex reservoir "overflows at (-53.7, 4.5, 52) off the part", which is on the side wall. By design it should overflow at the front spout lip, also at z 52.
   - `--detail pot.body` printed what looked like the whole digest.
   - The zoomed section drew striped hatching where the pot touches its seat. I couldn't tell contact from overlap by looking.

4. **What I couldn't write**
   - I found no `r:` for `hex` in the docs I read, so I repeated a long six-point polygon formula for every loft level. I wanted a rounded hex, or a reusable outline such as `hexo(a, r)`. I didn't test whether a `let` can hold an outline.
   - I also wanted a "constant wall" version of a loft, instead of working out each inner outline by hand.

5. **Most helpful single change:** warn by default when a cut breaks through a wall it wasn't aimed at, naming the cut, the wall and the point. My worst mistake got through with zero warnings, and a design without a water check would have hidden it.
