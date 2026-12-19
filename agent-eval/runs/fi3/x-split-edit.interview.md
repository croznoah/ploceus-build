# x-split-edit

## Problems

A reviewer found these problems:
- judge: 12 mm cable hole centred at z=9.5 but board centre is z=6.8 (board z 6..7.6): not centred on the board's height as requested (2.7 mm high, deliberate trade-off for the base fillet); cable hole nicks the -x/+y corner lid-screw boss (opens through bosses.side), contrary to the 'clear of the corner boss' comment; minor

## Answer

**1. What I assumed**

- **Off-centre hole.** I knew the board's centre was z 6.8. A 12 mm hole centred there reached z 0.8, and the bottom-edge fillet then failed with E0520. I chose to move the hole up 2.7 mm and keep the part's fillet unchanged. I did consider the alternatives, which were a smaller `base_round` or a smaller hole. I did not ask you first, and I only said so afterwards. The deviation was deliberate but I should have asked.
- **Boss nick.** I computed that the hole's edge, y = 23, sat just short of the boss's edge at y = 23.05. I wrote "clear of the corner boss" in the comment, but I only did that arithmetic for the first position. The 12 mm hole is wider than the 2 mm wall, so any hole near the boss would cut into it. I never rechecked after moving the hole or after the `depth: wall` change.

**2. Did I see it?**

The digest showed it, and I missed it. Its cable_hole line said "also opens through cavity.side(-x), bosses.side[4]". I read that as only a depth check on the cut. The section view also showed a boss nearby, and I never looked closely at it after the last build. The final render was a side view from -x, which cannot show the boss. A section at z = 9.5 after the final edit would have shown it. A line like "boss clearance: −0.05 mm" would have made it obvious.

**3. Confusing or missing**

- **`through wall` on a round hole.** It cut the whole box, through both walls. The digest listed the hole as x -37.5..37.5. The docs for `through wall` only describe slots and faces. Nothing warns that it behaves differently for a `hole`.
- **`at {z: …}` on a side face.** It places the hole's centre, but I had to infer that from the digest's z ranges. I got it wrong once (centre 7.5, which gave a bottom of 1.5, not 3.5).
- **E0520 message.** "the largest fillet that fits there is just under 1.52 mm" was clear and useful. It did not say the fillet was failing because of my new hole.
- **"also opens through bosses.side[4]".** This is the key sign of the nick. It is a plain note, not a warning, even though it means the cut broke into another feature.

**4. Single most helpful change**

Make a cut that breaks into a feature you did not name (here `bosses.side[4]`) raise a warning, like W0520 does for overlaps. Something like "cable_hole cuts into bosses (0.3 mm)". That would have caught the nick at once, and I would have had to deal with it.
