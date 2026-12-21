# h-drawerpull

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what I assumed.** I can't point to a clear defect in the design. I did cut some corners in checking it.
   - **Drawer thickness:** I assumed 18 mm and picked the screw length (about M4 × 25) from that. I didn't consider that a real drawer front could be 12 or 22 mm. I should have said plainly that this was a guess.
   - **Screw path:** I assumed the screw fit was fine because the drawer holes (4.5 mm) are larger than the tap holes (3.4 mm) and line up. I never checked that the screw could be reached or seated from behind. That part is untested.

2. **Did I see them?**
   - **Section render:** it shows odd chevron lines inside the red cut where each post meets the bar. I looked at it, took them for internal seams from joining two cylinders, and moved on without checking. I didn't probe them or confirm the joint is truly solid. A probe at that joint, or a note in the digest saying the two features fused, would have settled it.
   - **Views and probe:** I looked at one section view only. I didn't look at the iso or top views, and I didn't use `ploceus probe` to test the finger gap.

3. **Confusing or missing.**
   - **No screw note:** the digest gave no "first bite" note for the screws. The clearance holes live in the reference part and the tap holes in the pull, so the tool never linked them. Nothing told me it had skipped that check. The checked line said only "Not checked: … whether it does its job".
   - **Inferred placement:** `bar … at {x:…, z: post_h} along +x` gave a bar centred on z = 32. The docs say the shape grows from the point and is "centred on the axis line", so I inferred this rather than read it directly. The digest's z 26..38 confirmed it.

4. **Single change that would help most.** Have the build link a reference part's holes to the screw holes in my part. It should report which screws line up, which holes the screw passes through, and how much thread engages in the tapped hole. That is the one check I couldn't do from the numbers. A warning for seam lines in section views would help a little too.
