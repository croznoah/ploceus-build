# u09-one-way-turntable

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the tools said**
- **Lever and ratchet motion:** a pawl can either follow the drum in `steps` or have its own `range`, not both. The final file therefore checks winding only. I checked release in a scratch copy, where the nose catches the tooth by 0.46 mm unless the drum backs up slightly. I told the user to crank forward first, but didn't mention that figure. The docs say to "check the engaged position with `pose`", but not how to check release.
- **`frame.pivot.bore` (E0641):** I changed `hole` to `cylinder` to clear W0521, and the wall's name changed from `bore` to `side`. The message was clear, but the names could match.
- **W0521 on `frame.pivot`:** it said the screws "cross a 12.5 mm gap before they reach `ratchet`". That bolt has a lock nut behind the frame and never goes to the ratchet. The check should use the `hardware` line.
- **W0522 on `frame.screw`:** it wanted a screwdriver path for a screw turned by a knob.
- **W0751 after `fillet edges(spine, jaw_low.top)`:** the fillet also rounded the jaw's side edges. The digest could list which edges were picked.
- **"fine FEA … gave no result":** this left 4 checks not run. I guessed a sliver in the thumb pad was the cause, and removing it worked. The message should give the place and the likely cause.

**2. What would have shown them**
- The `N0300` motion note showed the release catch, but only in the scratch copy.
- The `N0604` print note and W0751 showed the bad fillet.
- The zoomed section showed the notch at the thumb pad. No digest line I read pointed to it.

**3. Confusing or missing**
- "8 of 11 passed, 4 not run" cases end with "0 errors, 0 warnings", which reads like success. Here it was "7 checks pass; 4 checks NOT RUN".
- With no problems there is no `problems` block. My last filter therefore printed no `end:` line, and I inferred "no open warnings" from that.
- Spring search is by exact size only. I wanted "outside under 6.5, length 24 to 39, stiffer", and my text filter found nothing.
- `mounted on wall` has no version for something clamped to a table edge.

**4. What I couldn't write**
- A ratchet joint: one-way, with a release lever.
- A nut in the middle of a bolt. The crank's clamping nut and the knob's locking nut are only on the shopping list, so their fit is unchecked.
- A check that 25 m of cable fits. I worked that out by hand.

**5. The one change**
Add a ratchet joint, such as `pawl ratchet drum release [0, 9]`. It should check winding, holding and release in one build, and report the lift needed and the thumb force under load.
