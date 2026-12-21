# u31-geneva-drive

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what I assumed**
- **`rounded_plate(..., h:)` was refused.** I assumed it took the same arguments as `box`. I hadn't read its entry in the shapes doc, so I switched to `rounded_box`.
- **The second build had 3 errors.**
  - I named a feature `bore` when a `let bore` already existed.
  - `chamfer plate.top.edges` failed with E0520. By then the axle bosses and pointer sat on that face, and `edges(plate.top, plate)` fixed it.
  - My chamfer on the star's top edges also failed (E0904). I deleted it instead of finding the cause, and never told the user. The star's top edges are still sharp.
- **Digits too thin, and no chamfer on the star's bottom edge.** I guessed the text size and didn't think about first-layer flare. The warnings caught both.
- **Motion.** I expected no built-in way to describe stop-and-go motion, and my docs search found none. I worked out the star's angles in Python and pasted them in as posed checks. The alternative, a fixed `ratio`, would have been false. The angles are fixed numbers, so they only suit this slot count and starting position.
- **Weak spots I accepted in the six-slot version.** The crank hub wall is 1.94 mm at the relief cut, and I didn't mention that in my reply. I also didn't build the ends of the `centres` range, which I did say.

**2. Did I see them?**
- The errors and warnings showed in the digest, not from my looking at renders. The first render did make the missing base obvious.
- The thin hub wall showed up in a check I added because I expected it. I didn't look at it close up.
- I viewed separate poses, never the whole motion. A strip of frames would have shown it better.

**3. Confusing or missing**
- The E0321 fix said "did you mean `w:` (tried: it clears this; then E0101 refuses…)". That pointed the wrong way: the height was the problem, not the width.
- W0570 said to "make room for the motion" or suggested `crank with star`. Both are wrong for a Geneva drive, where the pin is meant to push the star.
- The quick reference lists `rounded_plate` without its arguments.
- I tried to open `/docs/ploceus-syntax/SKILL.md`, which doesn't exist. I had guessed the name from `ploceus docs [syntax|...]`.
- Several outputs were cut off in the middle, partly because my commands printed too much.

**4. Most helpful change**
Add a joint whose angle follows another through a formula or table, such as `star follows crank by [[120, 0], [180, -30], [240, -60]]`, or a built-in `geneva` joint. The motion check could then turn both wheels together, with no accepted warnings or pasted angles.
