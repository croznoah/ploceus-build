# x01-toilet-roll

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Strength result contradicts itself.** `safety_factor(stand) >= 2` passed at 7.8, from the simple beam model, against yield "across the layers". In the same build, N0600 gave "safety factor 1.69 against the layer bond", from FEA. The check should use the lower figure, or say "passes on the beam model, but FEA gives 1.69: see N0600". I reported the 1.7 to the user, but left the check passing and the foot of the post unchanged.
   - **`tip_angle` with several parts.** I wrote `with: roll[1], roll[2], roll[3]` and the check was skipped. My quick reference shows only `tip_angle(a, with: b)`; it should also show `with: [a, b]`. The skip message gave the right form, so this cost little.
   - **Deflection fix.** The failure (3.79 mm) suggested a deeper post, a shorter span, a rib or printing on its side. On its side is poor advice for a post on a 160 mm disc. It didn't mention more walls, which is what I used (3 to 5, giving 2.72 mm).
   - **My own miss: roll height.** I told the user to change `roll_h` for taller rolls, but by my own check anything above 104 mm fails at the current `total_h`. I never ran `ploceus sweep` to test the range.

2. **Would something have shown it?**
   - The N0600 line showed the strength conflict, but no render I made did.
   - No digest line I saw warned about `roll_h`. A line such as "`roll_h` = 110 fails check 6" would have.

3. **Other confusing things**
   - "stopped refining at 37170 tets… allowance of 16000 tets" is hard to interpret. It should say plainly whether to trust the number.
   - N0601 suggests "a 10 mm fillet", but the roll's tube leaves only 3 mm there. The tool had reported that 2.99 mm gap itself.
   - The studio render came out nearly white, with little of the part's cream colour, so it was weak for judging looks.

4. **What I couldn't do**
   - Nothing was blocked. I'd have liked a check for "what sideways push tips it over?". I held the base fixed for 30 N, though the loose stand would tip well before that. I didn't search the docs for a way to do this, so one may exist.

5. **Most helpful single change**
   - Make `safety_factor` use the worst result the build has, including FEA and layer bond. A pass at 7.8 beside a 1.69 is the easiest thing here to be misled by.
