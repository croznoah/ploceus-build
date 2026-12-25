# y14-sim-rig-pedal-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**

- **Joined strength check, no answer.** Several `assembly_safety` checks in one build hit the 90 s CPU limit. The output said "running when it stopped: heat, water and movement" and "not simulated: the build was stopped first". It never named the solve that used the time. The advice "run the same build again first, as every simulation that finished is kept" didn't help me: the full file stopped again with all of its joined checks unanswered. It should say "`assembly_safety(base, case: frame)`: 14 parts, 60,332 elements, about 45 s CPU; run it alone".
- **Joined strength check, misleading answer.** With `tight: 5000 N` it reported "9 screws tightened to 5000 N, pulled with up to 14689 N" and a base safety of 1.23, with the peak beside the overload set screw. My reading is that two things caused this: bearings without a material were left out, so the pivot bolt squeezed the cheeks, and the set screw was tensioned like a clamping bolt. I inferred that from the contact forces; no message confirmed it. It should list the parts left out that a bolt passes through, and give the tension per screw.
- **`soft` on a reference part.** `reference material TPU soft` and `reference soft material TPU` both built, but W0570 still told me to "say so with `soft` after its part name". I never isolated whether `soft` was ignored there or the stopped build caused it. W0570 should say whether it saw `soft`. In the end the bought spring was listed under "make".
- **Total movement at a face.** `deflection(a) + deflection(b)` gave "unknown shape or function `deflection`", although `deflection` works alone in a check. It should say "a simulated value must stand alone on the left of a check".
- **Accept target.** The W0570 heading names `arm`, but I wrote `arm.plate`. W0591 explained that clearly, at the cost of one more build.

**My own mistakes, not the tools':** the first version had a soft spring, and I mentioned about 4 mm of travel without asking whether that suited you. I also first made the stop sleeve from plastic although a bolt clamps it, and cut the heel grooves with square corners. W0760 caught the grooves.

**2. Would a view or digest line have shown it?**

- The x=0 section showed the lever, the stack and the screws well. The right view at 5° and 25° confirmed the angle holes.
- No render showed the strength problems. The contact-force list under `--detail all` did, but the short digest cut it off.
- A digest line such as "pedal face moves X mm at full load, of which the spring Y" would have exposed the travel at the start.

**3. Other confusing or missing things**

- W0599 said "the design is a figure (`base.cheeks`, `cheek1.eye`)". It appears to have read my mechanical names as body parts.
- W0519 warned that bolt holes come out flat against another part, so "nothing gets through it (water, air, a cable)". That isn't useful for spare index holes.
- W0740 says "not tried in time, so build it to check", which is unclear.
- "Observation recorded, visual match unverified" doesn't say whether anything is left to do.
- The hardware list says "length not checked" for bolts in slots, which are normal on aluminium profile.

**4. What I wanted but couldn't do**

- Add up simulated deflections through a chain of parts.
- Hold a part at a pivot that is free to turn. `fixed arm.bore` also blocks rotation, so I had to balance the loads by hand.
- Declare a parameter with only certain values, such as 5, 10, 15, 20 and 25. I used a product of differences as a check, because `round` was unknown too.
- Check every angle setting in one build. I looped over copies of the file. `ploceus sweep` may have done this, but I only read its help.
- Model the load cell as a spring of known stiffness.

**5. The single most useful change**

Add a quick load-path check for mechanisms: pivots that turn freely, bearings, and springs or load cells of given stiffness. It should report the force at each joint and the total movement at the loaded face. That would have replaced most of my hand calculations and shown the excess travel in the first version.
