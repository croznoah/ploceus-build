# ee11-loudspeaker

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Port screws on the wrong end.** I wrote `on body.top` for a `revolve` placed `along -y`. That is the tube's inner end, not the flange, so this was my mistake. The build only gave a note: screws "go into nothing in the design (as screws into a wall should)". On a glued box this should be a warning, such as: "`port_tube.screws` are on `body.top`, which faces -y inside the box; the flange is `body.bottom`".
   - **Units.** I wrote the speed of sound as a bare `343000`. The error was "cannot use `-` on an area and a length (32 more lines wait on this)". It should show how each side got its unit and point to the bare number.
   - **Test file.** With only `include "../design.weave"`, my `let` names were unknown (`E0206`). Adding `use` as well fixed it. The instructions present the two as alternatives; they should say "write both if you need parts and params".
   - **Port flare overhang.** `W0751` was clear and useful. Its fix could also suggest stopping an arc at 45 degrees.

2. **What showed them**
   - The `--section x=0` side view showed the screws at once. The `N0200` line had already hinted at it in the first full build, but I missed it.
   - For units, the digest's `problems` block was enough, but it came after a long list of "FAILED (see problems)" lines.

3. **Other confusing points**
   - `--style studio` left out the reference parts, so the speaker looked empty, with no note saying so.
   - `N0303` said the stick-on feet do "not stay". There was no obvious way to say they are glued.
   - The screw notes said "short: 14 mm" but did not say whether that matters for a light driver.

4. **What I could not do**
   - I found no measure for the net air in a box made of several panels. I wrote a formula and an estimated allowance (`drv_vol`), then checked them with a scratch part. The formula check in the design does not measure the real geometry.
   - I also found no way to set box depth from a measured volume, and the catalogue has no woofers, tweeters or terminal cups.

5. **Most useful change**
   - Add `air_volume(...)` for a closed space between parts, less whatever is inside it. It would suit speakers, tanks and sealed cases. A close second is making screws that hit nothing inside an assembly a warning.
