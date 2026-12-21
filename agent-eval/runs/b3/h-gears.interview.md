# h-gears

## Problems

A reviewer passed the design.

## Answer

1. **What went wrong and why.**
   - I skipped step 3 of the workflow. I never rendered the design, never cut it open, and never checked it against my own requirements list. I also never wrote that list at the top of the file.
   - I took "0 warnings" to mean the gears mesh. I assumed W0520 reports collisions between ordinary parts. The docs only clearly say it does that for reference parts and for teeth that collide. I didn't check whether it applies here.
   - I wrote `spin 180 / gear_teeth` from the shapes skill's note and never tested it. I didn't load `ploceus-placement` or `ploceus-params` before using `at … spin` and `param`. It built, but I never confirmed the spin turns the right way or by the right amount.
   - My probe evidence was weak. I checked 3 points, and one of them was the bore centre. "Inside pinion" at (10.3, 0) shows the pinion tooth reaches there. I never probed the large gear's tooth gap at that point.
   - I did think about whether the teeth would collide. I applied the half-tooth turn up front instead of testing it.
   - My reply said a pinion tooth sits in a gap of the large gear. That was reasoning, not something I had seen.

2. **Would I have seen it?** I never looked, so I had no chance. A render of the top view or a `--section z=4` would have shown the mesh directly.

3. **Confusing or missing.**
   - The build line "0 errors, 0 warnings" reads as "the design is fine". Nothing in the digest says whether parts were checked against each other.
   - The shapes skill says "if the teeth collide (warning W0520), turn one gear half a tooth with `spin 180 / teeth`". It doesn't say which gear to turn, or that `spin` goes after `at`. It also doesn't say that a shifted gear gets no warning.

4. **Most useful single change.** Have the build print an explicit line for part-to-part contact, such as "pinion/gear2: no overlap, min gap 0.0x mm". It should work for any two parts, not only reference parts. Gears get an "ok" or a warning, so the result doesn't depend on me remembering to render and probe.
