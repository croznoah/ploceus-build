# c01-shims

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Sloped face name.** `body.side(+z)` gave E0514. The fix, "did you mean `body.side(3)` (tried: it builds)? (it faces +z tilted 1.6° toward -x)", was excellent. The quick reference was the gap: it lists `.side(+x)` and `side(start)`, but not numbered polygon sides. It should say "side(n) is the edge from point n to point n+1". I inferred that rule from this one case, so please check it.
- **Text ran off both edges.** This was the most serious problem, and no warning named it. The digest only said "also opens through body.bottom, body.top". That is hard to decode, because on a polygon laid `along -y` those are the front and back faces. It should say: "text '3 mm' is wider than the 30 mm face and is cut off at both edges; make it smaller or `spin 90`".
- **Text direction.** I assumed text would read along x, but on this sloped face it read across the width. The digest should state the reading direction, e.g. "reads toward -y".
- **Turning the text.** I guessed `rotate 90` and got E0106. It lists the valid clauses, including `spin`, but should say "did you mean `spin 90`?". I had searched the docs in the same call, but cut the lines at 400 characters, so the docs may well cover it.
- **W0512.** Giving only `x` on the slope warned that the point was "-0.55 mm off the face". The fix says to give "only the coordinates across it", but I had given only x. It should say "z was filled in from the face centre; leave it out and it will follow the slope", or just do that.

**2. What would have shown it**
The top view showed the cut-off text at once. The digest had a clue too: the label's range `y -72..-42` equalled the full shim width. The other problems were already reported as messages.

**3. Other confusing points**
- "Missing coords in `at` default to face centre" is a trap on sloped faces, as with W0512.
- W0512 and W0600 named only `shim1.label`, though the same line makes all four labels. "Also on shim2 to shim4" would help.

**4. What I couldn't write**
- `z` on the slope without working it out: I had to write `tip + (t - tip) * (length - 22) / length`.
- `side(+z)` for the face that mostly points up.
- I also hand-wrote the row centring as `i - 2.5`. I didn't check whether there is a better way inside a part loop.

**5. Single most useful change**
Add a warning when text is cut off by the edge of its face, giving the text's size, the face's size and the reading direction. The design had 0 errors and all 8 checks passing with clipped labels, and the one warning was about something else.
