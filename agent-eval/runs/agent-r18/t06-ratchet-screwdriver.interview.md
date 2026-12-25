# t06-ratchet-screwdriver

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Pin and spring drawn in the wrong place.** `hardware 4x32 dowel pin x1 at body.pin_hole` was drawn running up out of the head. The spring was drawn at its free length, through the body. The digest only said "in a d4.1 hole right through", though the hole is blind. It should say "pin sticks out 24 mm past the hole's floor" and "spring is 15 long, room is 8.2". I dropped `at` and used reference parts, so nothing checks the spring against its room. I caught one that would be pressed below its `short l` by hand.
- **Pawl strength was skipped.** The message blamed "its walls are thin for its size" and said "go by a plain stand-in". `ignore: [foot, tab, cam, arm_in, tip_in, clear_in]` worked. It should suggest that list, or name the feature that needs the small elements.
- **`screws` clashed with my `let`.** E0205 was clear, but the quick reference uses `screws` as a feature name and never says the names share one space.
- **`body.grip.side` does not exist on a revolve.** E0641 listed the real faces, which was a good message. The docs I read didn't mention it.
- **W0731 treated clearance rooms as pivot holes** because they shared the hinge axis. It should first ask whether the pin bears there.

**2. What would have shown them**
- The `y=0` section and the plain front view showed the pin. No digest line did.
- The `z=30` section showed the pawl's fit. W0520 and W0570 had already found the overlap, with coordinates.
- No view shows spring force, or which way the ratchet drives. I worked out IN and OUT by hand.

**3. Confusing or missing**
- "A ratchet has no line of its own": I had to compute the lift table in Python.
- `follows` steps must run from 0 to 360, so a range of `[-32, 0]` has to be written as 328 to 360. E0575 doesn't say that.
- The motion note said "see W0570" when there was no such warning, only a soft-part note.
- `gap … [C0202]` and the other checks were clear, but the shortened digest hid details I needed, so I rebuilt with `--detail all`.

**4. What I could not write**
- One pawl that both free-wheels and is switched by hand. I needed a second test file.
- "This contact blocks turning this way and frees the other."
- A spring with a fitted length, force and detent torque.
- A fillet where the head meets the neck: E0904, "not built yet".

**5. The single most useful change**
Add a ratchet and pawl check. From the real shapes, it would work out the lift, which direction locks, whether the pawl pulls itself in under load, and whether the spring returns it. That was most of my hand work, and it is the main thing the build does not prove.
