# g03-cookie-cutter

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

- **Mirrored bevel.** I added the cactus outline on `blade.bottom`, and it came out with y flipped, so the taper didn't line up with the blade. The outlines doc says "Points are in the placement face's own x and y", but not which way those run on a downward face. My instructions say "`{x:, y:}` points are world coordinates", which is true of `at` points but not of outline points. I suspected a flip and didn't check first. The doc should say: "On a bottom face an outline's y runs toward world -y; negate y to match a shape drawn from above."
- **Warnings named symptoms.** W0530 said "a wall 0.01 mm thick" with the fix "make it 1.2 mm or more". W0751 said "a flat underside sticking out 16.2 mm over nothing" with the fix to chamfer. Neither fix would have helped. A better message: "`bevel` covers only part of `blade.bottom`; its outline is mirrored there."
- **Strength check didn't run at first.** The message was long, but its fix, `ignore: [soft, under]`, was exact and worked. The mirrored bevel was still in that build, so I can't say how much it contributed.

**2. Would a view or digest line have shown it?**

Yes. The bottom view and the y=20 section both showed the mirrored bevel at once. The digest's box for `bevel` didn't: its x and y ranges matched `blade` exactly, because the outline's overall box is symmetric. A line giving how much of the face the new feature covers would have shown it.

**3. Other confusing or missing things**

- The final W0604 print note suggests "lying on its +y side (`print: +y`)" for strength. That is poor advice for a cutter, which would then need supports, and the safety factor was already 9.3.
- "stands on the table (z 0) on: … `cutter.opening`" names a cut as something that stands on the table.
- The motion note says "nothing stops it at 40 mm", which is just what a lift-out part should do.
- The 0.4 mm edge drew no thin-wall warning in the final build. I don't know if that was deliberate, and the digest doesn't say.

**4. What I couldn't write directly**

- I found no direct way to taper a wall down to a sharp edge on one side. I used a second outline with `draft`, plus a hand-mirrored copy of the points.
- I didn't find a way to place an outline on a bottom face in world x and y. For the spines I avoided the face and built upward from below.
- I would have liked spines that narrow toward the tip. `draft` narrows away from the starting face, so building upward gave the wrong direction, and I left them straight.

**5. Most helpful single change**

Let outlines on a face use world x and y, for example `on blade.bottom world`, and warn when an added outline would match the face only if mirrored. If that's too much, put the one-sentence rule from point 1 in the outlines doc and the quick reference.
