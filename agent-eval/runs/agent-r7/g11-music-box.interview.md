# g11-music-box

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **`check cycle(rod)` contradicted the motion check.** It said "collision: `stick` hits `tail` from `rod` = 0° to 348°, up to 4.28 mm deep", while N0300 said "moves freely, hits nothing" and N0100 found 0 overlaps, including at 0°. I guessed that `cycle` uses simplified shapes, but never confirmed it, and removed the check. It should say which shapes it compares, name the real part (`whale_front`, not the group's `stick`), and explain any disagreement with N0300.
- **Spline, E0573:** "the spline through these points crosses itself", on a wavy edge inside a `polygon`. The fix text talks about "a closed spline", which mine wasn't. I never found the cause; I respaced the points and it built. It should give the crossing's coordinates.
- **Stroke, E0520:** "profile segment 20 (round(13)) has zero length". I think the cause was collinear points with `r:`. It should name the point and say so, or skip rounding there.
- **Loft into ellipsoid, E0520:** "zero thickness along an edge". The location helped. The sculpt doc could warn against starting a loft at a body's widest section with the same size.
- **W0752:** it reported a 21.3 mm bridge for a slot 14.3 mm wide. I judged that the short way was what mattered and accepted it. It should say which direction it measured. The fix also called `seat` the slot `pushrod` slides along; it is the stick's fixed pocket.

**2. Would a view have shown it?**
- The tail hitting the deck: yes, W0570 gave the angles and place clearly. My render at 250° just missed it (214.8° to 232.5°).
- The dowel breaking through the skin: yes, in the front render and W0530.
- The `cycle` dispute: a section at the claimed point would have helped. I didn't make one.

**3. Other confusing or missing things**
- `--detail all` output was so long that the tool cut off its start, sometimes including the checks. That was partly my choice of flag.
- The loft doc doesn't say which way an outline's x and y point when placed `along +x`. I got it wrong first time.
- I found no example of `steps` on nested joints, though it worked well.
- W0599 cited `back.tongue`, a plain tab, as a sign of a figure.

**4. What I wanted but couldn't do, or didn't find**
- Write the two whale halves once. I didn't find a documented way to mirror a whole part or set `print:` per loop copy, so I generated duplicate text with a script. I didn't test either.
- Declare a pin in a cam groove and have the motion derived. I worked out the formulas and wrote them as `steps`.

**5. The single most helpful change**
Make `check cycle` and the motion check use the same exact geometry, or state plainly why they differ. Two tools disagreeing about a collision left me to pick one.
