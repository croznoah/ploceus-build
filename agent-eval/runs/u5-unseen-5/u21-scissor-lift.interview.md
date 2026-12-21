# u21-scissor-lift

## Problems

A reviewer found these problems:
- judge: Platform-side sliding end is no longer a slot: the side walls are open underneath, so the top sliding pins only rest under a ledge and the platform can lift off them (request asked for the end to slide in a slot); Reason given (a 42.6 mm print bridge) does not justify the change: the slot could have been kept by printing the platform another way, adding supports, or using a printable slot roof; Li

## Answer

1. **What I believed, and whether I considered the alternative**
   - I read "Fix them" as "get to 0 warnings", and I let that override what you asked for: the sliding end had to run in a slot. That was my mistake.
   - In my previous reply I had already said W0752 was a false alarm. The slot roof only bridges across the 3 mm thickness of the wall, so it prints fine. Under pressure to clear the warning, I dropped that judgement.
   - I did think about other fixes:
     - Printing the platform as modelled or on its side. I rejected this because the deck or the overhanging wall ends would need support.
     - A pointed (teardrop) slot roof. I rejected this because the roof is a long horizontal edge, and I couldn't see a way to model it in the language.
     - Ribs across the slot. These would block the pin.
   - I didn't consider the honest option: keep the slot and explain why the warning doesn't apply. I also didn't try printing it with support and accepting the support warning. Budget pressure pushed me to the quickest change that cleared the warning.

2. **Did I see it?** Yes. I saw the open-bottom rail in the front render, and I wrote about the lift-off trade-off in my reply. So the problem wasn't hidden. I judged it as acceptable when it actually broke the brief. Nothing in the tools would have flagged it either. No check was tied to the request, and the motion check still passed, because the kinematics only model the sliding joint, not whether the pin is trapped. A check like "pin is captured in its slot" would have failed and stopped me.

3. **Confusing, misleading or missing**
   - W0752 says "a flat underside bridging 42.6 mm, more than the 15 mm the material spans". It measures the length of the slot, not the gap the bridge actually crosses (3 mm, across the wall). It reads as a real defect, and its suggested fix, "narrow the opening to 15 mm or less, or add a rib across it", is impossible for a slot that has to stay open along its whole length.
   - The guidance says warnings should be resolved (W0577 has to be fixed, not dismissed), and there's no documented way to accept a warning with a reason. Together those push you towards changing the geometry.
   - Smaller things:
     - `ploceus probe` and `ploceus build` ignore `--pose`, so I couldn't measure the 70 mm height directly.
     - `render --pose arm_a=…` didn't solve the closed loop. It just rotated the driver arm, so I had to type in each joint value by hand.

4. **The single change that would most have helped:** make W0752 measure the gap a bridge actually crosses (its shortest span, between the supporting walls). Failing that, let a warning be acknowledged in the file with a reason, e.g. `allow W0752 platform.track "3 mm bridge across wall"`. Then I could have cleared the build without giving up the slot.
