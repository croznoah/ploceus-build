# d01-cable-tag

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **`let` in a `for` body.** I put `let w = [46, 22, 36][i-1]` at the top of the loop. I got "`w` is defined twice … fix: rename one of them". Renaming would not have helped. It should say: "a `let` inside `for` is not per pass; index a top-level list, `widths[i]`, or put the `let` in the part" (if that is allowed; I didn't test it).
- **List index.** I used `[i-1]` out of habit. "items are counted from 1" was clear and fixed it. The quick reference says the loop's `i` counts from 1, but not that list indexing does.
- **Follow-on warnings.** Those errors also gave W0520, W0510 and W0603 on parts built with wrong values. The digest did say "partial… Fix the errors first", which helped.
- **Fillet E0904.** `edges(gap, ring)` failed on clips 1 and 2 but built on clip 3, which has the same clip shape. There it reported "6 edges (4 along `tag`, 2 along `gap`…)", so it took more edges than the two I wanted. The fix suggested "`edges(face, feature)`", close to what I had already written. It should list the edges picked and give a selector for only the upright ones. I dropped that rounding, so the outer tips are still sharp.
- **Snap stiffness.** My first clip built with no warnings once I removed that fillet, but by my estimate it needed over 150 N to push on. Nothing in the build mentioned it.
- **FEA.** It ran on the thicker clip, then on the thinner final one said "did not finish within its budget". My command cut the message short, so I may have missed its advice. The final snap force and strain are therefore only scaled estimates.

**2. Would a view or line have shown it?**
- The top view, zoomed in, showed the lips and opening well. No view shows stiffness.
- The digest said "stays on `cable1` as modelled", but gave no opening width, push-on force or strain. A line with those would have shown the problem.
- The fillet's edge count on clip 3 did show the wrong selection.

**3. Other confusing or missing things**
- I searched only the errors doc for "snap". It covers snap hooks (W0586), and I saw nothing there on C-clips. I didn't search the mechanisms or shapes docs, so there may be something I missed.
- The rounded lips widened the opening from the 5.9 mm I set to about 6.2 mm. I had to find that with a row of `probe` points.
- W0600 first suggested "size: 16 or more" for TV, though its other suggestions, `bold: true` and `spacing`, were the useful ones.

**4. What I wanted but could not do**
- Write per-pass `let` values in a loop.
- Measure the opening between two lips directly. I know of no such check, but I didn't search for one.
- Simulate pushing the clip over the cable. I stood in for it with a 10 N sideways load on one arm.

**5. Single most useful change**
Add a snap-on clip feature or check, such as `check snaps_on(clip, cable)`, that reports the opening, arm flex, strain and push-on and pull-off force. This design depends on that, and I had to estimate it by hand.
