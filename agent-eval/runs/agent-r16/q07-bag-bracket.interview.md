# q07-bag-bracket

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Eye bolt with a nut.** This cost the most time. The catalogue says `hardware M12 eye bolt x1 at part.hole`. I added `nut: lock washer: nut`, and the build drew no nut and didn't say it had ignored those words. W0521 then said "nothing holds them there" and suggested "a post or boss under each hole". It should say: "`nut:` is not used on an eye bolt; model the nut as a part", or it should accept the nut.
    - I got round it with separate reference parts and by changing `hole(M12 clearance)` to `hole(d: 13.5)`. That also turned off the screw check, so I worked out by hand that the shank is long enough.
- **Bend radius.** The sheet skill says `r` is "about `t`". I used 4 mm on 3 mm S235, and W0766 asked for 4.5 mm. The skill should give the minimum by material and thickness.
- **Faces of a `stroke`.** I wrote `body.side(+x)` and got E0514. Its fix, `side(3)`, was right. The sheet skill's bracket line should say how to name the leg faces.
- **Large washer.** The docs offer `washer: [large, nut]`, so I guessed `std.large_washer`, which doesn't exist. E0582 suggested `sae_washer`, a different washer.
- **My own slips.** I gave a `let` and a feature the same name, `eye`, and put two standard parts in one part. E0205 and E0581 explained both clearly.

**2. What would have shown them**
- The front section showed the eye bolt without a nut. The digest hinted at it too: the beam bolts' N0201 says "held by a lock nut and washer", while the eye bolt's just stops after `bracket.eye`. It should say "no nut".
- The bend radius shows only in `makeable` and W0766, not in a render.

**3. Other confusing things**
- The `along_beam` case says "3 loads" but lists two forces. I had written two.
- Each strength check repeats a long FEA text, which helped push the digest "over the budget of 8000".
- "not placed: add `at part.holes`" appears for the eye bolt, washer and nut, although all three are modelled in place.

**4. What I could not do**
- Put a nut and a large washer on an eye bolt in one `hardware` line.
- I found no check for bolts bearing on wood or splitting it, though I didn't search the docs for one. The strength checks hold the bolt holes rigidly, so the beam and bolts are untested.

**5. The one change**
Make `nut:` and `washer:` work on every threaded catalogue item, including eye bolts, with length and spanner room checked. Until then, warn whenever an option is ignored.
