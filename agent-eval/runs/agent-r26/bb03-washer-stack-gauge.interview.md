# bb03-washer-stack-gauge

## Problems

A reviewer passed the design.

## Answer

1. Problems:
- **The drawing rounds toleranced sizes.** This was the serious one. 7.985 ±0.00125 printed as "7.99 ±0.0013" and 7.998 as "8 ±0.0013", so a shop following it would make a wrong gauge. No warning came from `build` or `drawing`. A toleranced size should print to at least as many decimals as its tolerance. Failing that, it should warn: "7.985 is shown as 7.99, off by more than its tolerance". The docs say the sheets "are all a shop needs", which was untrue here. My fix was to put the sizes in the title, and the wrong dimensions are still on the sheet.
- **`tolerance distance(...) gauge_tol` gave E0646:** "a length takes how far it may be off, not `gauge_tol`". It doesn't say that a param isn't accepted there. It should say "write a plain number here; params are not read in tolerance lines". The drawings doc doesn't mention this either.
- **W0773 suggests "ask for 0.01"**, which is useless for a gauge. It does also say "ground, honed or reamed after", but I found no way to declare a part ground, so I had to use `accept`.
- **`min_wall` failed at 4.513 mm** because of 0.3 mm deep lettering. The message named both faces, so it was easy to fix. The 5 mm limit was my own.

2. Only the drawing PNG showed the rounding. The digest was correct ("7.985 ±0.0013: 7.9838 to 7.9863 mm"), so reading it alone would have falsely reassured me. A digest line "on the drawing as 7.99" would have caught it.

3. Other confusing things:
- The deflection check says "is 0 mm", while the note below gives 0.000191 mm. Small values need more digits.
- The digest and drawing round ±0.00125 to ±0.0013.
- The drawing sheet has positions "36.5" and "-0.5" on a 36 mm wide part. They seem to be the notch centres, which lie outside the edge, but they read like an error.
- I found nothing on gauges or gauge-maker's tolerances in the parts of the docs I read or searched. I used ISO 1938 values from memory.

4. What I couldn't do, or found no way to do:
- Drive the tolerance from a param.
- Add my own note to the drawing. I didn't search further for a way, so one may exist.
- Declare a ground or lapped process.
- Tie the title to the params. I typed the sizes in by hand and didn't test whether a value in braces works there, so they can go stale if a param changes.

5. Make the drawing print every toleranced size with enough decimals for its tolerance, and make it an error when it can't.
