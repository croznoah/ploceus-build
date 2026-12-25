# ff08-canoe-paddle-grip

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **`tube` face names.** I wrote `upper.tube.side` and `spigot.body.side` and got E0641, because a tube has `outside` and `bore`. The error was good and listed the faces. The quick reference names a cylinder's `.side` but never a tube's faces; it should add "a tube's `.outside`, `.bore`".
- **W0731 on cross pins and bolts.** "`pin` breaks into the wall of `socket`… the part cracks or works loose" is wrong for a pin meant to cross a socket. The suggested fix, moving it to "-15.2 or less", would ruin the joint. It should recognise a hole crossing a bore on its axis, or say "if this is a cross pin, accept it". I accepted it twice.
- **Captive lock nuts.**
  - `nut: lock` gave W0584, "no room for the lock nut", although a hex pocket was there. Its fix did lead me to `nut: collar.nut`.
  - The parts list then added a plain "M5 nut (captive in `collar.nut`)" beside my two lock nuts. I found no documented way to say the captive nut is a lock nut, though I didn't search further.
- **Dowel pins.** `hardware 5x36 dowel pin x1 at grip.pin` drew the pin sticking out of the side. The digest said only "in a d5.1 hole right through". It should say where the pin sits and how far it stands out. I swapped the pins for `reference` cylinders, so the parts list now calls them "not made here" and gives no size to buy.
- **Fillet on the grip's flat (E0904).** I tried the first suggestion, flat before ends in one fillet, in a version of my own at three radii. All failed, so the edge is left for sanding.
- **Loft overshoot.** I wrote `ellipse(47, 38)` twice and got a collar 50.966 mm wide. The loft doc mentions overshoot only under leaning lofts. A digest line, "bulges 4 mm past its widest outline", would help.

**2. What would have shown them**
- The first four-view render showed the pins sticking out.
- The digest's part size showed the loft overshoot.
- The bolt tip standing about 0.7 mm proud of the collar had no warning. I saw it only in the z=22 section. A line such as "screw end stands 0.7 mm outside `collar`" would have caught it.
- Hole alignment at 45° and 60° needed posed sections, and the bolt is always drawn at its modelled place. I know of no check that says "these holes line up at this pose".

**3. Other confusing points**
- `--zoom` was hard to predict: 9 to 10 suited a front view of the joint, but a top view needed 2.5.
- With `--at` on the grip, the four-view studio render filled one panel with plain orange.
- The digest was long. Every load case repeated the `fixed` lines of all the parts, including ones not loaded in that case.
- The instructions mention "Python + PIL", but in my shell `from PIL import Image` failed with "No module named 'PIL'".

**4. What I could not do**
- Round the edge between a flat cut and a lofted bar.
- Limit a hinge to set positions (0, 45, 60). I wrote `range [0, 60]`, which also allows angles where no bolt fits.
- I did not try to solve the bolted, glued joint under twist. `assembly_safety` with `glued:` and `torque` may do it, so that gap is mine, not proven to be the language's.

**5. The single most useful change**
Let a hinge take set positions, for example `at [0, 45, 60]`, each with its own bolt location. The build would then check at every position that the holes line up, the bolt fits and its ends stay below the surface.
