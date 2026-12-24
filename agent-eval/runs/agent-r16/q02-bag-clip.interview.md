# q02-bag-clip

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

- **Ridge chamfer over a spline.** E0700 said "a round of 1.9 leaves a wall 0.02 mm thick between ridge.side(2) and ridge_v.start". At 1.6 on a narrower ridge it said the same with 0.01 mm at the other end. My line was a chamfer, not a round, and the ridge was 4.6–5.2 mm wide, so the thin wall made no sense to me. "Use a smaller chamfer" didn't help the first time. What worked was replacing the spline with a corner of large radius, though I changed the edge selection in the same step, so I can't say for certain which one fixed it. If the spline was the cause, the message should say so and suggest that.
- **`loop.top` on a revolve.** E0514 listed the real faces, which was useful. It also said it "may only come from `clip.ridge_v` failing", which was a wrong lead: that revolve simply has no `top`. The outlines doc says the flat end at the very top is "also `top`". It doesn't say that this fails for a ring or a part turn, if that is the rule.
- **`flex_strain` checks.** They passed at first, then were skipped after I added chamfers: "did not finish within its budget (5.0 s, stopped with 0% of the load on)". It suggested `fine: true`. With that on both checks, both were skipped again, and only then did it say to use it on one check at a time. With it on one, the closing check still failed to finish. The first skip should say which features make the mesh heavy.
- **"Too close to the limit to judge by".** This was said of 1.25% against a 2% limit, yet a later run passed on an estimate of 1.23%, reached with 65% of the load on instead of 25%. The message should state the margin or share of load it needs.
- **Rounding shaved the bow.** `r: 1500` on the ridge's peak lowered it by 0.26 mm, about a third of the intended pinch. Nothing pointed that out. A note such as "rounding moved this corner 0.26 mm" would help.

**2. Would a view or digest line have shown it?**

- The lost bow was visible in the digest: the ridge line's y maximum went from 3.1 to 2.84. That is where I caught it.
- The ridge's overhang was shown clearly by N0604, with its area and position.
- Nothing shows the clip closed. I set `open` to 0 in a scratch copy, and the latch fit was then clear in a zoomed top view. That is the undeformed shape turned shut, not a bent one.

**3. Other confusing or missing things**

- "Small details too fine to solve … are left out by the build itself", but `ignore:` is "not `flex_`". So the checks that most needed simplifying couldn't have it.
- "solve what bends as a plain part of its own" means keeping a second model in step by hand.
- `safety_factor` for the latch says "by beam bending" while its note says "FEA". It took me a moment to see that the lower of the two was reported.
- W0553 clears once any `seen:` text is written. The digest does admit "visual match unverified".

**4. What I couldn't write**

- One part that bends from open to closed, with a check that the latch engages and how hard the jaws press on the bag. I estimated the pinch force by hand, and it remains unproven.
- `ignore: [groove, ridge]` on `flex_strain`. Because I couldn't, the final file has no live bending check, only a comment with results from a scratch copy.
- A simple way to turn a finished feature about a point. I wrote an `up(x, y)` function and passed every upper-jaw point through it. There may be a way I missed, as I only searched the placement doc briefly.

**5. Single most useful change**

Allow `ignore:` on `flex_strain`, and have the skip message name the features to ignore. That would have kept both bending checks in the design and saved about three of my eleven tool calls.
