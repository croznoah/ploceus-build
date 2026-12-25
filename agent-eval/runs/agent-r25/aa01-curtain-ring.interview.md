# aa01-curtain-ring

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **`neck = fillet edges(lug, hoop.side) 2.5` went wrong silently.** It also seems to have rounded the hoop's rims all the way round, probably because the eye's sides were flush with the hoop's. No message said so. I'd want: "this fillet also took the two hoop rims, 148 mm each; to round only the neck, name the lug's sides".
- **E0520 on the next bevel pointed to the wrong cause.** It said "use a smaller chamfer (smaller sizes tried (0.6, 0.4, 0.25) do not build either)", which contradicts itself. It should name the earlier fillet that used up the space.
- **W0598 (sliver) gave no position.** "Two faces nearly line up" didn't say which, and "11 more like it" didn't say whether that meant per ring or across all 12. I tried six number changes that didn't help. What worked was a real fillet where the lug meets the hoop, and the message could suggest that.
- **E0205 (feature named like a `param`) was clear, but my mistake also caused E0310 errors.** The quick reference doesn't mention the rule.

2. **What would have shown it**
- The side and bottom views did show the oversized rounding. I noticed it looked too big, but only understood it after the next failure.
- A digest line for `neck` listing the edges it took would have settled it. The feature table was shortened to "6 more features built".
- For the sliver, coordinates or an automatic zoomed view would have helped.

3. **Confusing or noisy**
- W0755 called the ring "a close fit" at "0.02 mm from `pole`". It has 10 mm of play and simply hangs there.
- N0303 said the pole "does not stay", although it is a reference part and the design says `mounted on wall`.
- The N0604 print note was repeated for all 12 identical rings, and I filtered most of them out.

4. **What I couldn't write**
- I found no short way to say "make 12 of this part", so I looped 12 parts. My docs search was quick, so I may have missed one.
- I also wanted to say "this ring hangs on that pole" for the strength check. I used `fixed` on the top of the bore, which grips more firmly than a pole does, so the 4.9 safety factor is approximate. I didn't try `rests`.

5. **Most useful single change:** have every fillet and chamfer report the edges it took, with count, length and faces, and warn when it takes edges beyond the junction named.
