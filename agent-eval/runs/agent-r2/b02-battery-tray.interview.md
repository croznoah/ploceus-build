# b02-battery-tray

## Problems

A reviewer passed the design.

## Answer

1. **Only one real problem: laying copies along y.** I wrote `at row(2, pitch_y, along: y)` and got `E0321`: "`row` has no argument `along`", "fix: `row` takes n, pitch, center, centre".
   - The message was correct, but it didn't say how to get a row along y. I guessed `grid(1, 2, pitch_x, pitch_y)`, and it worked. It should say: "`row` runs along x; for a row along y write `grid(1, 2, 1, pitch)`".
   - The quick reference shows only `row(4, 20)` and never names the direction. I also guessed the argument without looking in the docs, so part of this is my fault.

2. **Would a view have shown it?** Yes. The digest line "grooves … FAILED (see problems)" showed it, and so did the render banner "PARTIAL MODEL (1 ERROR: WHAT FAILED IS MISSING)". Both were clear.

3. **Other things that were confusing or noisy:**
   - The digest repeats three lines for each of the 12 identical reference cells, which buried the tray's own lines. I filtered them out with `grep` on the second build. "cell1..cell12: same shape" would do.
   - `N0110` lists every cell touching the tray, which is just batteries resting on the floor.
   - `N0702` warns about trapped water and suggests drain holes, which doesn't matter for a drawer tray.
   - `min_wall` reported 2.4 mm at the floor. The walls beside the grooves are also 2.4 mm by design, but the output doesn't mention them.
   - `ploceus hardware AA battery` told me about `std.battery("AA")` and its matching hole. I ran it in the same call that wrote the file, so I had already modelled the cells by hand. That was my ordering, not a tool fault.

4. **What I couldn't write:** a row along y directly. I also had no way to check "easy to pull out". I worked out the 13.5 mm finger gap myself, and no check in the design guards it. I didn't try `gap(a, b)` between two cells, which might have covered it. A finger-access check, like the plug-room check on `port`, would be useful.

5. **Most helpful single change:** let `row` take a direction, such as `row(2, 28, along: y)`. If not, state its direction in the quick reference and give the `grid(1, n, …)` form in the `E0321` fix. Collapsing identical parts in the digest would be my second choice.
