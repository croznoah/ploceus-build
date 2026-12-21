# h-sdbox

## Problems

A reviewer passed the design.

## Answer

1. **What went wrong, and why**
   - **Pocket syntax:** I wrote `pocket(size(cav_w, cav_d), depth: cav_h)`. I assumed a pocket took a size, like `box` does. I never loaded `ploceus-shapes`, and I didn't consider the alternative. The prompt's own example used `pocket(inset: wall, …)`, and I didn't read it closely. The build caught it with E0320, and the fix was one edit.
   - **Skipped verification:** I didn't render, section, or probe anything, and I didn't write the requirements list as comments. I also didn't model a reference SD card. I treated a clean digest as proof. I judged the geometry only from the digest numbers.
   - **Design gaps:** I added no thumb notch or other way to get the lid off or the cards out. I chose the 4-card capacity myself without asking. I saw both gaps while writing and shipped anyway.

2. **Did I see them?** The E0320 error was clear and I fixed it. I didn't see the other problems because I didn't look. A render, section or probe would have shown the missing finger access. The first build's W0520 overlap warning was real. It also hid that the cavity had failed, so the lid lip appeared to overlap solid material. It disappeared once the pocket built.

3. **Confusing or missing**
   - The workflow says to render and check each item, but nothing in the tools enforces it. A build with 0 errors and 0 warnings reads as "done".
   - The failed feature printed `cavity  pocket(size(cav_w, cav_d), depth: cav_h)  FAILED (see problems)`. The box part still reported a volume and size, which looked fine at a glance.
   - The lid line shows as `box 37x29x2 at …`, which truncates the placement.
   - The error text itself was good: "`pocket` needs `inset`".

4. **Single change:** make `pocket` accept a size as well as `inset:`, or have the one-line shape signatures in the prompt list `pocket(inset:, depth:)`. More generally, when a build is clean and no render has been made, the digest could end with a reminder such as "not yet viewed: run render/section". That would have caught most of what I skipped.
