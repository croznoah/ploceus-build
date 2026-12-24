# i13-pcb-stack

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Airflow and the display:** `air_rise` ignored the reference display filling the lid window and reported "uncovered opening 1682 mm² … taken as a vent". It should say "reference parts do not close openings; `display` stands in this one", or count them as closing it. I found this only by testing copies.
- **Vents dropping out:** with wider slots, the bottom vents vanished from the openings list, probably because the ribs were thinner than the 1.3 mm grid. Adding side slots then raised the result from 20 to 37 K. It should warn "vents not resolved, result unreliable".
- **Board heat:** heat on `lower_board.pcb.side(-y)` gave 285 °C, against 77 °C on the back face with a more conductive board. I never found out why. The message should give the heated area. The default board conductivity (0.3 W/m/K) ignores copper; the sims skill should show how to set it.
- **Inserts:** W0584 and W0582 paired standoff inserts with lid screws, and clip screws with lid inserts at the far end of the same post. I had to accept three false warnings.
- **`no_overlap`:** the files skill uses `check no_overlap(box, lid, pcb)`, but the build says "`no_overlap` is not a check".

**2. What would have shown it**
- A section render coloured by what the solver treats as open, closed or vent would have shown both airflow faults. A temperature map would have helped with the hot spot. The normal renders looked fine.

**3. Other confusing points**
- `box` takes `x:, y:, z:` but `rounded_box` does not. E0321's "did you mean `w:`" doesn't explain how the axes map.
- `ploceus split` left the `material` line in `design.weave`, so two part files gave W0622 when built alone.
- The hardware search for "M3x25 standoff" said "nothing" instead of listing the nearest sizes.

**4. What I could not write**
- A bought part that blocks air but is not made. `fixed` worked, but put the display under "make" as 26.3 g of glass.
- A simple check that the clip snaps onto the rail and stays on. My 40 N test loads only the top hook, so the latch's hold is unproven, and nothing pointed that out.
- A DIN rail from the catalogue; I drew it by hand.

**5. The one change**
- Make the airflow solver count reference parts as solid, and flag vents its grid cannot resolve. That cost the most rebuilds. The lid slots were added only to gain the last 0.5 K, under a 70 °C limit I chose and a power split I assumed.
