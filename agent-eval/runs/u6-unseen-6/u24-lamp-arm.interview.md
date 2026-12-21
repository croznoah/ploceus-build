# u24-lamp-arm

## Problems

A reviewer found these problems:
- judge: Head groove is cut 14 mm tall (z 37-51) through the head pivot and breaks into the M4 bolt hole (z 47.8-52.2): around the bolt the tab is two 1.8 mm walls with a gap, so tightening squeezes them together and pinches the cable; the head hinge can't hold well by friction, and the designer's '1.8 mm clear of bolt holes' claim is false; Elbow and head use M4x20 bolts across a 20.6 mm fork: the bolt en

## Answer

1. **What I assumed, problem by problem**
   - **Head groove cutting into the bolt hole.** I meant the groove inside the head's tab to stop at pz − 4.4, giving the same 1.8 mm wall to the bolt hole as in the arms. The height expression I actually wrote, `ah/2 - gd + 9 + 0.6`, works out to 14 mm, so the cut reaches z 51 and runs right through the pivot. I never worked the number out or checked it against the bolt hole. My claim of "1.8 mm clear of bolt holes" came from the arm grooves, and I applied it to the head without checking. I didn't think about a different way to build that cut, such as a simpler height expression or two separate cuts.
   - **M4x20 bolts in a 20.6 mm fork.** I picked the bolt lengths in the first version, when the fork was about 20.5 mm wide. I never added up the stack: fork width plus a washer plus the part of the nylock nut that needs thread. When the upper arm became a full 20.6 mm bar, I didn't revisit the lengths. I assumed the hardware check would warn if a bolt was too short.

2. **Did I see them?**
   - **Groove:** no. The zoomed cross-section of the head was on screen, and the bolt hole sat inside a cut-away (teal) area rather than in solid red material. I looked at that picture to check the cable path, not the wall around the bolt, so I didn't notice. A `min_wall` check including `head` around `pivot` would have caught it. The check I had reported 4.75 mm, measured in the base, so it didn't cover this spot. A digest line saying "`groove` breaks into `pivot`" would also have caught it.
   - **Bolts:** no. The digest just said "1x M4x20 socket at `upper_arm.tilt`" with no remark. For the M3 screws it said "thread 9.6 mm into `base`", so the silence on the M4s read to me as "fine."

3. **What was confusing or missing**
   - The hardware docs say the build checks "the length… against the material along the path: too long for a blind hole (W0581), too little thread in the part it holds (W0582)." That covers screws biting into plastic. It doesn't say what happens with a through-bolt that ends in a nut trap. The `hex(M4 nut)` cut isn't tied to the bolt, so a bolt shorter than the stack gets no warning at all.
   - The `min_wall` pass line reports only the single thinnest spot overall. Another part's thin or broken wall can sit behind it and never show up.
   - Groove edges cutting into a hole weren't flagged as two features meeting, so there was nothing to prompt me.

4. **The single change that would most help:** for any bolt with a nut, have the hardware check add up the full stack (the joined parts, the gaps and the nut trap). It should report something like "M4x20 ends 0.6 mm short of the nut at `head.pivot`". On the geometry side, any cut that meets a bolt hole should get a warning by default.
