# d08-treat-jar

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Lid lobe rounding (E0904), the only real struggle; it took three failed builds.** I asked for radius 4. The message says "a fillet along an outline that turns a sharp corner between curved side faces is not built yet", and points at `cap.side and cap.bottom`. I took that to mean my selection had caught the bottom outline, so I changed the selector twice. The fix line, "(tried: it builds): the largest of 3, 2, 1.2 that does", was right from the start, and I should have used it sooner. Better wording: "Your selection is right (16 upright edges). Radius 4 is too big here; 2 builds."
- **Thread overhang (W0751).** The advice is to "chamfer the edge under it at 45 degrees", which can't be done to a `thread(…, real: true)`. It should say that 60° flanks are normal for ISO threads, give the step per layer, and say when to accept it. My acceptance rests on my own arithmetic, not a test print.
- **Bottom edge of the jar.** I used a radius of 3 on the bed edge and got the overhang warning. The fix line was clear, and a 2 mm chamfer cleared it.
- **Sealing ring (W0755).** This was clear, and its suggested line worked as written.

**2. Would a view or digest line have shown it?**
- **Lobes:** the top view showed the sharp corners. A digest line with the number of edges selected would have shown that the selector was fine, but a failed fillet only says "not built yet".
- **Overhangs:** the digest found these; I didn't notice them in the renders.

**3. Other confusing or missing things**
- `water_held(jar)` measures to the brim with the lid ignored. My "roughly 750 ml below the lid" was my own estimate.
- N0300 says "moves freely" over the range I typed. It doesn't say when the threads let go. "About three turns" came from my range and the thread lengths, not from a reported result.
- Nothing reported on grip or opening torque, so "wet hands" is a design judgement, not a checked result.
- I found no jar-and-lid example in the parts of the docs I searched. I didn't read every topic in full.

**4. What I couldn't do**
- Round the lobes at 4 mm.
- I'd also have liked a printable jar thread with 45° flanks. I saw no option for it in the thread section, and didn't try building one with a sweep.

**5. Single most useful change**
Add a jar-thread feature that makes a matching neck and lid with 45° flanks, and reports the turns to open and the capacity with the lid on. If you want something smaller, reword E0904 to put the radius that works first.
