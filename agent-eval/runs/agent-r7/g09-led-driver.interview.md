# g09-led-driver

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **Airflow (the most serious):** `air_rise` and `airflow` passed using "opening 4291 mm² at … (`case.low_b.bottom`)". The slots total only about 990 mm², so it seems to have measured the space at the baffle instead. I estimate a 20–25 K rise, not 9.7 K. It should count the narrowest opening on the path, or warn: "opening is at an inner baffle; the slots outside it are smaller".
- **Board heat:** the 194 °C first result came from my solid block of parts, treated as circuit board (0.3 W/m/K). The digest states that assumption, but not that it can dominate the result. The docs need a recipe for a populated board. I used aluminium, which gives only an average temperature.
- **`assembly_order()`:** "`clamp1` finds no way out past the rest" didn't say what blocked it. Surfaces drawn at the same diameter seem to be the cause, as 0.1 mm of clearance fixed it. It should name the touching faces and suggest a clearance.
- **Clamp screws:** W0581 said "use a 1 mm screw, or make the hole in `lid` deeper". The real cause was that my `along +y` hole put the screw head on the wrong side. It should say "the head is on the inner side; is the hole reversed?"
- **Strength:** with `rests`, the check was skipped because FEA ran out of budget. Dropping `rests` let it run. The message could suggest that.

**2. Would a view have shown it?**
- **Airflow:** the digest line did, but only because I compared its area with my slots. A render marking the counted openings would make it obvious.
- **Reversed screws:** a section through the clamp probably would have. I hadn't rendered yet.
- **Assembly:** no view I used would show surfaces that only coincide.

**3. Other confusing points**
- `box(x:, y:, z:)` is centred in x and y but starts at its lower face in z. I got this wrong for the sheet and pad. W0520 and W0514 caught it.
- A load on a downward-facing face pushes up into it by default. I meant a cable pull, and only noticed from "toward +z" in the digest.
- STL files come out in print orientation. I missed that, so my first vent test was invalid.

**4. What I couldn't do**
- Check touch safety. I wrote my own ray test, which covers straight lines only, not bent wires or a standard test finger.
- Check creepage and clearance distances for mains voltage.
- Show a clamp squeezing a cable and still have `assembly_order()` pass. I drew it with clearance, so its grip is untested.

**5. Most useful single change**

Fix how vents behind baffles are measured. A false pass on heat is dangerous, and baffled vents are the natural choice for a mains enclosure. A `touch_safe(case)` check would be my second choice.
