# n-vibe-cat-stand

## Problems

A reviewer found these problems:
- judge: Charging cable channel goes straight down and comes out on the flat underside resting on the table, with no groove to lead the cable out; there is only about 17 mm under the phone, so a plug and cable cannot be used while the phone stands, contrary to the designer's claim

## Answer

1. **What I assumed.** I treated "a cut through the slot floor" as a cable path without checking where it exits. I assumed the cut would open somewhere a cable could leave, and I didn't think about the head sitting flat on the table. In the section view the cut was a blue strip ending at z=0, on the table. The digest said so too: "stands on the table (z 0) on: … `cat.cable` within x -13..13, y -8.8..-0.5". I considered no alternative, such as a front notch, a groove under the base, feet, or a side exit. I wrote "a cable can plug in while the phone stands" as a claim without testing it. I also never added a `port` on the phone and `plugs_in`, which would have tested exactly this. The build warned W0549, and I ignored it.

2. **Did I see it?** I saw the data but didn't read it that way. The note that the cable cut rests on the table was in the digest. The section picture showed the channel ending on the floor line. What would have made it visible is a failing `plugs_in` check, which I skipped. A warning that a through-cut ends on the ground plane ("this opening is blocked by the table") would have caught it too.

3. **What was confusing or missing.**
   - W0549 told me to add a `port`, but I read it as optional. It was in fact the check that would have caught this.
   - The `tilt … toward +y` direction is not explained. I got it backwards, and only the section view showed me.
   - W0512 told me side-face `at` takes x and z. The error text said "give only the coordinates across it", which doesn't tell you what the axes are.
   - The `box(26, 8) … through` cut gave no hint about where it exits.
   - The "locked together" warning W0577 fired on an ordinary tilted slot. It only checks straight x/y/z removal, so it is a false alarm for a tilted slot, and I just explained it away.

4. **One change.** I'd make the digest or the `build` tool check cable access by default. If a design has a reference part with a charging socket, or text in its requirements about a plug or cable, it should report "plug can't reach it: path blocked by table" unless I've opted out. W0549 should read as a failure, not a suggestion.
