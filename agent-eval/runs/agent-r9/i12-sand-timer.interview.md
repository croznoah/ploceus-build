# i12-sand-timer

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**
- **Key and stop lug 4 mm too high:** I took `z` in `box(x:, y:, z:) at {…}` as the centre, but it is the underside. W0520 caught the key overlapping the base, but only said to "move one". It could add: "`at` z is the box's underside; for a box centred on the axis use z - h/2".
- **Click notch facing sideways:** this was my mistake, and no message mentioned it.
- **Click nose loose in its notch:** N0593 said "free up to there" (3.13°) but called it neither good nor bad. It could say: "at rest the spring does not touch; nothing holds the wheel at 0°".
- **Screw heads drawn outside the part:** N0201 said "6.3 mm down", which sounded seated, while the render drew the head at the hole's start, outside the part. It should say: "the hole starts 1 mm outside the part; the head is drawn there, not on the counterbore floor".
- **W0521, "nothing holds them there":** the wheel's own key fills that gap, so I accepted the warning.

**2. What would have shown them**
- The feature table gave the wrong z range for the key and lug, and the wrong y range for the notch.
- An x=52 section showed the loose nose, and a y=0 section showed the screw heads. The default four views showed neither clearly.

**3. Confusing or misleading**
- N0300 said "see W0570", but no W0570 was listed.
- With `range [0, 360]`, N0311 said "round and round" and N0593 reported collisions up to 700°, past the stops. The docs do say that range means `continuous`, but I missed it.
- The mesh check advised `spin -3.2`, W0710 `-3.38`.
- W0582 suggested an "M3 nut" for M4 screws.
- W0753 first said to turn the part or shrink the hole. It only suggested `print: teardrop` on the next build, after I had written my own roof shapes.

**4. What I couldn't do**
- Run the strength check on the toothed wheel. The suggested `ignore:` list didn't get it to run, so I tested a toothless copy.
- Chamfer the cap where the disc meets its ears (E0904).
- I found no check for "the spring presses the wheel onto its stop", nor for click torque at the crank.

**5. Most useful single change**
Add a detent check that reports, at each end of travel, whether the spring touches, which way it pushes, and the torque needed to click out. The click was a main part of this request, and I had to judge it from section pictures.
