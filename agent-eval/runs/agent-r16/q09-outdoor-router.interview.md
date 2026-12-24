# q09-outdoor-router

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**

- **Outlet slots merged in the airflow result.** With slanted slots on both sides, the digest gave one line: "opening 742 mm² at (86.8, -18.4, 143.9) (`shield.hollow.floor`)". That names the wrong part and only the +x side. I thought the left slots were missing and had to probe. Straight stand-in slots gave 17.6 K instead of 20.3 K. It should say: "16 slots on two sides merged into one opening on the 1.73 mm grid; area may read low."
- **Sun on the shield was counted as heat inside the box.** With `heat … in shield`, air_rise jumped to 43.9 K with "21.738 W inside", though the shield is outside the enclosure. That is wrong, and nothing warned me. I replaced it with a hand-estimated +4 °C.
- **Heat on a face was refused.** "heat source … on shield.body.side(1) lies outside `shield`". The build accepted `side(2)` of the same body for a `load`. I never found the cause. The message should give the point it tested and what it found there.
- **Units in `heat`.** `heat sun*absorbed*sw*zr/1000000 W` gave "got a quantity in mm^-2·t^-1·s^3". It seems the `W` binds only to the last number. The fix should say "put brackets round the sum: `heat (…) W`", not "e.g. `heat 2 W in board`".
- **Gland holes counted as open vents**, although a PG9 gland was placed in them with `hardware`. I added dummy plugs. The digest should say that hardware does not block air, or treat it as blocking.
- **Screw bosses only touching the wall along a line (my mistake).** `single_solid` passed. Only a fine strength run showed it, as 1327 MPa. A warning such as "`boss` meets `room.side(+x)` along a line only" would have caught it.

**2. Would a view or digest line have shown it?**

- The bosses: a section at y=-22 did show them, but I missed it at that scale. A digest line would be better.
- The merged slots: the opening lines hinted at it, but only through an odd coordinate and part name. A render with the detected openings coloured would have made it obvious.
- The sun error: yes, "21.738 W inside" in the airflow line showed it.

**3. Other confusing or missing things**

- `outdoor_sun` is listed as an ambient preset, but the text I read doesn't say what temperature it means or whether it includes sun on surfaces. I didn't test it.
- `ambient (38 + sun_gain) degC` failed with "a temperature is a point on a scale, not an amount". That is clear, but the fix doesn't show how to use a param there. The checks then ran in "a 25 °C room (no `ambient` line)" and some showed as passes, which could mislead.
- "FEA of `tray` did not finish within its budget" was hard to act on. `assembly_safety` also refused the shield as "too thin or finely curved".
- The airflow line lists every slot, twice, which buried the useful numbers.

**4. What I could not write**

- Sunlight on a surface: W/m², direction and colour.
- An outside shield with an air gap, solved separately from the air in the box.
- A rain check. Nothing I found tests whether driven rain gets in, so that rests on my judgement.
- Foam cord or strip from the catalogue: "the catalogue has nothing for `o-ring cord`".

**5. The single most helpful change**

Add a real outdoor case: `sun 500 W/m2 from -y` with a surface absorptance, keeping heat on outside parts out of the enclosure's air. The user's main question was how hot it gets, and the sun part of my answer is a hand estimate.
