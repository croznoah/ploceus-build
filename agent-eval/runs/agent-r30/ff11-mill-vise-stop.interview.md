# ff11-mill-vise-stop

## Problems

A reviewer passed the design.

## Answer

1. Problems, in order:
- **`follows wedge ratio tn`** gave E0575: "`ratio` takes a plain number like -0.5 or 2, got a plain number". That contradicts itself. It should say "`ratio` needs a number typed out, not a name or expression; tan(15) = 0.26795", or just accept expressions. I had to type 0.26795 and demote `angle` from a param to a `let`, so the angle and the ratio can now drift apart.
- **Key screws:** I first wrote M5x12, which left only 2 mm of thread in the base. The digest did say "thread 2 mm into `base`", but as a note among many. Under about 1x diameter it should be a warning.
- **Clamp and table screws:** N0201 said "length not checked (`wedge.seat_c` is a plain d21 hole, much wider than an M12...)". I left that unresolved. I worked out the thread engagement by hand, so no check covers it. The note's advice, put `at` on the clearance hole, doesn't say whether the head then sits on the counterbore floor, or what to do with a slotted hole like my `float`.
- **T-slot nuts:** `ploceus hardware T-slot nut M12` only offered nuts for aluminium profiles. I modelled the DIN 508 nut and the DIN 650 slots from memory, and my reply should have said those sizes were not looked up.

2. The digest line showed the M5 problem, and a section through the key at x=-31.5 would too. I rendered that section after the fix but didn't open it. The ratio error was only in the digest. The y=0 section shows the clamp screw's engagement, but not as a number.

3. Other points:
- N0300 says "nothing stops it at 4 mm". That is true here, because the lift is set only by how far the screw is turned. My reply gave the 4 mm but not that there is no stop.
- N0200 says "`table` sits over 1 of 1... so drive them before it goes on". That is just the normal order for keys, so it was noise.
- The digest was cut at 8000 characters with long notes shortened, so I needed `--detail`.

4. I wanted to:
- write `ratio tan(angle)`;
- tie the clamp screw to the wedge's travel, so engagement is checked both open and clamped;
- check the equal force itself. It rests on my friction argument and hand formula; `check push >= 10000` only tests my own arithmetic.

5. Accept expressions in `ratio`. If I may add a second: report thread engagement for every screw, including counterbored ones, and warn when it is short.
