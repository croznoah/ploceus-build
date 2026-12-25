# z11-can-tab-lock

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message should have said**
- **Spring strain:** `load 2.6 mm on` the three pads gave 4.9–5.5% strain, while a force on one arm gave about 1.4%. My guess is that the pushed faces are kept from tilting, but neither the message nor the docs I read say. It should say "pushed faces are held flat" or "free to tilt", and offer the other.
- **`fixed spring.hub.top`:** W0641 was helpful, but its suggested fix, `within x -6.5..6.5, y -6.5..6.5`, is a square whose corners reach onto the arms. My slightly smaller square gave a false safety factor of 0.284, with the peak "at a face that is held". It should suggest a round area or the bore. `fixed spring.eye` worked.
- **Motion:** for the click arms, the note said the spring "gives way", but the arms are on `inner`, which isn't soft. The spring was only carrying `outer`. It also said "too big to be a snap: inf mm". The motion lines said "see W0570", but no W0570 was shown.
- **`polygon([0, 0], [for …])`:** "expected a length, got a list" doesn't say that points and a list can't be mixed. It should show how to join them.
- **Fillet:** `lugs.side` was refused, then `edges(lugs, ring.bottom)` failed on a sliver 0.001 mm wide. The size and edge it named were useful.

**2. What would have shown them**
- A strain-coloured picture of the bent spring, with the held area marked, would have shown the first two. I saw no such view.
- The z=24 section showed the click arms and teeth well. Nothing showed the arms bending through a click, so I tested poses instead.

**3. Other confusing or missing things**
- The ratchet docs cover only a separate pivoting pawl, not springy arms that are part of a cap.
- `ignore:` is offered for details too fine to solve, but on the click check the estimate rose from 73,731 to 102,209 pieces. I had also changed what was held, so `ignore:` may not be the cause.
- `include` brought in the joints and checks but not the loads. My repeated joints then failed with "closes no loop", which doesn't say they had already been included.
- The digest is long, and `--detail N0593` reprinted nearly all of it.

**4. What I couldn't do**
- Give one part both a turn and a slide. I hung the outer cap's slide on the spring's hinge.
- Check "clicks this way, locks that way, and drives when pushed" in one line.
- Get bending or opening strength on the finished full parts. I used simplified stand-ins for the click arms, lugs and snap-on skirt. My reply should have said so: those results aren't among the checks in `design.weave`. The 150–250 N press-in force was partly a hand calculation.

**5. The single most helpful change**
A check for springy arms built into a part. It would turn or push one part past another, bend the arms, and report force, strain, clicks per turn and which way it locks.
