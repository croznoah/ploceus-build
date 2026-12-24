# p09-pillbox-lock

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

- **Spring load, pushed by distance.** I wrote `load preload + travel on …`, with both values lengths. It was read as newtons ("no unit in … read as N"). That line was only in the loads block, while `flex_strain` passed at 0.0048%. `flex_force` was skipped with "say how far", which did hint at it. It should be a warning: "`preload + travel` is made of lengths; write `(…) * 1 mm` to push that far, or N for a force" (whichever form is really valid).
- **`load 3.8 mm … toward +z`.** This gave 6988 N and "gives way (folds or snaps through)", with the advice "make the arm about 0.113× as thick". I think the pushed patch was held sideways, so the arm had to stretch, but I did not confirm that. The docs should say what a distance load holds. The message should question the setup before advising a thinner arm.
- **`fixed spring.hub.top`.** This clamped the arms too, because the hub and arm tops are one merged face. The result was "flex is 0 mm" with the advice "make it thicker … or shorter", which was wrong. It should say "the fixed face covers the loaded area; use `within`".
- **W0577.** "They can only be printed together" is false for a bayonet lid. The check tries only straight moves, and its fixes never mention press, turn and lift.

**2. What would have shown it**

- The clamp: `fixed spring.hub.top … (1,060.4 mm²)`, the same area as the whole spring on the bed. I saw that line and missed it at first. A picture of fixed and loaded areas would have made it obvious.
- The unit: the "read as N" line did show it, but too quietly.
- The lid motion: only my scratch file with posed gap checks showed it.

**3. Other confusing things**

- N0593 says "`lid` runs into `body`" and names `lid.grips`, when the overlap is the spring's. I never fully explained the `lid.grips` part.
- FEA answers changed between builds: "gave no result", then skipped because "the machine was busy". `fine: true` fixed it.
- W0600 on lettering took several tries: its suggested sizes did not account for the room on the box.

**4. What I could not do**

- I found no way to write a joint sequence: press, then turn, then lift. The saved design therefore animates only the press, and the turning proof is not in it.
- I found no way to model the spring already bent, so it is drawn overlapping the rim.
- I found no direct check for total pressing force. I worked out 22–25 N by hand from one arm.

**5. The one change**

Add a sequenced joint, such as `lid path: slide -z 2.9, turn +z 45, slide +z 20`. It should be swept for collisions, accepted by W0577 as the way out, and shown in the Motion tab. A bayonet example in the docs should go with it; my search for "bayonet" found nothing useful.
