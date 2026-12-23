# a14-counter

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what the messages or docs should say**
   - **Stepped motion:** the assembly doc says a ratchet "has no line of its own yet". It suggests `follows` with the average ratio, which turns the tens wheel on every press or, as I drew it, only shows 09 to 10. The build never tests the counting, so I wrote my own 2D simulation. A note should say "stepping not checked".
   - **Click springs:** W0570 called the wheels passing their click springs a collision. The notch is 1.7 mm deep and the doc allows snaps up to 2 mm. For the wheels it gave no reason for "not a snap", and "make room for the motion" was the wrong fix. It should give the depth, the rule that failed, and advice for a part meant to bend.
   - **Lists:** `cols[i][1]` failed with E0304, "only a feature made several times can be indexed… got a list". It should say how to read a value from a list, or that you can't. I wrote the points out by hand.
   - **Thin wall:** W0530 flagged my 0.8 mm pawl as "under 0.8 mm". It should show the unrounded value, or not fire at the limit.

2. **Would a view have shown it?** The section at x=-1, posed at `lever=13.5`, shows the pawl well, but only for the carry press. No view or digest line shows a normal press, where the pawl has to bend. W0520 did clearly catch my own mistake, the lever hub cutting into the roof.

3. **Other confusing points**
   - `render` prints the whole digest again, which buried other output.
   - A spring size that isn't stocked gets "the catalogue has nothing for…" with no nearest sizes. I worked out the spring force by hand and didn't check whether the catalogue gives it.
   - The placement doc doesn't warn that text on the back faces of a turning drum ends up upside down at the front. I worked out the `spin` for that.
   - `safety_factor(body)` was skipped until I added `fine: true`. The message did say so.

4. **What I couldn't do**
   - Declare a ratchet, or a wheel that moves only on every tenth step.
   - Mark an arm as flexible, with a printed shape and a bent shape.
   - Show the return spring compressing with the lever. I listed it only as hardware.
   - Engrave 0–9 with one looped line. I found no way, so I generated 20 lines with a script.

5. **Most useful single change:** a stepped joint, such as `ones ratchet lever steps 10` and `tens carry ones every 10`, with a check that runs a full count and lets named arms bend.
