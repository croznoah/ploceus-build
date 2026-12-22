# u34-cable-chain

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **`h:` on a polygon.** I wrote `polygon(...) h: 5` and got E0106. The quick reference shows `polygon([x, y], …)` with no height. It should show one full line: `add polygon([..], [..], h: 5) at {…} along -y`. The error's fix was good.
- **Pin gap.** I set 0.3 mm, but the check measured 0.281 and W0577 said it fuses. I assumed curve approximation and didn't confirm it. The message should say how round gaps are measured. The docs' "at least 0.3 mm" should say to model about 0.35 for round pins.
- **Nose rubbing mid-bend.** This was my geometry mistake. W0570 gave the angles and location clearly. Its ending, "contact extends past the 15 mm snap window from the modelled pose", was confusing for a plain collision.

**2. What would have shown them**
- The digest did show the gap and the rubbing. My bent render at 35° looked fine because the rub was only between 11° and 34°. A render at the worst angle would have shown it.
- Nothing directly confirmed the stops. "moves freely, hits nothing" doesn't say what happens past the range. I built a scratch copy with a wider range to find them (-2.4° and 35.1°).

**3. Other confusing or missing things**
- One fault repeated over nine joints gave 18 long warnings, and the full digest was 34,268 characters against a budget of 8,000. Identical faults should be grouped.
- The "wheels… To roll" note (N0306) is irrelevant to a chain.
- N0604 says "needs support under 2 faces". I judged those to be 12 mm bridges and told the user no supports, without opening the detail. The note should separate bridges from true overhangs.
- I found no worked example of a stop or a chain in the docs I searched.

**4. What I couldn't do**
- I found no way to repeat parts and joints, so I generated the file with Python. The link count is therefore not a parameter.
- I found no check for stop angles or for pin play. The "roughly 5°" and the 1.5 mm dip at the mount are hand calculations. I also didn't test the parameter ranges.

**5. The one change that would help most**
Add repeated parts with joints, such as `part link[i] repeat n`, with warnings grouped across the copies. Second would be `check stops(joint, at: 35)`, including pin play.
