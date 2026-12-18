# h-edit-enclosure

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what led to them**
   - **Ear holes cut the wrong way.** I put the wall-mount holes on `ears.top`, assuming "top" meant the upward face. The rule says "`top` is always the end away from the face a feature was placed on", so for a flange grown out of a side wall it points sideways. I didn't weigh the alternative. I guessed, and the build's first warning (W0514, copy "in the air") caught it.
   - **Doubled hole points.** I then gave explicit points on a two-face feature, so they were multiplied across both faces (W0515). The docs do say this ("every point you write is used on every face"), and I skipped it.
   - **Board fit never verified.** The workflow says to model the board as a `reference` part, but I never did. I judged by hand that the posts and bosses clear a 65 x 45 mm board. The post spacing (board size minus 6 mm) is an assumption, not a datasheet value. I told you that in the first reply, but the fit is still unchecked.
   - **Muddled orientation remark.** My last message said the box mounts "with its back flat against the wall" and then offered to change it to "flat against a wall with the lid facing out". Those are the same arrangement. The flanges sit at the base, so the base goes against the wall and the lid faces out.

2. **Did I see them?**
   - I saw the wrong-face holes only because the build warned me. The digest line `ears.top (facing +x, -x)` flagged it, but I read it as normal.
   - I could not see the missing board fit, because nothing in the build or renders reports a fit to something that isn't modelled.
   - I only looked at the +x flange in the iso render. The −x flange hole is confirmed from the digest alone.
   - The top view shows the M3 floor hole through the lid window, which looks odd. I left it unexamined.

3. **Confusing or missing**
   - **Face naming:** `top` is relative to the placement face, which is easy to misapply to an added feature on a side face. The digest only says "(facing +x, -x)" and doesn't say that `.top` is sideways.
   - **Warning wording:** W0514 says "they are in the air", which didn't point to wrong face orientation as the likely cause.
   - **Note wording:** `go into nothing in the design (as screws into a wall should)` is accurate for the wall holes, but it reads the same for any hole that misses.

4. **Single most useful change**
   - Make the digest print each added feature's face directions in plain words, for example `ears: top = +x, side(+z) = upward face`. Better still, make the W0514 fix text say "this feature's `.top` faces sideways; use `.side(+z)` for the upward face".
