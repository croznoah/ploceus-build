# m-dice-tower

## Problems

A reviewer found these problems:
- judge: No sloped bottom ramp: tower floor is flat and the exit hole is in the front wall, so dice stop inside the tower instead of rolling into the tray; Baffles are tiny (9.4 mm deep in a 26 mm shaft) and their gaps overlap, so dice can drop straight through without tumbling; Tilted baffles meet the wall only along a thin edge, a weak joint to print

## Answer

I'll be candid. Some of this was my own shortcut, and some was a gap in the tooling.

**1. What I assumed**

- **No sloped floor.** I assumed the dice would roll out across the flat floor, and I wrote that into my reply as a known weakness. I did not consider a floor ramp or a sloped bottom. I never sketched the die's path past the last baffle. I stopped once the exit hole was in the right place.
- **Tiny baffles and overlapping gaps.** My first baffles spanned the whole channel and blocked it. I overcorrected to 9 mm so that a 16 mm die could pass a 17 mm gap. I treated "a die can pass" as the goal and lost "a die must be forced to hit something". The two baffles are at different heights, but each gap sits beside a baffle, so a die can fall straight past both. I did not weigh a longer baffle in a wider shaft, and I changed the baffle length instead of the channel size. In the reply I said the tumbling would be "mild", which understated the problem.
- **Weak joint.** I used free placement with `tilt`, which only touches the wall along an edge. I saw the thin contact in the section view and accepted it because `single_solid` passed. I did not consider anchoring the baffle in a wall pocket or growing it from a wall face.

**2. Did I see it?**

I saw the baffles in the x=0 section, and the flat floor and thin joints were visible there too. I judged them "acceptable" instead of testing them. Nothing in the tooling pushed back: the build had no check for a die's path, and the digest only said `whether it does its job (write measurable needs as check lines...)`. What would have made it visible:

- a check that a sphere of die size cannot fall from the top to the floor without touching a baffle, such as a straight-drop or line-of-sight check;
- a check that a die placed at the last baffle can reach the exit;
- a warning for added features that touch the rest of the part only along an edge or a very small area.

**3. Confusing or missing**

- The `tilt` description doesn't say which end rises. I had to render the part to find out, and my first attempt was backwards.
- `lands(die, in: tray)` is mentioned in the prompt, but I didn't try it here. Nothing suggested that a tower needs a path check like it.
- The digest reports `single_solid` as a pass for baffles joined along a hairline, which reads as reassurance.

**4. Single most helpful change**

A path or simulation check for things that pass through the design, for example `check passes(die, from: top, to: exit)` with an option to require at least one contact. It would have caught all three problems in one go: the straight drop, the missing floor slope, and the dice stopping inside the tower.
