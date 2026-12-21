# n-snap-cover

## Problems

A reviewer found these problems:
- judge: Snap hooks are square blocks with no sloped lead-in, and the box rim has no chamfer, so pressing the cover down won't push the tabs outward and it can't snap on; both tabs must be pulled apart by hand; Tabs sit only 0.2 mm off the box wall, leaving almost nothing to grip when spreading them; Hook catches only about 0.4 mm into the wall because of the 0.2 mm gap, not the 0.6 mm claimed; Short, thic

## Answer

1. **Assumptions behind each problem**
   - **No lead-in:** I assumed a square hook plus a flexing tab would snap. I knew a chamfer was the usual fix, but I never weighed it. I didn't load `ploceus-edges` or `ploceus-assembly`, and I wrote the geometry from memory.
   - **Tabs only 0.2 mm off the wall:** I wanted the cover to sit close and look neat, so I used a small gap. I didn't think about how a hand would spread the tabs. My own rule of leaving room for hands applied here, and I didn't use it.
   - **Catch depth:** I sized the hook at 0.6 mm and the groove at 0.7 mm. I forgot that the 0.2 mm gap comes out of the hook's reach, so it bites only about 0.4 mm into the wall. The digest listed the hook at x 21.9..22.5 and the wall at 22.3, which shows 0.4 mm. I still repeated "0.6" in my reply.
   - **Short, thick tabs:** I picked 1.5 mm thick and 5.5 mm long without calculating the bending force or strain. I just assumed PETG at that size would flex. I did not compare it with a longer or thinner tab.

2. **Did I see them?** Not in the renders. The section view showed square hooks and a tiny gap, but I was checking that the parts touched, not whether the cover could be pushed on. I did not pose or move the cover. The digest note said "box comes off lid down past a catch about 0.59 mm deep: something must bend that far". That only covers coming off. I took 0.59 as confirmation of my 0.6 figure, when the real engagement was 0.4 mm. A check for the cover going on, with the rim force or the bend per tab, would have made it visible.

3. **Confusing or missing**
   - The note "something must bend that far each time it goes on and comes off" implies the catch works in both directions. It does not tell you that a square hook can't go on.
   - I loaded no skills, so I can't quote anything from them. The prompt says to load them "before you write something you are unsure of". I wasn't unsure, and I should have been.
   - Nothing warned that tabs were rigid, thick or short. There was no strain check and no check that the catch is actually engaged.

4. **Single most useful change:** make the snap note and a check cover both directions. Report the real overlap of the catch with the mating surface after clearances, and the force or strain to push it on. Warn when the leading faces are square with no slope, so the build says "can't be pushed on" rather than only "must bend".
