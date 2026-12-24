# k04-spice-rack

## Problems

A reviewer passed the design.

## Answer

1. **Problems and messages**
   - **Screw holes started on the front rail.** I wrote `on body.side(-y)`, but the back plate's inner face is `room.side(+y)`. W0512 noticed the -49.5 mm offset, but its fix ("give only the coordinates across it") would have silenced the warning and left the holes wrong. It should say: "another face lies at this point: `room.side(+y)`; did you mean that?"
   - **Two upper screws were too weak against a pull.** The safety factor was 2.25. The fix offered "deeper", a shorter span or a rib. It should also suggest adding fixings near the loaded edge. I added two lower screws and thickened the back.
   - **The W0755 fix had a side effect.** The suggested chamfer cleared the warning, but the strength checks then stopped finishing. My narrower chamfer brought the warning back. For a part screwed to a flat door, the "fit binds" warning also seems too strong.
   - **Strength checks were unpredictable.** Two were skipped in one build. A later `render` solved the missing case, and the next build passed from the cache. The skip message should say "run build again" if that is enough.

2. **What showed them**
   - The right view and the x-section clearly showed the screws floating at the front rail.
   - The digest's `y -4..0` looked correct, so it hid the mistake. A line saying "screw heads 49.5 mm from the material" would have helped.
   - The weakness only showed after I added the pull case; no view showed it.

3. **Other confusing points**
   - "the machine's load 9 on 8 cores: the machine was not busy" reads as a contradiction.
   - The build exited with 0 although two checks had not run.
   - The pull safety factor went 8.69, 9.79, 5.7 over small edge changes. The notes say refinement stopped early, but the pass line doesn't show that uncertainty.
   - `--part 'shelf[1]'` gave "no such part (or it did not build)", though that is how the source names it. It should suggest `shelf1`.
   - The first pull case listed the same supports twice, so it was unclear whether load cases inherit them.

4. **What I could not do**
   - I found no way to say "these two parts are identical, test one". I tested only the first by hand, and forgot `fixed` on the second, which caused W0541.
   - I also wanted one command that finishes all pending strength checks. The message offered `fine: true` per check, which I did not try.

5. **Most useful single change**
   - Make strength checks finish reliably across several calls: save progress, say exactly what to run next, and show how settled the number is.
