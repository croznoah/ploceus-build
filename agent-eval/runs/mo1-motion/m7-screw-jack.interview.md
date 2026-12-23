# m7-screw-jack

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Platform tilted at full height.** I had left the range off the closing `slide` line. The Linkages doc says "Give the other parts of the loop no range unless they have real stops", but a slide without one is error E0574. The doc should say "slides always need a range". In that build the motion note still said "moves freely, hits nothing". It should say "not checked: joint line 150 failed". I also cut off the output, which hid the full error.
- **W0722, "something in it flops".** It named the block, outer leg, inner leg and platform. The cause appears to be the sliding sleeve, which I had driven with `follows` instead of pinning to the leg, because the warning went away once I pinned it. It should name the free part and joint.
- **Strength checks skipped, then a build killed at 100 s.** The doc says `fine: true` takes "up to 20 s", but doesn't warn that several add up. One took 22.8 s. The build should save finished results, print as it goes and say "run these one at a time".
- **E0514, E0321 and E0641.** I guessed at `vertical_edges`, the `tube` arguments and a face that had merged into another. I didn't read the full text of these errors, so I can't fault their wording.

**2. What would have shown them**
- **Tilt:** the front view posed at `bolt=max` showed it at once, and the height check failed at 97.3 mm. The default view shows only the built pose. An automatic view at each end of travel would help.
- **Loose sleeve:** the `N0311` detail showed it: "`sleeve_er on platform` ranges -0 mm to 0 mm".

**3. Confusing or missing**
- "not placed: add `at part.holes`" is only a note, so the build is clean although no screw's length or grip was checked. I left it that way.
- The "untested" line treats the knob's finger grooves as holes that something fits into.
- `drive_torque` left out thread friction, and I found no check that the screw holds its height. My friction torque and "should stay at any height" are estimates.
- Long doc output was cut with "…truncated…", so I missed parts.

**4. What I couldn't write, or found no way to**
- Mirrored copies of a part. I wrote left and right parts by hand, with a sign parameter.
- One strength check over the whole travel, using the real joint forces. I worked out the leg loads by hand for the lowest position.
- A screw driving a nut as one joint line, with friction. I used `follows` with a ratio.

**5. Single most helpful change**
Add a complete worked example of a screw-driven scissor lift to the mechanisms doc. It should cover the closing lines, slide ranges, a full-travel height check and joint forces passed into the strength checks.
