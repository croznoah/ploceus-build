# ff01-chalk-holder

## Problems

A reviewer passed the design.

## Answer

The design had no build errors, so these are mostly gaps I worked around.

**1. Problems, and what the message should say**
- **W0570 on the nut:** "`nut` runs into `barrel` from 90.16°". That squeeze is how a collet works. The fix text covers "a spring arm, a rubber tube" and snap arms, but not a cone closing slotted fingers. It should name that case and give the closing distance per finger. "56.91 mm³ at most" doesn't tell me whether the chalk is gripped.
- **`min_wall(nut)`:** it reported 1.917 mm. By my arithmetic, about 1.35 mm is left between the grooves and the thread roots. The docs say "thread ridges are left out", but the pass line doesn't. It should add "thread grooves not measured; about 1.35 mm left behind them".
- **W0644:** its suggested fillet was "not tried in time, so build it to check", so it was only a guess. I rounded the slot ends in the real part, but did not rerun the finger simulation.

**2. Would a view or digest line have shown it?**
- **Grip:** no. A section with `--pose nut=360` shows the nut and fingers overlapping, not the fingers bent onto the chalk. A line such as "fingers close 0.3 mm per side, chalk gap 0.4 mm" would.
- **Thin wall:** a zoomed cross-section through the nut's thread (`--section z=55`) should show it. I didn't render one.

**3. Other confusing or missing things**
- I found no collet or clamping-nut example. My search of the skills for "collet" and "thread" turned up only thread material.
- N0303 says the chalk "does not stay: it moves 5 mm". That is true with the nut loose, but the note doesn't consider the tightened position.

**4. What I couldn't write**
- I didn't find a way to push all four fingers inward at once, so I simulated one simplified finger in a scratch file. I only skimmed the simulation docs, so I may have missed one.
- I also wanted a check for how hard the chalk can be pushed before it slips. I estimated the barrel's bending strength by hand, and should have added a load check or told you it was unchecked.

**5. The single most useful change**
Add a clamp or collet check that takes the nut travel, the fingers and the held part. It should report closing distance, finger strain and holding force, and recognise the W0570 overlap as intended.
