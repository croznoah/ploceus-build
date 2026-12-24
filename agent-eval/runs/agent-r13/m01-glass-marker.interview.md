# m01-glass-marker

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Edge bevel (`E0904`), the main time sink: errors in four builds.** It names one corner per part, so fixing that corner only revealed the next. It should list every blocking corner at once. It should also suggest what worked: make the shape stand slightly proud of its neighbour, so its top edge is a separate loop.
- **Contradictory advice.** For the fish it said "give the outline's corners a radius", but the corner was the end of a `spline`, where `E0341` forbids a radius. It should say "put a short straight piece between the spline and the corner".
- **False alarms.** `W0511` said the flower's `charm` "is not connected to the rest of the part", and `W0526` said the star's stopped short of the ring. Later lines joined both, and `single_solid` passed. These should judge the finished part, or say "joined later by `petals`".
- **`flex_strain` depended on solve time.** It gave 1.75% and passed, then was skipped at the same 1.75% after I changed only the fish. The heart's result should have been reused. My 10 mm stem result was also only an estimate from an unfinished solve, which I should have told you.

**2. What would have shown them**
- The top studio render showed the missing bevels on the cat and fish, but not why. A view marking all the blocking corners would have.
- `single_solid` already contradicted the connection warnings.

**3. Confusing or missing**
- One result read "0.02 (2%…)" and failed against `<= 0.02`. It needs another digit.
- The loads section gave about 4.9 N per arm, while the check said 11.5 N, without explaining the difference.
- The quick reference does say a spline's end points "stay corners (and take no radius)". I still got it wrong on the cat's ears, so an example with a rounded corner near a spline would help.

**4. What I couldn't do**
- Bevel the whole merged outline in one line.
- Round a corner where a spline meets a straight line.
- Check how hard the clip snaps on or pulls off, or which stem sizes it holds. I found only arm strain and clearance, so the 7 mm lower limit comes from the opening width, not a retention test.

**5. Most useful single change**
Make bevels work around sharp corners between curved sides. Failing that, have `E0904` list every blocking corner with a fix that works for each.
