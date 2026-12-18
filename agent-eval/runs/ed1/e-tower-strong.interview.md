# e-tower-strong

## Problems

A reviewer found these problems:
- largest volume ratio = [1.025], want 1.03..3

## Answer

1. **What I assumed.** The reviewer's problem is that the strengthened design is only 1.025 times the original volume, below the 1.03 target. I think "volume ratio" means the new part's volume against the original's. I never computed that. I picked the 6 mm radius because it fit the 10 mm of base around the column, and I only looked at the shape, not at how much material it added. The digest showed `root fillet 6 on 1 edge +550.5 mm³`, on a part of about 22,000 mm³. That is a 2.5% gain, which is small, and I called it enough. I did mention that a radius up to about 9 mm was possible. I didn't try it, because I had no threshold to aim for. I also didn't consider other ways to strengthen the joint, such as a thicker base or a wider column root.

2. **Did I see it?** No. The renders showed the fillet clearly, but nothing in them or in the digest said whether it was a big enough change. The digest gives each feature's volume but not a total against the starting design. Nothing told me what counts as "stronger", so I couldn't have seen it. A before/after volume line would have shown it. A stated target, such as the minimum change expected for a strengthening request, would have helped more.

3. **What was confusing or missing.**
   - The digest line ends with `Not checked: ... strength, printability`. That is honest, but it leaves me with nothing to measure strength against.
   - The fillet-size error message only says what is too big. There is no guidance on how much of a radius is useful.
   - The edge docs list `boss.bottom.edges`, but I used `column.bottom.edges` and it worked. The docs don't say clearly which spelling is the intended one for a foot fillet.

4. **Most useful change.** Have the digest show a total volume change against the previous build, or against a saved baseline, for example `volume 21,931 → 22,593 mm³ (+3.0%)`. That would have let me size the fillet to the change I wanted. A short note in the fillet docs on typical root-fillet sizes, such as a radius of about a quarter to a half of the column diameter, would also help.
