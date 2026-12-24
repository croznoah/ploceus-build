# g02-washer-lever

## Problems

A reviewer passed the design.

## Answer

I didn't open any of the topic docs, only the quick reference in my instructions, so some of this may already be covered there.

**1. Problems**
- **Load on a round face (E0641):** I wrote `load 60 N on wheel.tyre.side(-y)`, copying the pattern `load 150 N on bracket.arm.side(+z)`. The error suggested `wheel.tyre.side`, but said E0642 would refuse that next. It should give the finished line: `load 60 N on wheel.tyre.side toward +y`. I pieced that together from the C0303 message.
- **Thin wall at the drain holes (W0731):** this was my sizing mistake, and the warning was right. Its fix, "its y low side from -13.3 to 16.5 or more", makes no sense for a ring of holes. It should say "use d 3 or smaller, or change the ring radius".
- **Snap strain (N0301):** it seems to treat the C-shaped bush as a straight arm. For the wheel click it first blamed the wheel (about 5%), then the bush "9.5 mm thick" (about 6%). It also gave a 0.36 mm catch where I had set 0.25 mm, without explaining the difference. I relied on a rough hand estimate for opening the C (about 1%) and should have told the user that the tool's figures were higher.
- **Overhang and first-layer flare (N0604, W0755):** both messages were clear, and W0755's fix worked as written.

**2. What would have shown them**
- The digest showed the thin wall, overhang and flare. The section at x=0 also showed the flat overhang.
- No view or line showed snap force, or how the axle sits in the bush's open mouth under load. By my estimate it can sink about 0.3 mm further there, which could make a slight bump. I didn't tell the user that either.

**3. Confusing or missing**
- "moves freely, hits nothing" only covers the ideal position. It doesn't say whether the wheel still clears the frame after using up its end play, so I worked that out by hand.
- The quick reference has no example of a load on a round face, or of a split ring or C-clip.

**4. What I couldn't do**
I knew of no way to check a C-ring's snap force and strain, or to test a joint at the limits of its play. I didn't search the docs for either.

**5. Most helpful single change**
Add a snap check that handles C-rings and reports push-on force, pull-off force and strain. This design depends on its two snaps, and they are the least verified part of it.
