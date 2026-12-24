# h09-enclosure-fan

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Simulations in split files.** Six checks were skipped with "not simulated: write it in the design's own file". They were already in `design.weave`, the file I was building. Moving them to `lid.weave` gave the same message. It should say something like: "Simulations don't run in a design that uses `include`; merge it to run them", if that is the rule. I inferred the rule from two failed tries and a merged copy that worked. The strength skip was worse: "nothing loads `lid`: add what pushes on it", although the `load` and `fixed` lines were there. I only read the first 60 lines of the files doc and grepped the rest, so I may have missed an explanation.
- **Placing the grille spokes.** I needed a rib starting at the lid's underside and growing up into the plate. My first try, on `box.body.top`, was refused because only a part's first feature can stand on another part's face. The next fix said to "give the start point with `at {x: …, y: …, z: …}`", but not how to get a face's z. `.z`, `.center` and `height()` all failed. The message should say that a face's height can't be read, so use a shared `let`.
- **Fan nuts.** Placing them at `fan.holes` gave W0584, "does not look like a hex nut trap". A loose nut behind a bought part is normal. With `at` removed, the nuts are neither checked nor drawn.
- **`box_h` in `fan.weave`.** "unknown name `box_h`" suggested defining it. It could have added that `box.weave` has a `let` of that name, and that `include` doesn't share it.

**2. Would a view or line have shown it?**
- The skip lines and the end line did show that the simulations hadn't run, but not why.
- The top view and "3 SEPARATE SOLIDS" showed the missing spokes clearly.
- No view would have explained the simulation limit.

**3. Other confusing or missing things**
- The sims doc says "These run after the build, from lines and checks in the design's own file". That doesn't tell you a split design gets none.
- The fan-case example is a single file, and I saw no split version.
- The merged build's airflow result listed every opening, and repeated the list in two checks and a note. A total and the worst opening would do.
- W0521 warned that the fan screws "cross a 16 mm gap" when `lid.weave` was built alone. It went away once `lid.weave` included the fan.

**4. What I couldn't write**
- The height of a face as a number, or a feature on a face growing into the part.
- Heat, airflow and load checks that stay in the user's split project. They are not in the delivered files, so they won't re-run after edits.
- I also had no command for merging split files, so I scripted it. I didn't search the CLI docs for one.

**5. The single most useful change**
Run simulations across included files. `ploceus split` is the recommended layout for larger designs, and here it meant no heat or strength checks. Until then, state the limit in the skip message and the files doc, and offer a merge command.
