# e03-bike-hook

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Corner radius syntax.** I guessed `[x, y] r 14`. The quick reference in my instructions never shows a rounded polygon corner; the outlines doc does (`[x, y, r]`), but I ran my grep of it in the same call as the first build. E0101 said "separate arguments with commas", which is the wrong fix. It should say: "to round a corner write `[34, plate_h, 14]`".
- **Several loads in one `loadcase`.** I indented the second `load` deeper to line it up, and it was read as a continuation. The message "`load` does not go in a load line" describes the symptom. It should say: "this line is indented deeper, so it continues the line above; align it or use `;`". The params doc's own `loadcase pressed` example, as grep printed it, has the second `load` aligned under the first, which is what I copied.
- **FEA would not mesh the rounded part.** This was the biggest problem. The advice was "a larger radius there (wider facets), or a chamfer, meshes far coarser". I tried chamfers and that failed too. Even with all edge rounds removed and only the outline corners rounded, it failed. I had to hand-make a copy without rounds, so the delivered file still shows both strength checks as "not run".
- **"worked out once the loads are read".** This appeared when my `timeout` cut the build off. It reads like a fault in my load lines. It should say "build stopped before FEA finished; run again, finished cases are cached".

**2. Would a view or line have shown it?**
The syntax errors: no, only better messages. The weak lower right screw was found by FEA, and its stress location was very useful. A stress-coloured render would have shown it sooner. For meshing, a digest line listing which features block the mesh would have helped; the messages named a different place on different runs.

**3. Other confusing things**
- The early "safety factor at most 0.0127" came from a partial model whose arm had failed. Strength checks should be skipped then.
- "safety factor at most 8.83" is an upper bound, easily misread as a result.
- "deflection … is 2 mm" failed `<= 2 mm`; rounding hid the difference.
- The print note suggested `print: -x` for one load path, without saying whether that would be worse for the others.

**4. What I could not do**
- Have FEA ignore cosmetic rounds, with that stated in the result.
- State the wheel's wedging force from its geometry. I worked it out by hand, and nothing checked it.
- Check that the tip fits between spokes. I didn't look for a way to do this, and only told the user the 42 mm figure.

**5. Most helpful single change**
Make FEA fall back automatically to a simplified shape when meshing fails, and report "solved without rounds `seat`, `soft`", with the likely effect on the margin.
