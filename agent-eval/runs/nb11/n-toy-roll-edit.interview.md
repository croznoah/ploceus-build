# n-toy-roll-edit

## Problems

A reviewer found these problems:
- judge: Body now starts 4 mm above the bed with ~3170 mm² of underside over air; the build warns (W0577 x4) that the one-piece print with the wheels already on fails, and this was left unfixed; Designer's reason for not fixing it is wrong: break-off supports or tabs could hold the body on the bed and still leave floor clearance once removed; Added check min_z(body) >= 3 is skipped (not supported), so noth

## Answer

1. **Body floating over air.** I assumed that raising the body was the only way to get floor clearance, and that "supports are the slicer's job", which the digest's own "Not checked" note says. I did not seriously consider the alternatives. One was to connect the body to the bed with break-off tabs or sacrificial ribs, which I could have modelled and then removed. The other was to give the body a 45° sloped underside. My statement that any way of putting the body back on the bed would make it touch the floor again was wrong. I wrote it without testing it.

   **Skipped check.** I added `check min_z(body) >= 3` without loading `ploceus-params`, which would have said whether `min_z` exists. I guessed the name. It came back as "skip … `min_z` is not evaluated yet", so that clearance claim is backed by no passing check.

2. I saw the W0577 warnings in the digest. They said plainly that the print fails and `body` prints on air. I treated them as a trade-off to report, not as a defect to fix. The system prompt says to clear every warning, and I didn't follow it. The front render could not show this problem, because it shows the assembled car and not the printed state. The "skip" line was visible, and I wrongly let it stand.

3. Three things misled me:
   - The warning's fix text offers "stand every part on the bed (z = 0) or on another's faces sloped 45 degrees or more". That reads as if the only option is for every part to touch z = 0. It does not mention sacrificial or break-off tabs, so I concluded the problem had no fix.
   - "Not checked: … overhangs and supports (the slicer's job)" pulls the other way from W0577, which says the print fails.
   - The check list does not say which measurements exist. `min_z` looks natural, but it is not supported.

4. The most helpful single change would be a documented print-in-place recipe for a raised body on wheels. It would say to add break-off tabs to the bed, or ribs sloped 45°. The W0577 fix text should name that option. Second, `check` should reject unknown measurement names as an error with a list of valid ones, instead of silently skipping them.
