# n-vibe-toy

## Problems

A reviewer found these problems:
- judge: Body underside sits at z=0, level with the bottoms of the wheels (axle height = wheel radius), so the car rests on its flat body and slides instead of rolling; the body needs to sit above the ground; Claim of 'no supports' is too strong: each wheel touches the bed along one line, the lowest ~5 mm of each wheel overhangs more steeply than 45°, and the axle heads overhang the axles by 2 mm; The 'nos

## Answer

1. **Assumptions behind each problem**
- **Body on the ground, so it slides instead of rolling.** I first thought of lifting the body to z = 6. I dropped that because the skill says every part must sit on the bed or on the other part, and a raised body would print in mid-air. I chose z = 0 for printability and never worked out that this stops the car rolling. I saw the trade-off but didn't weigh other fixes, such as a raised body held up by angled supports, or a body that is thin where it meets the ground. I also set axle height equal to wheel radius without thinking about ground clearance.
- **"No supports" was too strong.** I took the digest note "each stands on the bed or on the other, and nothing flat lies over a thin gap" as proof that no supports were needed. I did not think about a cylinder lying on its side touching the bed along one line, or the 2 mm axle-head overhang. The digest also said overhangs were "the slicer's job", and I still made the claim.
- **Third problem (the "nos…" item).** The report is cut off, so I can't answer it with certainty. If it is about the nose knob, I added it as decoration without thinking about its purpose, and I didn't check it against what the car needs.

2. **Did I see them in the renders or digest?**
- **Body on the ground:** I could have, and I didn't. The front view shows the body's bottom level with the wheels' bottoms. I was checking that the parts fit together, not that the toy works when you use it.
- **Supports:** not visible. Nothing in the build reports overhang angles or lines of contact with the bed. A check for "lowest points of each part" and "overhang beyond 45°" would have shown it.

3. **What was confusing or missing**
- The print-in-place note ("they print together, already assembled… each stands on the bed or on the other") reads like a printability pass. The "Not checked" line says "overhangs and supports (the slicer's job)", but it sits at the end and I read past it.
- The skill says "every part on the bed (z = 0) or carried by the other through faces sloped 45 degrees or more". It doesn't mention that a wheel on its side touches the bed along one line.
- Nothing prompts you to walk through the toy's use, such as "does it roll?". There is no rolling or "rests on" check. `tip_angle` and `lands` exist, but nothing for a wheeled object.

4. **Most helpful single change:** a print-in-place analysis in the build. For each part it would list the lowest contact with the bed and any overhang steeper than 45°. It would also state in the digest, as a warning rather than a footnote, that wheels or rollers rest on the body or ground.
