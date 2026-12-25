# bb14-coffee-grinder-edits

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the tools said**
   - **Drawer slid open:** the digest said "nothing stops it at 125 mm: it slides on past it". That covers the open end only. It should add "nothing holds `drawer` closed at 0 mm: add a catch". This was mostly my miss: I knew it had no catch and only told the user.
   - **Stand slid on the counter:** nothing I saw mentioned it. I had checked tipping and strength, not grip, and didn't search the docs for friction. A useful line would be "a sideways push of X N slides it".
   - **Joined strength:** `assembly_safety` was skipped: "did not finish within its budget (7.4 s". It suggested `fine: true`, which I didn't try. I checked the parts separately instead.
   - **Sizes inside my own `param` ranges failed:** examples were E0341 and E0520 at a 90 mm ear span. The normal build passed and didn't say the range ends were untested.
   - **`well` not placed (W0513):** the quick reference mentions `at {x:0,y:0,z:0}` for a revolve only "when using `add`". It should say `cut` too.

2. **Would a view have shown them?** No render would have shown either user complaint. The drawer's motion note (N0300) came closest. For the size failures, a build at each range end would have shown them.

3. **Other confusing things**
   - After I added the hook, the digest said it "stands on the table (z -23.8)" on the hook, although I had modelled a `fixed` counter at -2.3. The `tip_angle` note then suggested measuring from the hook, which would be wrong.
   - "fine FEA: the quick one could not answer" appears on passing checks and reads like a fault.
   - The note that `bumper` "falls clear of everything" is noise for stick-on feet.

4. **What I couldn't write**
   - I found no way to describe a "lift, then slide" drawer. I accepted W0570 and tested a raised copy in `scratch/`.
   - I also didn't find a way to build with several parameters overridden at once, so I edited copies with `sed`. I only skimmed the CLI help, so I may have missed one.

5. **Most helpful single change:** add a "use" check to the build. For each sliding part, say what holds it at both ends. For anything standing on a counter and pushed by hand, say what sideways force makes it slide. That would have flagged both complaints before the user did.
