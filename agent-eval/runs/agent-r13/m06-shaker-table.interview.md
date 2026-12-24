# m06-shaker-table

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should have said**
- **Floating screws.** `cut hole(...) at {...} along [-s, 0, 0] through` started the holes well outside the part, so the clamp screws hung in the air. The digest gave only a note: "bites into nothing in the design". That should be a warning: "the hole starts N mm outside the part; give a depth or use `on` a face".
- **Leaf spring load.** I expected `load 0.5 mm on` a face to keep the top upright, but it was free to tilt. It gave 32.7 MPa against 52 by hand. The docs should say that a pushed face may turn. I used a 4x larger push to stand in for the clamped, two-way motion.
- **Bending rod.** W0720 and `cycle(shaft)` treated the thin neck as rigid and reported a collision, even with the rod marked `soft`. I dropped `cycle` and accepted W0720. The message should mention flexures.
- **Buckling.** "fine FEA ... gave no result" on the leaf and rod, then the build stopped and skipped the other strength checks. I replaced the buckling checks with hand formulas. One failed solve should skip only its own check.
- **`within y 13..20, y -20..-13`.** E0641 said nothing lies there. It should say: "y is given twice; write two `fixed` lines".
- **Motor screws.** The catalogue says "screw reach 5 mm", but the model's holes are 2 mm deep. So W0581 said too long and W0582 too short, "in plastic", for a metal motor.

**2. What showed them**
- The first four-view render clearly showed the floating screws.
- The leaf's "deflection 0.61 mm" for a 0.5 mm push hinted at the tilt.
- The `rod on table` range, -1.3° to 0°, shows that the neck bends one way only (0 to 1 mm), not evenly about straight. I noted that only in a file comment and should have told the user.

**3. Other confusion**
- "`along` says where its +z goes" is easy to misread for motors, whose shaft points along -z. I placed the motor backwards; W0520 caught it.
- Fatigue counts "from nothing to the full load". I found that only in the results, not in the parts of the docs I read.

**4. What I could not write, or found no way to**
- A clamped end that moves sideways without turning, or a fully reversed load.
- A flexure as a joint.
- The natural frequency of the plate on its four leaves as an assembly. I used a formula with a hand-estimated moving mass of 0.68 kg, which I never checked against the part masses.

**5. The one change**
Support flexures properly: a guided, reversing displacement load, plus a joint that accepts bending. That would have replaced most of my workarounds here.
