# m02-drawer-knob

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **Rounded corner beside a spline (E0341, one failed build):** this was my mistake. The quick reference says those corners "take no radius", and the error's fix was clear. A foot-and-neck example in the Revolve section would have helped.
   - **Head came out 35.07 mm, not 35:** the spline bulged past my widest point, and nothing warned me. A note could say "the run goes 0.036 mm beyond its outermost point; its widest is at y = …". The docs should show how to make a run vertical at a given point.
   - **Strength check failed at 2.49:** the suggested fix was "about 1.1× deeper". The peak was at the bottom of the insert hole, where I had fixed the part. The message should say when a peak sits at the edge of a `fixed` face and may be exaggerated. A small head reshape moved the result to 2.17, so I'd treat the final 3.54 as approximate. My reply should have said so.

2. **What would have shown them**
   - The digest's part line showed 35.071 mm; the renders did not make it visible.
   - A stress-coloured section might have explained the strength result. I didn't look for one.

3. **Confusing or missing**
   - The screw note says "bites into nothing in the design", then "6.5 mm of it past the mouth of the insert". It should say "6.5 mm of thread in the insert".
   - "fine FEA: the quick one could not answer" doesn't say why, or whether to trust the number.
   - The making note says "held 4 ways up, cut from +y, -y, +z, -z" for a lathe part. It also says "walls 1.5 mm or more", while `min_wall` gave 5.2 mm.
   - Searching `M4 insert` showed me the heat-set type first, which is wrong for oak. I needed a second search to find wood inserts.
   - Oak renders blue in studio style.

4. **What I couldn't write**
   - I found no `made: turned` in the instructions or my searches, so I used `made: machined`.
   - I also wanted to set a spline's direction at a point, and I saw no way to do that.

5. **Most useful single change:** add `made: turned`, with lathe-specific making notes and a complete knob example covering spline profile, grain, insert and screw.
