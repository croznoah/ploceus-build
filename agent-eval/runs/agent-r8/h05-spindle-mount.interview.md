# h05-spindle-mount

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should have said**
- **Vibration check would not finish.** This cost the most time. The skip said only "did not finish within its budget (20.0 s, stopped after 7 Lanczos steps)". The cause was my 0.8 mm chamfer on the bore and slit edges, which I found by deleting features in scratch copies. It should name the feature that makes the mesh heavy: "`lead` causes most of the small elements; try without it".
- **`ignore:` works on only some checks.** `safety_factor` takes it, but "`natural_frequency` has no `ignore`". The message was clear, but it came only after a build. The params doc describes `ignore:` in general terms, so it should list which checks accept it.
- **Two pieces of advice conflict.** W0755 told me to add a 0.4 mm chamfer, and a chamfer there stopped the vibration solve. I dropped it and accepted the warning. Small first-layer chamfers could be left out of the solve automatically, with a note.
- **Fillet selectors.** I guessed `fillet vertical` and `fillet inside`. Both gave "unknown name … define it first with `param inside = …`", which is misleading. It should say "no such edge selector; use `outside`, `edges(a, b)` or `<face>.edges`".
- **`fillet edges(foot.side(-y), block)`** also rounded edges at the bed, causing a W0751 overhang warning. The quick reference should show how to pick only upright edges.
- **Face names on polygons.** `body.side(-y)` failed on my outline, which has several faces that way. The error said "`body` has no face `side(-y)`", though its suggestion of `side(2)` worked. It should say "several faces point -y: …" and list them with positions.
- **Smaller mistakes of mine:** I guessed `length:` for `std.v_slot` (it is `l:`), and used corner radii that didn't fit. Both errors were clear.

**2. Would a view or digest line have shown it?**
- **Ring bulging past the mounting face:** yes, the top view showed it at once. No warning named it, though the rail had failed to build in that run, so an overlap check had nothing to compare.
- **Bed-edge fillets:** the W0751 line showed them.
- **Slow vibration solve:** nothing showed the cause. A mesh picture, or a line giving element count per feature, would have.

**3. Other confusing or missing things**
- The M5x20 screw was reported "0.4 mm too long" with a washer listed on the same holes. The washer's 1 mm did not seem to be counted, and nothing said so.
- "stopped after 85 s of processor time (12 s on the clock)": the solver's threads use up the CPU limit quickly. The strength and vibration checks together often hit it, even with some strength results cached.
- The catalogue search for "M5 t-nut" gave a DIN 508 nut, and "M5 hammer nut" gave a slot 8 one. I found no M5 nut for 2020 V-slot, so I drew a stand-in with assumed sizes.

**4. What I wanted but could not do**
- Use `ignore:` on vibration checks.
- Include the stiffness of the screws, T-nuts and rail in the vibration result. I saw no documented way, so 324 Hz assumes the screw holes are held rigidly.
- Treat the clamp slit as bolted shut. The model leaves it open, and the slowest mode swings most at the clamp ears.

**5. The one change that would help most**

Make the vibration check finish reliably on ordinary printed parts: skip tiny edge details automatically, accept `ignore:`, and name the slow feature when it fails. It was the check that mattered most for this request, and the hardest to get an answer from.
