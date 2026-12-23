# m5-turntable

## Problems

A reviewer passed the design.

## Answer

The design passed, so these are the snags along the way.

**1. Problems, and what the message or doc should have said**
- **Build killed at the CPU limit:** my first two full builds printed no digest. I guessed at the strength check, then the assembly, and removing the assembly block made it quick. It should print the digest so far, plus "motion check stopped: gear teeth overlap, fix `spin` first". Even with good gears, a build took about 60 s of CPU.
- **Cone cut:** `cut cone(25, 14.4, h: 5.3)` came out only 0.25 mm tall, with no warning on the cut itself. I never found out why and used a `revolve` instead. It should say "cut is 0.25 mm tall, 5.3 asked".
- **Chained `with`:** `knob with crank`, where the crank is itself `with worm_shaft`, gave E0576. The fix offered was "delete this line". It should say "write `knob with worm_shaft`". The docs I read don't mention this limit.
- **W0521:** it reported "a 18.7 mm gap", but that was the crank's own hex drive around the screw.
- **W0731:** it said the bearing hole broke into the cavity wall, but the solid boss fills that area.
- **W0755:** its suggested chamfer moved the warning to other neighbours, so it took several rounds.

**2. What would have shown them**
- The `meshes` check showed the tooth clash and gave the `spin` to use, but only once a build finished.
- The digest's feature table showed the short cone (`z 0..1.75`), as did the y=-35 section.
- The z=40 section showed the filled boss.

**3. Other confusing points**
- "the wheel can back-drive the worm" appears at a 5.36° lead angle with no friction value given. I'd expect printed plastic to hold there.
- `.sides` was refused on a hex (E0641), though the error did list the valid faces.
- Deleted `.weave` files came back in later calls.

**4. What I couldn't do**
- Have `spin` set automatically. Mine is a fixed number that goes stale if the tooth count changes.
- Run a strength check on the geared platform within the normal build. It suggested `fine: true`, but I used a simplified copy and didn't try that on the real part.
- Skip the motion check from the command line. I saw no option for it, so I made copies without the assembly.

**5. The single most useful change**

Run the cheap checks first and always print their results, then skip the motion check if gears already overlap. After that, automatic `spin` for meshing gears would help most.
