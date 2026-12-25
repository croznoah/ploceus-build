# v10-syringe-pump

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Name clash (E0205):** I named a feature `seat` when a `let` had that name. The message was clear, but the quick reference should say "features, params and lets share one set of names".
- **Two catalogue nuts in one part (E0581):** "use it as a part's first line" was clear. The suggested fix was a Raspberry Pi line, which had nothing to do with nuts. It should say "put the lock nut in its own `part … reference`".
- **Set screws off the rod axis:** this was my mistake. The only sign was a note saying "its tip against `syringe_block`". It should be a warning: "this set screw misses `rods` by N mm".
- **Thin wall at a set screw (W0527):** "to the part's edge or another hole" didn't say which. It cleared when I removed a small inside-corner radius, so it may have been a false alarm. It should name the face.
- **Parts list (`--bom`):** it showed one plain M8 nut where the design has three, and left out the rods, threaded rod and spring. It also listed the motor as 48.5 mm when the model uses 40 mm. I told you about the missing items but not the motor length. It should count reference parts and use their real settings.

**2. What would have shown them**
- The hardware note showed the set-screw error, and a section through a set screw should too.
- Only reading the CSV showed the parts-list errors.
- The name clash and the nuts needed no view.

**3. Other confusing things**
- W0752 called the finger-flange slot "the slot `plunger` runs along", which is wrong. Its advice was built on that.
- Spring search needs an exact size. `1x11x20` got "the catalogue has nothing", with no nearest sizes. Searching for a smooth 8 mm rod also found nothing.
- I first gave the screw drive the wrong sign for a right-hand thread, and the build accepted it silently. I found no example of a turning rod driving a nut that can't turn.

**4. What I couldn't do**
- I found no way to place loose hardware at a point, have it move with a part and be counted. I used reference parts, and a plain tube for the spring.
- I worked out rod bending by hand. I didn't try `assembly_safety` for it.

**5. Most useful single change**
Let `hardware` take a point and a part to ride with, then draw it, check it and count it in the parts list. That would have avoided the nut workaround and most of the parts-list gaps.
