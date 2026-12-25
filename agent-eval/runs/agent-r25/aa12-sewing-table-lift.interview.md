# aa12-sewing-table-lift

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **Loop names in `assembly`.** `for i in 1..2 { joist[i] with carrier; nut[i] with carrier; … }` on one line gave "`joist2` is not a clause … did you mean `joint` (tried: it builds)?". I put each clause on its own line and it worked, so I think `;` was the cause, but I didn't isolate it. If so, it should say: "one joint per line here; `;` does not separate them". The "tried: it builds" hint was wrong for what I meant.
- **`side(s*[1, 0, 0])` in a loop** failed with E0318. I guessed that syntax. I cut the E0318 text off in my own output, so I can't judge its wording. The quick reference shows left/right loops with `at {x: s*50}`, but not how to pick the left or right face. It should.
- **`spin:` inside an `at` list** failed with E0302. The docs I read don't say which keys a point may have. They should say "x, y, z only; to turn copies use `repeat` or a `for`".
- **`weighs machine_kg kg`** was refused with a clear message (E0108). The limit is the problem: the weight can't be a param.
- **Carrier strength.** The same board, only wider or thicker, read 1.76, 1.95 and 1.93, and the critical stress changed kind. The peaks were at countersink edges. The digest should say "local peak at a hole edge; away from holes the factor is N".
- **`accept W0520 guide`** did not match `guide1`. W0591 said it "matches no warning", but could add "did you mean `guide1`?".

**2. Would a view have shown it?**
- Mostly no: these were syntax or simulation matters. The digest lines did show the crossing pilot holes (W0731), the long knob bolt (W0581) and the weak carrier.
- The `y=0` section showed the screw, bearing and cap stack well. The belt and idler were hardly readable in the `z=-267` section, because references are pale ghosts.

**3. Other confusing or missing things**
- `skip … FEA did not run: the time a build has for longer runs went on the other c…`: four checks passed, failed or were skipped depending on time and cache. I found `--sim fine` in the sims summary. The skip line should name that command.
- `assembly_safety` with glued joists was refused: "about 231,685 small pieces to solve, at most 60,000". It should offer to ignore small holes itself.
- W0599 called a plywood lift "a figure (`cheek1`, `lock_cap.teeth_a`)". That looks like matching on part names, and is misleading here.
- N0305 said a cheek "with `table` on it falls over". The box hangs from the table, and I had not declared that. The note could ask what holds the design up.
- `ploceus hardware linear bearing 12` and `shaft support 12` found nothing, while `LM12UU` and `SHF12` did. The search needs plain words.

**4. What I could not write**
- A check on the difference between two poses (C0208). I wrote two checks instead.
- That a screw holds its load by itself. I wrote the lead-angle formula by hand; `drive_torque` is documented as frictionless.
- A belt round pulleys with an idler. I worked out the tangents by hand, and the belt length is also my own sum, not a check.
- Two arrangements of the same parts (crank fitted, or lock cap fitted). I tested the cap in a scratch copy. The prompt mentions "variants" in the params topic, which I never opened, so this may already exist.

**5. The one change**
A lead screw joint that knows its nut, lead and friction, and reports crank torque, turns and whether it holds by itself. That was the heart of this request, and the part I had to verify by hand.
