# j02-switch-guard

## Problems

A reviewer passed the design.

## Answer

The design went smoothly: two builds, no errors and one warning. I didn't open any docs topics, so I can only judge the quick reference and the tool output.

**1. Problems**
- **W0548 (switch 1.5 mm above the guard's floor):** I had left even play all round the plate. The warning was right and useful, but its wording assumes the switch rests on the guard. Here the switch is fixed to the wall and marked `fixed`, and the guard is the part being placed. It could add: "if `switch` is held by the wall, say so with …", or "move the guard up to it".
- **Tape:** the quick reference shows `fixed` for screws and says nothing about adhesive. `fixed guard.body.side(+y)` treats the tape as a perfect bond, so the safety factor of about 4 leaves out what may be the weakest link. The structural note should say "the hold itself is not checked".

**2. Would a view have shown it?**
- **Gap:** yes. The `--section x=0 --view right` render showed it faintly, and the digest line `switch to guard 1.5 mm at the closest` gave the number.
- **Tape:** no view or digest line showed that its grip was unchecked.

**3. Confusing or missing**
- "fine FEA: the quick one could not answer" doesn't say why, or whether I should act.
- N0604 says "needs no support", then suggests `print: +x` for strength, without saying whether that way up would need supports.
- N0604 also says a part loaded across its layers is "about half as strong", while the check says "yield … in the peak's direction". I couldn't tell whether the factor of 4 already includes that weakness. I should have mentioned this in my reply.
- Some notes were cut off mid-sentence with "[more: --detail all]", including the one about when mesh refinement stopped.
- In the front view, the axis label was drawn over the part and was hard to read.

**4. What I couldn't express**
- I saw no way to check the main need: an adult's fingers reach the rocker from above, and a toddler's don't. I worked out the 35 mm and 60 mm by hand.
- I also saw no tape joint with an area and a peel or shear limit. Either may exist in docs I didn't read.

**5. Most helpful single change**
A hand-reach check, such as `check reaches(adult_finger, switch.rocker, from: +z)`, with a child-sized version that must fail. Every check here could pass on a guard that nobody can use, or that a toddler can defeat.
