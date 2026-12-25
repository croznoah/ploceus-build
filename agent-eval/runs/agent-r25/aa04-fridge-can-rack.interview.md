# aa04-fridge-can-rack

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Jam at the drop (the serious one).** The build said "0 errors, 0 warnings; 10 checks pass" on a rack that jammed after 4–5 cans. Nothing said that motion was untested. A note could say: "10 loose round parts on sloped faces: rolling was not simulated". I only grepped the sims doc for a few words and its headings, so a suitable run may exist that I missed. I wrote my own 2D simulation in C instead.
   - **Nut.** I wrote `nut "joins the halves"`, a guess. E0580's fix line was good and solved it. The hardware examples in my instructions show only `nut: lock`, not a nut in a pocket (`nut: back.nuts`).
   - **Corner radii (E0341).** This was my mistake, and the message was clear.
   - **Pointed windows.** W0753 suggested turning the part or making the hole "10 mm or less". For a rounded corner of a polygon, "use a smaller corner radius" would be clearer.
   - **`fixed` (W0641).** The message was clear, and its `within x` fix worked.

2. **Would a view have shown it?** The `x=0` section showed the last lower can against the back wall with another above it, but not that it would jam. A few frames of the cans moving after the front one is removed would have.

3. **Confusing or missing**
   - `gap(can[1], front.upper)` measured to `front.wall_l`, a different feature from the one I named. I replaced it with arithmetic.
   - One build skipped both strength checks on `back` because the time "went on the other cases". The next build passed them. The message explains this, but "8 checks pass; 2 checks NOT RUN" is easy to misread.
   - N0200 said the screws "go into nothing in the design" while the real cause was the failed nut line.

4. **What I could not do.** I found no way to write "remove can 1, then can 2 must arrive at the stop", repeated until empty. My simulation also copied the dimensions by hand, so it won't follow changes to the design.

   I should also correct my last reply. "Every case I tried" holds for the final kicker size (36 runs), but two other kicker layouts failed 3 of 96 runs.

5. **Most useful change:** a built-in check for feeding loose parts, such as `check feeds(can, to: front.stop, count: 10)`, run over a range of friction and tilt, with pictures of any jam. If one already exists, the build should suggest it when it sees repeated round parts on a ramp.
