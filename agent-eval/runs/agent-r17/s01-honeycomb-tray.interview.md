# s01-honeycomb-tray

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **`chamfer body.bottom.outer 0.5` failed with E0308.** I guessed `.outer`; no doc told me it existed. The message was good: "the edges round it are `body.bottom.edges`". It could also mention `edges(base.bottom, base)` for the outline alone, since `.edges` takes hole rims too. I avoided that by moving the chamfer before the holes.
   - **The first honeycomb had uneven margins:** about 11 mm of solid floor at the ends and 7.6 mm at the sides, though I had set `border` to 4. `hexgrid(pitch, w:, h:)` keeps only the points that fit, so a column was lost by about 1.3 mm. The doc lines I read don't mention leftover margin. They could say: "whole rows only; up to nearly one row spacing may be left over at each side". I worked out by hand that 2.5 would fit another row and column.

2. **Would a view or digest line have shown it?** Yes, for the margins. The top view showed them, and the digest's `comb` range (x -91.22..91.22, y -64..64) gave the numbers once compared with `cavity`. A direct line would be quicker: "comb: 11.4 mm to the wall in x, 7.6 in y; one more column fits at border 2.7". The chamfer was caught by the error itself.

3. **Confusing or misleading**
   - N0702 says the tray "fills with up to 678.55 ml" and "no drain: it holds it all", and the digest says it "keeps 705.6 ml of water standing". The floor has 311 through holes. Perhaps it treats the desk as sealing them, but it doesn't say so in the part I saw, which was cut off at "[more: --detail N0702]". I didn't open the rest.
   - The honeycomb advice that gives even bars (`hex(af: 12)` with `along: y`) is in the sheet topic. The `hexgrid` entry in the params topic only says `along: y` "turns it". I found the advice only because I searched all the docs.

4. **What I couldn't write:** I know of nothing that was refused apart from `.outer`. I would have liked to write "fill this face with hexagons, this bar width, at least this border, centred with even margins". Instead I calculated the field from the inner size, the border and `cell*1.1547`. I didn't search for such a feature beyond "honeycomb" and "hex(".

5. **Most useful change:** a honeycomb fill for a face, such as `honeycomb(af: 8, rib: 2, border: 2.5)`, that picks the hexagon direction, evens out the margins and reports them in the digest.
