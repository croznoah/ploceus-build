# dd04-kettle-stand

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **`weighs` takes no param.** I wrote `weighs (kettle_mass) kg` and got E0108: "takes a weight written out as a number, not a param or a sum". The message was clear. The quick reference shows only `weighs 9 kg` and should say "a plain number only". The 4 kg now stands in two places, so changing `kettle_mass` changes the loads but not the tipping check.
   - **W0769 names the wrong thing.** It said "a strip 2.75 mm wide is left at `body.bottom`". It should name the hole: "between `bolts1` and the bottom edge; move the hole 0.1 mm or more".
   - **Flat size of turned legs is wrong.** N0760 gives `leg1` as "134.4 × 20 mm flat", but its identical copies `leg2` and `leg3` as "123.1 × 81.2 mm flat". That looks like a box around a pattern lying at an angle. It should be measured along the strip.
   - **Untested param ranges (partly my fault).** I told the user to change `light_h`, but never ran `sweep`. The ring height is fixed at 31 mm, so at `light_h` 25 the lights stand higher than the ring's lower edge (21 mm). Small values bring the top bend closer to the bolt holes. I saw no line saying the ranges were untested.

2. **What would have shown them**
   - The digest showed the first three. The N0760 lines for `leg1` and `leg2` disagree.
   - No default view shows the range problem. A sweep, or a render at each end of `light_h`, probably would.

3. **Confusing or missing**
   - The outlines doc explains a side-drawn `stroke` only for ±x, ±y and ±z. I guessed `along [sin(a), -cos(a), 0]` for the legs at 210° and 330°, and it worked.
   - The materials list shows "150 C" for S235 without saying in that line what the limit means. That matters above candles. I found no flame example in the parts I read, but I did not open the full sims doc, and I ran no heat check.
   - "each screw taken as tightened to 1946 N" is a large assumption, seen only inside a long check line.
   - After the failed build, `--look` wrote no picture, so the image request failed too.

4. **What I wanted to write**
   - A weight from a param.
   - One leg, bent once, then placed as three separate parts by turning it about z. I had to put sines and cosines in every position and direction.

5. **Single most useful change**
   - Let a part be a turned copy of another, such as `part leg[2] = leg[1] turned 120 around z`. That would remove the trigonometry, and the copies could share one flat pattern and one cut-list line.
