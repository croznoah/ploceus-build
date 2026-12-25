# dd02-fence-post-cap

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Peak rounding.** `fillet roof_.top.edges 2` failed, with the fix "`edges 1.5` (tried: it builds)". That was true and worked. After I changed the roof's corner radius from 8 to 6.5, 1.5 failed too, and the fix said only "use a smaller fillet", with no size. It should say which sizes were tried, or that none build.
- **Chamfer there.** E0904 said "not built yet… a fillet runs on across here", but a fillet had just failed on the same edges. It was honest that smaller sizes fail. It should suggest what worked: a short tapered loft on top.
- **`rests` alone.** The check was skipped with "`rests` only pushes back, and the loads do not press it on there". The load was straight down onto four sloped seats facing down, so it did press it on. I don't know if the cause is the slope or the solver. It should name the direction left free. Adding `fixed` on the screws solved it.
- **`rests cap.ceiling.side`.** I guessed this name. E0641 listed the real faces, which was good. A loft with rectangular ends could accept `.side` as all four.
- **Corner overhang.** Rounding the cavity corners caused 54° overhangs. The note gave the place and angle, but not the cause: corner radii that don't shrink in step with the sides make the corner shallower than the sides.

2. **Would a view have shown them?** The N0604 line showed the overhang, and `min_wall` with its coordinates showed the thin corners (1.9 mm). My y=0 section could not show those; a diagonal section would have. The fillet failures appeared only in the errors.

3. **Other confusing points**
- The safety factor fell from 4.71 to 2.43 when I added the crown and moved the load to it. The quoted yield also changed, from 40 to 28 MPa "in the peak's direction", and the peak moved to a screw "at a face that is held". The digest doesn't say whether that peak is real or an effect of the fixing.
- "the quick one could not answer" gives no reason.
- With the ceiling corners rounded, W0520 reported a 0.6 mm³ overlap and said it "may only come from `cap.peak` failing". It didn't: at `post=92` the fillet built and the overlap remained. The post's sharp corners were hitting the rounded corners.

4. **What I couldn't write**
- A quantity: "make 6". I searched the docs briefly, found nothing, and put "print 6" in the design's name. There may be a way I missed.
- A rounded tip on a pyramid with rounded corners.
- A plain pyramid or roof shape with a slope angle and wall thickness; I worked out the offsets by hand.

5. **Most helpful single change:** make fillets and chamfers work on the top edges of a rounded-rectangle loft. Until then, have the error offer a tested replacement. That problem cost me the most rebuilds.
