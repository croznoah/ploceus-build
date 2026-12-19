# n-enc-snap

## Problems

A reviewer found these problems:
- judge: Snap hooks sit at z 25.5–28, only about 1–3.5 mm below where the arms join the lip (z 29–31). The 14 mm of arm below the hook adds no flex, so the hooks can't deflect about 0.8 mm without breaking (about 35% strain, far beyond PLA). The lid can't be snapped on or taken off by hand as claimed.; The designer's reason for the warnings (12–14 mm free arm length) is wrong for this geometry. The hooks n

## Answer

**1. What I assumed**

- **Arm length.** I treated the 14 mm of arm hanging below the lip as the flexing length. That is wrong. An arm flexes between its root and the hook. My root is at the lip (z 29–31) and my hook is at z 25.5–28, so the free length is only about 1–3.5 mm. The 14 mm of arm below the hook adds nothing. The skill's rule is "L ≥ √(75·t·y)", and I sized the arm length to that number without checking where the hook sat on the arm. I never considered putting the hook at the arm's tip. I picked the window height (near the rim) first and placed the hook to match it. At that spacing the strain would be far beyond what PLA tolerates, so the lid would not snap on or come off by hand. My "12–14 mm free length" in the reply was an unchecked claim, and it was wrong.
- **The two warnings.** I called W0570 and W0577 "just the rigid model". The build had also stopped printing the `snaps:` note after I added the hooks. I took that as nothing to worry about, when it may have been the tool failing to recognise a workable snap. I didn't consider that the warnings were telling me something real.

**2. Did I see it?**

No. The section view showed the hook seated in its window. It also showed a long arm, but I never compared the distance from the hook to the root against the arm's total length. The digest lists each feature's z-range. If I had subtracted the hook's z-range from the root's, the problem would have been obvious. The earlier `snaps:` note (about 0.67 mm deep) gave a depth but no judgement on whether the arm was long enough. It disappeared in later builds without comment.

**3. Confusing or missing**

- The skill says "The arm stands free of the wall it snaps over… all along that length", and "Arm length: … free length L". It never says L is measured from the root to the hook. I read it as the overall arm length.
- The build gave no strain or free-length figure. I wanted a line like `arm free length 3 mm, strain 35%`.
- W0577 says "they interlock… print fails… make a way in" (an unchanged warning). It is written for print-in-place, and it doesn't say that a snap-fit overlap will always trigger it. That left me unable to tell a real defect from an expected one.
- Nothing told me why the `snaps:` note vanished after I added the hooks.

**4. One change that would help most**

Have the build report, for each snap catch, the free arm length from root to hook and the resulting strain, and fail or warn when the strain exceeds the PLA limit. This would replace the loose rule of thumb in the skill. It would also make the `snaps:` note appear consistently, and it would let the build treat the hook overlap as an intended snap rather than raising W0570 and W0577.
