# a10-iris

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **`E0101` on `polygon(p1, for i in …, h:)`**: it said "separate arguments with commas", but the commas were fine. It should say: "`for` works only inside a list: `polygon([p1, for i in …], h: …)`".
- **`W0521` on `back.holes`**: "cross a 5 mm gap… nothing holds them there" was wrong. The gap is `body`, clamped there with clearance holes on the same axes. I had to accept the warning.
- **`W0521` on `body.holes`**: it said the screws were heading for `dock`. That went away in the build where I placed the holes on the back face, so I think the face sets the assumed screw direction. The message should say so.
- **`W0541`**: "`dock` comes loose… slides down along `cap.shell_`", yet the dock's base is at z = 0. It stayed after I added `fixed`, and the advice about hooks and pegs didn't fit. It should treat z = 0 as the desk, or say how to declare one.
- **`E0904`**: my chamfer came after the engraving, and two numbers overlapped. It named the corner, but should add "chamfer before the text" and "`num5` and `num10` overlap".
- **`W0755`**: its suggested 0.4 mm chamfer on `body` later needed 0.5 mm. It should give the final size first.

**2. What would have shown it**
- The first front view showed the crowded numbers.
- The `N0200` screw note showed the wrong target, `dock`.
- No view was needed for the syntax errors. The two false alarms needed better logic.

**3. Other confusing points**
- "Round last" conflicts with engraved text on the same face.
- "untested: nothing is modelled in `back.window`" is noise for a see-through hole.
- `follows` is a ratio I declare. The motion note doesn't say that it isn't derived from the slot. The collision check only tests that the two agree.
- `ploceus search iris` or `inspire iris` returned an unrelated "island" example.

**4. What I couldn't write**
- I found no way to make eight copies of a moving part with their joints, so I generated eight part lines and eight slide lines with Python.
- I found no constant-width slot along a curve, so I wrote both edges as formulas.
- I found no pin-in-curved-slot joint that works out the motion from the slot.

**5. Most useful single change**
Add part arrays with joints, such as `part blade[i in 0..7]` with one matching assembly line. Irises, chucks and planet gears would all use it.
