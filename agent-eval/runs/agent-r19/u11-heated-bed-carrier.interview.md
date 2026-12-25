# u11-heated-bed-carrier

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **False heat passes.** Five `temperature(...) <= 80 degC` checks passed at exactly room temperature, 40 °C, beside a 110 °C bed. In the second build a separate note said "heat balance is off by 100%: the solve did not settle". Those checks should fail or be skipped: "not answered: solve did not settle". The sims doc doesn't say whether an open 18 mm gap is supported.
   - **`within` in a list.** `fixed a.side(-x) within x -200..0, b.side(+x) within …` gave "E0101 expected a value, found `.`". The likely cause is that the comma after `within` expects another axis range. It should say: "`within` takes the rest of the line; write a second `fixed` line". I didn't test that fix.
   - **Bearing pitch fixed by the plate.** My first design left no sideways float for the plate's thermal growth, and nothing flagged it. That was my design error, and I never tried the documented `thermal_fit`. A note on two parallel rods held by one hot plate would help.
   - **Rod sag.** No message said the rods could sag more than the carrier. I worked that out by hand and didn't try a check on the rods.

2. **What would have shown them**
   - The heat fault was visible in the check lines (mean 40 °C) and the N0700 note. A temperature-coloured section, if one exists, would make it obvious.
   - The front section at a bearing shows how it is held, but not the binding.
   - No view I used shows rod sag. A digest line such as "sag at the bed, rods included" would.

3. **Other confusing things**
   - `assembly_order()` passed with the bed as step 2, yet N0200 said of the strap screws, "drive them before it goes on".
   - The loads heading says "checks run FEA", while the checks say "FEA was not needed".
   - `--detail N0700` reprinted almost the whole digest.
   - Nuts, washers and bearings already modelled as reference parts were still reported as "not placed".
   - The materials table lists aluminium as good to 80 °C without explaining the limit. The digest said nothing about the 110 °C bed in `al6061`.

4. **What I couldn't do:** get a usable carrier temperature from the solver, so I estimated it by hand. I also wanted one sag figure for bed, screws, carrier, bearings and rods together. `assembly_safety` exists, but I found no documented deflection equivalent and didn't try one.

5. **Best single change:** never report "pass" from a simulation that did not settle.
