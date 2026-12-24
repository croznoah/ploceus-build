# k05-cable-chain

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Test clamp (cost the most):** `fixed link5.core` also held the ears, because their flat faces run on from the core's. The snap check then failed with "flex_strain is unbounded … 19077 N", and its fix was "make the bending arm longer or thinner", which was wrong. The real cause was my clamp. It should say: "`link5.core` shares faces with `link5.wide` and `link5.narrow`, so the arm is held along its edges; fix `core.side(-x)` instead."
- **Numbered parts:** I wrote `part link[1]` beside a loop making `link[2..9]`. E0101 was clear and gave the fix. The quick reference says "`blade[3]` names one", but not that this is only for parts made in a loop. The same slip also gave E0102, "unexpected `[` after this assembly line", which told me to split lines and never mentioned the cause.
- **Rubbing stop corner:** W0570 worked well, giving the angles, place and volume. It also listed `link2.ramps` and `link1.leads`, which I judged weren't involved.
- **`width(link2.way)`:** it gave 4 mm because width always means x. That was my slip, but the message could add "along x; `depth` is 15 mm".
- **Bridge:** "bridging 15 mm, more than the 15 mm the material spans" hides the real number by rounding. I guessed that my chamfer had widened it.

**2. What would have shown it**
- **Clamp:** the `loads` section did, with "fixed link5.core … 1,228.6 mm², 6 faces", but I missed it. A render colouring the fixed and loaded faces would have made it obvious; I didn't look for one.
- **Corner:** the motion check caught it. My posed render at full bend could not, because the rub was in mid-swing.

**3. Confusing or missing**
- N0301 says the link "comes off … down" and is "3.1 mm thick there". My links go together lengthwise, and the ears are 1.8 mm thick.
- W0552 treats a chain lying on a table as something meant to roll, so I had to accept it.
- `--detail all` repeats almost the same note for each of the ten links. The normal digest groups some of these, but not motion, balance or snaps.
- The print-in-place chain example doesn't warn that its gaps also let the stops overtravel. I worked that out by hand.

**4. What I couldn't do**
- I found no check for the snap itself: push one link into the next, let both ears bend, and get the force and strain. I split the 1 mm between the ears by hand and tested each alone.
- I also found no check for how far a joint can sag from pin play, so the "about a degree" I gave you is my own estimate.
- I wanted end links as variants of the middle link. I generated the near-copies with a script instead; I didn't search the docs thoroughly for a better way.

**5. Single most useful change**
Make `fixed` and `load` warn when the chosen feature's faces run on into another feature, naming that feature and a narrower face. The failure I got looked like a weak design when only the test was wrong, and it could push someone into changing a good part.
