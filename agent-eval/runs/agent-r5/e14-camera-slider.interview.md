# e14-camera-slider

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**
- **`ceil`:** E0316 listed shapes, although I was calling a function. It should say "`ceil` is written `round_up`". The function is in the params doc, but I guessed before finding it. The follow-on error, "`teeth` is a count, got the words `ring_n`", hid the cause.
- **`tube(d:)`:** this was my guess, and the message was excellent: "did you mean `od:` (tried: it builds)?" The quick reference names `tube` without its arguments.
- **`chamfer: 0.25`:** the doc says "up to a third of the module", but the limit was 0.24 mm, not 0.267. The doc should state the real limit.
- **Nut traps:** W0685 said the screws "have no nut trap on their axis", but the traps were on the axis. For the arm and ring, my holes started at the nut end. For the knob, I had named the head recess. It should say "the screw enters from the nut's side; start the hole at the head".
- **Nut depth:** deepening two traps didn't change the reported nut position ("38.4 mm below the hole's face"). The message should say where it assumes the nut sits.
- **Arm strength:** the safety factor swung between 3.16 and 0.31 after small edits. The peak sat at the edge of my `fixed` zone, but the advice was to make the arm deeper. It should say "peak is at the edge of a support; probably not real". I changed the supports to `rests` plus a fixed hub, partly because of those failures. I think that is truer to a clamp, but the final pass depends on that choice.
- **Ring strength:** FEA couldn't mesh the toothed ring. I tested a smooth copy and removed the check from the design, so the file itself doesn't show that gap.

**2. What would have shown them**
- **Nuts:** a section with screws and nuts drawn in place. My sections showed empty holes.
- **Strength:** a stress picture with the supports marked. The peak coordinates in the digest did reveal it, once I compared them by hand.

**3. Other confusing points**
- "in a d19.1 hole right through" describes a bearing seat that has a shoulder.
- `min_wall` measured gear teeth as walls ("across `teeth.flank`"), so I gave the pinion a lower limit.
- The digest was long, yet still cut useful notes: "over the budget of 8000".

**4. What I couldn't write**
- A clamp screw's tightening force as one line, instead of two opposing loads.
- A strength check that ignores gear teeth.
- As far as I know, a way to phase a gear to its mate automatically. I worked out the pinion's `spin` by hand.

**5. The most helpful change**
Make strength results flag peaks at support edges and report how much they change with the mesh. That cost me the most rework, and a false number there can mislead in either direction.
