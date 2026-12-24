# m10-camera-gimbal-plate

## Problems

A reviewer passed the design.

## Answer

**1. Problems and the messages behind them**
- **Named polygon sides.** The outlines doc says a named point makes `side(toe)`. This worked in `load` and `check` lines but failed in `datum`, `tolerance` and `finish` with "unknown name `foot` … define it first with `param foot = …`". That fix is wrong. Either names should work there, or it should say "use `side(1)` here". I fell back to numbers, which are harder to read.
- **Name clash.** I had `let face` and a point named `face`, and got "`base` has no face `side(22)`". It should say "`face` is also a `let` (22); rename one".
- **Set screw drawn wrongly.** `hardware M6x40 set screw at body.stud_hole` was drawn sunk through solid aluminium past the end of a 17 mm hole. The build gave 0 warnings. I expected "40 mm screw in a 17 mm blind hole", like W0581.
- **Threaded rod in a tapped hole.** W0588 said the d5 hole is "too small for the M6x40 threaded rod: it goes in a d6.4 hole". For a stud, a tapped hole is correct. Modelled as a reference part instead, it gave overlap warning W0520, which I had to accept.
- **Binding guide pins.** Two tight round guides on two pins could bind within my own tolerances. No check mentioned it; I noticed it while reading the drawing. A note could say "two pins in two holes: position 0.04 exceeds the clearance of 0.008".
- **`assembly_safety`** ran out of budget twice, the second time with the `fine: true` it had suggested. I replaced it with separate part checks using hand-calculated forces, which is weaker proof.

**2. What would have shown them**
- The y=0 or y=-20 section showed the set screw. The digest should also print where each piece of hardware starts and ends.
- No view shows binding. A `stackup`-style line for pin pairs would.
- The drawing PNG showed that the 50 ±0.05 was only in the notes, worded "DISTANCE(PLATE BASE SIDE(12), PLATE BASE SIDE(2))".

**3. Other confusing points**
- I guessed `rotate 90`, `check distance(...)` and `height` on a force. All three were rejected with clear messages. `distance` is valid in `tolerance` but not in `check`, which is easy to trip over.
- "nothing stops it at 0.9 mm" ignores the knob, and the same note for the plate ignores the stop screws.
- With errors present, the build and render output repeated the whole problem list, which made it very long.

**4. What I could not write**
- A fit on a slot: `tolerance jaw.guide_slot D8` was refused, so I typed the limits by hand.
- A stud as hardware, with one end in a tapped hole and the other in a knob.
- A sideways force acting above a face. I added a separate torque.
- I found no way to give a clamp preload. I didn't search all the docs for one.

**5. The most useful single change**
Make named faces work the same on every line, including `datum`, `tolerance` and `finish`. That one gap caused most of the 20 errors in my first full build. Next would be checking blind-hole depth for set screws and studs, because that mistake passed silently.
