# i11-camera-dolly

## Problems

A reviewer passed the design.

## Answer

1. **Problems and messages**
- **Lists in loops:** `tick[s, r] = …` gave E0101, "expected `=` after the feature name, found `[`". It should say: "a feature takes one index; loop over one list".
- **Text:** `{abs(r) / 10}` gave "`abs` takes a number, got the words `r`". `r` was a number from the list, so this reads as wrong or at least misleading. The fix line should say which expressions work in text.
- **Face names:** I guessed `body.well.floor`, `body.bay.top` and `body.pivot.side`, and all failed. E0641 lists the real names, which helped, but only after a full build. I also never found out how to name the underside of the deck inside a cut that is open at the bottom.
- **Front axle pin:** I cut its hole with `cut cylinder`, and the 4x18 pin was drawn sticking out of the fork. The digest only said "in a d4 hole right through". It should say: "pin sticks out 12 mm past `fork`". Changing to `cut hole` along -y fixed it. I assume the pin is placed from the cylinder's far end, but I didn't confirm that.
- **Body strength:** "fine FEA of `body` … gave no result" didn't say what made the mesh heavy. I guessed the engraving and vents, removed both, and it solved. I also changed the supports in that copy, so I can't say which change did it.
- **Fixed posts:** `fixed body.post.bottom` listed "90.7 mm², 1 face" though there are four posts. That may be one copy only, or all four areas summed. The line should say "4 of 4 copies".

2. **What showed it**
- The bottom view with the fork turned showed the pin. No digest line did.
- The `loads` table showed the "1 face" doubt.
- The y=0 and x=-45 sections were the most useful for checking the insides.

3. **Other confusing points**
- W0527 said "only 0.3 mm of material is left" at the holder screw, where the lip and backrest stand beside the head. I judged it a false alarm and accepted it.
- W0582 said "in plastic a screw wants about twice its diameter" about a screw going into the metal gearbox.
- N0306 said the wheels stand on the floor at "z = 1.5", because it ignored the soft tyres that reach z = 0.
- `slot` is refused as a `let` name. The message was clear, but the quick reference doesn't list reserved names.
- The heat check treats the charger as 0.3 W/m/K throughout. A real board with copper spreads heat better, so 82 °C may be too high. I found no way to set it, but I didn't search the docs for one.

4. **What I couldn't do**
- Use two indexes on a feature.
- Model a charging board from the catalogue: `TP4056` and `charger` found nothing.
- Leave the engraving out of the strength solve. I had to make a scratch copy, so the final file has no live strength check on the body.
- Write `with: all` in `tip_angle`; I had to list 14 parts.

5. **Most helpful single change:** let the strength solve skip engraved text and other small details by itself, and say so in the result. Failing that, name the features that make the mesh too heavy.
