# h-hook

## Problems

A reviewer passed the design.

## Answer

1. **The wrong-way holes.**
   - I assumed the polygon's `side(2)` and `side(9)` were the front faces of the plate. I also assumed `at {z: 15}` would use that face's local frame and the hole would go in along the face normal.
   - The first build put the holes running vertically along z. I never settled which way a polygon extruded `along +x` orients its face frame.
   - I did not seriously consider the alternative, free placement with `along -y`. I only switched to it after the render showed the holes were wrong. It worked, but I still don't know why the face-based version failed.

2. **Did I see it?** Partly. The first digest had two signs: "3 holes or loops through" for a part that should have had 2, and the W0512 warning "puts this point -15 mm off the face". I read past both. The section render then showed the vertical bores clearly. A digest line giving each hole's direction and entry point would have caught it before any render. For example: "lower_screw: enters at y=6, runs along -y".

3. **What was confusing?**
   - The W0512 fix says "on a top face: x and y". It says nothing about side faces of polygon prisms, or which way their local x and y run.
   - The polygon skill says faces are "`side(i)`, the face swept by the segment from point i to point i + 1". It gives no example of cutting a hole into one of those faces, and no rule for the face's frame.
   - The screw note, "meet nothing in the design within 40 mm", is normal for wall screws. It does not say the holes came out in the right direction.
   - I also never modelled the wall or screws as a `reference` part, though the workflow suggests it. It would have exposed the bad holes at once.

4. **Single most helpful change:** the digest should state each hole's axis and entry face in world coordinates. The docs should also say how a polygon prism's side faces are oriented (local x and y). A hole whose axis runs parallel to the face it was placed on should draw a warning.

I also said the hook "carries a backpack well". That was an assumption from the dimensions, not a checked load calculation.
