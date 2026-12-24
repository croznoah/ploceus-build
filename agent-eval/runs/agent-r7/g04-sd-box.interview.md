# g04-sd-box

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should say**
   - **E0306, three times in the first build:** inside `part base` I wrote `body.bottom` as `base.body.bottom`. This was my slip, but the quick reference invites it: in its example `base` is a feature, and across parts you do write `box.body.top`. The fix said "e.g. `body.top`"; it should give the exact replacement, `body.bottom`.
   - **W0586, latch would crack:** a good catch. Its fixes were a longer arm, a thinner arm or a shallower catch. None mentioned what worked: slitting the lid wall so the arm starts higher up.
   - **`latched` failed, hook 0.06 mm inside the ledge:** I had miscalculated the sloped face. The suggested cut (`y: 21.6`, centred at `y: -5.8`) would have run through the card slots. It should fit the hook only.
   - **W0570:** "not a snap: they are in contact from the start" was probably just a result of that same overlap. It should say to fix W0520 first.
   - **W0526 on both knuckles:** a false alarm, since the webs joined them. It went away when I put the webs before the knuckles. The message should suggest that, or judge the finished part.

2. **What would have shown them**
   - The `x=0` section, seen from the right, showed the hook and ledge, but 0.06 mm is hard to see. The `latched` line was clearer.
   - Only the `snap hooks` note and W0586 showed the strain; no render would.

3. **Confusing or missing**
   - For the same 75° hook, `latched` said "lets it pull off", while the snap note said "does not pull off".
   - `snap_strain <= 0.0075` was printed as `<= 0.007`.
   - The docs cover `release: 45` to `60` and 90, but not where between them a hook locks.
   - The water note listed 12 card slots as basins, which is noise here.

4. **What I could not do**
   - The catalogue has no SD or microSD card, so I used sizes from memory.
   - I saw no check for fingernail room at a latch, or for whether a filament pin stays in. Neither is verified in this design, though I didn't search all the docs for one.

5. **Most useful single change:** a complete, tested example of a hinged box with a fingernail latch, its arm slit into the lid wall and its matching ledge worked out from the hook. It would have avoided most of the second build's warnings.
