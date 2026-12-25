# u01-sponge-holder

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message should have said**
- **Wrong face held.** I wrote `fixed rack.floor.bottom` on an outline laid `along +x`, so it held an end face, not the underside. The safety factor of 1.46 was solved on that support with no warning. The quick reference does explain this, but only for `along -y`, and I missed it. A warning could say: "`floor.bottom` faces -x; the underside is `floor.side(1)`".
- **Corner radii too big (E0341).** This was my mistake. The `base` message was clear and named the points. The `stroke` one said only "the stroke's bends do not fit between its points", and should name the bend and the largest radius that fits.
- **Misleading hint.** "may only come from `rack.base` failing" appeared on two real faults: the stroke's own radii, and the rib corners cutting into the sponge (W0520).
- **Large sponges failed (E0321).** "a side or a round of it would vanish, or it has a spline side" doesn't say which side, or how far it can grow.

**2. What would have shown them**
- The digest did show the wrong face: "348.7 mm², 1 face, facing -x". I only caught it after a failed check made me look. A render marking the held faces and load arrows would help.
- Nothing in a normal build shows that a value inside a `param` range breaks the model. I found that by editing copies with `sed`. `ploceus sweep` was listed, but I didn't try it. I tested only some sizes, not the full ranges of `grip_h`, `rib_w`, `fall` and others.

**3. Other confusing things**
- The skipped strength check said "nothing holds `rack`… add the faces it is held by", though I had written a `fixed` line. The real cause was the failed `base`.
- "1 error, 0 warnings; 5 checks pass" reads too well for a partial model.
- The strength fix "print it on its side" ignores that this is a wide tray, which would then probably need support.

**4. What I couldn't write directly**
- I found no direct way to write a tray with a sloping floor. I used a block, a cut, a wedge and an `intersect`. There may be a better way in the docs, as I only searched parts of two topics.

**5. Most helpful single change**
- Build each design at the ends of its `param` ranges automatically, and report which values fail. The wrong-face warning is a close second.
