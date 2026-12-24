# g12-bike-light

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **W0584 looks wrong.** It said the nut in `bar_knob.nut` "sits in a pocket open toward the M5x40 hex bolt screw's head: tightening pulls it out". The x=0 section shows the pocket opening away from the head, with the nut against a 5 mm shelf. I accepted the warning. It should print the head's z, the pocket mouth's z and the direction it used. I don't know the cause.
- **Bolt drawn backwards.** With `M5x30 hex bolt at body.pinch`, the head was drawn in the knob. The only message was W0685, "have no nut trap on their axis in `torch_knob.nut`", although a trap was there. It should say "head taken to be at the +z end; the trap is on the head's side". Cutting the hole with `on trap.opening` fixed it.
- **`trap.floor` / `trap.opening`.** For a pocket cut from inside the part outwards, E0515 suggested `trap.opening` as "the cut's closed end". The suggestion worked, but the name reads backwards. The docs should say `.opening` is where the cut starts.
- **W0570 on the clamp.** Each joint was swept with the others closed, so the jaw hit the knob. The fix text suggested clearance or limiting `range`. It should also mention `follows … steps` for things that open in order.
- **W0522 on a hex bolt in a trap.** It asked for a "straight screwdriver path", but a trapped hex head needs no driver.

**2. What would have shown them**
- The `--section` renders through the bolts showed the reversed bolt and that the W0584 pocket was right. A digest line such as "head at z=…, tip at z=…" would have been quicker.
- The digest did catch my own mistakes: the torch overlapping the body, the knob overlapping the ring, and the weak pinch ring (safety factor 0.903).

**3. Other confusing or missing things**
- "problems: … and 12 more" and shortened warnings meant extra builds. `--detail W0570` and `--detail W0584` printed the general digest first, so my `head` cut off the part I wanted.
- W0599 called a clamp "a figure" and asked for a `looks` check, which seems out of place for a bracket.
- W0751 lists small overhangs beside large ones. A total support volume would help more.
- The hardware search had nothing for "M5 eye bolt" and offered no alternative, such as a hex bolt through a cross barrel.

**4. What I couldn't write**
- I found no way to include parts only in one variant. Variants change params, so I couldn't have "31.8 mm bar without shim" and "22.2 mm bar with shim" both checked. The file now shows only the 22.2 mm setup.
- I found no check for clamp slip from bolt force and friction, so I wrote that sum by hand with `let` and `require`. It is an estimate, not a simulation.

**5. Most useful single change**
Let variants switch parts on and off, for example `variant thin_bar { with: shim_upper, shim_lower, shim_sleeve }`, and check each setup fully. For adapters, that would replace a manual workaround with a real check.
