# c10-tripod-plate

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Inch holes.** The catalogue sells `1/4-20x0.375in` screws, but `hole(1/4-20 clearance)` and `hole(1/4-20 tap)` fail with E0327. The fix line lists only M3 forms and `d:`. It should say "inch threads are not supported in `hole`; for 1/4-20 use `d: 6.8`", or the forms should work. A later note suggests `hole(M6.35 clearance)`, which I didn't try. E0327 should mention it if it works.
- **Named polygon points.** I wrote `right: [hw, land]` and `left: [...]`. `side(right)` then failed with "has no face `side(right)` left in the finished part (a later feature removed it)". The same message gave the face's correct direction, and `side(4)` worked, so the reason given was wrong. `side(under)` worked for placing the recess. My guess is that `left`/`right` clash with something, but I didn't test that.
- **Seat face name.** A pocket cut at a free position calls its inner end face `opening`, but one cut `on` a face calls it `floor`. `recess.opening` sounds like the open mouth. The first E0641 again said "a later feature removed it"; it should say "the inner face here is called `opening`".
- **`stroke(..., round: true)`.** The ends are rounded inside the end points, so my first slot was 25 mm overall, not 25 mm of travel. My quick reference says only "`round: true` its ends". It should say "overall length = distance between the end points".
- **Corner radius.** I guessed `r 3`, then `r: 3`; the right form is `[x, y, 3]`. This one is partly on me: the outlines doc says so, and I hadn't read it. The errors ("separate arguments with commas", "write `]` before this") could have given the form.

**2. Would a view or digest line have shown it?**
- **Slot length:** yes. The digest showed `y -9..16`, and the bottom view and x=0 section showed it too. A "centre travel 18.2 mm" line would be clearer.
- **Seat face:** the `min_wall` line mentioned `recess.opening` near the seat, which is how I worked it out. A render with face names would be quicker.
- **Naming and syntax problems:** no view would help; those depend on the messages.

**3. Other confusing or missing things**
- "length not checked (`plate_body.screw` is not a round hole...)": a sliding screw needs a slot, so I worked out the thread reach by hand.
- The FEA failure said "give the edges there a larger radius, or a part with fewer small faces". The pocket already had 8 mm end radii. Flat octagonal ends, which I added for printing, also ended the failure.
- The W0753 fix offers only turning the part or making the hole 10 mm or less. A pointed or octagonal end also works.
- "keeps 4.3 ml of water standing after a rinse" is noise for this part.

**4. What I couldn't write**
- `check depth(plate_body.screw) - 6.8 == 25`: arithmetic on a measure is refused, so I hard-coded 31.8.
- A slot given by its travel, with a stepped head pocket and a screw that slides in it. I also didn't model the screw's movement, so no check covers head clearance along the travel.
- I found no ready-made tripod screw or Arca clamp: the search for `1/4 camera` found nothing. The dovetail fit is therefore untested, and I told the user to try it.

**5. Most useful single change**
Make face names predictable and E0641 truthful. Use `floor` for the inner face of every pocket, however it is placed, and have the error give the real reason and the closest valid name. Face names cost me two of the four failed rounds, counting the first, which also had the inch-hole errors.
