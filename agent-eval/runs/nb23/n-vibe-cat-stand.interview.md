# n-vibe-cat-stand

## Problems

A reviewer found these problems:
- judge: Cable tunnel runs flat into the slot floor right where the phone rests; there is only about 3 mm below the phone's bottom, so no plug can go up into its port. The claim that the cable reaches the port is false.; Cat only weakly recognisable: a rectangular block with squat cone ears at the front corners and a thin straight rod tail.; Body hides the bottom 30 mm of the phone and the ears block the l

## Answer

**1. What I assumed**

- **Cable tunnel.** I assumed that a tunnel opening into the slot floor meant the cable could reach the phone's port. I never worked out where the port sits. The phone's bottom edge rests on the slot floor, and the tunnel is about 8 mm tall at z 9–17, so a plug body of roughly 10 mm or more has no room to go up into the port. I considered a vertical hole under the phone, then dropped it because the cat sits on a desk. I also never weighed a port notch cut through the slot's front wall. I only chose the tunnel to clear a min-wall failure. The warning W0549 told me no port was modelled, and I did not add one, so `plugs_in` could not test it. My reply said I couldn't verify the port, but it also stated that the cable goes through to the port. That statement went further than what I had checked.
- **Cat recognisability.** I assumed that cone ears, eyes, a nose and whisker grooves on a box would read as a cat. I knew the body was a plain rounded block and moved on once the checks passed. I did not consider a real head shape, a sitting profile or a curved tail. I also treated `check looks(...)` as a note to myself and never judged the picture against it. The picture showed a box with two squat cones and a straight rod.
- **Hidden phone and blocked screen.** I assumed a 42 mm tall body was a fine base. I didn't compute how much of the phone it covers. The slot is 30 mm deep, so about 30 mm of the phone's bottom is hidden. I put the ears at the phone's lower corners without checking whether they cover the screen. I did mention in my reply that the ears cover a bit of the screen edge, but I did not fix it.

**2. Did I see it?**

- I did not look at these, even though the renders showed them. The front view shows the cones overlapping the phone ghost. The right view shows how small the tunnel is under the phone. A section cut at x=0 would have shown the tunnel against the phone's bottom edge. I never ran one.
- The digest never flagged these problems. It reported `cable … also opens through slot.floor` and passing checks, which read as success.

**3. What was confusing or missing**

- The `tilt` description is "Something standing in a tilted slot leans the opposite way to the cut's `toward`". It was easy to get wrong, and I had to confirm it from the render.
- The "Round last" and `fillet outside` guidance sent me to `fillet outside 1.5`. That failed on bottom edges and the tail with a "not built yet" error. I only found out by building.
- `cone(d: …)` gave an error. That was fine, because the message was clear.
- The cable and plug requirement is only a warning (W0549). It does not say that a cable path needs a clear volume below or beside the phone's port.
- The workflow says to judge each look against the views. Nothing forces that. The build counts a look as unjudged, but I could still finish without judging it.

**4. Single change**

Make an unjudged `looks(...)` check, or a reference part with a socket but no `plugs_in` check, a failing item rather than a warning. A related change: when a reference device has a known port position, the stand should check the plug's approach volume automatically. That would have stopped me claiming the cable reaches the port.
