# t01-tooth-brush-cap

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **Snap fit.** W0577 ("locked together") and W0570 both fired on the intended snap. W0577's fix text did lead me to the right answer: check the arm, then accept. W0570's fix offers only more room, a shorter `range` or `soft`. It should also say "if this is a snap arm, check `flex_strain`, then accept W0570". Its "contact extends past the 15 mm snap window" doesn't say what that window is or how to deal with it.
- **Strain check.** The first build skipped `flex_strain` after its 5 s budget. The message clearly suggested `fine: true`, but the render straight after said "4 checks pass" without it. I can't tell whether that was a longer run or a cached result. The two commands should agree, or say why they differ.
- **Drainage.** My end holes were blocked when the cap stood on a counter. N0702 caught this, but it says "no drain: it holds it all" and then mentions a hole that "reaches the counter". It should say "your hole is blocked by the surface it stands on; add a groove or feet".
- **Bump overhang.** My first bumps sloped 50 degrees from upright. N0604 gave the angle and place clearly.

**2. What would have shown them**
The digest showed all of them: the `skip` line, N0702, N0604 and the two warnings. The y=-5 section showed the bumps well. No single view showed the blocked holes as a problem.

**3. Confusing or missing**
- `front` looks from -y. I named the +y holes `vents_front`, so the front view showed a plain wall. That was my naming, but a reminder in the quick reference would help.
- After my fix the water note disappeared. A line saying "drains fully" would be better evidence than silence.

**4. What I could not write**
I didn't find a way to declare a snap between two parts and have the brush pushed through with the arms bending, giving insertion and pull-off force. I only looked up `flex_strain`, so there may be one I missed. As a result, grip is unproven. I also didn't build the head-size limits I quoted; `sweep` might have covered some of that, but I didn't try it.

**5. Most useful single change**
A snap-fit declaration for custom arms, such as `brush snaps past cap.bump_r, cap.bump_l`. It would replace both warnings, work out the bend from the overlap, check strain and report the push and pull forces.
