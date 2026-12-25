# x08-amp-chassis

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what should have been said**
- **Inlet fixing holes.** `ploceus hardware C14` lists "hole pitch 40, hole d 3.5" and "its panel opening: cut cutout(…)". I took that to include the two screw holes, but it doesn't. It should say "opening only; add 2 holes 40 mm apart". I found out only because I added a hardware line; W0584 and W0581 then talked about nut room and screw length, not "`chassis` has no hole here".
- **Potentiometer.** Its catalogue hole also leaves out the slot for the locating tab. W0520 showed the overlap, but the entry should give the slot.
- **Heat on thin sheet.** The note said peaks "may read low". On the bare case the simulation read 102–111 °C, against 90–98 °C in my rough hand model. I don't know which is nearer. With the heatsink it read about 11 °C lower than mine. An error range, or a finer grid on request, would help.
- **Nuts.** I guessed a bare `nut`. E0580 suggested only `nut: base.traps`; `nut: hex` also works and should be in that fix.
- **Heatsink screws from the wrong side.** W0541 said "comes loose" and suggested hooks and lips. It should have said "these screws start at the outer face, so they miss the heatsink".

**2. What would have shown them**
- **Inlet:** a back view of the chassis alone. The assembled view hid it behind the flange. A digest line, "inlet: 2 fixing holes, none in chassis", would be better.
- **Screws:** the N0201 line did show it: "bites into nothing in the design".
- **Heat:** no view would have shown it.

**3. Other confusing things**
- `ambient room degC` and `(…) degC` fail. E0102 suggested `(…) * 1 degC`, which the check then rejected: "cannot use `*` on a temperature". The form that works is `90 degC - x * 1 K`.
- With `ambient` rejected, the heat check still ran at 25 °C. It did say so, but deep in a long line.
- Air-rise results list every vent, which buried the errors.
- The sheet guide says `r` is "about `t`", or 2 to 3 times `t` for hard aluminium. It doesn't say which listed alloys count as hard. 5052 needed 3 mm.

**4. What I couldn't do**
- Pick a part's colour with an expression.
- Find a TO-220, heatsink, binding post or rivet nut in the catalogue.
- Ask for the chip temperature directly from a chip-to-tab figure. I had to lower the limit instead.

I also never ran a plug-clearance check on the inlet, and should have told you. I wasn't sure whether the catalogue inlet has a `port` for `plugs_in`; its entry should say.

**5. The one change**
Make catalogue cutouts include everything the part needs in the panel (opening, screw holes, tab slots), or warn when a bought part's fixing holes have no match in the panel.
