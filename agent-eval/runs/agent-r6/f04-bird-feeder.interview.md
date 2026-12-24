# f04-bird-feeder

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **Strength check (the biggest):** `safety_factor(body)` never ran. The skip message told me to `ignore` some features. I followed it, and the mesh estimate went from about 177,000 to 175,000, then to 207,000 tetrahedra. It should only suggest changes it has tried, give the resulting count, or say "test this region alone". I tested a simplified ear in a scratch file and replaced the check with a comment, so the full body's strength is still unproven.
   - **W0577 on the cups:** "locked together: neither comes off the other in a straight line" is literally true, but a keyhole needs two moves. The fix should mention `check assembles` and `soft`. I marked the cups `soft` and the warning went away, but I changed other things in that build and never proved the two-move path. "Moved up it stops after 5.23 mm" also looked wrong, as the slot leaves about 0.3 mm above the neck.
   - **E0108:** I guessed `roof.slab.side(+z)` for a sloped face. The error should list the part's flat faces. The W0751 fix did give the right name, `slab.side(3)`.
   - **E0107:** I left out `x1` for a single screw. The message was clear, but one could be the default.

2. **Would a view or line have shown it?**
   - Strength: the `skip` line and "1 check NOT RUN" did show it.
   - Keyhole: the zoomed front view showed the shape, but nothing showed the cup going in.
   - Roof face: a render labelling face names would have helped.

3. **Confusing or missing**
   - The W0752 fix says "tried: it builds but does not clear this", then ends "built and checked: the shorter bridges hold". Those seem to contradict each other.
   - N0303 describes a `fixed` window pane being "let go" and falling 206 mm, which is just noise.
   - The hardware catalogue has nothing for `suction`, so I assumed the button, neck length and cup depth.

4. **What I couldn't do**
   - Check rain at a given angle. My search of the sims doc for "rain" found nothing, so the 30° figure is only geometry.
   - Check suction cup holding force, or wind lifting the roof. I didn't search for either.
   - Run strength on one region of a part, with the cut edge held.

5. **Most helpful single change:** let `safety_factor` run on a chosen region of a part, such as one ear, with loads carried over from the whole. It would have kept a real check in the design file.
