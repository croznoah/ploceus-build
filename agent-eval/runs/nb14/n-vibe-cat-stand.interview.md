# n-vibe-cat-stand

## Problems

A reviewer found these problems:
- judge: The cable hole goes straight down through a flat solid base with no groove or side exit, so the cable gets pinched under the stand and charging is impractical; The tail base overlaps the rounded end of the slot by about 1 mm, leaving a small overhang; The front ears (up to z=57) partly cover the lower screen corners of the phone

## Answer

1. **The three problems**

- **Cable hole.** I assumed a vertical hole through the floor was enough of a cable path. I never followed the cable after it left the hole. It would run under a flat base sitting on the desk and get pinched. I didn't weigh a side channel or feet against the hole. I wrote "charging cable passes through floor hole" on my list and treated that as met.
- **Tail overlapping the slot end.** I picked the tail position with rough hand arithmetic against the phone's width and the body corner. I never compared it with the slot's rounded end. The digest showed the tail at x 40..52 and the slot at x -45..45 with y up to 17.5, and I didn't line them up.
- **Ears over the screen.** I first thought about putting the ears behind the phone, then moved the face to the front without working out what the ears would cover. I never asked whether the ears would block the phone's lower corners as seen from the front.

2. **Did I see them?**
   - Ears: yes, I should have. The front view drew the ears over the phone ghost, and I read it as "cute" instead of "blocking".
   - Tail: I only looked at the top view on the first build, and that was before I moved things. I didn't re-check it after the slot changed.
   - Cable: no render would show it. I would have needed to walk through "plug a cable in" as a step, and a check on the cable path would have forced that.

3. **Confusing or missing**
   - W0577 said "`phone` and `cat` are locked together… cannot be put in place or taken out as modelled". My tilted slot was legitimate, because the phone lifts out along the tilt. That warning sent me to a vertical slot, and I lost the "phone follows the slot" placement that the docs promote.
   - W0512: "`at` puts this point 1.7 mm off the face". `at` can't lift a feature off the face it is placed on, and the `tilt` pivot point isn't documented. So I placed the phone by trial and error in four builds, with hand-tuned numbers (y 4.8, z 18.9).
   - Nothing in the tools reports that a feature sits in front of a reference part's face (a screen), or that a cable has an exit.

4. **One change:** a visibility or clearance check against a reference part's face, for example `check clear(phone.front, view: -y)`. It would fail when my own features hide part of the phone from the front. A cable-exit check would be second.
