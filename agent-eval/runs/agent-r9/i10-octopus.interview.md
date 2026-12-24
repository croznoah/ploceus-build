# i10-octopus

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **Tapered curls refused (E0520).** "the path bends tighter near … (radius 4.235 mm) than the outlines reach from it (7.500 mm)". 7.5 mm is the thick end's radius, but the bend was near the thin tip. The check seems to use the largest outline everywhere. It should use the local size, or say "largest outline is used; split the loft".
- **Sphere placement.** I assumed `at z` set the sphere's bottom, but it sets the centre. The quick reference says the first feature "stands on z=0 growing +z unless `at`", and should add "spheres and ellipsoids: `at` is the centre" if that holds for both.
- **Little legs grazing the arm.** This took three rounds: W0598, then E0520, then E0598. E0598's fix, "the shape runs through itself", talks about self-crossing outlines, but two separate features were grazing. It should say "`leg_r1` grazes `arm_r`: start it inside the arm, or cross more steeply".
- **Handle overlapping its rest by 0.24 mm.** The smooth path rose above the points I gave. The docs should warn that splines overshoot.
- **Strength check skipped.** I first ignored a feature that another load case used. An example for one of two similar arms would help.

**2. What would have shown it**
- The digest's z range (-19..47) showed the sphere mistake at once, and W0520 gave the overlap.
- The bottom view showed the leg layout, but not the grazing. A zoomed render at the coordinates in the error, made automatically, would have.
- No default output showed the failure with a 28 mm brush. I found it by editing copies by hand. I didn't try `ploceus sweep`, which may cover this.

**3. Other confusing things**
- Support needs were notes until I added `print:` to the eyes, then the octopus got warnings too. "nothing says how the design prints yet" only hints at that.
- "5 checks pass" appeared beside a build error. "partial" is stated, but the passes still look reassuring.
- One final build said fine FEA "gave no result (12.1 s)", then that it took 16.8 s and passed. It didn't say what changed.
- `seen:` records my own words ("visual match unverified"), so it proves little.

**4. What I couldn't write**
- A tapered curl with a thick root in one loft. I had to split it into root and foot.
- I generated the repeated legs with Python. Functions and loops might have done it, but I didn't try them there.

**5. Most useful single change**
Make near-tangent joins robust, or have the error suggest a tested design-level move. They caused most of my rework, and some still appear at other handle sizes: 18/18 mm gave a sliver warning, and a 12 mm brush failed, so I narrowed the allowed range.
