# c12-blower

## Problems

A reviewer passed the design.

## Answer

The first build had 4 errors and 17 warnings, and it took about four rounds to clear them. Some were my own slips.

**1. Problems and what the messages should say**
- **Grip upside down:** `loft(ellipse(…, flat: 4)) along -x` put the flat on top. The outlines doc says the second coordinate is "always up (+z), whichever way it runs", but the loft doc doesn't say whether that holds for lofts. It should say which way local y points for each `along`. I got round it by lofting along +x.
- **W0685, "no nut trap on their axis":** the trap was there. The warning cleared when I changed the impeller bore from `cut cylinder` to `cut hole … on hub.bottom through`. "Put a trap under each screw" was the wrong fix; it should say which way it read the screw as running.
- **Crank FEA skipped:** it blamed the facets of `crank.soft.face`, then `crank.arm.top`. I suspect the hub, which had the same radius as the arm's round end. It ran after I made the hub smaller and added `fine: true` together, so I can't say which fixed it. The skip message should suggest `fine: true`.
- **W0710, modules "do not mesh":** this was a knock-on from the compound wheel failing to build, and should have been held back.
- **My slips:** I named a feature `posts` like a `let`, and used a gear chamfer over the documented limit. Both errors were clear.

**2. What would have shown them**
- The grip's z range in the digest (7.1 to 35.1) and a front view of the part both showed the flip.
- A section through each screw, with its direction drawn, would have explained W0685.
- The `z=60` section shows the gear mesh well.

**3. Confusing or missing**
- The screw notes say "bites into nothing in the design", while the next note says the screws thread into the inserts.
- `width(housing.outlet)` returned 27 mm, which is not the 20 mm bore. My check passed without proving the outlet size. A diameter check should be easy to find.
- `rests` stopped the grip FEA from finishing. I fixed the tongue's top face instead, so that 19 safety factor doesn't test the real screw joint. My summary should have said so.
- Long digests bury the problems list, so I had to filter the output.

**4. What I couldn't write**
- A chamfer round the arm top where it meets the hub, or a fillet on the grip's flat-bottomed end.
- I also wanted a gear tooth strength check from crank torque and a rough airflow estimate, but didn't find either in the docs I read.

**5. Most useful single change**
Have the digest state the direction it assumed for each `along` shape and each screw, such as "local y = -z" or "screw enters from +z". That would have exposed the grip and nut-trap problems straight away.
