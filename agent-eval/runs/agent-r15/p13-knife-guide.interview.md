# p13-knife-guide

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **`include` and names.** My scratch test failed with `error[E0206] unknown name 'toe_x'`, though `design.weave` defines it and the test file includes that file. The instructions only say "a design there takes files with `include "../…"`", not what comes across. The parts and checks did; at least `toe_x` did not. I didn't look up the rule in the docs. The suggested fix, "define it first with `param toe_x = …`", was misleading. Better: "`toe_x` is a `let` in ../design.weave; include does not share it", plus how to share it. I worked around it by copying the whole design into the scratch file.
- **`stands on the table (z 13)`** (N0102). The caps hang on the stone, whose bottom is at z 0. The note seems to ignore the reference stone and take the lowest printed face as the table. It should say "rests on `stone`; lowest printed face is z 13".

2. **Would a view have shown them?** The include failure was already plain in the build output and in the render's "PARTIAL MODEL" title. The front view shows the z 13 note is wrong. No digest line confirmed the thing that matters here, the ramp angle to the stone, except indirectly: the text line says "facing +z tilted 15° toward +x".

3. **Other confusing things**
- `min_wall(guide15) is 2.182 mm`, while the ramp's low end is 1.2 mm thick by design. It may leave out wedge tips on purpose, but the message doesn't say so. I should have questioned it; instead I set the limit at 1 and moved on.
- "fine FEA: the quick one could not answer" and "stopped refining at 29586 tets" leave it unclear how far to trust the safety factor of 21.
- The chamfer line "2 of them: 33 mm each, part of the … outlines: 47 mm long each" was hard to follow.

4. **What I couldn't do.** The `include` test was the only thing I wrote that was refused. I also wanted a direct check such as `angle(guide15.body.side(3), stone.block.top) == 15`. I didn't see one in the quick reference, but I didn't search the full docs, so it may exist. I used a mock blade instead.

5. **Most useful single change.** Make `include` share top-level `param`s, `let`s and shape functions, or have E0206 say that the name exists in the included file and how to reach it. Testing a design from `scratch/` is the recommended workflow, and this breaks it as soon as a test needs the design's own dimensions.
