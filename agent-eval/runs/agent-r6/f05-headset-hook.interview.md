# f05-headset-hook

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **`depth` on a hole:** I wrote `cut hole(...) on face at {...} depth X` and got E0106. My guess came from the quick reference, which shows `through 12` as a trailing clause. The error's fix was clear. The reference should show `hole(5x40 dowel pin, depth: 42)`.
- **Face names of a cut outline:** `channel.top.edges` failed with E0514, though `body.top` works for an added outline. The reference says an `along -y` outline has `.top`/`.bottom`, but not that a cut one has `.opening`/`.floor`. The error listed the right names.
- **Folding against the table:** W0570 fired because the hook is folded off the table. I found no way to say that, so I accepted the warnings and checked a copy without the table. The first message did list the arm and table collisions separately, and W0593 rightly stopped one reason covering both.
- **Creep case:** `check creep(hook, for: 1 year)` used the worst case, the brief 180 N tug, although only the bag load had `for: 1 year`. The docs I read show `case:` for `safety_factor`, not for creep. The result should say "using case tug; add `case:`".
- **Arm strength:** the fix kept saying "make `arm` about 1.1× deeper". Raising the pin 1.5 mm for more depth took it from 1.9 to 1.82. Thicker side walls and a larger corner radius, changed together, gave 3.19. For a local peak it should name the corner and suggest a radius or thicker wall.
- **My own mistakes:** an unused parameter in the first design, a square corner that hit the arm, and parameter ranges that were too wide. No message I saw mentioned the unused parameter.

**2. What would have shown them**
- The W0570 line did show the corner collision, with its location.
- A stress-coloured render would have helped most with the arm. I only had peak coordinates.
- I used no view of the range ends. `variant` might have covered them, but I didn't try it.

**3. Other confusing points**
- "3 not run" appeared beside a failed check. My filter hid the skip reasons, and a rebuild ran them.
- The arm's quoted yield moved between 34 and 45 MPa from build to build, which made small changes hard to judge.
- The upright got two messages that seem to conflict: "run along the layers (the strong way)" and "the load runs across the layers".
- `mounted on wall` is odd for something hanging on a table edge. I chose it to avoid tabletop assumptions.

**4. What I couldn't write**
- "Fold only with the table absent."
- One load on the assembled hook, passed through pins and stops. I worked out the hinge forces by hand and loaded each part separately. I didn't search the docs for a way to do it, so one may exist.

**5. Most useful single change**
Solve loads through a jointed assembly, including pins and stops. My hand-calculated forces are the least independently checked part of this design.
