# w12-sluice-gate

## Problems

A reviewer passed the design.

## Answer

One correction first: I told you the lowest margin at 800 N was 3.3, in the beam. It was **3.1, in the bracket**. The design still passes.

**1. Problems, and what the message or doc should say**
- **Wheel effort:** `check drive_torque(wheel) <= 1 N*m` passed at 1.43 N·mm, "against the parts' weight". That leaves out thread, collar and guide friction, and my hand formula gives about 419 N·mm. The result should say "no friction included", and the docs should show a screw lift with friction.
- **Several standard parts in one `part`:** E0581 was clear, but I only met it after writing the nuts that way. The prompt's catalogue line should say "one `std.` per part, first line".
- **Tube face names:** I guessed `rim.side`, then `rim.inside`. E0514 suggested only `rim.outside`, then only `rim.bore`. It should list all the faces: "`rim` has: top, bottom, outside, bore".
- **False wheel pass:** with `fixed wheel.trap`, the rim was held too, so safety read 44.3. With the neck held it was 5.15. The digest did say "they are held there too", but only in the loads list. It should be a warning when the loaded face is also held.
- **Cap check:** it was skipped because the build's solving time ran out. The message explained this well and gave the fix.

**2. What would have shown them**
- The loads list showed the held rim. A render colouring held and loaded faces would have made it obvious.
- The x=0 section helped me check the nut, cap and disc stack.
- No view shows missing friction. A line splitting the torque into weight, thread, collar and guides would.

**3. Other confusing or missing things**
- The digest says "over the budget of 8000", yet still printed long repeated lists. The same `fixed` lines appeared under every load case, and the tool cut off the start of the output.
- `guide2` and `bracket2` had notes saying they were "not a clean beam, plate or pressure vessel". I had only written checks for their mirror twins. "Same as `guide1`, mirrored" would be clearer.

**4. What I couldn't write, or found no way to**
- Water pressure that grows with depth. I used five bands of `pressure … within z`.
- Friction in a joint or thread. I searched the docs for screws and torque but didn't read every topic, so I may have missed something.
- A hand wheel or wall plug from the catalogue.

I also added no check for the plywood around the clevis bolts at 800 N, or for the rod buckling. I worked out the buckling by hand and should have told you both.

**5. The most useful single change**
Make `drive_torque` include friction for screw-driven parts, for example `friction: 0.2` on the thread, collar and slide. It should also accept a load case and report the force at the handle. That was half of your question, and the built-in check gave a pass that meant little.
