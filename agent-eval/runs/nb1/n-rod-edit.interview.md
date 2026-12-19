# n-rod-edit

## Problems

A reviewer found these problems:
- judge: The slot in the ring is cut along z, which points out from the wall; with +y up when mounted, it faces sideways, so the rod cannot be lifted out from above (request 2 not met).; The designer's figure of 43 mm for the ring's bottom off the wall is wrong: the ring starts at 45.5 mm and the rod's underside is at about 48 mm.

## Answer

1. **What I assumed.**
   - **Slot direction:** I treated +z as "up" because the views draw z upward and the digest talks about "height". The header comment said "The plate's bottom (z = 0) sits flat on the wall; +y is up", so z points out from the wall. I read that line and still cut the slot toward +z, which opens it away from the wall instead of upward. I did not weigh the alternative of cutting toward +y. This was my mistake, not a language quirk.
   - **43 mm figure:** I computed it in my head as ring centre 64 minus radius 21. I didn't compare it with the digest, which listed the ring at z 45.53..85 and the bore at 47.7..80.3. The outer circle's lower part is buried inside the arm, so 43 mm isn't a surface anyone sees. The rod's underside is at about 48 mm, so what I said about the rod's position was wrong.

2. **Did I see it?** No. The views are drawn z-up, and the slot looks like a U opening upward there. That made it look right, and I never compared it with the "+y is up" header. Two things would have exposed it: a render in the design's own mounting orientation, and a `check` that the opening faces +y. I didn't write any check for "can be lifted out", for example a `reference` rod that has to be removable in +y. I also never added the rod as a `reference` part, and the instructions told me to. A modelled rod would have shown both the direction and the real clearances.

3. **What was confusing.**
   - The views are labelled "UP: Z", while this design's convention is "+y is up". Nothing warns when a design's comment contradicts the view's idea of up.
   - A feature's listed extent covers only the material it adds, which hides the fact that part of the ring is inside the arm. That is why I got 43 mm wrong.
   - The digest's `opening ... [z 64..77.24]` gives no direction in words, such as "opens toward +z (away from wall)".

4. **Single most useful change.** Let a design declare its "up" direction, so that renders and digests say "opens upward" or "opens sideways" in terms of the real mounting. Failing that, make the workflow insist on a `reference` object and a removal or insertion check for anything described as "lift out" or "thread in".
