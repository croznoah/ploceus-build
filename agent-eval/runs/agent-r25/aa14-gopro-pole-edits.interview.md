# aa14-gopro-pole-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should have said**
- **Outline side numbers move without warning.** I held the clamp with `fixed base.body.side(8)`. Adding a corner to the polygon made that a different face, and the check passed with a false 2.16. The build should say "side(8) now faces +x, it faced -z before", or let me name a side.
- **The clamp strength failure was misleading.** It blamed "the section through (-18.1, 3, -6)" but put the peak at (58, -19.5, 0), far from that section. The main fault was mine: I held the whole top jaw. The docs I read had no C-clamp example. One should show the desk pushing one jaw and the nut pulling the other.
- **Strength solves timed out after the tube change.** Six checks were skipped with "did not finish within its budget". The clamp case then solved on a rerun of the same file. For the arm, "a beam needs a flat end" was the useful clue, but it should name the fix: `fixed arm.tube_.bottom`.
- **Pan and tilt were only swept separately.** Both notes said "moves freely, hits nothing", yet the camera hits the arm in some combinations. The note should say "each joint alone; combinations not tried".
- **Larger bores ran into the pinch bolts.** W0731 and W0527 caught this well, with sizes.

**2. What would have shown them**
- **Wrong face:** the `loads` block did, with "facing +x". It deserved a warning; no render I made showed held faces.
- **Pan and tilt:** a render with both joints posed should show it. I didn't make one; I used a rough Python check instead.

**3. Other confusing or missing things**
- The digest says "over the budget of 8000", but the output was still long enough for my shell to cut off its start. I ended up using `grep`.
- "5 not run" for variants is easy to miss. My first reply said two checks were skipped, although earlier digests had listed four or five.
- One W0755 fix said "not tried in time, so build it to check". It did work.
- I modelled the M10 screw and nuts as `reference`, so they were listed under "not made here" instead of "buy". I didn't try a `hardware` line for them.

**4. What I couldn't do, or found no way to do**
- Check a joint's whole range in combination with another joint.
- Check whether a pinch clamp or friction joint holds. I used a hand formula for tilt.
- Get total sag through tubes and printed joints. I estimated it, and didn't try the assembly checks.

**5. The single most useful change**

Make face references stable: named polygon sides, plus a warning when a numbered side used in a load or support changes direction. That was the only problem here that produced a false pass.
