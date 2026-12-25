# v03-battery-spacer

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Skipped checks.** I wrote `check top(cell[1].nub) - top(sleeve[1].body) >= 1.5` and a similar `bottom` check. Both were skipped: "a check compares one measure with a value, and they cannot be added, subtracted or used in a `let`". That message is clear. The gap is in the instructions, which list `top`, `bottom` and `height` as checks without that limit. They should say "one measure against one value; no sums of measures". The message could also suggest a way round it. I replaced the two checks with a height limit, which tests contact protrusion only indirectly.
   - **W0541, "comes loose: under its own weight nothing holds it".** This is a loose sleeve that a battery bay holds in use. The fix text is mostly about pegs, shelves and clips. The useful part, "if something outside the model holds it, say where: `fixed …`", comes near the end and should come first for a part with no screws or hooks. My `fixed` line cleared the warning, but it only states that the bay holds the sleeve. It proves nothing about grip.

2. **Would a view or line have shown them?** The digest's `skip` lines and "2 checks NOT RUN" showed the first one well. For protrusion, the front view and the z ranges of `cell1` and `sleeve1` showed the battery sticking out at both ends. No line stated the amount. For looseness, the 0.25 mm gap line showed that nothing grips the AA, but W0541 was about the sleeve, not the AA sliding out of it.

3. **Other confusing or missing things**
   - N0102 says the design "stands on `cell1` (z 0)", yet `cell1` starts at z -1.75 and the areas listed belong to the sleeves. I found that confusing.
   - The four identical sleeves repeated the same checks four times, though the part list did shorten them to "the same as `sleeve1`".
   - The battery catalogue gives only one size, which is the maximum for both AA and C. The minimum sizes I used came from my own knowledge, not from a tool.

4. **What I couldn't write:** a check on the difference between two parts' heights, meaning how far the battery stands out of the sleeve. I also know of no way to say "print 4 of this" from one part. I used a loop and didn't search the docs for a quantity setting, so one may exist.

5. **Most helpful single change:** allow differences between measures in `check`, such as `top(a) - top(b) >= 1.5`. Fit often depends on how far one part stands out from another.
