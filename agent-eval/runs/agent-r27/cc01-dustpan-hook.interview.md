# cc01-dustpan-hook

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should have said**
- **Peg through the back of the plate:** in my first version, the peg's rounded start stuck 0.5 mm out of the wall side. That was my mistake, but no message named it, even though I had written `rests hook.plate.side(+y)`. It should say: "`arm` sticks out 0.5 mm past the face that rests on the wall".
- **Failed chamfer:** E0520 said "try a smaller chamfer (smaller sizes tried (0.6, 0.4, 0.25) do not build either)", which contradicts itself. It should name the edge that blocks it.
- **Chamfers that did almost nothing:** one build reported "chamfer 1 on outside: 33 edges" but removed only 0.3 mm³. A later one listed 35 edges and −22.1 mm³, with no warnings, while the render showed patchy bevels. Both should warn that most of the edge length was not cut.
- **Pinched root:** a fillet after the chamfer left a pointed, weak joint with no shape warning. Only the safety factor (1.08) caught it. Its fix said "squeezed or pulled straight along there, not bent", which looks wrong for a peg loaded sideways.
- **Extra edge picked:** `edges(plate.side(-y), arm)` also rounded the plate's full-height edge. The digest did say "1 along `plate`", but not why.

**2. What showed them**
- **Peg through the back:** the right and back views, and `y -27..0.5` in the digest.
- **Pinched root:** the front view.
- **Patchy bevels:** the iso and right views, and the small mm³ figure.
- **Extra edge:** the front view.

**3. Other confusing points**
- One E0520 fix offered a line, then said "as written it does not build here, so adapt it".
- The sweep error said "Leave this feature out and tell the user". Pointing to a polygon or stroke would have helped more.
- The quick reference says "Round last", but doesn't say how to bevel an arm that sits flush with a plate and also needs a rounded root. I only searched the outlines topic for `stroke` and never opened the `edges` topic, so it may be covered there.

**4. What I couldn't do**
- Add a sweep with rounded edges flush with the plate's side.
- Chamfer the peg and round its root as separate features. I had to draw the plate and peg as one outline.
- I also wanted to test a 9 mm hole sliding along the curved peg. I didn't look for a tool for that, so the 10 mm handle limit is only my hand calculation.

**5. The one change that would help most**
Make edge rounding honest and reliable: report the length actually cut against the length asked for, warn when they differ, and name the blocking edge with a fix that has been tested.
