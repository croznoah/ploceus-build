# w03-gauge-feet

## Problems

A reviewer passed the design.

## Answer

1. **One real problem: W0760 on a drill point.** I modelled the 118° cone at the bottom of each blind tap hole. The build said "2 sharp inside corners no round cutter leaves, the deepest 10.3 mm, between `thread_a.bore` and `point_a.side`", with the fix "round them: `fillet(2.5 mm)` on those edges, or a relief hole in each corner".
   - That is wrong: a drill leaves exactly that shape. A 2.5 mm fillet also cannot fit in a 1.65 mm radius bore.
   - I removed the cones to clear it, so the model is now slightly less true to the real part. My reply gives the drill-tip allowance in words instead.
   - It should recognise a coaxial cone at the end of a bore as a drill point and pass it. Failing that, it should say "if this is a drill point, leave it out; the drawing assumes one", if that is so.

2. **The section view at y=0 showed the geometry was right**, so it helped me judge the warning false. No view was needed to find the problem, as the warning named both faces. The digest does not say that a blind hole's floor is flat only nominally, or how much metal is left between two opposed holes. I worked that out by hand (5 mm, about 3 mm after drill tips).

3. **Other gaps:**
   - The drawings doc says "threads ... are in the notes", but I found nothing in what I read on giving a thread length separate from the drill depth. The digest only says "hole d3.3 (M4 tap)".
   - I did not see it stated in the parts of the docs I read that a tapped hole is a plain bore in the STEP. I told the user so from the 3.3 mm bore in the model, without exporting a STEP to check.
   - My search for quantity wording found nothing on "make 6". I only grepped, so it may exist under another word.
   - `ploceus hardware standoff M4` lists sizes up to M4x20 and shows M4x5 at 7 mm flats. It does not say that 25 long is not in the catalogue.

4. **What I wanted to write:**
   - `hole(M4 tap, depth: 10, thread: 8, point: 118)`, with a lead-in chamfer in the same line. I used separate cones for the mouths.
   - A quantity on the part, such as `make 6`. I put it in the design's description instead.
   - A turned chamfer on hex bar in one line. I had to intersect with a revolved profile.
   
   I did not search every doc for these, so some may already exist.

5. **Most useful single change:** give tapped holes a thread depth and a drill point, carried into the digest, the drawing and the `makeable` check. That would remove the false warning and the hand-written tapping note.
