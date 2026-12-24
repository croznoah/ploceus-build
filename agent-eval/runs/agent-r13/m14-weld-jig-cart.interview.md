# m14-weld-jig-cart

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Swept tubes won't weld.** E0645 said "`cross1` and `rail1` do not lie on each other", yet the digest's N0110 said "`rail1` touches `cross1` in 2 places". Changing `sweep` to `rounded_box … along` fixed it. It should say: "they touch, but a swept face is not recognised as flat; use `rounded_box(…) along +x`".
- **12-part limit.** "13 parts touch each other here, more than are solved at once (12)" only came after I had written all the welds and checks. I didn't see the limit in the weld and assembly sections I read. A plain welded frame passes it easily.
- **Solver stops.** "(not simulated: the build was stopped first)" doesn't say what stopped it, what the limit was or what to do. With `fine: true` on 16 checks, the build crashed with "memory allocation of 139626 bytes failed".
- **False weld warning.** Upright on pad gave "a 2 mm bead is too small for parts 80 mm thick". The pad is 10 mm and the tube wall 2 mm. The real problem was that only 4 mm of bead was possible, which I learned from the solve.
- **`for i in 1..4, j in 1..2:`** was refused with "`for` round lines counts in whole numbers known before the build". These were whole numbers; the message should say that line loops take one counter.

**2. Would a view have shown it?**
- The `welds` list shows bead lengths ("4 mm long"), so a warning there on very short beads would have helped.
- The uprights standing on open rail ends were visible in the first render, but I missed it. Only `assembly_safety` flagged it. A stress picture would have made it clearer.

**3. Confusing or missing**
- Tubes are called "machined", with notes such as "no straight cutter reaches `hollow.side(-y)`".
- W0670 talks about filament and "15% infill" for a steel part.
- W0519 warns about water and air for a tapped hole that ends against a tube.
- The parts list gives weights for made parts, but no cut lengths.

**4. What I couldn't write**
- A tube profile with a cut length, and a cut list from it.
- A drawing of the whole assembly with weld symbols. I made a second file, `ga.weave`, with copied sizes and a false density. Its weight is still about 3% low after the width change.
- My own plate and hole sizes on a catalogue castor ("`std.castor` takes no settings").
- The full frame weld check inside the design. The corner results came from scratch files the user doesn't have.

**5. Most useful single change**
Add a square-tube frame member, such as `tube 30x30x2 from … to …`, solved as beams with weld checks. It should feed a cut list and one assembly drawing. That would have removed most of the trouble above.
