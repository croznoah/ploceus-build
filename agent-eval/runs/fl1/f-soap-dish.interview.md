# f-soap-dish

## Problems

A reviewer found these problems:
- judge: Request 2 not done: no rounding that tapers from 1 mm to 4 mm on the long top edges; only a flat 1 mm fillet on every edge; 16 outside edges left sharp (along body.side(-y) at the top and bottom), so not every outside edge is softened

## Answer

1. **What I assumed.**
   - **Taper.** I assumed a 1..4 fillet on `body.top.edges(along: x)` would work on the loft's long top edges. The freeform skill says fillets on some loft edges aren't built, but it only names the rounded-rect-to-circle case. My shape was rect to rect, so I thought it was safe.
   - **Wrong order.** My first attempt had the pocket before the taper, and the taper then hit the pocket's rim edges too. I moved it before the pocket, and it built. I never questioned whether the result was usable.
   - **Reverting.** After the second try produced a sliver, I reverted. I did consider alternatives, such as a drafted box or tapering the pocket rim. I only listed them in my reply and didn't test them.
   - **Sharp edges.** I treated the 16 sharp edges as a known limit after seeing the first W0524 warning. I tried 1 mm instead of 1.5 mm, which changed nothing. I did not try selecting those edges by hand, or a different loft shape such as drafted sides. I told you about the gap instead of trying to close it.

2. **Did I see it?** Yes, in the digest. W0524 listed the 16 sharp edges both times. The tapered result showed up in the iso render as a visible sliver, and the digest said `taper.end is only 0.02 mm wide`. What I missed is that the first and last builds look nearly identical. A "still sharp" overlay in the render would have shown the unrounded edges on the long sides without my reading the warning text.

3. **What was confusing.**
   - The edges skill says "Some edges along the sides of a `loft` or `sweep`... the bottom and top outlines of a loft from a rounded `rect` to a `circle`". That reads as if only the circle case is affected. My rect-to-rect loft failed the same way.
   - The W0524 text says "(not built yet: the line between the faces beside it leans away from it)". That is hard to act on, and it doesn't say which loft shapes avoid the problem.
   - A build with `taper` succeeded with 0 errors while producing a bad sliver. I would have preferred an error or a stronger warning.
   - I used `edges(body.top, body).edges(along: x)` at first, and the error `edges has no .edges(…)` was clear. The docs don't mention that `body.top.edges(along: x)` also picks up pocket rims when the pocket is cut first.

4. **Single most useful change.** Make the edges skill and W0524 state plainly which loft edges can't be filleted. Better, list a workaround such as a drafted `rounded_box`, which can be rounded fully. A "needs this fix" pointer in the warning would have sent me to that alternative instead of repeating the same fillet with smaller sizes.
