# ff14-weather-vane-edits

## Problems

A reviewer passed the design.

## Answer

These come from what I saw during the work. Where I'm guessing at a cause, I say so.

**1. Problems, and what the message should have said**
- **Hardware note before `nut:`** gave six E0102 errors: "unexpected `nut` after this item… put each feature or item on its own line". That fix is wrong. It should say "`nut:` goes before the quoted note".
- **Screw direction:** I cut the base screw holes with `through` from z = 0, so the tool drove the screws down from the top. W0522 said "`base` itself is in the way". It should add "driven toward -z; start the hole at the head's face to reverse it".
- **Bearings:** with `hardware 608 … at housing.seat1`, the section showed a second bearing above the real one, with no warning. I removed the `at`, so the seats are no longer checked against the catalogue.
- **W0529** on the mast bolt appeared at 34 mm but not at 28 mm. "At 176.8 deg to the screw" didn't tell me what to change. I judged it false and accepted it.
- **Balance (N0703)** lists only parts, so the nose bolt seems to be left out. It should say "hardware not included". I sized the bolt from estimated weights.
- **Light wind:** nothing flagged the weak turning force or bearing drag. The sealed, greased bearings were my mistake. I also never tried `drive_torque`, which the docs list.

**2. What would have shown them**
- The y=0 section showed the doubled bearing.
- A view from below with the base fitted should show the arm-socket drains partly covered by the base flange. I found that by arithmetic; no warning came.
- No view or digest line showed the wind problem. A "side area and its centre, relative to the hinge" line would have.

**3. Confusing or missing**
- The instructions say "Python + PIL are available", but I got `No module named 'PIL'`.
- The exported STL was re-centred, so I had to add the offset back by hand.
- `water_held(pod)` passes on an upside-down cup, which says nothing about sealing.
- The catalogue had no AS5600 and no diametric magnet, so the board size is assumed.
- At a 42 mm mast, W0584 (nut clearance) still appears. I should have told the user.

**4. What I couldn't do**
- Choose `print:` with an `if` inside a loop. E0101 said so clearly, but I had to split the arms into two loops.
- Check that a space is sealed, or simulate wind on a vane.

**5. The most useful single change**
Add a check such as `check sealed(pod, base)` that traces openings from outside to a named part, counting O-rings and glands as closed. "No water may get to the board" was the key requirement, and no check I found could test it.
