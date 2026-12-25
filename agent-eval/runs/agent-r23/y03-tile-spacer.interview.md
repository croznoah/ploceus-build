# y03-tile-spacer

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **`step` on a param.** I wrote `param nx = 5 in 1..8 step 1`, which was my guess. The error said "unexpected `step` after this item", with the fix "put each feature or item on its own line, and continuation lines indented deeper". That fix is misleading. It should say "a param has no `step`; write `param nx = 5 in 1..8`", and say how to keep a param to whole numbers, if there is a way.
   - **Part numbers worked out from a param.** `part spacer[ny*(i - 1) + j]` gave "`part spacer[…]` is for a part made in a `for`", but it was in a `for`. Changing `ny` to a literal `8` fixed it, so I think the params are what it refuses, though I didn't look that up. It should say "a part's number may use only loop variables and plain numbers; `ny` is a param". The quick reference shows `part cleat[4*(i - 1) + j]` without saying the 4 must be a literal.
   - **Loft bulge.** With four outlines, my loft came out as a smooth curve and swelled past the sizes I gave. `ploceus-freeform` explains this and `ruled: true`, but I read it only afterwards. The quick reference shows only a two-outline loft with `rect`, and should mention it.

2. **What would have shown them**
   - The bulge showed in the `right` and `bottom` views of a single part. The first digest had no line about it. A note such as "`grip` is wider than its widest outline" would have helped.
   - The two syntax errors needed better messages, not a view.

3. **Other confusing things**
   - The digest printed 39 near-identical "the same as `spacer1`" entries, and N0102 and N0110 listed the copies one by one. One line for the whole grid would do.
   - `fits_bed(spacer[1], …)` checks one part. I found no check for the whole plate in the parts of the docs I searched, so I wrote the arithmetic by hand.
   - My search named `ploceus-checks` and `ploceus-cli` skill files that don't exist. The instructions list the real topics, so that was mostly my mistake, but `ploceus docs` does have `checks` and `cli` topics, which makes it easy to mix up.
   - N0604 suggests lying the part on its `+x` side for strength. It doesn't mention what that would do to supports or to the fit on the plate.

4. **What I couldn't write**
   - I wanted one spacer plus "print 40 of these, 2.4 mm apart". I didn't find a way, so I made 40 parts and repeated the same long `at` expression on each feature.
   - I also wanted the row count to stay a param. It is now a fixed `let ny = 8`, with the 8 repeated in the part number.

5. **Most helpful single change:** a print-plate statement, for example `plate 40 of spacer gap 2.4 on bed`, with a check that the whole plate fits. It would remove the loop, the numbering, the repeated positions and most of the digest noise.
