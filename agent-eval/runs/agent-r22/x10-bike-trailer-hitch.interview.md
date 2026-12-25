# x10-bike-trailer-hitch

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Reserved and clashing names:** I got E0202 for `param tube`, and E0205 for features `ball`, `neck` and `bolts` that matched a param or let. The messages were clear. My quick reference doesn't mention either rule. It should say: "a feature can't share a name with a param, let or built-in shape."
- **Load height:** the instructions say "`height 35 mm` after it", so I wrote `height (-ledge_z) mm`. That gave "E0110 `mm` does not go in a load line", which is misleading because `mm` is allowed after a plain number. It should say: "after an expression, leave out the unit: `height (-ledge_z)`."
- **`assembly_safety`:**
  - The first run failed at 1.79 and also said "`arm` comes loose". It listed "pressed with 980847 N" between socket and arm, which is not believable under about 316 N of load. That should be flagged as an unreliable solve. I had not modelled working clamping there, so part of this was my setup.
  - After I changed the model and loads, it ran out of its 14 s budget. I didn't try the suggested `fine: true`. I switched to per-part checks, so the joined parts were never solved together.
- **Hardware `nut:`:** `washer: both` needs `nut:`, and `nut:` needs a nut trap. I found no way to write an ordinary through-bolt with a loose nut, and the messages didn't offer one. I didn't search the docs further.
- **Fillet E0520:** "plate.bottom is only 0 mm wide there" was correct, but didn't say that two faces were nearly level. E0904 was better, because in the scratch builds it gave a size that worked (1.5).

2. **Would a view have shown it?** Mostly no, as these were writing errors. The first four-view image did show the bracket plate missing. The `assembly_safety` line itself showed the odd contact force. The zoomed section at x=-34 was the best view for confirming how the pin holds the ball.

3. **Other confusing things**
- `ball … range [0, 35]` also swings the part all the way round. That reported collisions with the arm pointing forwards, which I hadn't intended. The short docs only say "tilts every way".
- The W0570 warnings were very long and repeated the same fix text. The first cause was simply a missing `coil with socket`.
- A section render of a design with errors only said "nothing to render" in the last line I kept. I had cut the output with `tail`, so the reason may have been above it.

4. **What I couldn't write**
- I found no ball joint with separate limits for turn, lean and pitch. I used a turning hinge in the design and two scratch files for lean and pitch, so combined angles were never tested.
- I didn't find a way to model external threads such as M14x1, so they are plain cylinders with a comment. I only did a quick search for this.
- I found no direct check for "held with the pin in, free with it out". I built two scratch files for that.

5. **Most helpful single change:** a ball joint with separate ranges, for example `ball … turn [-90, 75] lean [-32, 32] pitch [-24, 24]`, with the combined corners checked. That is the main movement in this design, and it is the part I could only check one axis at a time.
