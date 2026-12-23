# c03-key-tag

## Problems

A reviewer passed the design.

## Answer

There were no errors, only the W0600 thin-stroke warnings, which took two extra builds to clear.

**1. Problems**
- **Text size guidance disagrees with the checker.** The shapes doc says "about `size: 6` for plain text, 5 for bold". W0600 rejected plain text at 7 ("make it size: 8 or more") and bold digits at 5.5 ("size: 6.5 or more"). I wrote my first sizes in the same call that printed that doc, so it didn't cause my first miss, but following it would also have failed. It should give minimums that match the checker, with digits listed separately.
- **The W0600 fix ignores the available space.** For the phone number it said "size: 9 or more". Scaling from the 64 mm width at 5.5, that is about 104 mm, wider than the tag. It should say something like: "at size 9 this is 104 mm wide and the face has 85 mm: use bold or split into two lines".

**2. Would a view have shown it?**
- The warning caught the thin strokes; the renders didn't make them obvious. The digest's x range for each text let me judge the fit. A stroke width and a margin to the nearest edge or cut on that line would help.
- The bottom view is dark blue with thin dark outlines, so engraved text is hard to read there.

**3. Confusing or missing**
- "fine FEA: the quick one could not answer" and "stopped refining at 113966 tets" don't say whether I can trust the 2.32 result.
- For text on a bottom face, the doc says "turn them with `spin 180` if they come out upside down". It doesn't say which way is up. Here it was -y, which matters when placing two lines.
- The quick reference doesn't show `load … toward -x`. I guessed it, and it worked.

**4. What I couldn't write, or didn't find**
- Multi-line text in one feature: the doc says to write each line separately, so I set the line positions by hand.
- A "fit this text within this width" option.
- A check that a 10 mm strap passes through the slot. I only sized the slot for it.

I also used a box with rounded corners for the slot, because `slot` runs along x and I needed it along y. I didn't try turning it, so that isn't a proven limit.

**5. Most useful single change**
Add `text(..., fit: width)` with line breaks. It should choose the largest size that fits and say if the strokes are still too thin to print.
