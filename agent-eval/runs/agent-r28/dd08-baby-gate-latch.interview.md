# dd08-baby-gate-latch

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should say**
- **Wood screw hole:** I wrote `cut hole(4 wood screw)` and got E0327, "does not go in a round hole of its own". The fix line suggests `d: 3.4`, which isn't for this screw. It should say "for a 4 mm wood screw write `hole(d: 4.5, csk: 9)`". The catalogue entry has no "its hole" line either.
- **Spring search:** `0.63x7 din 2098 spring` returned "The nearest it has: Wood screw, DIN 7997; T-nut…". It should list the nearest spring sizes, such as 0.63x6.9x54.
- **Snap arms that a hand squeezes:** W0570 reported the lock teeth hitting the ceiling, which is correct when nobody squeezes. I marked the whole lifter `soft`, as its fix line allows. That turned the clash into a note, so motion with the wings squeezed was never checked. My flex check covers strain and force, not whether the teeth clear.
- **Strength hints:** "make `keeper` about 1.07× deeper" looked like a full fix, but the peak kept moving. The cover got worse after I rounded a corner (1.71 to 1.41), and the yield used changed from 37.6 to 32.6 MPa. The message should name the next-highest peak and explain the change in yield.

2. **Would a view have shown it?**
- The x=28 section showed the hook, pawl and springs well, but the springs seem to be drawn at free length, running into the housing. A digest line with installed length and force would have helped.
- No view shows the arms bent.
- The `gap` checks showed closing, but only in scratch copies I posed by script.

3. **Confusing or missing**
- N0303 says `gate`, "let go where it is modelled, does not stay", although I wrote `mounted on wall`. That is noise.
- "over the budget of 8000; shortened" still left long output, so I filtered it with grep.

4. **What I couldn't write, or found no way to**
- "The gate swings shut, the hook lifts the pawl, and a spring drops it." I used `follows lifter`, which only models opening. I didn't search the sims doc thoroughly, so a way may exist.
- A spring between two seats, giving force over travel. I worked those forces out by hand.
- The four gate screws are only in my reply. I could have added a `hardware` line and didn't.

5. **Most useful single change:** a latch check that closes one part against another with springs and bending arms. It should report whether it catches, the force needed, and whether it releases.
