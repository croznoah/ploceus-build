# a08-rock-tumbler

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Pulley direction:** I first placed the pulleys hub to the wall. `ploceus hardware 20T-6-B5 gt2 pulley` gives sizes, but not the origin or which end the hub is. I had to read the library source. It should say "origin at the hub end, teeth at z 8 to 15".
- **`tube(d: …)`:** the quick reference lists `tube` with no arguments. It should show `tube(od:, id:, h:)`. The error itself was excellent: "did you mean `od:` (tried: it builds)?"
- **`rod` used twice (E0205):** the message was clear, but the quick reference should say features can't share a name with a `param` or `let`.
- **Skipped strength check:** the advice was "round that edge with a larger radius", then "a larger radius there (wider facets)". What worked was lowering and insetting the buttresses, then recutting my bearing-seat relief. It should name nearly flush faces or tiny leftover arcs, if those are the cause.
- **W0753 (large level holes):** it only suggests turning the part or a hole of 10 mm or less. It should offer a teardrop relief.

**2. Would a view or line have shown it?**
- **Pulley:** yes, the front view.
- **Seat slivers:** the W0753 coordinates showed them. An automatic close-up would be quicker.
- **Floppy walls:** the 6.5 mm flex appeared only in an N0600 note while the safety check passed. It deserves a warning.

**3. Confusing or missing**
- The parts doc says "there is no separate `repeat`", but the quick reference teaches `repeat 6 around z`.
- The parts doc lists "belts", but searching `belt` found only pulleys and idlers.
- W0577 called the O-rings "locked together", and W0731 objected to set screws reaching their shaft. Both are normal practice.
- Screw length was "not checked" in slots, so I worked out the motor screws by hand.

**4. What I couldn't do**
- Export an animation, although you asked to see it turning. I stitched stills together.
- Show bought parts solid in studio style. They vanished, so I rendered a scratch copy with `reference` removed.
- Find a belt feature that draws the loop and checks its length. I did that geometry by hand.
- Find a friction drive joint. I typed the jar's ratio using `follows`, so the tool never checked contact or slip.

**5. The single most helpful change**
Add `ploceus render --animate motor_pulley=0:1080 out.gif`, with bought parts drawn solid. It would answer "show me it turning" directly.
