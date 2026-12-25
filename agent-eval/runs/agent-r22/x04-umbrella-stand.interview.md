# x04-umbrella-stand

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages said**
- **Rails stuck out past the rounded corners.** Nothing reported it: the build that contained it gave 0 warnings. A useful line would be "`lower.rail_r` sticks out past `shell` at the corners".
- **`assembly_safety` never finished.** The first message said to "run the same build again first", and that finished simulations are kept. I changed the design in between, but a later identical rerun gave the same "did not finish within its budget (14.0 s…)". It should say when a rerun cannot help and suggest `safety_factor` per part. I cut long lines in my output, so it may have said more than I saw. The joint was never checked.
- **`height (h_up) mm` failed** with "`mm` does not go in a load line". That misleads, because `height 200 mm` works. It should say "`height` takes a plain number here, not an expression", if that is the rule.
- **`fixed grate.plate.side` failed on a loft.** This was my guess, and E0641 listed the right faces. But the build still spent time on FEA it could not use.
- **Overhang at the funnel corners (W0751).** The location was good. The fix did not give the cause: 45° sides with a mismatched corner radius make the corners shallower than 45°.
- **Screw bite (W0582).** Clear, but the "twice its diameter" rule is not in the quick reference.

**2. What would have shown them**
- The studio iso render showed the rails. The bounding box could not, as it stayed 212 × 130.
- The digest showed the others.

**3. Other confusing things**
- `--look` left no image when the build hit the CPU limit, and I saw no line saying so.
- `upper` without its chamfers did not finish the 60 N case in a scratch file, yet the full part did in the main build. Whether a check gets an answer seems hard to predict.

**4. What I could not do, or did not find**
- Check that drips from the ledge land in the tray. I compared the edges by hand.
- Get the push force that tips the stand. I worked out the 5–6 N by hand. The docs mention `tip_angle(…, case:)`, which I did not try.
- Simulate the screwed joint within the limit.

**5. The one change**
Make `assembly_safety` give an answer within the limit, for example with a coarse, clearly labelled estimate. A close second is a warning when an added feature pokes slightly past the body's outer outline.
