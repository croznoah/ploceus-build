# re11-watering-can

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **Handle missed the body (first build).** My coordinates were wrong. The digest still said "0 errors, 0 warnings; 5 checks pass", because the handle was attached at its lower end. A useful note would be: "`handle.top` ends in open air, 9 mm outside `body`; is it meant to join?"
- **Strength check passed that same broken handle.** It said "safety_factor(can) is 243 by hand formulas", then "safety factor at most 243". An upper bound shouldn't count as a pass. It should say "not verified: upper bound only". FEA never finished for this part, and the advice to use "a larger radius there" didn't fit a slim spout.
- **Spout fillet, E0520.** The first message said "change the size there a little (a fillet of 1.25 instead of 1.2)", and later ones said "try a smaller size". Sizes 2, 2.5 and 3 all failed at the same point. Changing the spout root from 19 to 20 mm fixed it, as did 18.4 and 21. It should say: "changing the fillet may not help; change the diameter or angle of the shape that meets the body".
- **Handle fillet, E0904.** It suggested giving the outline corners a radius, but the outline was an ellipse. The cause was the handle's end cap showing through the wall. It should say: "the end of `handle` pokes out of `body`; start it deeper".
- **`check bottom(can.spout.top)`** was skipped with "give a part, or part.feature". Adding "for example `top(can.spout)`" would help.
- **`let` inside a part** gave "expected `=` after the feature name". It should say "`let` goes at the top level".

**2. What would have shown them**
- The front render and the y=0 section showed the loose handle at once. The digest's handle line hinted at it: z went up to 161 on a 138 mm body.
- A section near z=5 would probably have shown the end cap. No view would have explained E0520.

**3. Other confusing or missing things**
- `fits_bed` passed a 250 mm can on a 220 mm bed without saying it must be turned. I worked out the 45° myself.
- W0751 on the tilted rose advised "cut a flat across its -z side". That would have spoiled the part; it only needed laying face down.
- For tapered push fits, my one keyword search of the assembly and params docs found nothing useful. I didn't read further, so it may exist elsewhere.

**4. What I couldn't write**
- `print: [ux, 0, uz]`, or better `print: cup.top`, to put a slanted part's face on the bed. I had to add a `rose_on` parameter, which the user must remember to change before export.
- A check that the can pours from the spout before the rim when tilted. I didn't find one, so I did that by hand.

**5. The single most helpful change**
Let `print:` take a face of the part, and have export use it. Close second: never report "pass" on a strength figure that is only an upper bound.
