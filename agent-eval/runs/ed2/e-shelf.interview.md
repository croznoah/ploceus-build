# e-shelf

## Problems

A reviewer found these problems:
- judge: Screw holes are countersunk on the face that goes against the wall and the screws point away from the wall, so the screws can't go into the wall with flush heads. The countersinks should be on the front face of the back plate.

## Answer

1. **What I assumed.** I took "the back" to mean the +y face, because the holes were already cut there and the back plate is named `back`. I never worked out which side the wall is on or which way a screw would be driven. I did see the other reading, heads on the front face. I mentioned it in my reply, but I built the literal reading anyway and left the user to correct it. I should have worked out from how a shelf is used that the +y face is against the wall, and that heads flush with the visible face have to be on the front. I also never looked at look.png in any of the builds. I relied on the digest alone.

2. **Did I see it?** Not in the renders, since I never opened them. The digest did show it: "screw heads on the +y side, screws pointing -y". I read that as confirmation, not as a problem. The note "M4 … go into nothing in the design" was a hint that the wall wasn't modelled. If I had added a `reference` wall part, as the workflow says to do for mounting, the screws would visibly have pointed away from it.

3. **What confused or misled me.**
   - The digest line for the ledge, "`box 60x4x60 on back.side(-y)`", gives no reading for 60x4x60. On side faces the sizes run along the face, then up, then out, so the ledge's depth is the third number. I had to work that out.
   - `ledge.top` faces -y. The skill says "`top` is always the end away from the face a feature was placed on". That is correct, but it led me to a wrong first placement for the lip (warning W0512).
   - The screw note, "(as screws into a wall should)", reads as reassurance when nothing is there to receive the screws.

4. **The one change that would help most.** Make the digest or a warning compare the screw direction with the part's mounting face. For example: "screws point away from `X`; heads are on the face that touches the wall". The simpler alternative is to ask for a reference wall part whenever a design has screw holes that go through. Then "flush with the back" would have been tied to a surface I could see.
