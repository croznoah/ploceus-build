# i08-motor-mount

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message should say**
- **E0641, "`mount.pilot` has no face `side`".** My guess came from the docs' `wheel.tyre.side` example. The fix line gave the answer (`mount.pilot.bore`), so it cost one build. The load section should say "a hole's wall is `.bore`; a cylinder's is `.side`".
- **W0521, screws "cross a 6.1 mm gap".** This was fair, as I hadn't modelled the T-nuts. But its fix, "a post or boss under each hole", is wrong for an extrusion. It should say "in a slotted profile, model the T-nut or name it in the hardware line".
- **W0570 named the wrong part.** It said "`motor.body` against `rail.slot_a`", but the coordinates were those of my `lock_nuts.body`. It should name the part that actually touches.
- **`heat_safety` was skipped in the first build** because it ran out of time. The message was clear, and `fine: true` worked.

**2. Would a view have shown it?**
- An end-on section through a T-nut would have shown its corners in the slot walls. I didn't render one; the W0570 coordinates were enough.
- The missing nuts were visible in the first render, as screws ending in an empty slot.
- The `loads` block showed the missing 40 N: "add up to 3.923 N toward -z".

**3. Other confusing or missing things**
- `ploceus hardware t-nut` listed "M4-slot6-N hammer nut" as the smallest, and `M5-slot6-N` had nothing. I drew the nut from assumed sizes.
- "stands on the table (z -8)" is noise for a part bolted to an extrusion. The quick reference lists `mounted on` only for wall, pole or ceiling.
- The heat note assumes `rail` conducts "like a circuit board (0.3 W/m/K)", though it is aluminium. I gave it no material and missed the note, so the reported temperatures are less reliable. This deserves a warning for a catalogue aluminium profile, or a default material.

**4. What I couldn't write**
- I wanted to put the 40 N at the pulley and have it carried into the mount. The docs say a point load goes to the nearest surface, so I worked out the tilting forces by hand. `assembly_safety` with the load on the pulley might have done it; I didn't try.
- I found no check that two clamped screws hold a slide against 40 N by friction. I didn't search far, and relied on the tension screw.

**5. The most useful single change**
Add a worked example of a bracket on 2020 extrusion: placed T-nuts, a slide with locking screws, and a belt load at the pulley. It would have covered most of the above.
