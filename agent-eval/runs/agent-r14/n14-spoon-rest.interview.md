# n14-spoon-rest

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should have said**
   - **Draft on a leaf outline:** E0520 "the draft is too steep for this outline: a tight bend of the spline closes up" gave no location or limit. It should say which point closes up and the steepest angle that works there. It should also suggest a loft between two outlines, which is what worked.
   - **Rounding where the stem groove leaves the body:** this took three failed builds.
     - The fixes led in a circle. One said "round the whole outline in one fillet rather than part of it". I tried that and got "a fillet of 1.5 mm does not fit… smaller sizes tried… do not build either". Separate fillets then gave "not built yet".
     - Another fix suggested `rect(40, 40, r: 4)`, which has nothing to do with a spline outline cut by a sweep.
     - It should say plainly: "a groove running out through a spline side cannot be rounded here; reshape the cut or round the rim first."
   - **Cove fillet:** "no ball fits near (63.98, 6.57, 5.00)" was useful because it gave a place. The largest radius that fits would have made it better.

2. **What would have shown them**
   - The y=0 section showed the solid, heavy stem, and `makeable` gave its thickness (13.1 mm). That check worked well.
   - The zoomed studio view showed the groove's edges best. N0111 also lists the edges still sharp, but only as ranges of coordinates. A render with those edges highlighted would help. Some sharp edges remain in the final design, around the groove and arch, and I should have told the user.
   - No view would have predicted the fillet failures.

3. **Confusing or missing**
   - Searching the docs for "food" and "dishwasher" found only the `dishwasher` heat preset. I found nothing on glaze, food contact or porcelain shrinkage, so that advice came from my general knowledge.
   - `keeps_shape` passed porcelain at "930 °C below its highest temperature", which says nothing about glaze or thermal shock.
   - `looks` accepts whatever I write in `seen:`. The digest does say "visual match unverified", but the warning still clears.
   - `inspire` took an output path in `/tmp`, but the image viewer needs a relative path, so I never saw its picture.
   - W0599 quoted "-shaped" as the look requested, which reads like a parsing slip.

4. **What I wanted to write but couldn't, or didn't find**
   - An outline built from a centreline and a list of widths, then inset for the foot and dish. I generated the points in Python instead, so the leaf's length and width are not parameters. I didn't test whether the language's own lists or `grow:` could have done it.
   - One "soften every edge by about 1 mm" that copes with corners where cuts meet spline sides.

5. **Single most helpful change:** make fillets work where a cut crosses a curved side. Until then, have the error name a workaround that has been tried on that geometry.
