# u11-cable-reel

## Problems

A reviewer found these problems:
- judge: Stand snap ring is far too stiff: the ~6.75 mm thick ring wall, with only its short upper part able to flex, would have to spread 0.8 mm each side (about 20% strain in PETG), so it would crack or not snap in; Crank hinge has no friction (3.4 mm hole on a 3 mm pin, 0.3 mm side gaps), so the claim that friction holds it in either position is false; No stop, detent or latch holds the crank in the wor

## Answer

1. **What I assumed for each problem**
   - **Stiff snap ring.** I treated "an opening narrower than the axle" as a snap fit and never worked out the bending. The digest said "a catch 0.8 mm deep: something must bend that far… an arm long enough to bend that far". I read that and added a lead-in chamfer, but I didn't check whether the ring could actually bend. The ring wall is about 6.75 mm thick with only a short stub above the axle, which is close to rigid. I considered a lead-in but not the real alternatives: a thin split ring, long cantilever jaws, or relief slots.
   - **No hinge friction.** I set the crank hole to 3.4 mm out of habit for a pin that turns. Then, in the reply, I said friction holds the crank in place without checking it against that clearance. That claim contradicted my own dimensions. I didn't consider an interference fit, a tightening screw and nut, or a spring washer.
   - **No stop or detent.** The build said the crank "moves freely, hits nothing", and I took that as success. Nothing physical stops the crank at the open position or holds it there while it's being turned. I didn't think about the load from cranking.

2. **Whether I saw it.** No. The renders showed the shapes, and they looked correct. The digest flagged the snap but gave no number for how hard it would be. What would have made it visible: a strain or force figure for the snap (for example, "ring wall 6.75 mm, flex length ~5 mm → ~20% strain, PETG limit ~4%"), and a note on joints that don't hold their angle, like "hinge has 0.2 mm clearance; nothing holds `crank` at 0° or 90°".

3. **What was confusing or missing**
   - The snap note is advisory and gives no measure of stiffness. "An arm long enough to bend that far" is a hint, but it doesn't tell you whether your shape actually qualifies.
   - "Moves freely, hits nothing" sounds like a pass, but for a crank or a folding handle, moving freely is the problem.
   - The guidance lists "travel stops" for sliding parts, but nothing in the docs mentions detents or holding a hinged part at a set angle.
   - No check exists for a hinge's friction or holding force, so I could write the friction claim without anything catching it.

4. **The single most useful change.** A snap-fit check that estimates bending strain (and insertion force) from the geometry around the catch, and compares it to the material's limit. Something like `check snaps(stand) strain <= 4%`, with a warning by default when the flexing wall is far too thick for the deflection. Second choice: a warning when a hinge has no stop or detent at the ends of its range.
