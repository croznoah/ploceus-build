# z09-hinge-weld

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Load units (E0640):** `load pull/2 N` failed with "got a quantity in mm^-1·t^-1·s^2". The fix line (brackets) was right and worked. But `load down N`, a bare name, was accepted, so the rule looked inconsistent. The message should lead with "the unit binds to the `2`; write `(pull/2) N`" and drop the odd unit. The quick reference does show the bracketed form, and I missed it.
- **Standard parts (E0581):** I put three washers in one part. The quick reference shows `m = std.nema17()` but doesn't say "one std part per part, as its first line".
- **Weld to a round tube (W0645):** The weld was "not counted" on my round eye, so I changed to square bar. That's a sound part, but the tool drove the choice. The weld docs I read don't mention this limit; they should.
- **Solver gave up:** Five checks were skipped because the parts "did not settle". I had given the pin a material, which joined the post side and gate side through contact. The advice was `fine: true` or a slice. It should name the contacts that didn't settle and suggest fixing each side separately.
- **Gate plate too wide:** The gate is a `reference`, so I wrote no weld to it, and nothing said that joint was unchecked. I found the problem only in a scratch model.

**2. What would have shown them**
- **Gate plate:** A top view close up, with weld beads and the tube's rounded corners drawn, would have shown it. My gate was a plain box, so no existing view could. A digest line such as "`gate_plate1` touches `gate`, no weld or fastener" would also have caught it.
- **The others:** The build messages already showed them.

**3. Other confusing things**
- W0599 called a farm hinge "a figure" and asked for `check looks(…)`. That seems wrong for a steel bracket.
- `single_solid(post_plate, …)` was skipped because names in a loop need an index. The message suggested `post_plate1`, while the source form is `post_plate[1]`.
- After a clean result on the lugs, the note "`post` is nearer its limit" was very useful.
- In the zoomed studio render, one of the four views was filled by a close-up of the hole and was useless.

**4. What I couldn't do**
- Get a round eye's weld counted.
- Have pin bending checked together with the hinge. I did it by hand.
- Keep the gate upright's strength check in the design, because the gate is a weighed `reference`. It lives only in a scratch file the user doesn't get. I should have told them that.

**5. Most helpful single change**
Support welds onto round bar and tube, and report every touching metal pair that has no weld or fastener.
