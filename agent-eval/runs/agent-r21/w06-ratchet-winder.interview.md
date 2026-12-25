# w06-ratchet-winder

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the tool should have said**
   - **Pawl lift:** I pasted the steps `one_way` wrote, and the build still gave W0570: 0.18 mm³ of overlap at 360°. I raised the lift slightly by hand (-8.53 to -8.9). The written steps should pass the motion check as they are. Before that, W0570 suggested `soft`, a snap arm or `hub with pawl`. For a pair that passes `one_way`, it should say "paste the `follows` steps".
   - **Pivot bolt:** I chose M6x35, which stuck out behind the plate, where the stand may be. The digest only had a note: "the screw passes 9.8 mm beyond it". It should warn when a bolt sticks out of a face marked `rests`, and name a length that fits.
   - **Hub strength:** it failed at 1.64, then 1.93, partly because I had held it only at the cross bolt. Adding the plate's bore as a support took it to 6.79. The fix line suggested more depth or printing it on its side. It could have asked "this part turns in `plate.journal`: is that support missing?"
   - **Grip:** W0752 was clear and correct.

2. **What would have shown them:** the `x=0` section showed the bolt sticking out, and so did the N0201 note. The W0570 line showed the pawl overlap. For the hub, the `loads` block listed `fixed hub.cross` as its only support, but nothing marked that as incomplete.

3. **Other confusing points**
   - The variant line says "5 checks pass, 2 not run" without naming the two. I built the mirrored version separately to see its strength.
   - Mirrored, the plate's safety factor was 2.21 against 3.44, and the pawl's 3.26 against 4.26. I don't know why. My crank load wasn't mirrored, but the loads on those two parts were.
   - "`stand` sits over 1 of 1 … so drive them before it goes on" ignores that the crank can turn away from the stand.

4. **What I couldn't write:** a pawl that both clicks over the teeth and can be tipped to its let-off stop. I found no documented way to combine `follows` with a hand-moved range, so I tested letting off in a scratch copy, and those checks are not in your file. I also found no way to place a second nut partway along a bolt, so the grip's clamp nut is only on the parts list.

5. **The most useful single change:** make ratchets complete. One joint line should cover both clicking and release, and `one_way` should also check the let-off position and whether the pawl stays there.
