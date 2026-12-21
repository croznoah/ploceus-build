# h-funnel

## Problems

A reviewer passed the design.

## Answer

1. **What I assumed.**
   - **Reference neck placement.** I first put the bottle neck below the funnel at z −20..0. I was thinking "spout goes down, neck goes below" and never worked out that the spout has to enter the neck. The digest's `0.79 mm at the closest` gap was the only sign. I fixed it after the first build.
   - **Collar blocking the bore.** I added the collar after `shell`, as the skill's handle example advises. I didn't think about the fact that a solid disc added there plugs the spout. I fixed it with a through-hole.
   - **Air venting.** I never considered that a flat collar resting on the rim can seal the bottle and stop air escaping while it fills. That is a real usability gap, and I only noticed it now. I could have added vent notches or ribs.
   - **Skills.** I skipped `ploceus-shapes` and `ploceus-placement` and guessed the syntax (`hole(d: 15.7) on collar.top through`, `cylinder … at {z: 25}`). It happened to build, but I didn't check the docs.

2. **Did I see them?** I caught the first two from the digest and the section render, not from the first build. The first build reported 0 warnings and a 0.79 mm gap that read as a near fit. The funnel line had no `hole or loop through` mention, which I only noticed later. A "spout inserted N mm into bore" line would have exposed the placement error at once. Nothing flagged the venting problem.

3. **Confusing or missing.**
   - "0 errors, 0 warnings" next to `whether it does its job (render it and check your list)` is easy to over-trust.
   - Nothing warns that a feature added after `shell` is solid. The handle example mentions it only in passing.
   - `gaps between parts` reports distance but not whether a part enters a bore.
   - Nothing covers the venting issue or other "does it function" concerns.

4. **Single most useful change.** For a reference part with a bore, have the digest say whether another part enters it, how deep, and the radial clearance. An example would be `funnel.spout enters bottle.bore 20 mm, 0.8 mm radial clearance`. A failure to enter would then show up as a warning.
