# m-dice-tower

## Problems

A reviewer found these problems:
- judge: Tower shaft is a straight 100 mm drop with no baffles, so dice don't tumble and the roll isn't randomised, which is the main job of a dice tower; Exit ramp stops about 5 mm short of the opening, leaving a flat strip where a die can slow or stop

## Answer

1. **No baffles.** I read "dice tower" as "a shaft that drops dice into a tray" and treated the baffles as an optional extra. I knew about them, and my final reply says I left them out. I didn't weigh them against the stated need, because randomising the roll is the real job of a tower. I skipped them because tilted features were uncertain and I was keeping the cost down. I did try one tilted ramp, so I knew the idea was available. I should have added at least two alternating baffles.

   **Ramp short of the opening.** I assumed the tilted box would run down to the floor level at the opening. The digest showed the ramp at `y 22.9..42` while the exit was cut at `y 13..18`, so a flat strip of about 5 mm remained. I had only checked the 15° version, whose ramp started at y=18.4. When I changed to 25°, I didn't re-inspect the section. I also wrote "roll off" without checking that a die could keep moving across the flat strip.

2. **Baffles:** The render showed a plain straight shaft, so I could have seen the missing baffles. I judged it against my own list, which never included randomising, so I didn't flag it.

   **Ramp:** The digest numbers showed it (`y 22.9..42` against the opening at `y 13..18`). I didn't look at the 25° section view again. A `check lands(die, in: tray)` from the reference die would have exposed both problems. I never wrote it, because the tool text says it "must slope all the way", and I didn't connect that to the ramp.

3. Nothing in the docs was wrong. These parts were missing or unclear:
   - `tilt 25 toward -y` doesn't say what the tilt pivots about, so the box's landing position was a surprise. The digest only reports it afterwards.
   - The system prompt's "walk through one use" step doesn't prompt for the purpose of an object. It prompts for fits, paths and hands. I never listed "randomise the fall" as a requirement.
   - `check min_wall` and `single_solid` passed and looked like success. The "checked:" note does say that "whether it does its job" is not checked, but it is easy to read past.

4. The change that would help most is a worked example, or a prompt in the workflow, for a through-path object such as a tower, funnel or chute. It would say to model a die as a moving reference part and to write `check lands(...)`. It should also note that a ramp must reach the opening's floor edge. A digest line that flags a flat strip between a slope and an exit would have caught the second problem directly.
