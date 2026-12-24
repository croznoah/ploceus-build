# p04-bee-entrance

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Face names on a cut (my wrong guess, then an incomplete message):** I wrote `summer.top` for the "WINTER" label. E0514 listed "floor (faces +z), opening (faces -z)" as valid. I picked `floor`, and E0515 then said that is "where the cut comes out of the part, so there is no face there". E0514 should leave out faces that no longer exist, or say "for the ceiling of this notch use `summer.opening`". The names also mislead: here the "opening" is the closed end. That cost one extra failed build.
   - **`include`:** my test file in `scratch/` used `slot_w` from the included design and got "expected a length, got the words `slot_w`". It should say that params don't come through `include`, and how to reach them. The included load case was lost too: "no load case `squeeze`; the cases are )", which is also a broken sentence.
   - **Weak joint and long bridge:** these were my design errors. The safety factor check and W0752 explained both well.

2. **Would a view or line have shown it?**
   - The digest showed the joint and bridge problems. A render with face names drawn on it would have prevented the label error.
   - No result confirmed the winter fit. My winter picture in the hive came from a partial model whose slot had failed to cut. After fixing that I didn't render it again, and relied on the square section instead. I should have told you that.

3. **Other confusing points**
   - W0570 reported a collision "over its whole 0..90°", but the bar is rolled outside the slot. Its fixes don't include "taken out, turned, put back".
   - `flex_strain` was "not run" in one build and passed in a later one with the design unchanged. The final line should say "run again to finish".
   - I only searched the docs for text and dovetails, so some answers may already be there.

4. **What I couldn't do**
   - I found no way to declare two resting positions and check fit in each without checking the path between them. I used a hinge as a stand-in.
   - I also didn't find a check for fingertip room, so the small grip is my judgement.

5. **Most useful single change:** named positions, such as `position winter { left turned 90 }`, with overlap, gap and opening checks run in each. Many things without tools are removed, turned and refitted.
