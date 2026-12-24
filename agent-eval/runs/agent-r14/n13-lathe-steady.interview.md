# n13-lathe-steady

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**
- **`rounded_box(x:, y:, z:)`, E0321:** the instructions say "`box(x:, y:, z:)` sets world-axis dimensions on any face", and I assumed `rounded_box` did too. The error was clear, but its fix only repeats `w, d, h`. It should add: "for a rounded opening through a front face, use a polygon with `r:` corners `along -y`". The instructions should say that only `box` takes x/y/z.
- **Set and thumb screws in tapped holes, W0520 and W0570:** `std.set_screw("M12")` overlaps `hole(M12 tap)`, so a correct thread is reported as a collision. The fixes offered (move it, clearance, `soft`) don't fit. It should say "screw in its own tapped hole: thread engagement, X mm" and not warn. I drew the screws at root size instead.
- **`makeable(frame)`:** it said "no straight cutter reaches `thread2.bore`… from any side". It passed in the next build, where I had replaced 0.866 with `cos(30)`, though I also fixed the window then. My guess is that the boss face was a hair off square to the bore. If so, it should say "bore is 0.00x° off the face normal".
- **W0577 on the lower fingers:** it tests only x, y and z, though the finger has a declared slide along its tilted bore. It also talks about print gaps for a machined bronze part. It should try the joint's own axis and drop the printing text.
- **`clamp_bar.stud` on `groove.floor`, E0515:** the message suggested `groove.opening`, "not tried in time". I went back to `bar.top` and drew the bolt myself.

**2. What would have shown them**
- The first section at y=0 showed the bed bolt upside down, and the isometric view showed the hinge pin floating clear of the part. The digest only said the pin was "in a d6 hole right through". It should say "stands N mm out of the hole".
- Nothing visual would have shown the `makeable` or W0577 causes.

**3. Other confusing points**
- W0599 said "the design is a figure (`top.ear`, `top.eye`, `finger1.nose`)". It appears to go by feature names. Those are ordinary machine words, so I renamed them.
- W0577 named only `finger2`. I accepted it for `finger3` as well and got W0591.
- The frame's strength check was skipped twice, first for meshing and then for a busy machine. It passed on a later run, so the result depends on machine load.
- W0521 treated the bed between the foot and the clamp bar as an unsupported gap.

**4. What I could not do**
- Place a set screw at a chosen depth with `hardware`, so it is drawn, checked and listed in one line. I found no way, and listed the screws unplaced. Their fit, and whether those exact lengths are sold, went unchecked.
- I also found no simple way to load a finger at full reach, so that margin is a hand calculation. I only searched the simulation docs and did not read them through, so a way may exist.

**5. Most useful single change**
Let `hardware` take a depth and direction, and treat a screw in its matching tapped hole as thread engagement, including while it moves. That would have removed the most workarounds here.
