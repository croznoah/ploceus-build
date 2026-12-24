# f02-door-stop

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **`E0641`, "`wedge.body` has no face `side(+z)`":** I loaded the ramp as `side(+z)`, but it tilts 8.1°. The message was good: it named `side(3)` and the tilt. But the quick reference uses `side(+z)` in its load examples and never says a sloped face doesn't count. It should say: "a sloped face is not `side(+z)`; use its number or `facing(+z)`". I didn't test `facing` here.
   - **`W0755`, "the flare closes the gap there, so the fit binds":** the door is meant to touch the wedge, so there is no fit to bind. The suggested chamfer was worth having and built first time. The message could say "if they are meant to touch, this only matters for looks".
   - **`W0514` on the ridges:** this was my own spacing mistake, and it showed only when I built at `gap = 8`. The normal build said nothing about the rest of the declared `8..16` range.

2. **Would a view or digest line have shown it?**
   - The front view shows the slope, but not the face's name. Face labels on it would have prevented the first error.
   - No view at 12 mm could show the ridge problem. A digest line such as "at gap = 8: W0514 wedge.ridges" would have.

3. **Confusing or missing**
   - `N0303` still said the door "does not stay" after I marked it `fixed`. Either `fixed` should silence it, or the note should say why it doesn't.
   - `N0600` was hard to read: "14 separate pieces (two arms or legs share the load)" describes a solid wedge with grooves. It also gave a section of "45 x 94.7 mm" on a part 19.4 mm high, without explaining the direction of the cut.
   - The safety factor of 17.2 holds the sole fixed, so it says nothing about sliding, which was the actual request. The digest should say so.

4. **What I couldn't do**
   - I found no way to check slip, such as `check slides(wedge, on: floor, friction: 0.6)`. I used `atan(rise) <= 10` instead, which is only a rule of thumb. I didn't search the full docs for a friction check, so one may exist.

5. **Most useful single change**
   - Add a friction and slip check for parts held by grip, and mention it in the strength guidance. For this design, it would have tested the main requirement directly.
