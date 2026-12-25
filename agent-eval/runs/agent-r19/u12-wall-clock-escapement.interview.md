# u12-wall-clock-escapement

## Problems

A reviewer passed the design.

## Answer

The build ended clean, so these are the snags along the way. I only looked closely at the messages I hit.

**1. Problems and what the message should say**
- **Overswing jam (the one real design fault):** past about 8° the anchor point hit a tooth before the rod reached its stop. The digest said "moves freely, hits nothing", which was true only for the 6.5° I had written. It should add: "checked only to ±6.5°; the stops at `column.stops` are not reached".
- **E0314, `asin` of angle / plain number:** the fix says "divide two lengths". It should say "this is angle / plain number; give `swing` the unit deg".
- **E0322, `hole(M4 tap, through wall)`:** "too many values for `hole`" should say "`through wall` goes after the bracket". The misplacement was mine.
- **E0514, `repeat 3 around body.axis`:** it listed the wheel's many side faces. It should say "a polygon has no axis; use a round feature's side, such as `hub.side`".
- **E0574, cord path:** I gave 25 points along an arc. It should suggest the version that worked: a few corner points with `r:`.
- **E0341, crossing outline:** my point order was wrong, and the message found it well.

**2. Would a view or line have shown it?**
- **Overswing:** no default view did. A front view at the 9° stop would have. I had to build scratch copies with a larger swing.
- **Crossed teeth:** a sketch of the failed outline with numbered points would have shown it. The render just left the wheel out.

**3. Confusing or misleading**
- **W0570 named the wrong features:** "`pendulum.grub`, `anchor_shaft.rod` against `column.stops`", when the location fits the pendulum rod.
- **W0751 looks wrong:** it called the bob channel's roof "held at one end only, so it is no bridge", but there is a wall on each side. I accepted the warning on that reasoning and did not slice it.
- **W0755** treats the intended tooth-to-pallet contact as a fit that binds.
- **Irrelevant notes:** "`pendulum` tips over if tilted 0.7 deg" (it hangs on a joint), and "at 600 rpm it shakes its bearing" for a pendulum.
- **`--then`** did not keep my `--view` and zoom, and the docs I read don't say so.
- **`--detail N0300`** printed other notes too.

**4. What I could not write or do**
- **Drive by time:** I had to invent a hidden `beat` ring as a fake part.
- **Pose a driven part by itself**, such as the anchor at 9° with the wheel held.
- **Simulate the escapement:** I found no check for whether the weight keeps the pendulum swinging, so I used a rough energy estimate in Python.
- **Show a cord** that pays out over a drum.

**5. The single most useful change**
Add a time driver plus a worked escapement example: `time` as an input, `follows time steps`, and an overtravel check that moves a driven part to its physical stops. That would remove the fake part and would have caught the one real fault.
