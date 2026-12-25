# ff09-tape-gun-feeder

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Hopper skirt cutting into the tube:** the overlap warning (W0520) said it "may only come from `housing.seat` failing: fix that first". That was misleading. The skirt really did hit the round tube, whatever the chamfer did. W0570 showed this by naming `auger.screw` against `hopper.skirt`. W0520 should name the two features that overlap and only blame the failed feature if it lies in the overlap.
- **Thumb screws used as locking pins:** the note said "length not checked … much wider than an M4; cut it `hole(M4 …`". The hole was correct for its heat-set insert, so that advice was wrong. It should say "threads into the insert, tip ends 2 mm inside `housing.pin_n`". I worked out the pin engagement by hand.
- **Auger wider than its parameter:** the flight came out 40.36 mm across, not 40, because the outline is square to the helix. The helix docs say it "stands square to the path" but don't warn that a wide, leaning outline then reaches past its nominal diameter.
- **Load on the wrong face:** I miscounted and wrote `side(7)` instead of `side(6)`. That was my mistake.
- **Chute warning (W0731):** it treated the auger room as a bearing because it shares the hinge axis. Nothing bears on that wall, so I accepted the warning.

**2. What would have shown them**
- The y=0 section would show the skirt overlap.
- The digest already showed the auger's size (40.359) and the load direction ("toward +x").
- I never zoomed in on the lock pins. A section through each screw would have shown their engagement.

**3. Other confusing points**
- "keeps 37.1 ml of water standing after a rinse" doesn't say in which position. That matters for a washable part.
- The suggestion to print the hopper on its +z side was right, but "not tried in time" made it look doubtful.
- I found the axis mapping for `along +x` spelled out for boxes. For polygons I inferred it.

**4. What I couldn't write or didn't find**
- A check for the volume an auger moves per turn, or for which way it conveys. I calculated the first and judged the second from a render.
- A check that parts come off in a stated order, for washing. I didn't look specifically for one.

**5. The change that would help most**
Add an auger shape with diameter, pitch, hand and flight lean. It should keep to its stated diameter and report volume per turn and conveying direction.
