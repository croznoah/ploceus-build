# ff03-copper-busbar

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Units in a computed heat.** I wrote `heat watts W in bar`, with `watts` worked out from `bar_w*bar_t`. The error was: "`W` cannot go behind `watts`: it is a quantity in mm^-1", with the fix "e.g. `heat 2 W in board`". The cause was right, but the fix didn't help. It should say: "`area` carries mm²; divide lengths by `1 mm` to get a plain number". I guessed that form and it worked. My instructions show `load (mass * 9.81) N on …`, but don't say what happens when a length is in the sum.
- **The same cause, reported a second way.** `check amps/(bar_w*bar_t) <= 2.5` was skipped with "cannot use `<=` on a quantity in mm^-2 and a plain number". That was clear, but it gave no fix.
- **Misleading pass.** In that failed build, `temperature(bar)` showed "pass" at 40 °C because "nothing heats it: no `heat` line". There was a `heat` line, but it had failed. The check should be skipped, naming E0670.
- **Washer drawn wrong.** With `washer: head`, the section shows the washer at z 4.6 to 6.2, overlapping the bolt head and 1.6 mm above the bar, whose top is at z 3. It should sit at 3 to 4.6. The head and the 11.4 mm thread figure do allow for the washer.

2. **Would a view have shown it?** For the washer, yes: `--section y=0`, zoomed on one bolt. The digest said nothing. A line giving the z range of each washer and head would have shown it. The unit errors were already in the digest.

3. **Other confusing things**
- With an error present, the digest still says "3 checks pass", though one of those had no heat applied. The "partial" warning above it does help.
- The heat note says "`terminal2` have walls thinner than a 0.99 mm cell". That is bad grammar, and I don't know why only `terminal2` is named when all four are the same.
- "stays on `terminal4`, `terminal1`, `terminal2` and 1 more as modelled" is hard to read.
- I found no busbar or current example, but I only searched a few topics with grep, so one may exist.

4. **What I couldn't write**
- I know of no way to state a current and have resistance, voltage drop and heat worked out from the copper. I did that by hand, with a guessed 10 % allowance for the holes.
- I also didn't find a way to print a computed value. To read `watts`, I added a check meant to fail, `check watts <= 0.01`, in a scratch file.

5. **Most useful single change**
Add an electrical load, such as `current 150 A from bar.holes[1] to bar.holes[4]` (my invented syntax), that reports current density, voltage drop and heat, and feeds the temperature check. It would have removed the hand formula and the unit trouble with it. The washer drawing is a smaller fix, but it should be made too, because it makes a correct design look wrong.
