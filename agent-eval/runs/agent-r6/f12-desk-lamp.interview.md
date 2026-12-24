# f12-desk-lamp

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages or docs should say**
- **Two inputs in one loop (W0722, cost the most time).** I had two independent arms, each with a spring closing a loop. The tool merged them and said "driving `lower1` leaves 1 motion(s) … free: something in it flops". Its fix was "join the loose part to one more part". Nothing was loose: `upper1` was a second input with its own range. It should say "this loop has two inputs, `lower1` and `upper1`; only one is supported", and suggest `follows` for a parallelogram. That idea was mine, and `spring2` is still only an approximate drawing.
- **Swivel carrying a linkage (W0722).** "cannot put `mast` at -148°: the joints do not close there" was misleading, because turning the whole linkage about z should not open it. I made the base turn under the mast instead. The docs should state this limit.
- **`repeat 8 around z`.** It turned the heatsink fins about the world axis, not the heatsink's, and scattered them. The docs I read say "about an axis" but not that it passes through the origin.
- **`holds_at`.** It lists `spring: 2 N*mm/deg`, a linear torque. A real extension spring between two pins doesn't fit that.
- **W0581 on the clamp screws.** It spoke of "the hole in `led_head`", which has no hole. It should say "the tip runs 2.5 mm into `led_head`".
- **`stays_upright(base)`.** It first weighed only the 260 g base, although the other parts rest on it. It should list what it left out and offer the `with:` list.

**2. What would have shown it**
- The first four-view picture showed the scattered fins at once, as did the digest's "8 SEPARATE SOLIDS" and 453 mm width.
- A posed render showed the springs coming away from the arms in my trial version.
- No view or line shows the balance. A table of gravity, spring and leftover torque against angle would. I worked it out in Python and typed masses into the `require` lines by hand, so they won't follow if the parts change.

**3. Other confusing or missing things**
- Long docs came back as "…truncated…", so I had to read some again.
- The digest cuts lines with "[more: --detail …]", sometimes in the part I needed.
- "nothing stops it at -144°" went away only when I modelled the steel stop pin.
- Wing nuts and lock nuts are listed as "not placed", so their clearance to moving parts was not checked. I only estimated it.
- I found no list of materials. I tried PC and ASA to see whether they worked.

**4. What I could not write**
- An extension spring between two pins that stretches when posed and pulls with its catalogue force. `std.extension_spring` "takes no settings", so I drew two telescoping halves.
- A joint with a clamping force and friction that the balance check uses.
- A stated mass for a bought part. I didn't find a way, so I thickened the heatsink core until it weighed about 111 g.

**5. The one change**
Add a real spring element, such as `spring "0.8x9x60.6" from mast.pins[2] to lower1.pin`. It should stretch in poses, not count as a loop, and feed `holds_at` over the whole range. That would have removed most of the workarounds here.
