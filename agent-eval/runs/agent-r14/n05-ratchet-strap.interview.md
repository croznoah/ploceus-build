# n05-ratchet-strap

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **Washers and lock nuts:** `ploceus hardware` says "buy it: hardware M10 lock nut x1 at part.hole". I did that, and they were drawn on the wall side, not on the bolt's free end. W0584 then said to "cut a nut trap", which is wrong for a nut on a washer. It should say how to put a nut and washer on the end of a bolt.
   - **E0581:** "a standard part is a whole part: use it as a part's first line". The rule is clear, but the fix shows a Raspberry Pi. It should say "one part per washer or nut", using my line. Seven small parts became six `reference` parts and the bill of materials lists them without sizes.
   - **E0575:** "go up from 0 to 360 at most" didn't name the bad pair. I think it was the repeated angle where one tooth ends and the next starts. It should say "15 appears twice; angles must rise".

2. **What showed it**
   - The side section (`--section x=0 --view right`) showed the misplaced washers and nuts. The N0201 lines listed them but not which side they were on.
   - Nothing in the digest pointed to the repeated angle.

3. **Confusing or missing**
   - N0200 said the M4 screws "go into nothing in the design", while N0201 in the same build said they go "into captive nuts".
   - N0311 gave the lever's range as "-0° to 11°", then "turns back at -47.3°". I couldn't make sense of that.
   - `assembly_order()` passed with the crank going "in from +z (set straight on)", though it goes on from the front. It also didn't say that the axle and pivot bolts must go in before the base is on the wall.
   - W0570 repeated the same collision 12 times, and `render` printed the problems again.
   - The balance note talks about 600 rpm for a hand crank.

4. **What I couldn't do**
   - Have the lever follow the wheel and also be lifted by hand. I tested release and reverse blocking in scratch copies, so the saved file has no release motion and no check that the drum is blocked backwards.
   - I found no check that the lever stays parked, so I worked that out by hand from its centre of mass.

5. **Most useful single change**
   - A bolt stack in one line, such as `hardware M10x50 hex … washer: large nut: lock`. It would place everything on the correct end, check the length and list the sizes. A ratchet joint with a release would be my second choice.
