# i18-plywood-stool

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should say**
- **Processor limit.** The first build stopped with "NOT FINISHED: stopped after 85 s of processor time (14 s on the clock)". The advice was "make what was slow simpler, or take that line out". The render in the same call then reported "4 checks pass", and a plain rebuild finished. The message should say "run the same build again first; finished solves are kept", if that is what happened. It should also name the slow check. It only said "running when it stopped: heat, water and movement", and my design had no heat or water.
- **Sideways push.** `assembly_safety` gave no figure: "did not finish within its budget (14.0 s…)". It suggested `fine: true`, "for a run of up to 20 s". I did not try that, and I should have before replying that it couldn't be simulated. A rough lower-tier answer, marked as rough, would have helped.
- **Part names.** I wrote `side[1]` in the file, but `--part side[1]` gave "no such part (or it did not build)". The name it wanted was `side1`. The message should list the part names or accept both forms.
- **Router corners.** My grep of the docs for dogbone, plywood, router and similar words returned no matches. I worked out the corner reliefs myself.

2. **Would a view have shown it?**
- The missing reliefs would show in a zoomed top view of a slot, which is how I checked mine. No digest line covers it: `makeable` says "holes and strips wide enough" and doesn't mention inside corners or a bit size. I didn't test whether it would catch a sharp corner.
- No view would show the sideways looseness or the top being held only by friction. A digest line such as "`top` lifts off +z, held by nothing" would.

3. **Other confusing things**
- The N0305 note says "`side1` tips over if tilted 4.2 deg… widen or lengthen the base". That treats one panel as standing alone, though it is slotted into the rails. It should judge the assembled stool.
- One result said "`top` on `side1` pressed with 0.752 N, sliding", with no hint whether that matters.
- `made: cut` doesn't say whether it means laser, router or both.

4. **What I couldn't write**
- I found no way to state a cutter diameter and have inside corners relieved, so I wrote separate cylinder cuts for each set of corners.
- I also didn't find a slot-and-tab or half-lap joint that cuts both parts from one line, or a sheet nesting command. I did the 800 × 600 layout by hand. I didn't search the docs for either, so they may exist.

5. **Most useful single change**
Add a router setting to `made: cut`, for example `made: cut bit: 6`. It should add dogbones where another part seats, warn about inside corners the bit can't reach, and come with a short plywood joint example in the docs.
