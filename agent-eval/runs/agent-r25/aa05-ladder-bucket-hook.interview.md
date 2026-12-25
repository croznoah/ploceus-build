# aa05-ladder-bucket-hook

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **`assembly_safety(hook, tight: 1000 N)` was skipped:** "stopped solving for how the parts press on each other (it did not settle)". It suggested `fine: true`, which I didn't try. I switched to separate `safety_factor` checks with each part fixed at its bolts, so the joint was never solved as an assembly. The message should name the contact that failed to settle and say whether `rests`-only supports, with nothing `fixed`, can cause this.
   - **Tiny load face:** my first seat had only a 0.2 mm flat, so 100 N sat on 6 mm². The digest listed the area without a warning. It should say "load face is only 0.2 mm wide; did you mean the rounds beside it?"
   - **The lap joint overlapped by 0.2 mm:** this was my sign error. W0520 gave the exact range, so I fixed it straight away.
   - **Flex:** the fix line said "1.08× deeper". I made it deeper but also set 40% infill in the same edit, and flex rose from 3.76 to 4.79 mm. Mixing the two was my mistake. The fix line could also offer width and infill, since bed size limited the depth.

2. **What would have shown them**
   - The `loads` lines showed the tiny face, and W0520 showed the overlap. The right view didn't make either obvious.
   - A render of deflected shape would have helped show where the flex came from. I didn't look for one.

3. **Confusing or missing**
   - W0755 said "the fit binds" where the handle and rung simply rest on the bracket. That is contact, not a sliding fit.
   - `side(14)` meant counting polygon points by hand. I confirmed it only from the direction and area in the digest.
   - "over the budget of 8000" shortened some notes, so I had to rerun with `--detail all`.

4. **What I couldn't do, or didn't find a way to do**
   - I wanted to check that the bucket hits the leg before the ladder when it swings. I worked that out in Python. A hinge on the bucket with `--pose` might have done it, but I didn't try.
   - I wanted to tilt the ladder under the finished bracket. Changing `lean` reshapes the bracket too, so those test builds didn't prove that one printed bracket fits other angles. A scratch file with separate ladder parameters might have worked.
   - I wanted to name polygon edges, such as `seat` or `foot`.

5. **Most useful single change:** make `assembly_safety` give a usable answer for two bolted parts that only rest on something. That is the real load case for any hook-on bracket. If it can't, it should name the contact that failed and give a working example.
