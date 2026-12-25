# dd13-aquaponic-siphon-edits

## Problems

A reviewer passed the design.

## Answer

1. **Problems, in order**
   - **Guard strength never proven.** `check safety_factor(guard)` was skipped: "FEA would need about 195,462 tetrahedra… more than mesh and solve in the 5 s fine budget". Its advice was "a larger radius there (wider facets), or a chamfer, meshes far coarser", which doesn't help a thin slotted tube. `fine: true` was skipped too, with a budget of only 7.5 s, though the docs say "up to 20 s per part". My simplified test guard needed even more elements (317,194). I dropped the check and its load, and used a hand formula. The message should say "this shape can't be solved here; check one bar like this: …".
   - **E0329 on the bell inlets.** I combined `box(x:, y:, z:)` with `spin`. The error was clear and its fix worked. But the instructions say only that `box(x:…)` "sets world-axis dimensions on any face", not that it can't be spun. My first version, with the inlets at 45° steps, built without comment even though those cutters weren't turned to face the wall. I spotted that from the code.
   - **W0513 on the guard foot.** The instructions say the first feature stands at z=0, but not that a later `add` without `at` gets a warning.
   - **W0570, bell hits lid.** This was a very good message: it gave the exact `check sequence(...)` line to add.
   - **My own miss:** the first guard had an open top only 10 mm above the gravel. No tool message was at fault.

2. **Would a view have shown them?** The section view showed the open top, but nothing pointed to it as a way in for gravel. The bottom view of the bell shows the inlet directions. No view would have settled the strength question.

3. **Confusing or missing**
   - `part bed fixed` put the grow bed in the bill of materials as "416.1 g PLA (assumed)". The docs name `fixed` beside `reference` as needing no material, so I expected it not to be listed as something to make.
   - "stands on `pipe` (z -5)" is odd wording for parts that stand on the bed floor.
   - `ploceus search "bell siphon"` found no example, and the catalogue had nothing for `pipe 25`. I assumed the pipe's bore and the seal size.

4. **What I couldn't do**
   - Check that the siphon starts at 150 mm and stops at 30 mm. I could only check edge heights.
   - Check the open area of a passage directly. I wrote those sums by hand as `require` lines.
   - Check that particles of a given size can't get in.

5. **Single most useful change:** make strength checks work on thin slotted or perforated shells, with a shell or beam-frame model or a longer time budget on request. For this kind of design, a `flow_area(...)` check would come next.
