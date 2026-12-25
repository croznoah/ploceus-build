# ee03-door-strike-shim

## Problems

A reviewer passed the design.

## Answer

The build had no errors or warnings, so this is a short list.

1. **Problems:**
   - No message was wrong. The real risk was missing measurements: latch opening, screw size and corner radius. The digest says "0 errors, 0 warnings; 8 checks pass" even though I guessed those sizes. It could add: "3 sizes are assumed, not given: …", if the language had a way to mark them.
   - `min_wall(shim) is 2.5 mm, between body.bottom and body.top` only gave me the sheet thickness. For `made: cut` parts it should also give the narrowest strip between cut edges, here 4.25 mm between hole and opening. I wrote that check by hand.

2. **Renders:** The top view shows the layout well, but has no dimensions on the strips and can't show that a size is a guess. A digest line for the narrowest strip would help. I didn't model the strike plate, latch or door, so no view could show a blocked latch or a door hitting the plate.

3. **Confusing or missing:**
   - In `made: machined|sheet|cut|…`, "sheet" means folded metal, while a flat part from sheet is "cut". The sheet doc explains this, but the quick reference doesn't.
   - The laser advice says of the beam width "say so in your reply, the shop offsets for it". I left that out of my reply. That was my miss, but the `N0760` note could repeat it.
   - I found nothing about shims or fitting behind existing hardware in what I read, but I only searched the sheet topic.

4. **What I couldn't do:** Nothing blocked me. I wanted to mark a parameter as "assumed, measure this", and knew only comments for it. I also cut the opening with `h: t + 2` and `z: -1`, because I wasn't sure `through` works on a `rounded_box`. I didn't test it or look it up, so that may just need an example in the quick reference.

5. **Most useful change:** An `assumed` mark on parameters, listed in the digest and on drawings, for example: "assumed: `latch_l` = 28 mm, measure before cutting". For a part that fits something already there, a wrong guess is the likeliest failure, and no geometry check can catch it.
