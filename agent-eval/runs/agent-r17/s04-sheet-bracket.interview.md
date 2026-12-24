# s04-sheet-bracket

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Wrong face for the screw holes.** I wrote `on body.bottom` for a `stroke` laid `along -y`, where `.bottom` is an end of the strip. My instructions say this for `polygon`, and I missed it. The bracket section of the sheet doc shows `stroke` in one line, with no face names and no holes. It needs a full example of a flanged channel with holes.
   - **Wrong causes given.** The hole warnings said "may only come from `bracket.straps` failing", but the holes came before the straps and failed on their own. E0641 said "a later feature removed them", when the holes had never cut anything. It should say "`holes` cut nothing, see W0510". One mistake also gave four warnings (W0510, W0512, W0514, W0515).
   - **Load units.** For `load (1.2 * 9.81 + pull) N`, E0640 reported "mm^2·t^2·s^-4". It should say "`pull` is already in N, so remove the N after the bracket".
   - **Brick overlapping the stops' bend.** This was my mistake, and W0520 and W0570 reported it clearly.

2. **What would have shown it**
   - The digest line did: "holes … (facing +y) … ±0 mm³". The top view also showed no holes.
   - The overlap was hard to see in the four small views. A section at x=27 should show it, but I didn't render one.

3. **Other confusing points**
   - The digest doesn't list a stroke's numbered sides. I guessed `side(3)` was the floor's top, and only the load's area and direction supported that.
   - "stopped refining at 27108 tets (the next mesh … would pass the run's allowance of 16000 tets…)" reads as a contradiction, since 27108 is already over 16000.
   - "keeps 5.2 ml of water standing" doesn't say where, which is odd for a slotted floor.

4. **What I couldn't do**
   - My searches found no pan-head wood screw, only countersunk wood screws and pan-head plastic and tapping screws. I drew plain cylinders instead, so the screws aren't a `hardware` line, and I ran no driver-access check.
   - I wanted face names such as "floor, inside" on a stroke. I didn't try naming its points, which the outlines doc mentions for bends.

5. **Most useful single change**
   - Add that flanged-channel example to the sheet doc, with every face named, holes in the flanges, slots in the walls and a load on the floor. It would have prevented most of my first-build errors.
