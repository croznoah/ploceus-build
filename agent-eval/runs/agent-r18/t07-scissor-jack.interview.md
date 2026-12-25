# t07-scissor-jack

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**

- **Gear between arms on different carriers.** `up[2] … on nut_bar gear up[1]` gave E0713, "they ride on parts that turn about different centres", and W0710, "axes are 144.31 mm apart". The first build only said the loop leaves "1 motion(s) … free: something in it flops". The 144 mm looks like the distance between the arms' own hinges, not between the gears. The fix suggested "`follows <carrier> ratio 2.5`"; what worked was `follows up[1] ratio 1`. W0722 should name the free part (I took it to be the saddle), and the gear docs should cover gears meshing at a linkage's far joint.
- **`round()` does not exist.** The error offered "did you mean `around`". It should say `floor(x + 0.5)`. First, inside text, it blamed `knob_f` as an "unknown shape or function", although that was my own `let`. "Braces hold a param, a `let` or a sum of them" should add "not a function call".
- **Lock nuts on bolts through several parts.** `nut: lock` put the nut "against `low1`, 12.3 mm from the face it goes in at", inside the jack. The docs say it finds the far side of everything the bolt passes. I didn't isolate the cause. I modelled the bolts and nuts as reference parts instead.
- **Strength checks came and went.** The same check passed in one build and was skipped in the next. "Build again and it goes on" helped for some, but the arms only settled after I ignored the gears.
- **Loop part names.** `low[1]` works in joints and checks, but not in `pose: "low[1]=max"`, which needs `low1`. The error did list the right names.

**2. Would a view have shown it?**

- The nut: yes. The N0201 line gave it away, and a y–z section through a bolt would show it.
- The arms' print face: the N0604 line "0 mm² on the bed" showed it clearly. That deserves a warning of its own.
- The loose motion: a picture of the free part moved a little would have shown it. The normal posed render looked fine.

**3. Other confusing or missing things**

- "along the face: it drags on it and does not push into it" appeared for a sideways load on a round bar, which does push into it. I left those loads as they were, so I can't say how the solver applied them.
- Checks on a `let` function print the whole expanded formula, and the value gets cut off. I worked out the force table in Python instead.
- The digest repeats eight near-identical gear notes, which pushed useful lines out of view.
- A standard retaining ring in its own standard groove is reported as an overlap. I marked it `soft` to quiet that.

**4. What I wanted but could not write**

- One part used twice, turned half round. I wrote each arm pair in a loop with mirrored maths.
- A tapered outline round two circles. I worked out the tangent points by hand.
- The knob's turns driving the linkage. I didn't try it: I drove it from an arm, so the knob doesn't spin in the motion view, and the knob force is my formula, not a simulation. Only the torque at the arm was cross-checked.
- A bolt and its nut in one reference part (E0581).

**5. The one change**

Add a screw-driven linkage: a rod turning in a nut on a moving pivot, with thread friction, so `drive_torque(knob)` answers directly. A worked jack or clamp example in the assembly docs should go with it. This request was mainly about that number.
