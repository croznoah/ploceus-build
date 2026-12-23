# re06-bike-hook

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Named outline points.** I wrote `tray: [-wall, 0, 3]`, then `side(tray)`. The outlines doc says this works, "and a rounded corner there `round(toe)`". I got E0641: "has no face `side(tray)` left in the finished part (a later feature removed it)". The cause looked wrong, because `side(4)` in the same list worked. I didn't isolate it; names plus radii, or the later cuts, may be involved. It should say "the name `tray` was lost; that face is now `side(4)`", or keep the name.
- **`rests` made the stress solve slow or impossible.** The skipped check did suggest `fine: true`, which helped. But the sideways case then hit 30 s with no result and no reason. It should say something like "contact did not settle; nothing resists this sideways load except the screws", if that is the cause, and suggest a fix.
- **Skipped checks.** "worked out once the loads are read" didn't tell me which case had failed. It should name it.
- **A failed `rests` line still gave numbers.** The digest reported safety factor 0.408 and "make `hook` about 2.72× deeper", with the wall support missing. It should say "not valid until E0641 is fixed".
- **Load direction.** `load 130 N on` a sloped face pushes square to the face, while a weight in kg goes down. I misread this at first. The short reference should state it.

**2. What would have shown them**
- The `loads` block did show the direction: "toward -z tilted 20° toward +y". That exposed my mistake, including my wrong idea that the horns would carry almost nothing.
- The section view at x=0 and the `min_wall` failure (0.006 mm) covered the sliver my corner radius left at the slot.
- No view showed the lost names or the solver trouble. A picture of supports and load arrows would help.

**3. Other confusing things**
- W0599 took "stands out toward -y" in my comment as a request for a look. Comments shouldn't trigger it.
- The safety factor "49.2 by hand formulas" was marked `pass`, though it was only an upper limit. That should not be a pass.
- W0577 said the pedal was "locked together" with the hook, though it tested only x, y and z moves. It should suggest a tilted `slide`.
- My instructions point to `ploceus-<topic>` files, but I looked for `ploceus-cli/SKILL.md` and it doesn't exist. `cli` is only a `ploceus docs` topic.

**4. What I couldn't do**
- Give one load case its own supports. I didn't find a way in the part of the docs I read, so I used a scratch copy. The sideways result is therefore not in the design file.
- Work directly in a tilted frame. I wrote every sloped point with `cos` and `sin`.

**5. The most useful single change**
Make contact solves reliable, or let each load case set its own supports. When a solve fails, name the case and the reason. This took most of my time.
