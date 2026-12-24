# p05-stirling-stand

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **`print:` with a vector.** I wrote `print: [sg[i], 0, 1]` because `along` and `slide` take vectors. E0101 said "expected a side: +x, -x, +y, -y, +z or -z". It should add "or a flat face, e.g. `print: body.top`". My instructions did show `print: ramp.bottom`, so this was partly my slip.
- **`box(x:, y:, z:) at {z:}`.** I took `z` as the middle of the box, but it is the bottom, while x and y are middles. That left the wrist pins 3.25 mm thick instead of about 4.25. Nothing warned me. The quick reference only says "First feature stands on `z=0`"; it should say "`at` is the middle in x and y, the bottom in z, also with `x:, y:, z:`".
- **`check assembly_order()`.** It failed with "cannot be put together in any order found". It seems to move parts only as posed in the model, and a rod has to swing straight to pass down the bore. The message should say "tried in the built pose only; joints were not moved". I replaced it with `assembles(crankpin)` and `assembles(handle)`, plus a scratch test of the straight rods. That test did not cover the whole sequence.
- **W0755's suggested fix.** `chamfer edges(web.top, [key, socket]) 0.4` caused W0598 slivers in two parts. My own replacement recess then caused W0751. The wrist fix was marked "not tried in time"; these two had no such note.
- **W0526.** It reported a 1.54 mm gap between `foot` and `disc`, which `post`, written on the next line, filled. It should judge the finished part, or say "at this point in the feature order".
- **`load … on handle.knob.side(+z)`.** My instructions do give the round-side form, so E0641 was my mistake, and its fix was clear.

**2. What would have shown them**
- The wrist pin showed in the digest as "5 x 21.5 x 3.25 mm". I only noticed on a later read. A section through the pin shows it too.
- The rod loading problem needs a view or check with the joints moved.

**3. Other confusing points**
- `assembly_safety(handle)` "did not finish within its budget (14.0 s…)". I switched to `safety_factor(handle)`, which checks the handle alone, so the crankshaft and its joints were never checked under load.
- One command with a build and renders hit the 90 s processor limit, and I got no pictures. The same work was quick once results were cached.
- The digest is long, and I filtered it with `sed` each time.

**4. What I could not write**
- `assembles(...)` in a chosen pose or along a joint's path. I had to make an altered copy of the design with text replacement.

**5. The one change that would help most**
- Let `assembles` and `assembly_order` move the joints, or accept `pose:`, and have failures say which poses were tried.
