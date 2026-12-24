# g01-curtain-ring

## Problems

A reviewer passed the design.

## Answer

1. **Problems:** There were none in the build: it passed first time with 0 errors and 0 warnings. I didn't open any docs, so I can't judge the topic files. Three results were unclear:
   - **Drop note:** "`pole`, let go where it is modelled, does not stay: it moves 9.9 mm". The pole is the fixed support and the ring hangs from it, so this is backwards. I hadn't marked the pole `fixed`, and the note should suggest that: "if `pole` is held by the wall, write `part pole reference fixed`". `mounted on wall` didn't prevent it, and the quick reference doesn't say which part it holds.
   - **Strength result:** "the quick one could not answer" doesn't say why, or whether the result is less reliable. "stopped refining at 81108 tets" raises the same doubt, and the rest of that note was cut off. It should say plainly whether the result has converged.
   - **Support area:** I guessed the contact patch (the top 1 mm of the bore), and the safety factor depends on it. Nothing commented on whether that was realistic.

2. **Would a view have shown them?** The drop note itself showed that the pole wasn't held. The front view showed the ring hanging correctly. No view shows the load and support areas unless I ask for one, and I didn't check whether one exists. Nothing tested a real hook in the eye either; I only gave its limits in words.

3. **Confusing or missing:**
   - The quick reference shows `within x 80..100` only with plain numbers. I guessed that expressions work there, and they do.
   - The strength numbers assume solid plastic, while the material note assumes "2 walls... 15% infill". My "at least 4 walls" advice was a rule of thumb, not a calculated result.

4. **What I couldn't write:**
   - I knew of no way to say "make 12", so the count is only in the design's description and the bill of materials says just "make ring". A quantity setting may exist, but I didn't search for one.
   - Through-cuts along y needed a hand-written overshoot (`h: width + 2`, `y: width/2 + 1`). `cut hole(d: …) on` a face with `through` might have been neater, but I didn't try it.

5. **Most helpful single change:** Add a short "hangs from a pole or hook" example to the quick reference. It should show the fixed pole, a realistic contact patch, the load and the quantity to print.
