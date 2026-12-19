# n-vibe-toy

## Problems

A reviewer found these problems:
- judge: Body bottom is level with the wheel bottoms (both at z=0) and the wheels are as tall as the body, so the flat base sits on the floor and the bus slides instead of rolling; Axle disc gaps differ by side (1.2 mm on +y, 0.6 mm on -y), not 0.4 mm as intended, so the wheels wobble along the axle

## Answer

**1. What I assumed**

- **Rolling.** I put the body on the bed at z=0 so the print would be supported, and I made the wheels 30 mm to match the 30 mm body height. I did not ask whether the bus would roll once a child set it down. I took "print on the bed" to mean "model it at the bed height", and the skill says that is the intended pose for print-in-place parts. I never considered the other option, which was raising the body above the wheel bottoms. That would have meant the body hangs from the axles while printing, and I assumed that was not allowed. In fact the body could have sat on a thin support or the wheels could have been larger than the body.
- **Disc gaps.** I wrote the head positions by hand with `10.8 + c*2` and did not add up the stack: 0.2 overlap into the body, 0.4 gap, 10 wheel, then the head. The +y head came out at y=29.6, which is 1.2 mm from the wheel. The -y head was placed at the axle end, which gives about 0.6 mm. I wrote "0.4" in the comments and my reply without checking either number. I did not consider deriving the positions from one shared expression.

**2. Did I see them?**

- **Disc gaps.** The digest showed them: the heads at y 29.6..32.6 and -32..-29 against wheels ending at 28.4 and -28.4. I did not subtract those numbers. The build had no check on the head-to-wheel gap, so nothing flagged it. I only checked `gap(body, w1)` and `gap(body, w4)`, which pass because the gap to the body is 0.4 mm. A check like `gap(w1, body) >= 0.3` could not catch a gap that is too large anyway.
- **Rolling.** The renders showed it, but I did not look for it. The front view clearly shows the body bottom and the wheel bottoms both at z=0. The digest gives only z extents. A tipping or rolling check, or a note such as "body bottom is level with wheel bottoms; the body rests on the ground", would have shown it.

**3. What was confusing or missing**

- The skill says "Model them as they print, every part on the bed (z = 0)". I read that as ruling out any ground clearance. It does not say that a rolling toy's body must still be raised above the wheel bottoms.
- The digest says "each stands on the bed or on the other, and nothing flat lies over a thin gap". That reads as a pass and gave me false comfort. It checks printability only, not function.
- The hinge assembly line reported "moves freely, hits nothing". It did not mention that the body would also touch the ground.
- There is no tool to check an axial gap or play. The only check is `gap` between two parts, which looks at the minimum distance, not at how much a part can slide.

**4. Single most useful change**

A "ground contact" note in the digest for anything that is meant to roll or stand. It would say what touches z=0 in the assembled pose. For example: "body, w1, w2, w3, w4 all touch z=0; the body drags." That would have shown the rolling problem straight away. A similar note on play along a hinge axis, saying how far each moving part can slide, would have caught the disc gaps.
