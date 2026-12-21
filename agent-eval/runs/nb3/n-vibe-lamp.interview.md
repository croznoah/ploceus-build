# n-vibe-lamp

## Problems

A reviewer found these problems:
- judge: Base plate is solid: no cord exit and no socket seat/fixing, so the modelled E14 bulb cannot be wired or held; designer assumed E14 so this could have been done; Shade just rests on a flat base plate with no locating lip/groove; it is unattached and can slide off; Shade has no E14 shade-ring/holder mount, so it can't go on a standard lamp fitting either; Reply's clearance figures (7 mm / 27.5 mm) 

## Answer

1. **Assumptions behind each problem**
   - **Base plate, cord and socket:** I treated the base as a plain stand and the lamp as a ghost, so I never asked how the socket gets held or wired. I didn't weigh the alternative. I knew E14 and still skipped the fixing and the cord exit.
   - **Shade rests loose on the plate:** I saw "touches over z=4" in the gaps note and read it as "sits on it". I never asked what stops it sliding off, because the brief said nothing about holding it in place. A lip or groove would have been easy to add. I didn't consider it.
   - **No E14 shade ring:** I chose a free-standing shade, so I never thought about standard lamp fittings. I didn't consider the ring alternative.
   - **Clearance figures in my reply:** these were wrong. The 7 mm came from the first build, where the bulb was misplaced at z 56..101. After the fix the gaps note no longer printed a lamp-to-shade distance. I reused the stale number and wrote a muddled sentence. About 27.5 mm is the real figure at the bulb's widest point. I never added a `check` line for it.

2. **Did I see them?** No. I looked at the views only to confirm the holes and the pattern. The section view showed a solid plate under the socket with nothing for a cord, and I didn't look for it. Having my own requirements list include "wired, held, located" would have made it visible. So would a `check gap(lamp, shade) >= 15` line. A line saying what keeps the shade in place would also have helped.

3. **Confusing or missing in the tools and docs**
   - After the E0204 fix, the digest dropped the lamp-to-shade distance. It only said "1 other pair more than 10 mm apart", which made it easy to carry the stale number forward.
   - The sphere's reported extent was odd: x -11.25..22.5, not symmetric. I didn't question it.
   - The placement skill says "elsewhere its centre is at the spot it is placed at". It doesn't say the sphere still needs `add` in a later feature, so I hit E0204 (the message itself was clear).
   - I only loaded the shapes and placement skills. I skipped `ploceus-parts` and `ploceus-assembly`, which probably cover E14 sockets, fixing and located fits. Nothing prompted me to load them.

4. **Most useful single change:** make the build repeat the gap note when it changes. For example, always print "reference `lamp` to `shade`: N mm closest", or warn when it is missing. A second option is a prompt for fixing and locating, such as "what holds this part in place and where does the cord go?", whenever a design has a reference part resting on a base.
