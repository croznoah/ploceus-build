# q03-pan-lid-rack

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Tilt limit.** I wrote `tilt 90 - lean toward +x` (82°) for the example lids and got E0538: "must be more than 0 and at most 75 degrees". The limit is in the placement doc, but I hadn't read it before writing. The quick reference only says "`tilt 20 toward +x` leans a feature", so it should add "up to 75°, not cones or revolves". The error's fix, "say which way it goes: `along +x`", doesn't help at 82°. It should suggest what I ended up using: `sweep(circle(d: …), along: path([…], […]))`, which takes any direction.
- **Cones.** I also tilted a cone. The doc says cones "cannot be tilted yet", but the error only mentioned the angle, so fixing that alone might have led to a second error.
- **Lid and lip overlap (W0520).** This message was good: it gave the volume and the range. It was partly caused by my crude dome shape. I opened the lip outward and it cleared.

2. **Would a view have shown it?** The digest showed all of these directly. The overlap was too small (1.6 mm³) to notice in my section render, so the warning line was what mattered.

3. **Confusing or missing**
- N0303 said `lid3` "does not stay: it moves 4.6 mm and comes to rest on" its own stand. That could be harmless settling or a real problem. It should say whether the lid is still held upright. I didn't look into it, and I didn't mention it in my reply.
- The load note says the force "drags on it and does not push into it". I had loaded the post's top face sideways on purpose, and it was unclear whether the note was a criticism.
- Polygon sides are numbered, so I counted points by hand to find `side(9)` and `side(5)`. The digest doesn't say where each one is.
- Nothing prompted me about the main doubt, whether 90 mm was the total closed height. I had to work that out myself.

4. **What I couldn't write**
- A disc or cone leaning at any angle, in one line.
- Names for polygon edges, such as `rest` or `lip`.
- I also didn't find a way to state the clear space above an open drawer and check the lids against it, though I didn't search the docs for one.

5. **Most useful single change:** let any shape point along any direction, such as `along [cos(8), 0, sin(8)]`. That would have avoided all three errors in my first build.
