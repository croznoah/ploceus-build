# q10-self-watering

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **`param outside`** gave E0202 "`outside` is a built-in name". The message was clear and suggested a fix. The quick reference has no list of reserved names, though `fillet outside 1.5` does hint at this one.
- **Mirrored engraving:** I reused `add text(…) along -y` coordinates with `cut`, and the text came out rotated 180°. I may have missed a rule, as I only grepped the docs. The text section I read covers `on` a face but not free text with `along`. It should say which way `cut text … along -y` reads and which way it cuts, or simply "for engraving, use `on <face>`".
- **Raised scale marks:** 1 mm ticks failed `printable`, and also `min_wall`, because a tick's own height counts as a wall. That second result was unhelpful for a decorative rib.
- **Chamfer round the foot of a rounded-square loft:** E0904 said it "is not built yet". It was honest, but I had to stack two lofts instead. The fix "a fillet runs on across here" was useful, and I used a fillet at the rim.
- **Face names:** I guessed `planter.body.side(11)` and `planter.well.floor`, and both were wrong. The second error listed the valid faces, which was ideal. The first only offered `side(10)`, "not tried in time". My `fixed planter.body.side(5)` was also wrong (the outer wall, not the seat) but was accepted.

2. **Would a view have shown them?**
- The front render showed the reversed text at once. The digest has a "reads toward" line for text, but I had filtered those lines out of my output.
- The loads section showed the wrong `fixed` face, by its area of 44,975 mm².
- A render with numbered faces would have prevented the face-name errors. I did not try `--highlight`.

3. **Other confusing points**
- `use "../design.weave"` in a scratch file gave E0206 "unknown name `planter`" from the `fixed` and `load` lines, although the instructions say loads "stay behind".
- The long `require level(days)` check was printed fully expanded and was unreadable. It should show `level(days)` and its value.
- N0604 suggested printing the planter on its side for strength, which is poor advice for a pot with a safety factor of 26.
- "nothing stops it at 80 mm" is noise for a lid that is meant to lift off.

4. **What I could not do directly**
- Ask for the volume of water between two heights. `water_held` only measures to the brim, so I solved the level by formula and checked it with a separate solid (square pot) or by arithmetic (round pot).
- Write one tapered rounded-square shell with an even wall. It took several stacked lofts and hand-calculated 45° seat heights.
- Check wick flow or evaporation. I found no check for either, but did not search the docs for one.

5. **Most useful single change:** add a function such as `fill_level(reservoir.cavity, 420 ml)` that returns the water height, with a matching volume-to-height check. Containers with level marks are common, and that was the hardest part of this design.
