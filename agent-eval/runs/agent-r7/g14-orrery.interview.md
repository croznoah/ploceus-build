# g14-orrery

## Problems

A reviewer passed the design.

## Answer

1. Problems, in the order I hit them:
- **Function returning an outline.** I wrote `let web(g) = polygon(…)` and then `web(0)(h: lid_z)`. The error was "only named functions can be called". The quick reference shows `let peg(d, h: 6) = …` and `key(h: 5)`, but not that the two can't be combined. The message should say: "a `let` with arguments can't be called twice; put `h:` in its arguments: `let web(g, h: 3) = polygon(…, h: h)`", if that form works. I didn't try it; I wrote out the points instead.
- **Gear phase.** All three meshes started tooth on tooth. The fixes were exact, but `check meshes` said to turn `idler.g` by -3, and W0710 said `spin 3`. For the moon pair, one said to turn the lid gear by -1.5 and the other to turn the pinion by 18. Both should name the same gear and number.
- **Gear chamfer.** W0755 told me to put `chamfer: 0.3` on the 10-tooth `moon_pinion`. That failed with E0520, "a side shrinks away to nothing". The docs say "up to a third of the module". They should give a lower limit for small tooth counts, and the fix should be tried first. 0.15 worked.
- **Follow-on error.** That failure also gave E0576, "`lid` does not move… give `lid` a joint line". That is wrong advice for a fixed gear, though it did say it might come from the first error.
- **Foot chamfers.** The W0755 fixes for `crank` and `moon_carrier` caused W0598 slivers.
- **My own mistakes.** The crank gear's pad ran under the idler teeth, and my first crank lead-in left a ledge. W0755 and W0751 caught these.

2. The digest showed every one of these. For the pad, a section at y=0 zoomed on the crank gear would also have shown it. W0755 gave the place, but called it an elephant foot problem. "`idler` teeth overlap `base.pad3` by 1.7 mm in plan, touching at z 5" would have been clearer.

3. Other points:
- "checked over 3 turns… `year_wheel` turns only 90°" was clear and useful, but I had to build a temporary copy with a `range` to check the year.
- `gap(moon, sun)` reads "at the closest", but seems to be measured only as built. It should say so.
- The digest is long. "Form (advisory)" lines and passing print notes crowded out the problems, and one result was cut off.
- `ploceus inspire orrery` and `search orrery` gave me nothing I could use. The examples I saw were phone stands.

4. I wanted:
- a hull or tangent outline round circles (I searched the outlines doc for "hull" and "offset(" and found nothing, so I worked out the tangent points by hand)
- gears that set their own phase from the `gear` line
- a way to check a full turn of the slowest part without editing the joint

5. Set gear phase automatically from the `gear` joint line, or at least give one agreed `spin` per pair. That would have removed three of the five failed checks in my first build, and probably affects most gear designs.
