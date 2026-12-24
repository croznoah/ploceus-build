# i16-sheet-shelf-bracket

## Problems

A reviewer passed the design.

## Answer

1. **Problems, by message, doc or tool result**
   - **Screws backwards:** I cut the holes from the wall side and from above, so the heads were drawn between bracket and wall, and on the shelf face. The build said "0 errors, 0 warnings", with only "hardware: 3x 5x40 wood screw at `bracket.wall_holes`". It should say which side the head is on and which way the screw points, and warn when a head sits on a face that `rests` on something.
   - **Countersunk screw in a plain hole:** there was no message about this either. It should say "countersunk head in a plain hole: add `csk`, or use a pan head".
   - **DXF not written:** with `--dxf dxf`, a build with 0 errors but one failed check wrote no file, and I saw no line saying so. It should say "DXF not written: 1 check failed".
   - **Bend radius:** I guessed 2 mm. The failure message was good ("2 mm sheet needs 3 mm or it cracks"), but the materials text I read gave no minimum radius per metal.
   - **Fillet, E0520:** I picked the wrong edges, the long thin ones. The message suggested a fillet "just under 2 mm". It could also have suggested the corner edges, `edges(shelf.side(end), shelf.top)`.
   - **`depth t + 2` after `along`:** this was my syntax mistake, and the E0106 fix was clear.

2. **What would have shown them**
   - The four-view render with hardware showed the backwards screws at once, but the digest didn't.
   - The `makeable` check caught the bend radius.
   - Only listing the folder showed the missing DXF.

3. **Confusing or missing elsewhere**
   - **Strength checks came and went:** the same shape was solved in one build and gave "skip" in another: "FEA of `bracket` did not finish within its budget". It depended partly on machine load. The next command solved it.
   - **Sheet metal docs are hard to find:** they are in `ploceus docs materials`, but the instructions' list of `ploceus docs` topics leaves that out. My search of the SKILL files for sheet and DXF turned up little beyond the drawings topic.
   - **"Only .weave files outside ideas/ are saved":** the user asked for a flat pattern, and I could only give them commands to make it.
   - **K-factor:** the flat pattern drawing doesn't print the one it used. I worked out about 0.37 from the blank size.

4. **What I couldn't write**
   - I found no flange or bend feature, though I didn't search every topic. I drew each flange as a `stroke` and worked out the bend zones and corner notch by hand.
   - I also wanted a pan-head wood screw. The catalogue search offered only plastic and tapping screws with that head.

5. **The one change:** add a sheet metal flange, such as `flange(30, r: 3) on web.side(+y)`, that sets the minimum radius and corner relief itself. For a smaller step, add the head-side warning for screws, because that mistake passed every check.
