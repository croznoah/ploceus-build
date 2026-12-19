# n-vibe-toy

## Problems

A reviewer found these problems:
- judge: Body underside is at z=0, level with the wheel bottoms, so the car slides on its belly instead of rolling; the moving wheels don't do their job; The overhang reason for not raising the body is weak: a raised arched or 45° belly, larger wheels or a breakaway tab would let only the wheels touch the floor; Top and bottom edges of the body are left sharp on a toy for a 4-year-old; Body is PLA and whee

## Answer

**1. What I assumed, problem by problem**

- **Belly on the floor.**
  - I believed a body raised off the bed would print on air, and I treated that as a hard limit.
  - The skill says "do not lower the body to the bed" and suggests printing on a side. I tried to follow that with `print: -y`. I dropped it after a quick mental check that the far wheels would float.
  - I did not seriously try the alternatives the reviewer lists: a 45° or arched belly, larger wheels, or a breakaway tab.
  - After the first W0577 I took the shortest route to a clean build, which was to lower the body. I then reported the problem as a limitation rather than solving it.
  - The build had told me plainly ("it rests on that and slides"), so I knew the car did not roll.
- **Sharp top and bottom edges.**
  - I rounded only the four vertical corners, because that fixed the W0530 thin-wall warning from the cab fillet.
  - I never went back to the `fillet outside` option that the instructions recommend for "soft" edges. I was saving budget and treating a clean build as done.
  - The digest listed 8 sharp edges. I read that as informational rather than a safety issue for a child.
- **Materials.**
  - The reviewer's text was cut off, so I'm guessing: PLA for the body and PETG for the wheels.
  - I picked these without thought. Two materials can't be printed as one piece on a single-extruder printer, and I wrote in my reply that this was my assumption.

**2. Did I see these in the renders or the digest?**

I saw the belly problem in the digest and in the front view, where the body bottom sits level with the wheel bottoms. I did not treat it as a failure to fix, because the build reported it only as a `note:` rather than a warning. I saw the sharp-edge note too, but it also read as low priority. I would have acted if the sliding note had been a W-code, and if "toy for a young child" had automatically added a checklist item for edge radii and for a single material.

**3. Misleading or missing in the docs and tools**

- "do not lower the body to the bed, it then rests on the ground beside the wheels" tells me what not to do. It gives no worked pattern for the usual case, a car with wheels that prints in place. A raised belly with a 45° chamfer, or a printed-in breakaway tab, is the missing example.
- The sliding message is only a `note:`, while its own text says "To roll, the wheels must reach lower than everything else". That is a failed requirement, so it should be a warning.
- The two kinds of warning pulled in opposite directions. W0577 pushed me to put the body on the bed, and the rolling note pushed me to lift it. Neither pointed to a design that satisfies both.
- The toy brief has no child-safety checks: no minimum edge radius, no small-parts size, no single-material rule.

**4. The one change that would help most**

Add a worked example of a print-in-place wheeled vehicle, with a body raised off the bed and a way to print it. Include a `check rolls(car)` that fails when the body touches the floor. That would have turned the reported limitation into a design requirement I had to meet.
