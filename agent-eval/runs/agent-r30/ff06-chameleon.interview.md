# ff06-chameleon

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Loft over a tapering path (E0520).** "the path bends tighter near (-10.7, -1.2, -53.8) (radius 3.296 mm) than the outlines reach from it (11.500 mm)". The outline at that spot was only about 2 mm in radius. The check seems to compare the tightest bend with the largest outline anywhere, so I had to split body and tail. It should compare locally, or say "largest outline anywhere on the path". The freeform doc states this rule only for sweeps and rounded path corners.
- **Fillet over a smaller corner round.** I put a 4 mm fillet over a 1.5 mm corner round. The fillet itself was accepted, then all 15 later features failed with "could not rebuild face brow.face: open boundary". The error belongs on `brow`: "this 4 mm round is larger than the 1.5 mm corner it runs round; use less than 1.5 or enlarge the corner". The edges doc says such a fillet is refused, but this one wasn't.
- **Face names of a free cut.** I guessed `grip.top` and `grip.bottom`; the only names were `floor` and `opening`. After I split the cut in two, `sole_top.floor` didn't exist, but `sole_low.floor` did. The error called `opening` "the cut's closed end", which contradicts its name. The closed end should always be `floor`.
- **Mouth groove sliver (W0598).** The fix said to move a face by 0.05 mm. Moving the groove sideways twice didn't help. What cleared it was starting the cutter 1 mm above the face. I think the cause was the cutter's top lying in the same plane as `head.top`; the message should name that.
- **Eye cone (E0520).** "this case is not built yet… Leave this feature out". An ellipsoid worked, so it could suggest one.

**2. Would a view or digest line have shown it?**
- The front render showed the failed parts missing, but not why.
- For the fillet, a check on the `brow` line would have caught it. The render of the head alone looked fine.
- For face names, listing each cut's faces in the digest would have saved two builds.
- The sliver wasn't visible in the zoomed view; only W0598 showed it.

**3. Other confusing things**
- The fillet failure repeated nearly the same error 15 times. One error plus "14 later features not tried" would do.
- "may only come from `chameleon.body` failing" pointed at `body`, but the fault was in `brow`.
- `path(..., smooth: true)` appears in the freeform doc only inside the guide rail example. I inferred that it works for `along:`.
- The digest says "stays on `shelf` as modelled, settling 0.28 mm", but not how it settles or how much pull would dislodge it.

**4. What I couldn't write**
- One tapered loft for body and tail together.
- A rounded end on a loft. I added spheres instead.
- A rounded corner next to a spline run, which the docs say isn't possible.
- A simple way to join two point lists. I used an `if` inside a `for`, and didn't search the docs for another way.

**5. The single most useful change**
Check the solid after each feature and report the failure on the line that caused it, with the numbers that conflict. That would have turned the 15-error build into one clear message.
