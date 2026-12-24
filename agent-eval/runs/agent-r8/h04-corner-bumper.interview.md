# h04-corner-bumper

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Softness couldn't be checked on the real part.** `flex` at full height "did not finish within its budget (5.0 s, stopped with 0% of the load on)". The advice to add `fine: true` then used up the 90 s CPU limit and killed the build. I cut an 8 mm slice in scratch files instead, so the saved design has loads and a comment but no softness check. The message should say "this section is the same all the way up: solve a slice", or the tool should do that itself.
- **Ribs too soft, then rings too stiff.** My first ribs folded in my own Python beam model. That model then made the rings look about four times too soft, because I ignored where they fuse into the walls. That was my modelling error, but I only needed the model because `flex` was too slow. The docs have no worked TPU cushion with typical wall sizes.
- **Pull-off strength.** `safety_factor` with `rests` was skipped, and one reason given was a busy machine. I tested simplified copies in a scratch file, and the first tab was weak. That result isn't in the saved design either.
- **Chamfer.** E0904 first said "`0.6` (tried: it builds)". I changed the ring size as well, and then 0.6 failed. The useful fix would have been "chamfer before the cut and the rings".
- **Small syntax errors.** `tube` takes `od:`, but `cylinder` takes `d:`. The quick reference lists `tube` with no arguments. The error's fix was right.

**2. Would a view have shown it?**
Not the softness: the renders looked fine. A force against squash curve in the digest would have. The pull-off weakness needed a solved result; the `structural:` note only gave a bound, "safety factor at most…".

**3. Confusing or missing**
- "flex is 2.18 mm" is the largest movement anywhere, not the squash under the load. I had to work out which from the coordinates.
- "keeps 58 ml of water standing" is wrong for this part: the cells are open at both ends.
- `check flex(bumper) <= 5 mm` is documented, but not how long it takes or what size of part it suits.
- I found no printed value for TPU stiffness. I guessed it from pass/fail checks.
- `body.side(4)` worked for the rounded corner, but I guessed the number.

**4. What I couldn't write**
- "Squash between 2 and 6 mm at 100 N, and don't bottom out at 300 N", checked on every build.
- A hip as a soft, rounded thing pressing on the corner. I used an even force on a face.

**5. The one change**
Let `flex` solve a slice automatically when a part has the same section along its height, and report force against squash at the loaded face.
