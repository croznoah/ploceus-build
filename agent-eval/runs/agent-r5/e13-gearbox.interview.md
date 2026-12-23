# e13-gearbox

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**
- **Screw direction.** M4 screws were reported as "bites into nothing in the design", and W0685 suggested "use M6x195". My guess is that a free `cut hole … along +y through` starts its mouth far behind the point I gave. Switching to `on plate.top` fixed it. It should say: "this hole's mouth is taken at y = -122; put it `on` a face".
- **False strength failure.** The clamp case gave 0.753 from "the section through (-7, 34, -4.9)", with its peak at (58, 6, 0), far from that point. I read this as a tilted section reaching the held face. It went away when I fixed only the area over the pad, which is also more realistic. The message should give the section's tilt and say the bound may not apply.
- **FEA skips.** The frame check was skipped or passed depending on machine load. The message did say so, which helped.
- **Torque.** `torque` on a shaft is documented, but only a skipped check told me it "is not applied in FEA yet". The params doc should say so.
- **My syntax guesses.** I wrote `toward +z` inside `check moves(...)`, where it is `toward: +z`, and `toward [x, y, z]` on a load, though slides accept a list. The first error only said "separate arguments with commas".

**2. Would a view have shown it?**
- **Screws:** the N0201 line showed it, but not the cause. Drawing the bought screws in section views would have made it obvious.
- **False failure:** a picture of the section used would have shown it.
- **Reversed clamp bolt:** W0520 caught it, and the render showed it too.

**3. Other confusing points**
- The ratchet advice is to mark the pawl `soft`, though it is rigid. The `motion:` note then still said "see W0570" when no W0570 was listed.
- `moves` quietly counted a screwed-on crank as a fixed holder, although it was not in my `against:` list. My ratchet check passed for the wrong reason until I changed the crank hole to a plain diameter.
- The digest was long even when "shortened", so I filtered it with grep.

**4. What I could not write**
- A ratchet joint: free one way, blocked the other, with the pawl following the teeth.
- A torque in `moves`. I used a force on one side of the shaft instead.
- A solved twist check. The 2.3× figure is my hand calculation.
- A check that the pawl lifts when cranked. I reasoned that from the geometry, and only checked that the raised pawl clears the ratchet.

**5. Most useful single change**
Add a ratchet-and-pawl joint, with a worked example and a check that it holds one way and turns the other. That was the key requirement here, and it needed the most workarounds.
