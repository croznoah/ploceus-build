# f08-fox

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**
- **Body path too tight (E0520).** My spline looked like a 25 mm arc, but the message said "bends tighter (radius 10.868 mm)" without saying where. It should give the point. The offered fix, "use larger corner radii", doesn't apply to a spline; it should suggest `path(..., r:)`. `arc(r:, angle:)` is in the docs, and I didn't try it.
- **Blends refused at three-way joins (E0904).** The muzzle blend failed because the tail already crossed that join. The sculpt doc does say "join one, round the join, then add the next", and I ignored it at first. The error could say "move this line above `tail`".
- **Hip blend.** "the blend surface needs too many cross-sections" means nothing to a user, and "use a smaller fillet" didn't help: 5 and 3 both failed. I gave up on it and left a crease.
- **Flat foot.** The cut left the tail 0.003 to 0.045 mm below z=0. W0754 then reported "0.4 mm² of bed" and W0751 "sticking out 76 mm over nothing", which describe a floating fox. They should say "`tail` dips 0.003 mm below the flat base; the rest misses the bed". A micron-sized dip arguably shouldn't count at all. The pad is my workaround.

**2. What would have shown it**
- For the foot, the digest line `z -0.003..59.555` showed it. The bottom render looked fine.
- The left and top views showed the body's flat cut end and the badly seated ear.
- The digest says "2 sealed hollows" but not where or how big. I never sectioned the model, so my statement that they lie where the body, tail and base meet was a guess.

**3. Confusing or missing**
- The docs I read don't say which way an outline's x points for `along [vector]`. I guessed the ear `spin`, and the first guess was wrong.
- "may only come from `fox.hip` failing" appeared on errors that had other causes.
- `ploceus inspire fox` returned nothing, not even "no match".
- W0599 and W0553 repeat long source lines, and `render` repeats the build errors.

**4. What I couldn't write**
- A smooth union of several shapes with one radius.
- A local frame for the head, so the snout, ears and eyes could be placed relative to it and turned together. I calculated those coordinates in Python, so the file has bare numbers and no useful params.
- A curve drawn directly on an ellipsoid, for the eyes. The docs list wrapping for cylinders, cones and balls.

**5. The one change that would help most**
A smooth union for figures, such as `blend all 4`, that copes with places where three shapes meet. Most of my rebuilding was about joins and feature order.
