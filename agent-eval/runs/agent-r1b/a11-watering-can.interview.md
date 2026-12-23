# a11-watering-can

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**
- **`water_held` gave the wrong answer.** It reported "213.5 ml" for a can that holds about 930 ml. N0702 said it "overflows at (22.4, 36.6, 35.9) … over `can.spout.side`", but my own flood test found no leak there. My guess is that the water-column method can't follow a sloping spout. The params doc says "for how much liquid it holds, use `water_held(part)`" and gives no such limit. It should flood-fill properly, or say "not reliable with sloping or enclosed channels". I dropped that check and wrote a flood fill in Python. The design now only checks cavity volume, so no built-in check proves it is watertight.
- **Strength check never ran on the can.** FEA needed about 275,000 tetrahedra. The message advised "a larger radius there", but removing the spout and fillets didn't help either. It should say early that thin-walled vessels this size can't be solved, and suggest a cut-down test model. I used simplified stand-ins, so the real can has no strength result.
- **Rose exported tilted.** After mating, "print pose" was the tilted assembled pose. The `print:` docs list only axis sides, but don't warn about parts mated at an angle.
- **`top(can.bore) - spout_bore`** was refused, though the message was clear. The checks doc should say up front that measures can't be used in arithmetic.
- **Sweep outline direction.** I got the handle's width and thickness swapped. The doc says "its x is the face's x where the path leaves the face straight out", which doesn't cover a path that starts at a slant.
- **`side(4)` on a component** failed with E0311, which listed joined face names but not what to write instead.

**2. What would have shown them**
- The y=0 section showed an open, sound spout, which made me doubt `water_held`.
- The first studio render showed the thin handle. The digest's y -5..5 range did too.
- The N0604 line showed the tilted rose: "0 mm² on the bed".
- No view showed the FEA limit. Only the skipped check did.

**3. Other confusing points**
- The bed check says "does not fit … even turned a quarter turn", and its fix says "make it smaller, or split it". The can fits at 45°, taking about 190 × 190 mm. It should try diagonals.
- W0751 counts the handle's 36 mm bridge, supported at both ends, as an overhang needing support.
- For the tilted rose, the W0751 fix said "it lies on a round: cut a flat". The real answer was to print it face down.
- The section view of two touching tapers showed speckled patches that looked like gaps.

**4. What I couldn't do**
- Set a print side by face, such as `print: body.bottom`.
- Show one part both assembled and laid out for printing. I needed a component plus a reference copy.
- Measure the volume below a given height, to place the 800 ml line. I worked that out in Python, so it doesn't follow the parameters.
- Check push-fit grip on a taper. I found no taper-fit feature in the docs I searched.

**5. The single most helpful change**
Make `water_held` a true 3D flood fill, with an optional fill height. It is the main check for any vessel, and here it was confidently wrong. Letting `print:` accept a face would be second.
