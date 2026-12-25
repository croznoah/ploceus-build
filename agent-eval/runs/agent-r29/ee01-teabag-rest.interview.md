# ee01-teabag-rest

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should have said**
- **Shell on the leaf (E0520):** the message said the wall was "thicker than blade.side curves near (54.6, 0, 0)", at radius 2.438 mm. My wall was 2.4 mm, so its own first fix, "make the walls thinner than 2.438 mm", was already met. It also said smaller walls "do not build either", so the real cause stayed unclear. It should say: "shell cannot offset this tip; cut a second, smaller loft instead." That is what worked.
- **Rounding the stem where it meets the blade (E0904):** the message explained the corner well, but not the fix I used: build and round the stem first, then add the blade.
- **Rounding the swept stem's end (E0904):** the freeform doc recommends `ellipse(…, flat: …)` for grips. I found no warning in the part I read that its flat's corners stop the end being rounded. The advice to "list the point inside that `spline(…)`" doesn't apply, because I had written an ellipse.
- **Fillets at other sizes:** the stem and rim roundings failed only at some param extremes. The normal build doesn't mention this. The rim still fails at 150 × 76 × 12 mm with a 2 mm wall.

**2. What would have shown them**
- The errors showed the build failures; a render wasn't needed.
- The swept stem's underside rose about 0.5 mm off the table in the middle. The support note hinted at it ("z 0..0.5"), and the y=0 section showed it faintly. A plain "stem is 0.5 mm off the table" would be clearer.
- Nothing in the default build shows the failures at other sizes.

**3. Other confusing points**
- W0510, "does not change the part", appeared for the veins only because the bowl had failed. It did say "may only come from `dish.bowl` failing", but could be held back until that is fixed.
- `looks(… seen:)` accepts any text. I wrote mine in the same command as the last stem change, before seeing that render. The later picture matched, but the tool couldn't know that. It does say "visual match unverified".

**4. What I couldn't write**
- An inward offset of a spline outline. The outlines doc says `grow:` is "not splines", so I scaled the leaf with hand-picked factors (1.7 and 1.25). The wall is therefore only roughly even.
- A fillet that shrinks to the largest size that fits.

**5. The one change that would help most**
Support inward offsets of spline outlines, for `grow:` and `shell`, including at tight tips. That would make organic dishes and trays simple. Next would be an automatic build at the param extremes. I didn't try `ploceus sweep` for this; I edited copies with a script instead.
