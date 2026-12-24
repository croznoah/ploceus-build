# m09-ski-wall

## Problems

A reviewer passed the design.

## Answer

First, a correction: **the check for the tips pushing the arms apart doesn't test that.** After I merged both arms into one feature, my `+x` and `-x` loads landed on the same face (`side_.side(6)`) and cancelled out. I told you this case was covered, and it isn't. By hand I get about 3.5 MPa at the arm root, well below PETG's strength, but it needs a proper check.

**1. Problems and what the messages should say**
- **Cancelling loads:** there was no warning. It should say: "120 N +x and 120 N -x act on the same face and cancel; did you mean two faces?"
- **Rounding the arm edges:** this took five failed or flawed builds.
  - E0520 gave the largest radius that fits, which helped. Once it said "use a smaller fillet" when the real fix was removing the 5 mm corner radius on the outline.
  - When the round stopped at end caps, the digest only said "part of the ? and ? and ? outlines". It should name the faces left out, such as `side_.round(5)`.
- **Safety factor:** it went from 3.9 to 2.9 on an unchanged bracket. The yield used fell from 42.7 to 33.1 MPa "in the peak's direction", and nothing explained why. I told you it "varies a little between runs", which was a guess.
- **W0541, "comes loose":** the bracket had screw holes and listed screws. The fix that worked was a `fixed` line, which the message didn't mention.

**2. What would have shown them**
- The `loads` block did show the cancelling: the same face twice, in opposite directions. I missed it. Load arrows on a render would have made it obvious.
- The iso render showed the fillet notches clearly.

**3. Confusing or missing**
- "FEA did not run" depended partly on how busy the machine was, so a check could pass or skip on the same design.
- `ignore: [bear]` got the checks running, but they then leave out any stress at those rounds.

**4. What I couldn't write**
- "Round this whole top outline, but not the bottom". I had to list 11 faces.
- A load on one arm's part of a shared face. `within x` may do this, but I didn't try it.
- I found no check that the skis stay hung. The model only shows a 0.2 mm gap to a tip shape I assumed.

**5. Most useful single change:** warn when loads in one case cancel on the same face, and draw load arrows in the default render. A passing check that tests nothing is worse than an error.
