# f10-mini-vise

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **`edges(...)` with three features:** I wrote `chamfer edges(frame.side(-y), tunnel_a, tunnel_b)`. The error was "too many values for `edges`", with the fix "`edges` takes along", which I couldn't act on. It should say: "`edges` takes two things; write one line per pair". The quick reference shows only two-item examples and never states the limit.
   - **Face names on `hex`:** I used `main_nut.bottom` because the shapes table lists `top`, `bottom` for `hex`. As a cut it has `floor` and `opening`. The error listed the right names, but the table should say they change for cuts. It also doesn't say which end is `opening` on a cut placed only with `at … along`. I assumed the starting end.
   - **Cascading message:** the bad face name left `table_clamp` with "0 loads", so its check was skipped with "does not both load and hold `body`". It should say "its load line failed, see E0641".
   - **FEA on the body:** it was skipped as too big to mesh. The advice to use `ignore: [screw_bore]` was good, and ignoring the bores and small edge details worked. The three body results therefore leave out the screw holes, which I should have said in my reply.
   - **Tunnel bridging (W0752):** the 15 mm limit was clear, but the suggested fix led to another warning. "Bevel the ceiling corners at 45°" would have been better.

2. **What would have shown them**
   - The digest showed the bridging and knob overhangs clearly, under `problems`.
   - The x=0 section confirmed the nut seats and rod reach.
   - No view I used showed loads and supports. A picture with arrows and held faces would have caught the empty load case and confirmed which nut face was loaded.

3. **Other confusing or missing things**
   - `fixed` lines are global, so the digest lists jaw supports under body cases. That is hard to read.
   - I found no documented way to say "this bar is held by a sliding fit in a tunnel". I used `fixed` on the last 40 mm, which is an approximation.
   - The axis mapping for `polygon … along +x` wasn't in the parts I read. I guessed [y, z] and the render confirmed it.
   - The shell footer kept saying "3 warn (stale: piped build hid summary)" after I piped the output, which was distracting.

4. **What I couldn't do, or didn't find a way to do**
   - Apply one load to the assembled vise and have the forces pass through the rod, nut and bars. I worked them out per part.
   - Put a computed length in a `hardware` line. I didn't try it, so the text still says 140 mm if `opening` changes.
   - I also wrote the rod and nuts as quoted, unplaced hardware instead of trying catalogue entries, so their fit wasn't checked by the hardware rules.

5. **Most useful single change:** assembly-level load cases. Give the clamping force once and let the build carry it through screws, nuts and slides, with a picture of the resulting loads and supports.
