# bb04-spice-drawer-insert

## Problems

A reviewer passed the design.

## Answer

1. **Problems.** All three came from rounding the ramp edges; the rest built first time.
   - **`fillet edges(slope, troughs) 1.5` gave E0904**, "would leave a step where a round's edge stops short". The fix suggested `fillet outside 1.5`. I used 1.2, and it left 13 edges sharp, including the ridge edges I wanted rounded (W0524). The message should say that this fallback will probably skip the same edges.
   - **`fillet slope.edges 1.5` gave E0520**: "`slope` and `plate` are less than 3 mm apart... use a fillet under half that gap". The same line then says 1.15, 0.75 and 0.45 "do not build either", which contradicts that advice. The reported point was at the top rear corner, z 30, far above the 2.4 mm plate top. My guess is that the real cause was the sloped cut meeting the ramp's back and side faces there. A better fix line would be: "draw the side outline as a polygon with `r:` corners and extrude it". That is what worked.
   - **W0598 reported a 9.9e-5 mm sliver on `tile8` only**, though all nine tiles have the same shape. It looks like rounding error that depends on position. It should say so, or copies should be built once and moved.

2. **Would a view have shown it?** The `tile[1]` iso render showed the edges still sharp, and W0524 listed them. For E0520, an automatic zoomed picture of the failing point would have helped most.

3. **Confusing or noisy**
   - The digest was long: 27 jar entries, and the same water note for each of the nine tiles. While the fillet was failing, identical tiles were also listed in full instead of as "the same as `tile1`".
   - Render titles list every part name and take up much of the picture.
   - The jars are such faint ghosts that the fit is hard to see in the iso view.
   - "stays on `jar2`, `jar1`, `jar3`" reads oddly for a tile that carries those jars.

   I read only the first lines of the checks summary, not the `edges` topic, so I can't say whether it covers the fillet trouble.

4. **What I couldn't do**
   - Round the long ridge edges beside the troughs. They are still sharp-cornered, at a blunt angle, and I should have told you that in my first reply.
   - I also wanted to declare one tile as "print 9 of these". I used a loop and didn't look for another way.

5. **Best single change:** make fillets on the rim of a cut work where the rim meets another edge. Failing that, have the error name the edges that can be rounded and give a tested replacement line.
