# e07-headphone

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Strength check skipped (two builds).** The first arm had a spline crown and small fillets, and the mesher ran out of time. One message blamed `arm.neck.side(-y)` and suggested a larger radius; the next only said "ran out of time". I rebuilt the arm with simpler geometry and it solved, but I don't know which change fixed it. It should name the sliver faces or edges with their sizes.
- **`E0101`, my syntax error.** I wrote `[-4, -7, r: 3]`. The docs have `[x, y, r]`, but I sent the edit in the same call as the grep that showed it. The fix text talked about named points; it should say "to round this corner write `[-4, -7, 3]`".
- **`W0524`: "a corner the kernel cannot round yet".** It listed the edges but not the cause. My guess is the tangent or coplanar joins between hub, neck and saddle. If so, it should say "make these one outline".
- **`W0581`: "13.7 mm too long: the hole in `desk` ends 6.4 mm below the head".** This was wrong for my design. The bolt's head sits against the desk and its thread points down, but the tool assumed it was driven up into the desk. "Use a 6 mm screw" would have been harmful advice.
- **`W0584` on the lock nut.** The round recess was deliberate, for a socket. The message should offer "or a round socket recess", without needing an `accept`.
- **Chamfer caught the hole rims and peg.** `base.bottom.edges` after the cuts included them. My instructions did mention `edges(base.bottom, base)`; I missed it.

**2. Would a view or digest line have shown it?**
- Chamfer: yes, the digest line "14 edges (8 along `base`, 1 along `bore`, 4 along `screws`, 1 along `peg`)" showed it.
- Sharp edges: `W0524` and the arm render.
- Bolt: the `x=0` section shows the pocket and recess, but no bolt, washer or nut. I worked out that stack by hand, so nothing in the build confirms it.

**3. Other confusing things**
- `N0200` still says the pivot bolt has its "first bite into `desk`", which is false.
- After I moved the bolt to `plate.head`, its length was "not checked". The build then passed with that only in a note.
- "it is held part way along, not at an end" was hard to turn into an action.

**4. What I couldn't write**
- I found no way to state a bolt stack: head here, through these parts, washer, nut there, pointing down. `nut: arm.trap` is documented for a nut trap; I didn't try it with a round recess.
- I didn't find an arc-slot shape in my search, so I made one from a three-point `stroke` with a bend radius.

**5. Single most helpful change**
Let `hardware` take a direction and a full stack, for example `from plate.head toward -z washer nut: arm.nutway`. Then draw it in sections and check grip length, thread through the nut and socket room. That would remove the false warning and the hand calculation.
