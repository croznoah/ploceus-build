# x-split-edit

## Problems

A reviewer found these problems:
- judge: The 12 mm cable hole, centred at z=6.8, reaches down to z=0.8, overlapping the -x mounting tab (z 0-4) and the floor (below z 2). The clear opening through the wall is only about 8.8 mm high, so a 12 mm cable or plug won't pass.; Under the cable hole the base fillet leaves only about 0.3-0.8 mm of material, below the 1.6 mm wall minimum.; The old 10x5 cable slot is kept and overlaps the new round 

## Answer

1. **What I assumed**
   - **Hole position and size:** I took "centred on the board's height" literally, so z = 6.8 for a 12 mm hole. That put it at z 0.8 to 12.8. Before building I noticed this would hit the floor and the tab (I wrote "messy"), but I went with the literal reading. I never considered a higher centre or a smaller hole. I also never asked what the hole is for, so I never checked that a 12 mm cable could pass. Outside the wall the tab blocks everything below z = 4, and inside the floor fills everything below z = 2. That leaves roughly 8.8 mm of clear opening.
   - **Thin base under the hole:** I only looked at the 0.8 mm sliver the warning named. I didn't think about the base fillet beneath the hole.
   - **Old slot:** I read "add" as "keep everything else". I didn't consider replacing the slot or merging it into the hole.

2. **Did I see it?** The signs were all in front of me: the extent `z 0.8..12.8`, the section view, warning W0530, and the digest line "also opens through … cavity.floor". I read them as a thin-wall issue, not as a hole that doesn't work. I also never modelled a cable or plug as a `reference` part, which my own workflow says to do. A clear-opening number or an overlap warning with that part would have made it obvious.

3. **What was confusing or missing**
   - **`through wall` on a round hole:** my first attempt with `hole(d:…) … through wall` cut through both walls, extent x -37.5 to 37.5. The docs say it cuts "only the wall under the face". I had to switch to `depth: wall`.
   - **Digest and checks:** the digest says "walls at least 0.8 mm thick" while the guidance says 1.6 mm. The original `require wall >= 1.6` only tests the parameter, not the real geometry, so it gives false comfort.
   - **E0904 fix text:** it suggests giving outline corners a radius, which doesn't apply when the corner comes from a hole meeting a slot. I just deleted the chamfer.
   - **Tab and floor overlap:** nothing warns that a through-wall cut runs into the floor or a tab.

4. **Single change:** when a cut through a wall is blocked by other geometry (floor, tab, fillet), the digest should say so and give the usable opening height and width. For example: "cable_round: 12 mm hole, clear opening 8.8 mm high; blocked by floor below z 2, tab below z 4." That would have turned my judgement call into a visible failure.
