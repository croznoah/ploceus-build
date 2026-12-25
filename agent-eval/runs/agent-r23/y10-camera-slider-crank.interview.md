# y10-camera-slider-crank

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**
- **Torque units:** `torque (hand * lever_l / 1000) N*m` gave E0301, "leave `N*m` out". I did, and got E0640, "got a force". What worked was `* 1 mm`. E0301 should say: "`hand` is in N and `lever_l` has no unit; write `hand * lever_l * 1 mm`".
- **Locked parts (W0577):** the message only says the parts "interlock" and suggests notches, lids or snaps. The shaft and bores were modelled at the same 15 mm. Small clearances cleared it, so I think that was the cause. It should say "same diameter, no clearance: make the shaft 0.02 mm smaller". Fixing the lever then brought up `bush2` and `collar2`, which the first build had not listed.
- **Joining lists (E0318):** "cannot use `+` on a list and a list" has no fix line. It should say how to join lists, or to write separate features.
- **Gear strength:** the skipped check said the safety factor was "at most 0.544", while the structural note for the same part said "at most 13.1". One must be wrong. I gave you my hand figure of about 6 and should have told you about this conflict.

**2. What would have shown them**
- No render would have shown these. A digest line giving the clearance for each shaft and bore would have shown the W0577 cause.
- The `balance` note did show the lever's weight torque, but the default digest cut it before the number.
- Nothing flagged that a 40 mm tool stack closes just as the ram hits its stop. The `motion` note, which names the stops, could add "no travel left for pressing".

**3. Confusing or missing**
- The catalogue has nothing for `rack`, `pinion`, `spur gear` or `parallel key`, though rack and gear drives are documented. Searching `key` returned a key switch.
- `plate` is reserved (E0202), but the params doc's examples of reserved words are only "`slot`, `hole`, `row`, `size`".
- The digest budget shortened the bill of materials. I never read it in full, so the 6 kg was my own sum.
- The quick reference doesn't show `cbore:`. I first drew counterbores as two holes, so the screw length wasn't checked.

**4. What I couldn't do**
- Load a gear tooth by name. A point load needs exact surface coordinates, which move when the gear is turned.
- Get a gear tooth strength result: the simulation needed about 250,000 elements, over its budget.
- Put 1000 N on the ram and have it carried through to the gear, shaft and frame. I didn't find a way, so I split the loads by hand. I didn't try `drive_torque`.

**5. The one change**
Add a built-in gear and rack strength check that takes the tooth force from the mesh and uses a standard tooth formula. It would remove the point load, the failed simulation and the conflicting limits.
