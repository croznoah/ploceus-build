# j06-hinge-steel

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Strength solve timed out.** Five hinge checks were skipped: "did not finish within its budget (14.0 s, stopped solving for how the parts press on each other)". The advice was `fine: true`, but that failed too: "stopped counting the elements of all the parts: too many". The message should name the parts that cost the most and say how to leave them out. I got answers only by moving the hinge into its own file, without pin, bolts, posts and gate.
   - **Pin hole.** `bar.side(-y)` gave E0514 on a cylinder: "its faces are: side, bottom, top". It should also show how to cross-drill a round bar. I used a free cylinder along +y.
   - **Lip thickness, my mistake and still in the design.** I drew the sloped lip 6 mm wide horizontally, so it is only about 5.2 mm thick, yet I told you it was 6 mm plate. W0769 said "a strip 5.18 mm wide is left … in 90 mm sheet". It took the 90 mm height as the sheet thickness, and its fix was "45 mm or more". I removed `made: cut` instead of heeding the number. It should say: "5.18 mm thick between its slanted faces; is this meant to be 6 mm plate?"
   - **Sprung latch.** W0570 did suggest `soft`, which worked, but a latch bolt that springs back isn't really soft.

2. **Would a view have shown it?** For the lip, yes: the top section at the latch, with a thickness dimension. The digest also had "butt, right through, 5.8 mm thick" and the 5.18 mm figure. The skipped checks were plain in the digest. No render would have shown why they stalled.

3. **Confusing or missing**
   - W0599 called welded lugs "a figure" and asked for `check looks(…)`.
   - Welded joints were reported as "glued … compare with your glue's strength".
   - W0740 said "not checked yet" for `stop`, although its weld check had passed.
   - Countersinks in a `cut` part fail `makeable`, though drilling after cutting is normal. I accepted that warning.
   - The files guide says "Do not lay a design out over files by hand", but a separate strength file was what worked.

4. **What I couldn't do**
   - Choose which parts a strength check includes.
   - Find coach or carriage bolts in the catalogue: my searches for M10 returned nothing.
   - I also didn't find a way to state a sloped plate by its true thickness, or to say "make two of this assembly". I didn't search the docs for either.

5. **Most useful single change:** let a strength check name its parts, such as `check assembly_safety(strap, only: [strap, gate_lug])`, and have the timeout message suggest it.
