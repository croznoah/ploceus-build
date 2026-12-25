# v14-vent-louver-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Light gaps when closed:** no check covers this. `visible()` is documented for faces only. I measured the first version from render pixels, reported slits of about 1 cm², and left them in. For the second I wrote my own ray test. A `check light_tight(from, to, pose: "knob=max")` would cover it.
- **Assembly order:** `assembly_order()` tries parts only "as drawn". I guessed `assembly_order(pose: "knob=max")`; it returned the same failure and never said whether `pose` was used. It should support `pose` or reject it. I removed the check and used my own script instead.
- **Knob stops:** N0300 said "nothing stops it at 0° or 150°". I told the user the slot ends stop it, from my own geometry, and didn't mention the note. `follows … steps` doesn't model the pin in its slot, so the tool couldn't confirm either claim. The note could say "stops inside a `follows` drive are not checked".
- **Snap hooks:** W0586 was excellent, with strain, limit and fixes. The docs' "arm 1.6x10" example led me to start too short for an upright-printed arm. A minimum length table for each print direction would help.
- **Polygon list:** E0323 "expected a length, got a list" didn't say that two lists can't be joined, or show the single-list form.

**2. Would a view have shown it?**
- **Light gaps:** yes, the front view at `--pose knob=150` showed the straight-on ones. Angled gaps need a ray test.
- **Assembly clash:** the open-position section at x=8 would have shown the sill in the bottom blade's way. I rendered that section closed.
- **Stops:** the N0300 line did flag it.

**3. Confusing or missing**
- W0525 said the heads are "on the side that goes against the surface". They weren't: the spigot simply enters the duct hole.
- W0518 warned about a pocket made for the hook root.
- "80° a turn" for a stepped follower is misleading, since the knob turns only 150°.
- N0703 gives unbalance "at 600 rpm" for hand-turned louvre blades.
- `drive_torque` passed at 0.6 N·mm for weight only. It should say "friction not included".
- STL files come out in print position, so I had to work out the transforms back to the assembled position.

**4. What I couldn't do**
- I didn't find a documented pin-in-slot joint across two axes, so I computed the blade angles by hand.
- I couldn't run every check in a chosen pose, or export posed STLs.
- I found no way to model friction or a detent hold.

**5. The single most useful change**
Let every check and export take `pose:`, including `assembly_order`, and give an error when an argument is ignored. For moving designs, the closed position matters as much as the drawn one.
