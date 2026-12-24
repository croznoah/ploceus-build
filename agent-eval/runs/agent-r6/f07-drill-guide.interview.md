# f07-drill-guide

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Label text:** I wrote `text("{spacing} mm")` and it engraved the literal word "spacing". The quick reference says only that `text("{i}", …)` writes the number, in the section on loops. It never says whether a `param` works there. W0603 and W0600 quoted `"{spacing} mm"` but only discussed size and overhang. They should say: "`{spacing}` was not replaced; only loop names are" and give the way to print a param, if there is one. I dropped the label without looking for one.
- **Conflicting fixes:** For that same label, W0603 said "make it `size: 6`" and W0600 said "make it size: 12 or more". Each fix breaks the other. One combined message should suggest `bold: true`, or moving or shortening the text.
- **Drill bushings:** The catalogue said it "has nothing for `drill bushing`", so I modelled them by hand. My search for "press" in three skill files found no press-fit advice. I didn't search the others, so it may exist elsewhere. The 0.1 mm allowance is my guess.

**2. Would a view or digest line have shown it?**
- Yes, for the label. The top view in the first `--look` image showed "spacing mm", and the digest line repeated `text "{spacing} mm"`. A digest line giving the final engraved words would be clearer.
- The bushing fit appeared in the gap note as "0.05 mm at the closest". It didn't say whether that is a press, snug or loose fit.

**3. Other confusing points**
- The safety factor fell from 39.2 to 8.32 after I added the relief grooves. The digest printed the new value but didn't point out the drop.
- "fine FEA: the quick one could not answer" doesn't say why, or whether it matters.
- `min_wall` failed at 1.38 mm because of the shallow engraving near the edge, not a structural wall. The message named `label_size.side`, but could say that plainly.

**4. What I couldn't do**
- I found no way to engrave the current spacing so that it follows the param.
- I had no ready-made drill bushing or press-fit hole to call on.
- I didn't build the design at the ends of its param ranges. `ploceus sweep` was available, so that was my omission, not a tool limit.

**5. Most useful single change**
Make `{param}` work inside `text()`, or give an error when a name in braces isn't replaced. As it stands, the wrong word can be printed on the part with no warning about it.
