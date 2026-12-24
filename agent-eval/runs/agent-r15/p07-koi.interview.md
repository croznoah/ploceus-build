# p07-koi

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages or docs should have said**
- **Fillet on the leaf edge** (4 failed builds). The first try, E0904, was a sharp corner between spline sides. Its fix said to give the corner a radius ("a point of a `polygon` or `stroke` takes one"), but the freeform doc says "Corners next to a run cannot be rounded", so the fix could not be used. After I redrew the leaf as a closed spline, E0520 said "use a smaller fillet" without giving the largest one that fits. It named one spot per build: first the notch, then the tail tip. It should say "largest that fits: 0.45 mm; tight at A, B, C".
- **Heat result depended on the grid.** With a 0.8 mm air gap, the dish read 54.6 °C at 140 mm across and 82.4 °C at 150 mm. The 140 mm check just said "pass". A note did say walls were thinner than a cell, but nothing said the air gap was. It should warn: "air gap 0.8 mm is under one 1.89 mm cell; result unreliable". I only found this by trying another dish size.
- **W0750 "starts in mid-air: nothing under it"** looks wrong. Probes just above and below the floor were solid at y 35, and a section showed the koi joined to the floor. I accepted the warning.
- **W0530 thin walls between grooves** was correct, but it showed one place per build, so I fixed the fin and tail rays one at a time. It should list every place.
- **List joining:** `polygon([for …], [for …])` gave "expected a length, got a list". It should say whether lists can be joined, and how. I worked around it with separate shapes.
- **My own mistake:** a scripted edit left stray lines behind, which caused E0103 and E0101. Those messages were clear.

**2. Would a view or digest line have shown it?**
- **Leaf:** a top view marking every spot too tight for the fillet would have.
- **Heat:** a temperature section with the grid drawn on it, or a line giving the result on two grids.
- **Mid-air spot:** the `--section y=35` view settled it.
- **Thin walls:** a top view colouring everything under 0.8 mm. I didn't look for one, so it may exist.

**3. Other confusing or missing things**
- "1 hole or loop through" gives no location. I never found the loop, and I should have told you that in my first reply.
- `gap(glass, dish) >= 0` passes when the parts touch, so my check proved little. The message does suggest `clearance`.
- The docs have nothing on candles that I could find, so the 4 W is my guess. A typical figure for a tea light would help.
- The digest is long, so I cut it with `grep`, which may have hidden notes from me.
- One call hit the 100 s limit when I put a build, 15 separate probes and renders in it. `probe` takes several points at once, so that was partly my fault.

**4. What I wanted but could not do, or found no way to do**
- Place shapes by distance along a curved path and offset from it. I wrote my own spiral functions, and the fin and leaf points became very long lines.
- Put overlapping scales on a lofted body. The docs list `bumps` only for flat faces, cylinders, cones and balls, so I placed 72 spheres using a hand-made fit of the body's width and height.
- Read a loft's width and height at a given point along it.

**5. The one change that would help most**
Make "does not fit" and "too thin" messages list every place at once, with the largest size that works. That would have saved the most rebuilds here. For safety, the heat warning about thin air gaps matters more.
