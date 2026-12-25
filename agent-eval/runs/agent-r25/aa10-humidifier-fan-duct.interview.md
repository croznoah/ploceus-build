# aa10-humidifier-fan-duct

## Problems

A reviewer passed the design.

## Answer

1. Problems, in the order I hit them:
   - **Fan silently dropped.** This was the worst one. A reference part named `fan` was counted until I moved the sleeve 11 mm further from the shroud ceiling. Then airflow fell from 24.84 to 2.17 m³/h, with no warning. The docs say "Reference parts named *fan* over a vent count as fans too" but not how "over a vent" is decided. It should say: "`fan` is no longer counted as a fan: it is not over an opening of `sleeve`; write `fan 60 mm on shroud.body.top toward -z`". I also skipped the explicit line at first, though the docs show it.
   - **Pocket ceiling.** `cut box` has no `top` face. E0514 listed the faces that exist, but not the way out: "use `cut pocket … on body.bottom`, then `.floor`".
   - **Holding the heater at a temperature.** "nothing of the faces of `heater` held at 110 °C is open: another part lies on all of them". The sleeve was 0.2 mm away on every side, so "lies on" was unclear. I guess the gap was lost in the 7.7 mm cells. If so, it should say that.
   - **List of faces after `heat`.** E0670 refused it, while `load` accepts a list. The error did show the accepted forms.
   - **Loose posts.** W0511 and W0526 were clear and gave the 0.92 mm gap. That was my arithmetic.

2. For the fan, yes: the N0701 airflow line showed the drop, but as a note among many. The FAILs named only temperatures. A render would not have shown it. The section view did show the fan screws' heads on the wrong side of the plate, and N0201 said "bites into nothing in the design".

3. Other things:
   - N0200 said "go into nothing in the design (as screws into a wall should)". That reads as if it were fine, when it was a real mistake.
   - Two dead-fan models disagreed: 81 °C on the shroud with the fan part renamed, 104 °C with it uncounted but the airflow network on. Nothing explained which to trust.
   - The shroud and nozzle are solved in cells of about 7.7 mm with 3 mm walls. The digest says so, but gives no error band.
   - `sleeve` was treated as "machined" though I meant folded sheet. I had not written `made: sheet`, so that is partly mine.

4. What I could not do, or found no way to do:
   - Switch a fan off in a load case. I made copies with the part renamed.
   - Model a self-limiting PTC heater, a cut-out that trips at a temperature, or a closed box whose air warms up. I assumed 48.5 °C return air and did the box's heat balance by hand in Python.
   - Find a PTC heater in the catalogue, so its size is a guess.

5. Print one plain line per fan on every build: counted or not, over which opening, and its flow, with a warning when a part named `fan` is not counted. Fan on/off per load case would be next, since fan failure is the case that matters most for a heater in plastic.
