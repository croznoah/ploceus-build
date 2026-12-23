# b04-glasses

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Body rounding (E0520):** a 6 mm fillet failed, and the fix said only "use a smaller fillet". I think the petal roots were in the way: after I moved the fillet before the petals (and reshaped the outline a little), 7 mm worked. It should name the nearby feature and suggest filleting first. "Round last" in the instructions pointed me the wrong way.
   - **Petal tips (E0520):** "no ball of that size touches both faces" came with the same fix. I didn't try a smaller size. A more useful fix would be to loft along a path and shrink the last outlines.
   - **Thin lip at a petal root (W0530):** the location was right, but "make it 1.2 mm or more" missed the cause. The root overhung the rounded edge and needed sinking in.
   - **Strength:** the check gave safety factors of 83 to 231. My hand estimate for the same push at the tip is about 3. The load was spread over the whole petal, and the text says the stress is "at least that", so a lower bound was reported as a pass. It should say "not proven" or run FEA.
   - **Layers:** N0604 says the load path "runs along the layers (the strong way)". The petals print upright, so bending pulls their layers apart.

2. **What would have shown them**
   - The right and iso studio views showed the blunt tips, and W0530 found the lip.
   - No view or line showed the strength problem. A line giving the stress across layers for a load at the tip would have.

3. **Other confusing points**
   - `looks(… seen:)` can be filled in without looking. I wrote mine in the same edit as the last shape change, before seeing that render. It cleared the warning, though the digest did say "visual match unverified".
   - `ploceus search glasses` showed me phone stands.

4. **What I couldn't do**
   - Ask for a rounded loft end in one word, such as `end: round`.
   - Ask for a smooth blend from petal to body. A faint crease remains. I didn't try a root fillet, because the docs list several loft fillets as not built.
   - Check tape against peeling. I found no such check in what I read, and `fixed` assumes a perfect hold.

5. **Best single change:** make the strength check honest. Test the load at the tip, count layer direction, and never pass on a lower bound. The other problems were visible; this one looked like a pass.
