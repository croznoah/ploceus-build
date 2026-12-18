# a-hinged-box

## Problems

A reviewer found these problems:
- judge: Pin is solid with both box knuckles and the lid knuckle has a closed bore, so separately printed box and lid cannot be assembled; Lid rests on the box rim with zero gap (touches over the whole rim at z=35), so printing both together already assembled would fuse lid to box; Minor: flat lid has no lip or locating feature

## Answer

**1. What I assumed**

- **Pin fused to the box, bore closed on the lid.** I treated "printed pin hinge" as geometry to get right in the model, and I never asked how a person would put it together. I fused the pin to both box knuckles, so it is one solid with the box. The lid knuckle sits between those two knuckles with a closed bore. No path exists to slide the lid onto the pin. I did not consider the alternatives: a separate pin part, a print-in-place pin with clearance on both sides, or a pin that is only fused at one end. I took "single_solid passes" and "bore has 0.3 mm clearance" as proof that the hinge works.
- **Zero gap between lid and rim.** I made the lid plate sit directly on the box top at z=35 and thought of that as correct for a lid on a box. I wrote that the parts "print separately", so I did not think about a print-in-place case. I did see the digest note `box touches lid over x -40..40, y -30..30, z 35`. I read it as the fit being right and did not ask whether it was a problem.
- **No lip.** I never listed a locating feature in my requirements. A lip or recess is what a person would expect, and I skipped it to keep the design simple.

**2. Did I see them?**

No. The renders show a lid that opens and a hinge that looks right. The digest said "moves freely, hits nothing" and "0 overlap", so everything looked fine. Two things would have made the problems visible:

- A check that the parts can be assembled and separated, meaning a path exists to move each part away without a collision.
- A note that the pin is fused to a part that is trapped by the other part.

**3. What was confusing or missing**

- I saw no assembly-order or printability check, and the digest says so: "Not checked: … printability, whether it does its job". Nothing prompted me to ask whether the hinge could actually be assembled.
- The `assembly` docs say "A hinge needs real hinge geometry too (knuckles and a pin…)". They give no worked example of a pin that is a separate part, and no guidance on whether the pin should be separate or fused.
- The "touches" note and the W0511/W0526 warnings ("`k1` is not connected to the rest of the part") were noisy. They pushed me to dismiss warnings, which let me wave off the real issue too.
- I misjudged how `at` places cylinders `along +x`. The cylinder starts at x rather than being centred. The docs did not state it, and it cost me one build.
- The shell was denied, so I had to rewrite the whole file instead of editing a few lines.

**4. The single most helpful change**

Add a check or digest note on parts that are meant to be assembled: "can `lid` be separated from `box` by translation or rotation without collision?", plus a reported trapped-pin case. That would have flagged the pin/knuckle trap immediately. A short worked hinge example with a separate pin part would also have helped.
