# ff02-cable-comb

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **`step` on a param:** I wrote `param n = 12 in 2..14 step 1`, guessing the syntax without checking the docs. E0102 pointed to the right spot, but its fix was wrong for this case: "put each feature or item on its own line". It should say something like: "a param takes only `= value in min..max`; `step` is not supported", plus how to get a whole number, if there is a way. The quick reference doesn't mention whole-number params either.
   - **Sharp slot rims:** I chamfered the body before cutting the slots, so the rims where the sleeves rub are still sharp. I missed this and didn't tell the user. N0111 says "sharp outside edges running into the rounds", which I didn't connect to the slots. It could say "the rims of `seats1` and `seats3` are unchamfered".
   - **Snap fit:** I never tested tooth bending. `flex_strain` is in the instructions, so that is my omission, not a gap in the docs. The `soft` sleeves also produced no note about the 3.4 mm mouth against the 4 mm sleeve. The digest only described the seated position.

2. **Would a view have shown them?**
   - The build error showed the `step` problem straight away.
   - The iso render shows the sharp rims, and a zoom with `--at` would have made them clearer.
   - No view I made shows the squeeze at the mouth. A digest line such as "sleeve 4 mm passes a 3.4 mm mouth, 0.6 mm squeeze" would.

3. **Other confusing things**
   - After the failed build, the render said "no part `comb`: there are " and stopped there. It should say that no parts were built because of the error above.
   - "stays on `sleeves` as modelled" was unclear. I couldn't tell whether it meant held, resting or something else.
   - The same syntax error was printed three times because I chained a build and two renders.

4. **What I couldn't write:** only a whole-number param with a step. I didn't look for another way, so one may exist. I'd also have liked a check for pushing a soft round thing through a narrower mouth, but I didn't search the docs for one.

5. **Most helpful change:** make E0102 recognise the statement it is in and show that statement's valid form. Here, that would be the full `param` syntax, including how to handle whole numbers.
