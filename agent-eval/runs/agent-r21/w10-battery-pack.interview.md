# w10-battery-pack

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the message or doc should have said**
   - **Several faces in `on`:** I wrote `on shell_.side(+x), shell_.side(-x) at …` and got "unexpected `,` after this feature … put each feature or item on its own line". That fix is about something else. The placement doc says "On several faces at once" but its examples use one name covering several copies. The message should say whether a list of faces is allowed and how to write it, or "write one line per face".
   - **`ambient room_temp` with a param:** the error was "`room_temp` is not an environment Ploceus knows". It should say "ambient takes a literal temperature, not a param", if that is the rule. The sims doc doesn't mention it.
   - **`heat 0 W`:** "a heat source gives off more than 0 W" is clear, but its fix, "e.g. `heat 2 W in board`", doesn't help when the value is a param that may be 0. Zero could simply mean off.
   - **Heat in load cases:** I repeated the cell heat inside `loadcase hard`, and it was added to the main heat: 18 W of cell heat, not 12. The params doc says that outside a loadcase only `fixed` and `gravity` hold in every case, and other lines make the case `main`. Heat evidently behaves differently. The sims doc should say "heat lines outside a loadcase also count inside every loadcase".
   - **Chamfer on `plate.top.edges`:** this also took the vents and lettering. The error explained it well and gave the right fix.
   - **Strength of the real body:** FEA never finished. The message suggested a stand-in, which worked only after I simplified it further and ran one check on one case.

2. **Would a view or line have shown it?**
   - The heat note's "20 W" total and the list of heat lines in the temperature check exposed the double counting. A `heat` table per case, like the `loads` block, would have been plainer.
   - The airflow line showed the holders choking the draught (inner openings of 30 to 37 mm²). No render shows that. A picture of temperature or airflow would help.
   - The others were syntax or solver problems that no view would show.

3. **Other confusing or missing things**
   - The air rise barely moved some cell temperatures. In one trial the air got 4 K cooler and the hottest cell got slightly warmer. Nothing said what then limited the cell, such as its surface film.
   - One spacing trial gave 54 °C where its neighbours gave 65 to 66 °C, with no warning that the result might be unreliable. Results have no error band, yet I had to pass a limit by 0.2 °C.
   - The checks print very long lines, repeating every `heat cell_heat / 8 in cell…`. The build output was cut off, and I resorted to `grep`.
   - The XT60 model has the same plain body for both genders. It doesn't show how far the mate goes on, so I assumed 8.5 mm.
   - I searched the docs for "keyhole" and found nothing.

4. **What I wanted but couldn't do**
   - Put one cut on two opposite walls in one line, the way I tried to.
   - Set the room temperature from a param.
   - Get strength results on the real vented body.
   - Use a ready-made keyhole or a flanged panel-mount XT60. The catalogue search for "xt60 e" found nothing.

5. **The single most useful change:** make strength checks work on real enclosures by automatically leaving out vents and small rounds, and saying what was left out. As it is, the actual body has no strength result, only the simplified copy does, and the final design file contains no strength check.
