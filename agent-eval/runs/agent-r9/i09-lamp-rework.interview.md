# i09-lamp-rework

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Heat:** the first build gave the shade 35 °C in a 35 °C room and the base 37 °C, both `pass`. The note does say the bulb and holder are assumed to "conduct like a circuit board" and "peaks may read low", but the check still reads as a clean pass. It should say "low confidence: holder material assumed" and give a range. I only found that PLA softens in the base by forcing the holder to 70 °C.
   - **Shade strength:** this never ran on the real shade. The advice, "a larger radius there (wider facets), or a chamfer, meshes far coarser", doesn't help with 168 leaf cuts. It should suggest a stand-in, or make one.
   - **Cable:** in my first version the cable's bend began inside the threaded tube, which a real cable can't do. I didn't tell you then. I saw no message about it, though I didn't read every shortened note.
   - **Clamp:** W0521 ("cross a 2 mm gap") appeared only on the shorter version, though the first had the same 2 mm gap. I don't know why.

2. **What would have shown them**
   - The zoomed `--section x=0` view showed the cable bend.
   - The `N0700` heat note showed the holder at 57 °C against 37 °C for the base, which was the clue to the heat problem.
   - No view would have shown the strength gap; only the `skip` line did.

3. **Confusing or missing**
   - `keeps_shape` compared PLA with 55 °C when "lightly loaded" but 60 °C when "unloaded". Removing the load lines from my test copies changed the limit.
   - `--section z=9 --view bottom` showed the outside of the cover, not the inside of the base. The charcoal base seen from below was almost black.
   - Test `.weave` files in the design folder get saved with the design. The instructions do say so, but should suggest `/tmp` for them.

4. **What I couldn't do**
   - Pick an E27 holder from the catalogue; it has "nothing for `E27`". I guessed 40 x 52 mm and modelled the holder and the M10x1 tube by hand.
   - I also wanted a check on cable bend radius. I didn't find one, but didn't search the docs for it specifically.

5. **Most useful single change:** make heat checks report how sure they are, and automatically try a hotter case where a hot bought part touches a printed one. Real lamp parts in the catalogue, with their materials, would make that much better.
