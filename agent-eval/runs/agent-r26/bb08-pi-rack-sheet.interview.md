# bb08-pi-rack-sheet

## Problems

A reviewer passed the design.

## Answer

**1 and 2. Problems, and what would have shown them**

- **The flat pattern overlapped itself, but the build passed it.** This was the worst one. `makeable` passed, and N0760 said "bends it takes, holes and strips wide enough", with 0 warnings. The only signs were a missing `tray.dxf` and the drawing tool's "it laps over itself laid flat: make it of two parts, or shorten a leg". Neither said where. The build should fail `makeable` and say, for example, "ear_r overlaps the front wall by 0.8 mm near (217, 0, 0)". N0760 had also dropped the flat size without comment. A flat-pattern view with the overlap in red would have shown it at once.
- **Feature name clash.** I named a feature `usb_a`, which `std.raspberry_pi_5` already uses inside. I got W0515 "copies 2 of `usb_1` sit exactly on earlier copies", then E0515 with the fix "write `on usb_a.side(-y)`", which is what I had written. Renaming cured it. It should say: "`usb_a` is also a feature inside `board`; rename yours". The digest listing did show the name.
- **A shallow cut shaved the front panel.** W0766 said "4 corners folded sharp" and advised rounding them. The cause was my cut going 0.3 mm into the panel. "`low_l` cuts part-way through the sheet" would have been clearer. A zoomed render showed the step.
- **Rack screws were drawn backwards.** The head follows the cut's direction, and nothing in the output I read flagged it. The iso render showed it.
- **Weak ears.** The check caught this properly, but its advice to make the tray "1.62× deeper" was no use in 1U. Folding the ears from the side walls was the real fix.

**3. Confusing or missing**

- E0318 "cannot use `+` on coordinates and a list" gave no corrected line.
- W0520 said the lid overlap "may only come from `tray.eth` failing". It was a real overlap.
- W0769 named `body.bends_y.side(1)` without coordinates.
- `air_rise` was skipped for "an opening wider than 16 mm" without naming which one. The temperature was solved in still air despite a part named `fan`, so the fan's effect is untested.
- The sheet doc recommends clinch nuts, but the catalogue has none.
- The Pi 5 model has only 1 mm markers for its connectors, so I used typical jack sizes.
- Nothing questioned my 0.1 mm gaps from lid to fan and back wall. I set those check limits to match the model, and they are tight for folded sheet.

**4. What I could not write**

- A folded part with a different height for each wall, walls left out, or flanges and ears on a wall edge. I had to cut and patch `folded_tray`.
- Clinch hardware as a `hardware` line.
- A screw in a slot with its length checked.

**5. The one change**

Have every build unfold each `made: sheet` part, fail `makeable` if the pattern overlaps, and give the place and the amount. An edge-flange feature for `folded_tray` would come second.
