# a06-bike-hook

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Corner radius:** I guessed `[x, y] r 3`. The outlines doc has the right form, `[x, y, r]`, but I wrote the file in the same call that looked it up. The error said "separate arguments with commas", which doesn't lead there. It should say "write `[x, y, 3]` to round this corner".
- **Named sides:** I put `tray:` on a point and used `side(tray)`. The error said "a later feature removed it", yet `side(4)` was in its list and worked. The notch was also misplaced then, so I can't say if this is a bug. The error should say "`side(tray)` is `side(4)`" or name the feature that removed it. For `side(lip)` it suggested `side(1)`, the wall face, which builds but would load the wrong place.
- **Upside-down notch:** the docs say points `along -y` are (x, z). With `tilt lean toward -z`, my positive second coordinate went down. The docs should say how tilt turns the outline's axes.
- **Stress analysis:** it was skipped as too big, and the message advised `fine: true`. That ran out of time and advised removing `fine: true`. The likely cause was the notch floor lying flush with the tray: raising it 1.2 mm fixed it. The message should say "these two faces are flush; offset one".
- **Wall support:** I found no way to say "the wall can push but not pull". I held only the screws, which is too strict.

**2. What would have shown it**
- The front view showed the upside-down notch, as did its `z 69.99..95.08` line.
- The `structural:` note said the peak was on the screw-hole rim, where a rigid clamp "makes a spike", and to judge by the 6 to 7 MPa away from it. My filters cut that off, so I read it only after thickening the plate from 10 to 16 mm. That may have been unnecessary. The note also said the peak had not settled. I should have told you both.

**3. Also confusing**
- `skip` still ends with "0 errors, 0 warnings", so an unproven strength check is easy to miss.
- The spike warning belongs on the check line, not deep in a long note.
- The note suggests "a slide support", but I saw no syntax for one in what I read.

**4. What I couldn't do**
- Model push-only wall contact.
- Keep the 1 mm edge chamfers and still get a stress result.
- Check that the bike balances. The lean and the 44 cm height are my hand estimates.

**5. Best single change**

Add a push-only support, such as `rests_on hook.body.side(1)`, and use it in the wall-bracket example.
