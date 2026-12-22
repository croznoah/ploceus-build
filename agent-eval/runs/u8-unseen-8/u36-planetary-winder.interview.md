# u36-planetary-winder

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the tool or doc should have said**

- **Motion check killed.** The full build died with only `Killed` (rc 137) and an empty log. A 0–20° range died too, and even sun, one planet, pin and carrier over 0–7° timed out at 28 s. I first guessed memory; about 88 s of CPU time in 21–30 s of wall time points to the 90 s CPU limit. It should stop itself, print the static digest and say: "motion of `planet_1` not checked: too slow; try …".
- **Zero backlash.** The gear docs give no backlash option. The mesh check did say "backlash about 0 mm (printed teeth run freer with 0.1 to 0.2 mm: 27.21 mm apart gives 0.15)", but still passed. Its advice can't work for a planetary: the sun wants 27.21 mm, the ring 26.79 mm. It should say "thin the teeth" and offer a way to do it.
- **`rim:`.** The docs say "`rim:` the outside diameter". I wrote `rim: 91` and got a 266.75 mm ring, which fits 84.75 + 2 × 91, so it acts as thickness past the roots. Fix the doc or the code.
- **`print: -y`.** The quick reference doesn't say whether that side goes down or up. I guessed wrong on most parts.
- **`spin` on `cut … along +y`.** It appears to turn opposite to `add`: reversing the sign on the two sockets cleared the overlaps. I found no mention of this, though I didn't read the placement doc.
- **Intersecting two gears.** `planet_1` alone went from 0.3 s to over 25 s, with no message naming the slow feature.

**2. Would a view or digest line have shown it?**

- Rim: yes, the housing size line and the N0650 "outside d 266.8" showed it.
- Print side: yes, N0604 "lies on its +y side".
- Backlash: yes, the `meshes` line.
- Spin: W0520 showed the overlap but not the cause. A section through the hex would probably have shown it.
- Slow builds: nothing showed it. Per-feature times would.

**3. Other confusing things**

- The W0755 fix says "not tried in time, so build it to check".
- I passed `ploceus build` through `cut` and `head`, and when it was killed I saw no output and "exit 0". That was partly my piping, but a progress line would have helped.
- The hinge docs say "with no range, a full turn", but not how costly gears are to sweep.
- I found no planetary example: my search of the docs for "planet", "sun" and "carrier" returned nothing on it.

**4. What I couldn't write or do**

- A gear with backlash. I generated planet outlines in Python, so they are fixed at 18 teeth and module 1.5, and I dropped the `check meshes` lines.
- A working planetary in `assembly`. The final file has no `assembly` block. A `turn` parameter poses the train instead, so the file itself doesn't check continuous motion. I tested separate angles, plus a 2D script for the teeth.

**5. The single most helpful change**

Add `backlash:` to `gear` and `ring_gear`, understood by `check meshes`. Close second: a fast 2D motion check for gears, so planetary sets can be swept within the limits.
