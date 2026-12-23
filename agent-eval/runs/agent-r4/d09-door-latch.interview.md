# d09-door-latch

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**
- **Face names:** my first build had four E0514 errors because I wrote `flange.side(+z)` on a box. The instructions list `.top`, but their load examples use `load 2 kg on bracket.arm.side(+z)`, which suggests it works everywhere. They should say "on a box, +z is `.top`", or accept both. The error's fix was good, but it named only the first wrong face, not `side(-z)` too.
- **Click (W0570):** the closed-end ridge was recognised as a snap, but the open-end one was reported as a collision. The assembly doc explains that a snap must be within 15 mm of the modelled pose. The message's reason, "too big to be a snap", was about the padlock; it gave none for the ridge. It should say "more than 15 mm from the modelled pose".
- **Bolt strength:** the margin fell from 4.53 to 1.86 when I added chamfers. The peak was at x 72.3, right by the edge of my `within x 40..72` support, so it may be an artefact. I thickened the bolt without settling that. The message should say "peak is at the edge of a support".

**2. What would have shown it**
- The `y=-6` section showed both ridges clearly.
- The peak's coordinates hinted at the support edge. A stress picture with the supports drawn on it would have shown it better.

**3. Confusing or noisy**
- W0599 took "stands out" in my comment as a look request. It then called the bolt "a figure", citing `eye`, `nose` and `mouth`. Both were false alarms.
- The drop notes for the door and frame, and the outline notes, didn't help here.
- `ploceus inspire` needs an output file, which the quick reference doesn't mention.

**4. What I couldn't write**
- I found no way to mark only the spring arm as `soft`; the docs describe it for a whole part.
- `accept W0570 bolt` covered the padlock and the ridge together. I wanted to accept each contact separately, since this could hide a new collision.
- I found no check for the click force of a hand-drawn arm. The 7 N I quoted was my own hand estimate.

**5. Most useful single change**
Add a detent feature: a spring arm marked soft within its part, with ridges at named positions. It should report push force and strain, and count each click as intended.
