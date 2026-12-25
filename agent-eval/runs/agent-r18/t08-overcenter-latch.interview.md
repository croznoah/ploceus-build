# t08-overcenter-latch

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Snap reported as a crash.** W0720 said "move `lever` out of the other's path" or limit its range, but the collision was the snap itself. It should add: "if this is a snap, mark the tongue `soft` or accept this". The assembly skill does describe `soft` for detent arms, but as a separate part; my tongues were part of the base plate.
- **Link strength model.** I put `fixed` on a pin hole, which also stops it turning. The link was solved as a cantilever and showed 2.31 mm of deflection. The note should say "this hole cannot turn here; a real pin lets it". I kept the result as probably conservative, without proving it, and didn't tell you.
- **Unused params.** In my first version `draw` and `grab` drove nothing, and I saw no warning. It should say "param `grab` is never used". `draw` still only feeds a check: changing it does not resize the latch.
- **Nut pocket overhang.** W0751 suggested a chamfer or a steeper face. For a hex pocket, "add `spin 30`" is the useful fix.

**2. What would have shown them**
- The `mechanism:` note showed the pull was short: 3.53 mm at 80°. It was the most useful line.
- W0520 caught the prong touching the ridges when shut. A zoomed section through the detent would also have shown it, but I didn't render one.
- The link's `structural:` note showed the odd deflection, but nothing flagged it.
- I noticed the unused params only by rereading the file.

**3. Confusing or missing**
- W0599 called a latch "a figure" because of names like `ears` and `cheeks`.
- "time ran out with 90% of the load on" appeared beside a pass. A later build completed that check.
- The mechanism note gave the lid dipping 0.18 mm into the box, but I saw no overlap warning and don't know why.
- Long doc reads and check lists came back with "…truncated…", so I missed parts of both.

**4. What I couldn't write**
- A hook that pulls on a bar, then lets go. I found no contact joint for this, so I used a closed loop plus a scratch file for the open state.
- Gap checks against the bought screws. The docs say these checks do not see hardware, so I modelled the bar again.
- A check for over-centre holding force or shaking. My release force is a hand calculation.

**5. Best single change**
Add a one-way contact joint, such as `link hooks keeper.bar`, that pulls, releases and reports the force along the travel. A worked draw-latch example would help too: searching for `latch` found none.
