# n10-tilt-solar

## Problems

A reviewer passed the design.

## Answer

The geometry built first time. Most of the trouble was in the strength checks and in checking the three settings.

**1. Problems and messages**
- **Buckling:** the check was skipped with "`strut1` is not loaded in compression in case lean, so it does not buckle". I had loaded the strut's top hole towards its foot, which should be compression. I didn't look into why, and used a hand formula instead. The message should give the axial force it found, its sign and the axis used.
- **Worst case:** with no `case:`, that check answered only for `wind_behind`. The docs say it "answers for the worst of all cases".
- **Strength checks:** the first build skipped all of them because the solver ran out of time, and building again fixed it. The end line should say "build again to finish 8 checks".
- **E0641:** my load point was in the middle of a bolt hole. The message gave the distance, but not that the point was in a hole, or how to load one hole of several.
- **False alarms on bolts:** "bites into nothing in the design" appeared for bolts that get lock nuts. Thin nuts sitting on their bolts were reported as "falls clear of everything".

**2. What would have shown them**
- The `loads` block listed directions, but not tension or compression.
- The variant lines gave sizes but no pass count or margins. I built separate copies at 20° and 50° to see those.
- No view showed the lock nuts, so I worked out nut room and bolt length by hand. The studio view left out the panel and slabs.

**3. Other confusing points**
- "machined, held 7 ways up" is no help for sawn and drilled angle.
- The colour list above each render takes up much of the picture.
- Long doc output lost its beginning ("…truncated…"), partly because I asked for too much at once.

**4. What I couldn't write, or didn't find**
- Aluminium angle as a stock section, with a cut list. The catalogue "has nothing for `aluminium angle`".
- A tilted working plane. I wrote the trigonometry myself.
- Wind on a ballasted frame, with sliding and uplift. I used hand formulas.
- Concrete as a material. I based one on glass with a changed density.
- A nut and washers as part of a bolt line, without a nut trap.

I also never modelled the change from one angle to another, or ran `assembly_order()`.

**5. Most useful single change**
Show every check's result and margin for each variant, in one table. For a mount with three settings, that is the main question.
