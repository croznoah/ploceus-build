# h-phonestand

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what I assumed:**
   - **Where the reference phone pivots when tilted.** I assumed `box(...) at {x, y, z} tilt 25 toward +y` stands the box on the `at` point and tilts it about its bottom edge. It doesn't. The first build put the phone 3.6 cm³ into the stand. The extents showed it tilts about a point I couldn't work out: I asked for y = −14.5, but the centre came out near y = +1.5. I didn't seriously consider other pivots, and I didn't load `ploceus-placement`, which may explain it. I fixed it by trial: two rounds of nudging and reading the digest.
   - **Hand-computed profile.** I worked out the polygon points with trigonometry by hand (`[22.9, 62.4]`, `[-3.4, 6]`). So the 25° angle, the backrest length and the ledge depth aren't settings. Changing the angle means redoing the maths. I considered building the points from `let` expressions with sin/cos but didn't check whether the language has trig functions. A reviewer passed it, but the design is less adjustable than it should be.

2. **Did I see them?** I saw the overlap at once from W0520, which gave the volume and region. That was good. The pivot itself was never visible; I only saw where the result landed. If the digest had said "tilted about (x, y, z)", I'd have known at once. The rigid profile showed up nowhere. Only a review of the design would catch it.

3. **Confusing or missing:**
   - The instructions describe `[tilt angle toward dir]` but never say what it rotates about.
   - The outlines skill says "points are (y, z)" for `along -x`. That's clear. But it doesn't say whether point coordinates can be expressions such as `sin(65)`, or whether trig functions exist at all.
   - The overlap warning's fix, "move one, or make room", is generic. That's fine here.
   - The `checked:` note was honest and useful: "Not checked: … whether it does its job."

4. **The single change that would most help:** state the tilt pivot in the docs and the digest. Better still, let a feature tilt about a named edge or point, for example `tilt 25 toward +y about bottom`. Placing a leaning reference object against a sloped face would then be direct instead of trial and error.
