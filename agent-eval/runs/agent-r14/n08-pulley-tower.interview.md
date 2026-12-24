# n08-pulley-tower

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Post foot screws (still open):** the digest says "bites into nothing in the design" for `base.bolt1` and `base.bolt2`. I modelled an M3 tap in the front sleeve wall, on the same axis. I don't know if the note is wrong or if my two separate holes don't count as one screw path. I shipped it without settling that or telling you. It should name the tapped hole it found on the axis and say why it doesn't count.
- **Block screws:** I placed them `at block_front.screws`, but the holes were cut from behind, so the screws were drawn sticking out of the wrong side. The note said "its tip 22 mm out past the far side". It should add "the head sits on the inner face; cut the hole from the outside".
- **Groups made in a loop:** `with: [post, head, sheave, rod]` failed with "unknown name `post`", and the fix was "did you mean `posts`", which is my list of numbers. It should say "`post` is a set: write `post[1], post[2]`", or accept the set.
- **W0577 on the hook:** "locked together" tests only straight lines along x, y and z, but a hook comes off by lifting and then moving sideways. It should try two-step moves. I accepted it on my own arithmetic, not on a simulated removal.
- **W0600 on text:** each new size or spacing brought a different complaint, and larger spacing led to a thin-wall warning. It should give one size that clears every digit and fits the face.

**2. What would have shown them**
- The front and right views showed the reversed screws, and the x=45 section confirmed the fix.
- No view settles the foot screws. A line listing each screw's path would: clearance, gap, thread length.
- Tipping only appeared once I wrote `stays_upright`. A default "tips at … N" line for tall, free-standing things would have shown it in the first build.

**3. Other confusing points**
- Accepted warnings depend on the pose: W0591 reported my toggle `accept` as unused at 40 mm lift but not at 15 mm.
- Messages say `post1`, but the source needs `post[1]`.
- "(not tried in time, so build it to check)" makes a fix look more certain than it is.

**4. What I could not do**
- I found no way to model a cord over sheaves that links the handle, block and wheels. I used a `lift` parameter and fixed cord shapes, so the 4:1 motion comes from my formula, not from a simulation. I only searched the docs by keyword, so I may have missed something.
- I also found no check for pull force with sheave friction. The 70 g and 220 g figures are hand estimates.

**5. The one change that would help most**
Add a cord or belt joint that runs over named sheaves, keeps its length, moves the parts and reports the pull with friction. That is the whole point of this design, and it is the part the tools could not check.
