# h02-price-tag

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the tools should have said**
   - **Clip force and strain were never simulated.** `flex_strain` skipped with "did not finish within its budget (5.0 s, stopped with 65% of the load on)", even on a narrow test slice. It suggested `fine: true`, which then hit the 90 s processor limit ("NOT FINISHED"). The message should estimate the cost first, or suggest a 2D slice for a constant profile. I worked around it with ordinary force checks, so the 14 N and 12 N I gave are scaled estimates.
   - **Load units.** `load grip on …` was read as 1 N, because `grip` has no unit. The loads list said so, but it should be a warning when a `flex_` check is present.
   - **W0755** said "the fit binds" and advised widening the gap, which would remove the grip. For a `soft` part pressing on something, it should be a note.
   - **W0520** came back in the unfinished build although the clip was already `soft`. It should say that the soft-part test hadn't run.
   - **My own miss:** there is a shallow groove, about 0.3 mm, where the tilted frame meets the top arm. I saw it and didn't mention it to you.

2. **What would have shown them**
   - The `x=-10` section showed the groove; no digest line did.
   - The loads list showed the 1 N reading.
   - The deflection result showed my first force guess (35 N for 1 mm) was far too high.

3. **Other confusing points**
   - After I added the `pushed` case, `deflection(clip) >= 1.4 mm` switched to reporting that case, although I meant it for the spring arm. I should have named the case, and the docs could warn about this.
   - The studio front view of a white part was nearly blank.
   - The quick reference doesn't mention the cost of `flex_strain`.

4. **What I couldn't write**
   - I wanted to draw the frame upright and tilt it as a group. I wrote trigonometry helpers for every point instead. I didn't search the placement docs, so a way may exist.
   - I also wanted to give the shelf's 1 mm squeeze and get the grip and pull-off force directly.

5. **Most useful single change:** a fast, reliable spring-clip check. Given the overlap with a reference part, it would report force, strain and pull-off force, using a 2D section where the profile is constant.
