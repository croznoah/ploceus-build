# a07-nas-fan

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages or docs should say**
   - **Box sizes:** I wrote `cut box(x: 12.4, z: 8) … through wall` and got ten E0329 errors, "needs all three sizes". The instructions mention `box(x:, y:, z:)` but not that `through` can't supply the third size. Say so, with a side-wall window as the example.
   - **Point sets:** `row` takes `center:`, but `corners` doesn't ("`corners` takes w, d"). I also guessed `offset`. The E0106 fix lists every clause, but should suggest `row(…, center: …)` or `+ {z: …}`.
   - **Heat from a param:** `heat pi_watts W in pi` failed with "`W` does not go in a load line". The fix text describes force loads, not heat. It should show how to use a param for watts, or say it isn't possible. I fell back to fixed numbers.
   - **Heat in reference parts:** the first run gave 109 °C in the network socket, because heat was spread through a body assumed to "conduct like a circuit board (0.3 W/m/K)". I split out an aluminium processor and heatsink, and guessed the 5.5/2.5 W split. The docs need a worked board, chip and heatsink example. They should also say whether the 20 W/m²K surface cooling responds to fan speed or distance.
   - **Fan screws:** W0521 said "nothing holds them there", although the fan fills that gap. It should recognise a clamped part.

2. **What would have shown them**
   - The syntax errors were clear in the digest, and no render was needed.
   - The N0700 line, with its hottest point and coordinates, exposed the socket problem. A temperature-coloured section would have been quicker.

3. **Other confusing things**
   - N0200 says "DRIVER BLOCKED for 4 of 4" because of the lid, while `assembly_order()` says "driver from +z, clear for 80 mm".
   - Airflow lists "opening 9252 mm² at … `body.inside.floor`", but the floor has no opening. I didn't resolve that, so I'm less sure of the airflow figure.
   - Long airflow lines crowded out other output, including my first no-heatsink result.
   - The Pi 5's connectors are mostly 1 mm markers, so I used typical sizes. I didn't model `port`s or run `plugs_in`, so plug fit is unchecked. I should have told you that more plainly.

4. **What I couldn't do**
   - Get a 2.5 inch SSD from the catalogue. I entered its size and hole positions from memory.
   - Set heat from a param.
   - I also found no documented way to give the fan's real flow curve.

5. **Most useful single change**
   - Add a complete, tested electronics-enclosure example: board with real connector sizes, side-wall openings, `plugs_in`, fan, heatsink and heat checks. It would have prevented most of these problems.
