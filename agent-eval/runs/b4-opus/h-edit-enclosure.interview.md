# h-edit-enclosure

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what I assumed**

- **Not modelling the board.** The workflow says to add the board as a `reference` part and to write a requirements list at the top of `design.weave`. I did neither. I checked by hand that the bosses clear the board, that the vents don't hit it, and that the post spacing (3 mm inset) was right, and I assumed the old post spacing still applied. I knew about reference parts and skipped them because the change felt small. That was the wrong call.
- **`slot(vent_w, vent_l)`.** I assumed the first argument was the size across the face. It's the length. The error gave the right fix straight away.
- **Wall-screw points on `ears.side(+z)`.** I assumed each point would go only to the face it lies on. In fact every point goes on every face, which made four holes, two of them duplicates. Warning W0515 explained it clearly.
- **Fillet inside the floor.** I assumed rounding the floor-to-wall edge would simply blend around the corner bosses. I didn't think about the bosses already sitting in that corner. It failed whether I put it after the bosses or before them, so I dropped it.
- **Lid edge fillet and screw-hole chamfer.** I picked the sizes without checking how close the screw holes are to the edge. The errors gave the exact size that would fit.

**2. Did I see them?**

- Every problem except the first showed up in the build output, not in a render.
- The missing board never shows up, because nothing checks against something I didn't model. If the build output pointed out that the design holds a board but has no reference part, I would have caught it.
- Where the ears join the rounded base, I couldn't tell from the digest or the render whether the bottom fillet ran under the ears and left them weakly attached. I had to probe points to find out.

**3. What was confusing or missing**

- `could not rebuild face bosses.side[2]: edges cross without a shared vertex near (…)` with the fix `a fillet of 1.5 mm may be too big for these edges; try a smaller size`. The cause was the bosses sitting in the corner, not the size, so the fix pointed the wrong way.
- `ear_r fillet 4 on 8 edges … ±0 mm³`: this looked like nothing happened. Really, the material added at the inside corners cancelled what was removed at the tips.
- `foot fillet 2.5 on 10 edges`: it doesn't say which edges were left out (the ones under the ears).
- The placement skill does say that points are used on every face, but only as the fix text for W0515. It's missing from the "Several copies" section, where I would have read it before writing the line.
- How the round ends of `slot(l, w)` relate to its length was clear in the shapes table. I simply hadn't read it yet.

**4. The single change that would help most**

Fillet failures should name the feature that blocks them ("the bosses at the cavity corners interrupt this edge") instead of suggesting a smaller size. Close second: the digest should give fillet volume added and removed separately, and list edges it skipped.
