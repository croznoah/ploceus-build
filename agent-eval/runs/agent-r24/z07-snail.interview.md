# z07-snail

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**
- **Hinge screw (`W0730`), the slowest one.** It said the screw has "no thread, nut or part to bite into". First I had a plain 2.6 mm hole and the head at the wrong end. After I switched to `hole(M3 tap, …)` placed with `at … along +y`, it said the same. It was only accepted once I put the hole `on ear_b.bottom`. I don't know why. It should name the holes the screw passes through and say why each doesn't count.
- **`fixed shell.flat` (`E0641`).** It said "a later feature removed them", but only a pin hole came later. `flat` was itself a cut, so I suspect that reason is wrong. It should list the faces that cut left behind and their names.
- **Opening angle.** At 160° the motion note said "hits nothing on the way", but the shell was below the ground. It should add "goes below z = 0 from about N°".
- **`stalk[-1]` (`E0303`).** This was my mistake, as the quick reference shows `for i, s in [-1, 1]`. The fix line could suggest that form.
- **`E0540`.** Also mine: I left an `along` behind in an edit. The message was clear.

**2. What would have shown them**
- **Ground:** the `--pose shell=160` render hinted at it, and I worked out the angle by hand. A lowest-point figure in `N0300` would have settled it.
- **Screw:** the first renders showed the head on the wrong side. The `z=24` section showed the short grip, which `W0582` also stated clearly.

**3. Confusing or missing**
- The first build said the body "keeps 36.3 ml of water" despite two drain holes. I guessed that the table was blocking them, and grooves under the foot fixed it. The note should say so.
- `assembly_safety` gave only the weakest spot, an eye stalk, so I never saw a figure for the shell itself.
- My search for "hinge" in the mechanisms topic found living hinges and print-in-place pins, but no lid on a screw. I didn't read the assembly topic, so it may be there.
- The prompt mentions sun for heat checks. I skipped them and should have told you.

**4. What I couldn't write**
- I found no tapering spiral path, so I computed 27 points for a groove. I didn't try real coiled whorls because I expected a self-crossing error.
- I knew of no check for "this key fits, with this much room". My 58 × 26 mm limit was worked out by hand.

**5. The one change**
Make the motion check treat the ground as an obstacle for things that stand on it. The other problems at least raised a message, but this one passed as clean.
