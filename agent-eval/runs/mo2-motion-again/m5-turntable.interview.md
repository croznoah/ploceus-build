# m5-turntable

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Wheel size:** I gave the wheel the worm's module (1.5), but it needs `module * cos(lead angle)`. The docs only say the worm's "note gives the wheel that runs with it", and the digest cut that note off at "a wheel …". Put the formula and a full worm-and-wheel example in the docs. The `check meshes` message was excellent.
- **Tooth position:** I had to build to learn `spin 3.33`, then `spin 4.72` after flipping the gear. That number is now fixed in the file, so changing `teeth` or `worm_d` may break the mesh. I didn't test that or tell you.
- **W0755, wheel:** it said to move the worm "0.28 mm further off", but the warning went away once the teeth were aligned. It should say "fix the mesh first".
- **W0755, crank:** the suggested chamfer ("not tried in time") caused a sliver warning, W0598.
- **W0751, worm:** its advice to cut a flat 0.15 of the diameter deep would cut well into the thread. The docs need advice on printing worms.
- **W0527:** "only 0.25 mm of material" didn't name the neighbouring face. I moved the screws without finding out which it was.
- **W0599:** it called the design "a figure", apparently because features were named `tail` and `nose`. I renamed them and it cleared.

**2. Would a view or digest line have shown it?**
- The zoomed section at z=40 shows the tooth alignment, and the full N0650 note may have given the wheel size.
- The bottom view was almost solid black, so the feet recesses didn't show.
- "Moves freely" covered `0..360°` of the crank, which is only 10° of the platform. My "all the way round" claimed more than that. The digest should state the driven part's travel.

**3. Other confusing things**
- E0641 listed the faces for `grip.side(-z)`, but didn't suggest `grip.side toward -z`.
- "The wheel can back-drive the worm" gives no friction assumption. I should have passed that on to you.
- `render` reprints the whole digest, so output was truncated several times.

**4. What I couldn't do, or found no way to do**
- Have the teeth align themselves.
- State an assembly order. "DRIVER BLOCKED" stayed, though those screws go in first. Threading the worm in from the side is my reasoning, not something a tool checked.
- Check wobble through the stem and bearings. The 0.02 mm sag is for the platform alone, held at its hub.
- Check tipping under crank force. I estimated that by hand.

**5. Most useful single change**
Add a matched worm-and-wheel shape that sets module, helix, centre distance and tooth alignment from the parameters.
