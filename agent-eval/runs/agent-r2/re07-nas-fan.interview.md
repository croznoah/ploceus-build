# re07-nas-fan

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **`for` over a list (E0104):** I wrote `[for p in lid_pts: {...}]`. The message was clear, but its fix only shows a range. It should add: "to use a list of points, write `at lid_pts` on a face". My guess at the syntax caused this.
- **`row(...) + {x:, z:}` on a face (E0519):** the offset counts from the face centre, but I read it as world coordinates. The quick reference says `{x:, y:}` points are world and point sets count from the middle, but not what `set + {…}` means. The only example I saw was a free shape, where the two agree. The error gave "z 59.55" without the reason. It should say: "`+ {z: 33.6}` was added to the face centre, z 25.85".
  - The same mistake moved the tray slots and low vents with no error of their own. They showed up only as thin walls and a missed screw hole.
- **Processor at 136.6 °C:** I had drawn the chip as part of the board, so it conducted at 0.3 W/m/K. The sims doc warns about this for heatsinks, but its own example puts `heat 2.5 W on board.chip.top` on a chip drawn that way. The failed check should say: "most of the rise is inside `pi.chip`, which has no material".
- **`plugs_in`:** "`case` is in the way 3.8 mm out from it" did not say where or by how much. My opening was first too small, then clipped at its rounded corners, and the text was the same each time. It took three rounds of fixes. It should name the feature and the shortfall, e.g. "`front_w` corner, 0.4 mm short".
- **Lid chamfer (E0598):** `plate.top.edges` included the screw holes, whose chamfers met the outer one. The fix said "make `soft` smaller". It should suggest `edges(plate.top, plate)`, which skips holes. The quick reference did mention that form.

**2. Would a view have shown it?**
- **Slots:** yes, a top view of the tray alone. I didn't render one, and a world position range on each `row` line would also have shown it.
- **Plugs:** the front view showed the opening, but not the room the plug needs. Drawing that envelope would have.
- **Heat:** the N0700 line gave the hot spot's position, which led me to the cause. A temperature-coloured section would be quicker.

**3. Other confusing or missing things**
- **Drive bay air:** the airflow note lists "opening 8920 mm² at … (`case.room.floor`) out 7.98 m³/h" and "8 W inside", though I gave 10.5 W. I take that to mean the drive bay counted as outside. With no fan, the SSD stayed at exactly 43.6 °C, so that figure is probably optimistic. It should warn: "`ssd` is treated as in open air".
- **Pi 5 model:** most connectors are 1 mm markers, so I put in sizes and a processor position from memory. No check can catch an error there.
- **SSD:** the catalogue has nothing for `ssd 2.5`, so its screw positions are also from memory.
- **W0582:** it applied "in plastic a screw wants about twice its diameter" to a drive's own thread. I had given the drive no material.
- **Digest length:** long check lines, with failures repeated, made my output get cut off.

**4. What I couldn't write**
- A loop over a list of points.
- World coordinates for a row on a face.
- An opening sized from a port, such as `cut plug_room(pi.power_in)`.

**5. The single most useful change**
Add that last one: an opening cut from the port itself, using the same envelope `plugs_in` tests. Sockets are in nearly every electronics case, and this took me the most rounds.
