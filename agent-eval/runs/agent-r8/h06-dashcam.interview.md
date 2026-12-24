# h06-dashcam

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
- **Hole through two plates:** `cut hole(...) at {…} through` drilled the shelf and also the tape plate above it. The only sign was inside a feature line: "cuts 2 separate pieces of material". That should be a warning: "also pierces the plate at z 60–69; use `depth:` or `on` a face".
- **Load and support on the same face:** I wrote `side(+z)` for both, and both resolved to the shelf top, not the tilted tape face. There was no warning, only an indirect note ("held part way along, not at an end"). It should say: "`fixed` and `load` are on the same face; `side(+z)` left out tilted `side(7)`".
- **Checks that change between identical builds:** `safety_factor` was skipped with "meshing failed: ran out of time", then passed when I ran the same file again. It should say "run again, partial work is cached", or just finish.
- **Creep:** "Ploceus has no creep data for Polycarbonate", yet this is an obvious material for a hot car. The message should suggest a substitute check, such as a limit on constant stress.

2. **What showed them**
- The first four-view render showed the hole in the tape plate and the screw hanging below the shelf.
- The `loads` block showed the same face and area (1,174.1 mm²) for both the load and the support.

3. **Confusing or missing**
- The sims doc lists `car_dashboard` without its temperature. I only learned it was 90 °C from a check result.
- `heat_safety` gave the same 4.24 for "braking" and "hand". I suspect heat expansion against the fixed face dominates, but the message doesn't separate that from the load.
- I worked out the `side(7)` numbering from the hole's digest line. I hadn't read the whole outlines doc, so it may be explained there.
- N0303 said the windscreen "does not stay". That is noise for a reference part standing in for the car.

4. **What I couldn't do**
- I found no way to describe a tape pad with an area, grade and temperature and check its peel and long-term load, so I did that by hand. I didn't try `glued: true`, which reports how hard the glue is pulled.
- `mounted on` had no windscreen option that I saw, so I used `ceiling`.

5. **Most useful single change**
- Add an adhesive joint, such as `taped holder.frame.side(7) to windscreen with VHB 40x40`. It would act as the support and check the bond when hot. The bond is this design's main untested risk.

**A gap of mine:** I told the user they could set `glass_angle` anywhere from 24 to 36°, but I only built it at 30°. I should have run `ploceus sweep` first or said it was untested.
