# n-fan-duct

## Problems

A reviewer found these problems:
- judge: The cone starts at the full 120 mm square and covers the whole flange, so all four M4 holes open into a closed ~5 mm-high wedge under the sloped wall and come out through the 45° cone surface; There is no flat, reachable seat for an M4 screw head or nut on the adapter side, and no driver access, so the fan cannot be properly screwed on; an inset cone base would have left the hole corners clear

## Answer

1. **Assumption.** I assumed the screws go in from the fan side. The fan's own holes would give the driver access, and the adapter holes would only need to be clearance holes. I did not work through the screw path on the adapter side: where a head or nut sits, and whether a driver can reach it.

   I also made the cone base the full 120 mm square because that matched the flange. I did not consider insetting it to leave the hole corners clear. When the first shell failed, I switched to subtracting an inner loft. From then on I was only trying to get a valid solid with 2 mm walls.

   The digest said "screws: M4 through adapter.screws x4 go into nothing in the design (as screws into a wall should)". I read that as normal. I never modelled a fan with its holes, so I never tested the screw path. I also wrote "meant to be driven from the fan side" in my reply, which was a rationalisation.

2. **Visibility.** Yes, I saw part of it and explained it away. The section view showed the holes breaking into the sloped wall. The screws line also said "cuts 2 separate pieces of material (its faces meet cone.corner(-x+y), inner.side…)". I noted that the holes cut into the cone wall and moved on.

   Two things would have made it clear. One is a 120 mm fan as a `reference` part with M4 screws placed in its holes. The other is a check on whether the screw head or nut has a flat seat and a clear driver path. The build only said the screws go into nothing.

3. **Confusing or missing.**
   - The workflow says "every screw needs a straight, clear path for the screwdriver from its head". Nothing in the tools checks it for holes in a part without hardware.
   - `ploceus-parts` lists 40 and 30 mm fans but not a 120 mm fan. That made it easy to skip modelling the fan.
   - The skills do not say how to make a shelled hollow with different inside and outside offsets. The shell on a loft failed with "the offset of edge 5 could not be fitted". The fix was subtracting an inner loft, which I found by trial.
   - `at {z: 4}` on a cut loft silently clipped the cut to z 0..4. Only `along -z` worked.
   - The "walls at least 0.8 mm thick" note and the min_wall check measure perpendicular thickness. That was useful, but I had to find the slope effect myself.

4. **Single change.** Add a 120 mm fan to `ploceus-parts`, and make the build check screws against a modelled fan. It should report the head and nut seat and driver access for every hole in the part, not only "goes into nothing". Either would have pushed me to model the fan and see that the holes open into a closed wedge.
