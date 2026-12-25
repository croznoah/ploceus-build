# v09-poe-box

## Problems

A reviewer passed the design.

## Answer

The reviewer passed it, but some gaps below are in my own answer, and I've marked those.

**1. Problems and what the messages should say**
- **Airflow:** `air_rise` said "7 W inside" even with the heatsink outside. The heat solve sends much of the processor's heat out through that heatsink, so the 60 °C air figure is probably too high. I suspected this and didn't tell the user. It should say how much heat leaves by metal, or state that it ignores that.
- **Snap hook strength:** the skill says the length is worked out for repeated bending and "a shorter one is refused". Mine was accepted at 0.67% strain, against 0.47% "over and over". This was only a note, and the short digest cut the figures off. It should be a warning.
- **Assembly:** `assembly_order()` passed with the Pi "snapping on past a catch 0.3 mm deep". A rigid circuit board shouldn't snap past anything, so that should fail or warn.
- **Hook ledge:** the skill mentions "the underside of a ledge", but its worked example uses a window. I placed the ledge wrongly. `latched` gave useful coordinates, but its paste-ready line was for a window.
- **`rounded_box(x:, y:, z:)`:** this was my error, as the instructions say only `box` takes them. The fix text could suggest `box(x:, y:, z:)` plus a fillet.

**2. Would a view have shown it?**
- The `x=-4` section shows the hooks and ledges, but I missed the 0.3 mm catch there and found it in the `assembly_order` line.
- Hook strain was in `--detail N0307`.
- No view I used shows heat flow. A watts-per-path line would have helped.

**3. Other confusing or missing things**
- The Pi's connectors are mostly 1 mm stubs. I sized the ethernet and USB bodies from memory.
- I found no statement of which way `spin` turns a part laid `along -y`. My first try was upside down.
- A failed `air_rise` lists every opening and buries the result.
- `safety_factor` was skipped once because "the machine was busy".
- The heat grid was about 2.2 mm, coarser than the 2 mm pad and fins. A note mentions thin parts, but doesn't say how far the temperature could be off. I should have told the user.

**4. What I couldn't do**
- The catalogue had no PoE hat, and its standoff entry listed only female-female ones. I drew plain tubes, so nothing checks the threaded studs that hold the Pi.
- Loading the lid gave W0740, because nothing held it in the model. I moved the 40 N to the box's front rim instead of trying `assembly_safety(lid)`. So my "40 N against the front" does not cover the lid.
- I also didn't run `heat_safety`, though the instructions ask for it on parts loaded while warm.

**5. Most useful single change**
Use one heat balance for the solid and air models, and print it: watts out through the heatsink, walls and vents, with an error range. The user's main question depended on it.
