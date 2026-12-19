# n-enc-hinge

## Problems

A reviewer found these problems:
- judge: Snap catch can't close: the ridge's 0.4 mm top chamfer covers only part of the 0.7 mm hook reach, and the hook's square bottom lands on the ridge's flat top (y -38.7..-38.1, hook tip at y -38.4) with no slope to push the tongue out; Snap tongue is short (~6-7 mm free length, 1.8 mm thick) for a 0.7 mm bend: about 4% strain, beyond what PLA takes, so likely to crack or stay bent; Hinge pin has 0.2 

## Answer

The reviewer's text was cut off at "Hinge pin has 0.2", so I am guessing the last point is the 0.2 mm pin clearance.

**1. What I assumed**
- **Catch that can't close:** I assumed a small chamfer on the ridge would let the hook ride over it. I never worked out the geometry. The hook reaches 0.7 mm past the ridge face, but I chamfered only 0.4 mm, and I never checked how the hook's flat bottom meets the ridge top. I chose the chamfer only because `chamfer 0.6` failed on the first build. I shrank it to 0.4 until it built and never asked whether it was big enough. I did not consider the better option: a ramp on the hook's bottom, or a bigger 45° ramp on the ridge.
- **Tongue too short:** I sized the tongue (about 7 mm long, 1.8 mm thick) by eye and never calculated the bending strain for a 0.7 mm deflection in PLA. I did not consider a longer tongue or a thinner one.
- **Pin clearance:** I copied 3 mm pin / 3.4 mm bore from the skill example. I took it as a sliding fit and did not think about the extra 0.1 to 0.2 mm that FDM bores usually lose. I did not consider other clearances.

**2. Did I see it?**
No. The renders were too small to show a 0.7 mm hook overlap. The digest said "0 overlap", and the clean overlap result made the catch look fine. I posed the lid open but never posed or sectioned the closing motion at the catch. A `--section x=0` zoomed on the catch would have shown the flat-on-flat contact. A "hook engagement / interference" line in the digest would also have shown it.

**3. What was confusing or missing**
- The tools only report a warning when parts overlap or interlock. Nothing checks that a snap can pass: the lid's hinge range said "moves freely, hits nothing", and I took that as meaning it was fine. It only covers the hinge motion, not the snap.
- W0577 says "locked together… Printed as separate parts they cannot be put together". For a deliberate snap fit it gives no way to say "this interlock is meant to flex". I could only accept it.
- The chamfer error said "use a chamfer under half that gap". That pushed me to shrink the chamfer, not to rethink the ramp.
- The docs have no snap-fit guidance: no tongue length or strain rule of thumb, and no hook-ramp pattern.

**4. Most helpful single change**
A `check` or digest note for snap fits. It would model the lid closing, report the deflection each flexing feature needs, and flag when two faces meet flat with no slope. A snap-fit example in the skills, with a ramped hook and a length rule for the tongue, would do nearly as well.
