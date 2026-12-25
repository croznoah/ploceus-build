# bb05-trailer-pipe-clamp

## Problems

A reviewer passed the design.

## Answer

1. **Problems and their messages**
   - **Upside-down M6 screws.** I put them at `cap.clamp_bolts`, a plain cylinder cut through the cap, and they went in from the wrong end. W0685 said they "have no nut trap on their axis in `saddle.nuts`", but the traps were on the axis. It should say: "the screws enter from the top of the cap and point away from the nuts; cut the hole from the head's side".
   - **Face names on a free cut.** With a hex cut `along -z` starting inside the cap, the closed end is called `opening` and the open end `floor`. E0515 suggested the right name, but the naming is backwards from how I read it.
   - **Load units.** With `carried = 15 kg`, `load (carried * 9.81) N` failed with E0301. The instructions show `load (mass * 9.81) N` without saying `mass` must be a plain number. The message could offer the working line.
   - **Corner fillet.** E0904 said a round's edge "stops short" and gave a position. It didn't name the cause, which seems to have been the outline's `r: 30` bend at the same height. Moving that bend 8 mm down fixed it.

2. **Would a view have shown it?** For the screws, yes: the front view and the `--section x=60` render both did. N0201 also hinted at it with "its tip 18.4 mm out past the far…", but the line was cut off. For the fillet, only the coordinates in the error helped.

3. **Other confusing things**
   - Strength checks were skipped with "build again and it goes on with this one", so I built three times in a row.
   - When the safety factor failed, the advice was to make the part deeper. I widened the bolt spacing and thickened the crown and cheek together, so I can't say which helped most.
   - "Assumes solid" is easy to pass over. I never wrote a `printer` line, so my 6 walls and 50% infill were judgement, not a calculated result. So was the 1 m clamp spacing. I also didn't run `assembly_safety`, so the bolted joint wasn't solved as an assembly.

4. **What I couldn't do**
   - I found no way to say which end a screw enters. There may be one that I missed.
   - I couldn't round the lower ears with fillets (E0520, E0904), so I redrew them as an outline with rounded corners.

5. **Most useful single change:** let the hardware line state the head side, for example `head: -z`, and have the digest always print which way each screw points.
