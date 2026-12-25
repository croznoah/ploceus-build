# cc10-battery-swap-station

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the message or doc should have said**
   - **Thermal pad:** I wrote `contact pad`, but the pad part had no material, so it was solved at 0.3 W/m/K. That cost about 7 °C. The only hint was inside a very long `tier:` text. It should be a warning: "`pad1` has no material and carries 9 W; it adds N °C".
   - **Heat-set inserts:** W0730 said the cradle screw "holds nothing" and suggested a longer screw with a nut. It cleared when I replaced my plain cylinder with `cut hole(M4x8.1 heat set insert)` in a slightly longer boss. It should suggest that hole. The M3 inserts are still in plain cylinders and got no warning, which is inconsistent.
   - **`keeps_shape`:** once the heat lines were inside load cases, it passed at 35 °C with no heat counted. It should say "heat exists only in cases even, hot_spot; name one".
   - **Housing strength:** the check was skipped because "meshing failed: ran out of time". It should name the features to simplify. I had to build a stand-in by hand.
   - **Missing `specific_heat`:** this blocked steady-state checks, which shouldn't need it.

2. **What would have shown them**
   - A line of temperature drops (board, pad, plate, air) would have shown the pad problem at once.
   - The `keeps_shape` line did show 35 °C, but as a pass.
   - No render I looked at showed any of these.

3. **Other confusing points**
   - On a cut, `chan.side(-y)` "faces +y". The cut's floor is `.floor`, not `.bottom`.
   - The first airflow result listed one 496 mm² intake inside the box and didn't explain why my bottom slots were missing.
   - The fins are 1.6 mm thick and the heat cells about 6 to 7 mm. A note says thin walls are kept as one cell, but not how far to trust the heatsink result. I should have told you that uncertainty too.
   - N0303 says a board "does not stay", though screws clamp it.
   - The digest ran to 22,000–30,000 characters against a "budget of 8000", with the same heat text repeated for every board.

4. **What I couldn't do**
   - Pick a heatsink from the catalogue ("nothing for `heatsink`"), or enter one by its rated K/W. I didn't find a way to do the second, but I didn't search all the docs.
   - Ask for a simplified strength check of a vented housing within the same file.

5. **The one change that would help most:** print a short heat path for each heated part, with the degrees lost at each step, the conductivity used and whether it was assumed.
