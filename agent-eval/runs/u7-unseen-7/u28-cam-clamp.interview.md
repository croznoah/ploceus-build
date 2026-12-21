# u28-cam-clamp

## Problems

A reviewer passed the design.

## Answer

**1 and 2. Problems, what I assumed, and whether I saw them**

- **Base key and bolt hole on the wrong face.** I assumed `body.bottom` meant the underside. On a polygon extruded `along -y`, it is an end face. I knew the outline was drawn sideways but didn't think about the face names. W0512 told me, and the section render showed the hole in the wrong place.
- **`cut slot(...) on body`.** I guessed that a feature could stand in for a face. The error made it clear.
- **Handle outline.** I put corner radii next to a `spline`, which isn't allowed. In the next version, `fillet outside` left the 170 mm outline edges sharp. I saw that in the render, and W0524 confirmed it. A closed spline fixed it.
- **Cam edge chamfer.** I expected to chamfer the cam after joining it to other shapes. It failed twice, so I built the chamfer into a revolved profile. Only the errors showed this.
- **Name clash.** I called a feature `foot` when a `let` already had that name. That was careless.
- **Handle length range.** I wrote 75 to 110 without testing it. The normal build only tries 90, so nothing showed that 75 failed. My own test builds did, and I then changed the tip and rounding.
- **Arm motion.** I first hinged the lever on the arm, which was wrong: the barrel nut stays on the upright bolt while the arm tilts. I spotted this by reasoning, not from a render.
    - The final file only moves the lever. I tested the tilt in a scratch copy with the arm, pad, base, bolt and nut, but no lever or stock.
    - I worked out the lever's fit on a tilted arm, the bolt reach and the 4 mm pad lift by hand. My reply should have said so.

**3. Confusing or missing**

- `body.top faces -y` is correct but easy to trip over. The quick reference doesn't warn about it.
- W0751 suggested `print: -y` for the base, "not tried in time". That would have left the key overhanging.
- The arm/pad overlap was reported as `W0520 arm` in the summary, but `accept W0520 arm` "matches no warning". I couldn't tell which name to use.
- The same past-centre squeeze was first called a snap, then W0570 with "7 mm deep exceeds the 2 mm snap limit". The overlap was only about 0.06 mm high.
- "DRIVER BLOCKED" was reported for a bolt whose head sits in the T-slot and is tightened by a nut.
- `E0205` said "same name as a parameter", but it was a `let`.
- I looked for `/docs/ploceus-syntax/SKILL.md`, which doesn't exist. `ploceus docs syntax` made me expect it.

**4. The one change that would have helped most**

Let a design declare several working setups, such as 10, 15 and 20 mm stock with the lever open and closed. Each would set part positions and parameters, and every build would check them all. That would have replaced my scratch file and hand calculations, and it could have caught the handle length failure too.
