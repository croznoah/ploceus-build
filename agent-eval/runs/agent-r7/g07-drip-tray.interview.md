# g07-drip-tray

## Problems

A reviewer passed the design.

## Answer

1. **Problems and their messages**
   - **Deck strength never answered (C0303, C0301).** This was the biggest one. The skip suggested `ignore: [air]`. I did that on a stand-in deck, and it still refused: "about 141,393 tetrahedra". Yet `deflection` ran on that same stand-in with 92,423, and its N0600 note printed "safety factor 16.7" while the safety check said "not proven". It should reuse that result, marked as rough, and only suggest `ignore` if that gets under the limit.
   - **Naming the deck's support (E0641).** `deck.rim.bottom` had merged with the plate. The fix offered `within`, but the examples I saw use straight x/y/z ranges, and this seat is a ring. I put a 0.2 mm step in the real deck just to get a face I could name. The message should offer a ring-shaped stretch.
   - **Float weight.** `mass(bob) + mass(rod)` was skipped with a clear reason, but the docs summary doesn't mention the limit. I used fixed limits of 8.1 g and 4.4 g, which don't follow `float_d` or `draft`. That is a weakness in my file.
   - **Bad parameter range.** I first allowed pot floors down to 95 mm, where the float would hit the column. I found that by hand; the builds I ran, all at 115 mm, said nothing about it.

2. **Would a view or line have shown it?**
   - Strength: yes, the stand-in's N0600 line.
   - Range: a render or build at 95 mm probably would have. I only tried 105 and 140.
   - Float: no view or line gives its floating depth.
   - The float overlapping the reservoir was caught well by W0520 and W0570.

3. **Other confusion**
   - `^` isn't supported. The error was clear, but the quick reference doesn't say so.
   - "0 errors, 0 warnings" reads like success even with 2 checks not run, though the same line does say so.
   - `water_held(tub)` gives 358 ml for the empty reservoir, not the usable amount with the float and column in place.
   - I only searched a few docs, so I can't judge the rest.

4. **What I couldn't write**
   - A check that the float floats, how deep and how upright.
   - A sum of masses, or a limit on a ring-shaped area.
   - Water capacity with other parts inside.

5. **Most helpful single change:** make strength checks always give an answer for thin, perforated plates, even a coarse one with a stated error margin. A float check comes second.
