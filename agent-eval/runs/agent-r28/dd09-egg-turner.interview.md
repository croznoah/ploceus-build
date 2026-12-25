# dd09-egg-turner

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Print side in a loop.** `print: (if s > 0 then -x else +x)` gave E0101, "expected a side: +x, -x, … or a flat face". It should add that `print:` takes no expression, and show how to write a mirrored pair. I switched to `print: auto`, which laid the arm on its +z side and then warned that it needed support. I ended up writing the two arms out separately.
- **Load case for torque.** `drive_torque` was skipped with "load case `half_full` puts nothing on a moving part". The likely cause was E0641 in the same build: my load point was 8.7 mm off the tray, so the load was dropped. The skip should say "its load failed, see E0641". I first blamed my `fixed` lines and moved them, which didn't help.
- **W0640 on a torque-only case.** It said the case had "nothing holding the parts still", though the case was only used by `drive_torque`, which passed. I had to accept the warning. It should stay quiet there.
- **`heat_safety(tray1)`** was skipped as "too thin or finely curved" (242,577 pieces, limit 60,000), while `safety_factor` solved the same tray with 103,365 elements. I moved the check to the arm, so the tray has no heat result.

2. **Would a view have shown them?** Mostly no; the digest did. The `problems` list showed E0641, but the skip line didn't point to it. The section at the cam confirmed the notch and roller line up.

3. **Confusing or missing**
- `closest approach: the rest passes crank at 0.11 mm` doesn't name the part. "The rest" should be the real part name.
- `rubbing: crank slides 22 mm against the rest` appears to be the motor shaft against the motor it belongs to, so it's noise.
- N0305 says `motor_plate` "tips over if tilted 2.4 deg", though the design is bolted through a wall. I ignored it.
- `assembly_order` passed, but has the tray and eggs in before the crank and frame, and puts the `arm_drive.pin` bolt "into `upright_drive`", when it holds the rod. It isn't usable as instructions.

4. **What I couldn't write**
- A bolt length that follows `wall_t`. I assumed it had to be a constant and didn't test an expression. I put the rule in a comment, so changing the wall leaves the wrong bolts on the list.
- A synchronous gearmotor and a roller-lever V switch from the catalogue. It had neither, so I drew both from memory.
- I also found no check that an egg stays in its cup at 45°. I only reasoned that through, and my reply didn't say so.

5. **Most useful single change:** when a check is skipped because something earlier failed, name that error in the skip line.
