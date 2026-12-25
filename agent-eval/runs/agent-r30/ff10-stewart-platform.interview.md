# ff10-stewart-platform

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what should have been said**

- **Rods came off in posed views (the worst one).** I wrote `rod ball … on arm` plus a closing `rod ball … on spider`.
  - The N0311 note said "no parts run into each other over the cycle", with 0 errors and 0 warnings. But `--pose` and `gap(…, pose:)` left the rods 8 to 10 mm away from the platform.
  - The only hint was `rod5=0` in "moved with it:", while the check line claimed "closed loops solved".
  - It should either pose ball joints properly or warn: "`rod5` is on a ball joint; its turn is not posed, so pictures and pose checks are wrong by 8 mm".
  - I worked around it by splitting each lower ball into its own part with two hinges. I don't know whether the cycle check itself had the right rod angles.
- **Closest approach and pose gap disagreed.** After that fix, N0311 gave 0.21 mm as the closest approach at the end of the tilt, where my pose `gap` checks gave 0 to 0.01 mm for the same rods. After the last fix it was 1.16 mm against 0.22 mm. The note may leave out pairs that are joined or sampled differently, but it doesn't say. It should say what it excludes.
- **Six inputs.** With six servo arms as inputs, only `arm1` drove, and W0722 said "leaves 5 motion(s) … free: something in it flops". Nothing flops; it's a six-input mechanism. It should say "one driver per loop is supported; drive the platform instead". I found that by trying it.
- **`let` inside `assembly`.** The error was "`k` is not a clause". It should say "`let` is not allowed in `assembly`; use a top-level function".
- **Fixes that don't build.** W0751, W0754 and W0545 offered fixes marked "tried: as written it does not build here, so adapt it", without saying why they failed.

**2. What would have shown it**

- A posed render did show the loose rods, but only at full size and from the front or back. In my first small posed picture they looked attached, and I missed it.
- A digest line giving the distance between each joint's two halves at both ends of travel would have caught it at once.
- Bolts are drawn with the head on the printed boss, not outside the bought ball. The picture shows about 6 mm too much thread sticking out, and I had to check bolt lengths by hand.

**3. Other confusing or missing things**

- The assembly docs explain closed loops with planar examples only. They don't say that 3D loops with ball joints work, or what their limits are.
- `ploceus hardware` has no rod ends or ball joints. For "rod end" it suggested "Threaded rod; Shaft support, SK; Disc magnet".
- The SG90 model is an outline: "Ear holes and the shaft position are not published". Those are the sizes a servo mount needs, so I used typical values from memory.
- Notes that repeat for each copy (N0200, N0201, N0604) crowded out the useful ones, and N0311 was cut short. `--detail N0311` then repeated the "can spin" sentence six times.
- The FEA on one small arm was skipped as needing "about 122,304 tetrahedra". It took `fine: true` and an `ignore:` list to get an answer.

**4. What I couldn't write or do**

- Drive one platform with several inputs, or give one part lift and tilt together without dummy parts. I used a `lift` param with my own inverse kinematics.
- Sweep params and poses together from what I'd read. I scripted 18 builds in Python, and didn't look closely at `ploceus sweep`, which may do part of this.
- Check how far a ball joint leans, or the servo torque over the whole range of poses. I worked both out in Python, so no `check` line in the file covers them.

**5. The one change that would help most**

Make closed loops with ball joints pose correctly everywhere (render, `gap`, Motion tab), and have every build report an error when a joint's two halves separate at any pose. A clean build should not be possible with the rods hanging loose.
