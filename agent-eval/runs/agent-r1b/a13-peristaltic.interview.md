# a13-peristaltic

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**
- **Roller gap:** `gap(roller_a.body, body.track)` gave 0.5 mm, not the 1.6 mm squeeze gap. It had measured down to the ledge, because a cut's floor counts as part of the feature. My first check (`<=` only) therefore passed for the wrong reason. The result should name the two faces and the point it measured, and suggest `.side`.
- **Body strength:** FEA was skipped as too large, even with `fine: true`. It blamed `drain.side` and `relief.side`. I removed the body's load and check from the design and tested a simplified copy, so `design.weave` has no body strength check. The message should offer to ignore small holes.
- **Rotor strength:** this check passed, then was skipped after I added a chamfer that left a sliver. The skip message should point to that W0598 sliver as a possible cause.
- **Bearings:** `x2` at one seat gave W0580, "has 1 place". It should say to write one line per seat.

**2. Would a view or digest line have shown it?**
- **Gap:** the x=0 section shows the ledge under the roller, but a dimension drawn on it would have made the error obvious.
- **Sliver:** W0598 did show it.
- **Strength:** the `skip` lines were clear that nothing had been checked.

**3. Confusing or misleading**
- The thumb screws "bites into nothing in the design", though the same line mentions the insert.
- "DRIVER BLOCKED for 4 of 4" named the lid, which goes on after the motor screws.
- "first bite into `lid` 35.737 mm below the hole's face" was meaningless for the rotor axle holes.
- For an unused `accept W0527`, the fix was "did you mean `W0520`", an unrelated warning.
- `--section` with studio style stopped with "sections and highlights require engineering style". I'd rather it switched style and said so.

**4. What I couldn't write**
- A soft tube that is meant to be squeezed. I drew it round and accepted three overlap warnings, which could also hide a real collision.
- I found no way to place one part three times, so the roller is written out three times. I only did a quick search, so the docs may cover it.
- Pumped volume per turn. I calculated it in Python, so it's only a comment and won't follow the params.

**5. The one change that would help most**

Add a soft or compressible reference part with an allowed squeeze, such as `tube reference soft squeeze 1..2 mm`. Intended contact would then be checked against limits instead of accepted as a warning. It would also help with seals, gaskets and grips.
