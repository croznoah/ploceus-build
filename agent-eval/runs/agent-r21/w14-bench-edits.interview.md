# w14-bench-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**

- **Plywood `grain:`.** I wrote `grain: x` along the board's length, as the docs do for solid wood ("`grain:` along its length"). For plywood the build seems to read it as the axis across the sheet. The brackets then failed at 1.83; with `grain:` removed they passed at 10.7. The only clue was in a long note: "cut out of sheet that lies across x (`grain: x`)". The sheet doc should say: "plywood: `grain:` is the sheet's thickness direction; normally leave it out". A warning is needed when that axis isn't the 18 mm one.
- **Lip read as "40 mm sheet, 1200 × 18 mm flat".** `grain: y` did not change this, and there was no warning although every other part is 18 mm. My way round it was `made: machined`, which drops the lip from the DXF export. It should say: "lip needs 40 mm sheet, the other parts 18 mm: is this a strip drilled in its edge?"
- **`'flap.pilots' names no faces of the part`.** The holes existed. My guess is that they were simplified away before solving. If so, it should say that and suggest `fixed … within`.
- **W0570 on the folding order.** The motion check moves one joint with the others as modelled, so a correct lift, swing, lower order always collides. The fix text offers only `with`, more room, a smaller range or `soft`, not "another joint must move first".
- **Contradictory screw notes.** For the lip, N0200 says the screws "go into nothing in the design", while N0201 says "42 mm into `panel`".
- **Unit error.** "cannot use `<=` on a stiffness (N/mm) and a force" was correct, but my hand stress check ended up comparing a stress with "235 N". An example of a stress formula with units would have helped.

My own mistakes: I allowed widths down to 800, where the brackets collide, and my first hinges were too weak.

**2. Would a view or line have shown it?**

- **Lip:** yes, the N0760 "making" line, which is how I caught it.
- **Grain:** the N0600 structural note, but it was buried. No render I made showed sheet direction.
- **Narrow bench:** only building at other widths. The digest never tried the ends of a param's range.
- **Hinge overload:** nothing in the digest; I found it by hand calculation.

**3. Other confusing things**

- W0519 warned that "nothing gets through it (water, air, a cable)" about screw holes. It went away once hardware was added.
- W0541 said the parts come loose before I had written the joints and screws.
- The digest shortens itself at 8,000 characters, but `--detail notes` gave about 30,000. I filtered with `grep`, which risks missing things.
- The catalogue lists the hinge's `hole d` but not whether it is countersunk, nor a load rating.

**4. What I couldn't write**

- A folding sequence, checked all the way through: lift the top, swing the brackets, lower the top. I used gap checks at a few poses.
- A bought hinge opened to 90°. I saw no angle option in its catalogue entry, so I modelled the leaves by hand.
- A strength check through a hinge joint, covering leaf bending and screw pull-out. I did not try `assembly_safety` or `pullout` here, so part of this may already be possible.

**5. The single most useful change**

A `sequence` line in `assembly` that moves joints in order and checks collisions throughout. Folding furniture depends on it, and I had to accept two real collision warnings without it. The plywood `grain:` wording is the cheapest fix and comes a close second.
