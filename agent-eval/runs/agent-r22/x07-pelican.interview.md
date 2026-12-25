# x07-pelican

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Wing loft lay flat.** I wrote `ellipse(38, 14)` along a horizontal spline and the wings came out like shelves. The freeform doc gives the outline's x direction only for a path leaving a face "straight out". It should say which way outline x and y point on a level path, and the digest should print it, e.g. "outline x = world y at the start".
- **Beak tip fillet.** At 1.5 mm it said "no ball fits… use a smaller fillet". At 0.6 mm it said "the blend surface needs too many cross-sections", again with "use a smaller fillet". The second reads like a kernel limit, so that advice looks doubtful. It should say whether any size works, or "leave this edge sharp".
- **`fixed pelican.flat`.** E0641 said the face was removed by a later feature and might only come from the failed fillet. I removed the fillet and changed the face name in the same step, so I don't know if that hint was right. Naming the faces now on the underside would have settled it.
- **Strength check skipped.** FEA needed "about 347,294 tetrahedra", over its 5 s budget. The message did suggest a stand-in, and that worked. The strength guidance should warn that organic hollow shapes may not solve.
- **Chamfer under the beak band.** This error was good: it gave the point where the edge bent too tightly, so I blunted the tip first and it worked.

**2. What would have shown them**
- The studio front and top views showed the flat wings at once. The digest's y range (±50.57) also hinted at it.
- The first render showed a bucket with a duck behind it. No digest line would say that.
- The y=0 section showed the back wall and neck gap well.
- The second build's single wing showed in the top view. That was my mistake: I wrote only the left one.

**3. Confusing or missing**
- `inspire "pelican"` returned two phone stands with no note that nothing matched. It should say "no match".
- Support needs were only notes until I added `print: -z`, then became W0750 and W0751. The note does explain this, but it came late for me.
- W0750's fix was a post "not tried in time, so build it to check". I didn't try it; I accepted the warning, as that spot is in the gap that needs support anyway.
- The digest was cut at 8000 characters, partly by long loft lines repeating "spline outline through 8 points".

**4. What I wanted but couldn't do, or found no way to do**
- Offset a loft inward by an even wall. I didn't try `shell`; I shrank each outline by hand, so the wall thickness is only approximate.
- Round the thin end of a loft.
- Colour the beak differently within one part. I didn't search the docs for this.

**5. Single most helpful change**
Add a worked animal example to the sculpt or freeform doc: a hollow body, wings lofted along a level path with the outline directions drawn, and a rounded thin tip. The tortoise covers only joined ellipsoids.
