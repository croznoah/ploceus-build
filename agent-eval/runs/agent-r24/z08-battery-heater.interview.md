# z08-battery-heater

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Coldest point:** `check temperature(battery) >= 5 degC` passed with "temperature is 18.5 °C … (mean 5.1 °C)", so part of the battery was below 5. The docs do say "hottest point of a part", but a `>=` check on the hottest point proves almost nothing. It should use the coldest point, or warn. That line is still in my file and is weak evidence. The thermostat check also reads that part's hottest point (5.9 °C, mean 2.2 °C).
- **Thin metal in the heat solve:** cells were 8.59 mm and the cradle is 3 mm. The digest said "`mat` and `cradle` do not touch, so their `contact` carries nothing", though they share a face at z = 43. It should say "too thin for the grid, contact lost, result unreliable", and mark the check as uncertain. With 40 W always on, it gave 52.7 °C and passed my 55 °C limit. My own model, which has its own assumptions, gave about 86 °C. I removed that check and reported the higher figure.
- **`side(5)` on a `stroke`:** I guessed the number and loaded a wall instead of the floor. The check passed with a margin of 19.8. The loads line should say which way the face points and warn when a weight sits on a vertical face.
- **`if` inside a part:** the error was "expected `=` after the feature name, found `1`". It should say "`if` cannot open a block here; use `for … if`". I got round it with `for k in 1..1 if i == 2`.
- **Custom material:** the docs list `specific_heat` without its unit. The error did give the unit.

**2. What would have shown it**
- A `render` coloured by temperature, with the coldest point marked, would have shown both heat problems. I found no such view in the docs I read.
- The full N0700 note gave the clue: cradle at most -0.1 °C, battery up to 18.5 °C. The default digest cuts that note short.
- For the wrong face, a render with load arrows would have helped. The area in the loads block (42,298 mm²) was a hint.

**3. Other confusing things**
- "`floor_foam` reaches 164.4 °C, within 10 °C of its glass transition (100 °C)" is wrong: it is 64 °C above it.
- The sheet docs suggest a bend radius "about `t`; 2 to 3 times `t` for hard aluminium", but the example uses the default. I copied `r: t` and got W0766.
- `--apart` laid the parts out in one long row, too small to judge.

**4. What I couldn't do**
- Test the shell under braking. The joined check needed "about 287,582 small pieces", against a limit of 60,000. The plain stand-in it suggested was refused too. Thin sheet boxes need a shell solver.
- Model a thermostat switching on and off, heat lost along cables, or a battery that conducts differently in each direction. I put these partly into a separate Python model, without numpy. The switching was only an average power.
- Mark the folded corners as welded within one sheet part.

**5. The single most useful change**
Add `min_temperature(part)` and make the heat solver handle thin sheet and its contacts properly. If it can't, the check should say "not answered" instead of "pass".
