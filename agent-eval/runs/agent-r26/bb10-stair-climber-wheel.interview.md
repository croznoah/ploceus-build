# bb10-stair-climber-wheel

## Problems

A reviewer passed the design.

## Answer

The first build had 6 errors and 8 warnings, and the second cleared them down to 4 errors. The third was clean.

**1. Problems, and what the messages should say**
- **Bearing seat on `hub.top` (E0515).** The hub's end was level with the plate's face. Moving the cut to `plate.top` fixed it. I cut the output short and never read the full E0515 text, so I can't fault its wording. The quick reference should say: "a face level with an earlier one belongs to the earlier feature; cut on that one".
- **`on plate[if i <= 3 then 1 else 3]` (E0575).** The message was "`on` names the parent joint part, like `on yoke`". I had named one, through an `if` in the index. Two plain loops worked. It should say whether an `if` is allowed there, and suggest splitting the loop.
- **`band.side` on a tube (E0514).** The quick reference gives "a cylinder's `.side`" but not a tube's `.outside`. The error itself was good: it listed the faces.
- **Skipped strength checks.** "load case `climb` does not both load and hold `plate1`" was a knock-on of the failed seat. It should say "because `plate1.seat` failed".
- **Bearing ledge (W0751).** The suggested 45° chamfer would eat into the shoulder the bearing sits on. A narrower ledge cleared it, but the part of the message I read gave no allowed width.

**2. Would a view have shown it?**
- The digest's FAILED lines showed the seat and chamfer errors.
- No standard view shows the stair fit. I needed a scratch file with stairs and a posed render, and I read the arm clearance from my own sums, not a measurement. The limit of about 10 mm of tread overhang is also only a sum.

**3. Confusing or noisy**
- With `--pose`, the render was posed but the warnings described the unposed design: "`core3` runs into `stairs` all the way round". Another said a bolt was "439.5 mm too short for the lock nut behind `stairs`", because it counted the reference stairs as clamped material. The picture also had a stray ring in the stairs, probably that nut.
- "stopped refining at 34536 tets (… would pass the run's allowance of 16000 tets …)" reads as a contradiction.
- The tipping notes treat each plate as standing alone, though an axle joins them.
- W0570 assumes fixed ground, so a tumbling wheel always needs an `accept`.

**4. What I could not do, or found no way to do**
- Check a gap in a chosen pose, such as arm to step edge at 56.2°. I saw no way in the docs I read, but I did not search for one thoroughly.
- Simulate the climb: rolling, tipping over the riser, and the pull needed. I did not look in the `sims` topic, so it may cover some of this.

**5. The one change that would help most**

Let checks and collision warnings run in a named pose, for example `check gap(plate[1], stairs, pose: plate[1]=56.2) >= 5`, and make `--pose` warnings use that pose. That would have turned the main function of this design from a picture and hand sums into a check.
