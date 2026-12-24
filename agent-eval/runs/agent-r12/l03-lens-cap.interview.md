# l03-lens-cap

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Pad hitting the window corner at 1.52 mm:** this was the worst one. The earlier full build ended "0 errors, 3 warnings", and none of them was this. It printed only `spring1 is soft and gives way: … [more: --detail N0593]`. I saw the collision only when a later build stopped early and listed it as W0570, after "also runs into `spring2`". The hard hit was probably in the cut-off note, but I didn't open it to confirm. A hit on a rigid part should be its own warning: "jaw1 hits shell.wells from 1.52 mm".
- **Strength check on the jaw:** it was skipped twice, then `fine: true` used up the build's processor time. The message blamed the budget, not the cause. Splitting off the ridges and ignoring them and a small chamfer fixed it. It should say "small faces on hook make the mesh too large; try `ignore: [...]`".
- **`start: [-36, 144]`:** E0323 said "`start` is an angle, got a list", with no fix line. It could suggest a `for` loop.
- **Screws:** `M2x5 countersunk` was matched to socket screws, which start at M3. W0587 should suggest `countersunk cross screw`.

2. **What would have shown it**
- A top view posed at `jaw1=1.8`, zoomed on the window corner, should show the pad collision. I hadn't rendered that before the message appeared. A digest line giving free travel against rigid parts would be better.
- The section at y=0 showed the ridges clearing the thread, but could not show the corner.

3. **Confusing or missing**
- `see W0570` stayed in the motion notes even when no W0570 was listed.
- W0755 said the fit "binds" where a sprung ridge is meant to touch the thread.
- The spring search ignored my 0.4 mm wire size and showed a truncated list. `0.4x3 spring` worked, but `0.3x3 spring` found nothing.

4. **What I couldn't do**
- I found no way to model a spring that shortens as the jaws move, so I used a soft tube and worked out the pinch force by hand.
- I found no check for grip on a thread.
- The 0.4 mm outward travel off the lens is in the slot, but I left it out of the motion range because the lens would be in the way. It was never simulated. A second pose range without the lens would help.

5. **Most useful change:** never fold a collision with a rigid part into a soft-part note or shorten it. Give it its own warning with the two features, the position and the travel where it starts.
