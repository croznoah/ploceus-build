# b09-scissor

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should have said**
- **Hinge pin bore broke out of the deck skirt's end.** This was my mistake, and nothing warned me. The hardware note said only "in a d4.12 hole right through", and `min_wall` passed at 2.3 mm. It should say: "`deck.pins` breaks out through the skirt's end at x -45".
- **Tilted frames.** W0751 said "it lies on a round: cut a flat", but the frames already had flat sides and were only tilted as assembled. It should say so. The `mate`/`align` docs don't say that export uses the placed pose. I remodelled the frames flat expecting that to help, and it didn't.
- **W0577 on the pins.** It advised opening the cut or splitting the holding part. The real cause was two loose pins in one `part`. It should say: "this part is two separate solids; make each its own part".
- **Strength check on `frame_b` skipped.** The message said to check "without `fine: true` first", but I hadn't written that.
- **My syntax guesses.** I guessed `tube(d:, inner:)` because the quick reference lists `tube` without arguments. I also wrote `mirror [0, 1, 0]`. The errors for both were clear.

**2. What would have shown it**
- The `y=0` section showed the broken bore, but only because I looked closely. A digest line would be more reliable.
- The `print:` note's "0 mm² on the bed" showed the tilt clearly.

**3. Other confusing or missing things**
- The docs say `mirror` uses "the middle of the part's first shape", but `mirror [y]` on an off-centre pin mirrored about y = 0.
- `drive_torque` gave 9.37 N·mm and didn't say whether thread friction was included. It appears not to be, and friction dominates in a screw.
- The digest says its budget is 8,000 characters, but the full one ran to 25,000–30,000, and finding the useful lines took filtering.
- Nothing prompted me to run `assembly_order()` or a tipping check. I ran neither, so my assembly steps and balance advice were my own reasoning, which I should have told you.

**4. What I couldn't do**
- Give a print direction that isn't an axis, or name a face to lay on the bed.
- Write `abs(top(deck) - 40) <= 0.5`.
- Put a load on the deck and have the linkage pass the forces to each part's strength check. I worked out the 225 N rod pull by hand.

**5. Most helpful single change**
Warn whenever a hole meant to be enclosed breaks out through a side of its part. That was the one real design fault here, and every automatic check passed it.
