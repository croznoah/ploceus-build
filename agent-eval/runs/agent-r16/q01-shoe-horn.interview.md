# q01-shoe-horn

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should have said**
- **Strength of a curved part:** `safety_factor(blade)` and `assembly_safety(handle)` were skipped ("about 162,702 small pieces to solve, at most 60,000"). The advice was a "plain stand-in", so I solved a joint copy and worked out the blade by hand. The final file therefore has no load or strength check. That note should give an estimate from the cross-sections instead. My first blade was near yield at my assumed load, and no digest line said so.
- **`height` on a load:** the instructions say "`height 35 mm` after it when its middle stands off the face", without saying it is for weights only. E0640 explained that, but only after a failed build. E0110 for `load … Nm` should name `torque`, which it didn't.
- **Torque from params:** `torque pull * grip_h / 1000 N*m` failed with "got a quantity in mm^-2·t^-1·s^2". It should say how the unit was read and show a working computed torque.
- **Rounding the handle top:** I tried several fillets and chamfers. E0520 and E0904 suggested smaller sizes, and 0.45 and 0.3 then left slivers (W0598). What worked was leaving `r:` off the loft outline and putting `fillet outside 1` before the cuts. The message should suggest that.
- **W0525:** it assumes screws go into a wall. Here the screw joined two parts, and its nut was already named in the `hardware` line. It should stay quiet then.

**2. Would a view or digest line have shown it?**
- The weak blade: no view I used showed it. A line with peak bending stress and its height would have.
- The first tip had no rounded corners, which was my omission. W0510, "`tip` does not change the part", caught it, and the front view showed it too.
- The tongue overhang and the thin trough edge were caught clearly by W0751 and W0530.

**3. Other confusing points**
- W0751 asked for support under 0.5 mm², then 1.3 mm². I accepted it as harmless; a minimum area would avoid that.
- W0584 said there was "no room for the hex nut" although I had cut a pocket. Its fix, naming the pocket in `nut:`, did work.
- Whole-object renders of a long thin part are tiny, so I had to zoom.

**4. What I couldn't do**
- Put a sideways force at a distance from a face, as a lever.
- Get FEA on the real blade, or on both real parts together.

**5. Most helpful single change**
Give every long loaded part an automatic beam estimate when FEA can't run, using its real cross-sections.
