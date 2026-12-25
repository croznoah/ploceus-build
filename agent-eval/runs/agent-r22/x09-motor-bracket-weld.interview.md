# x09-motor-bracket-weld

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the tool should have said**

- **Weld solve skipped (cost the most time).** The message was "meshing failed: ran out of time building the volume mesh". It named `face`, `base` or `gusset1` in turn, never the U-bolts. A later version gave "the first near (-86.0, 45.8, -36.2)", which is on the U-bolt, and that was the clue. It should say: "`ubolt1` (reference) is in this solve and takes most of the mesh; leave it out with …".
- **Which parts are in the solve.** The sims doc says "every part it touches or is screwed to". I drew a 0.2 mm gap (0.49 mm at the holes), and the mesh still failed at the U-bolt. I never found the rule. The doc should give the contact distance and say whether reference parts count.
- **CPU limit.** "NOT FINISHED: stopped after 85 s of processor time" advises running the same build again. That helped once in scratch, but on the full design the rerun gave meshing failures instead. `taskset` with two cores helped in one scratch case; I had to guess that.
- **Units.** `fillet (leg) mm` and `height (pull_y) mm` failed, though `load (mass * 9.81) N` is shown as correct. The error's fix was clear, but the weld doc should show `fillet leg` with a param.
- **W0740.** It suggested `check weld_safety(face) >= 1.5`, then said "it builds but does not clear this". It should offer only the check that clears it, `assembly_safety`.

**2. Would a view or digest line have shown it?**

- **Mesh failure:** no view or line I saw did. A line such as "solved together: base, face, gussets, tube, ubolt1 (N elements)" on skipped checks would have. Passing checks do list their parts.
- **Fatigue failure:** the check line showed it well, with place, cause and a useful fix. A stress picture would help, but I didn't look for one.

**3. Other confusing or missing things**

- "`tube` is taken to be of PLA (assumed)" was buried in a long passing line. For a part in a strength solve, it deserves its own warning.
- `safety_factor(face)` was skipped with "add the faces it is held by", which is wrong advice for a part held only by welds.
- W0577 called the U-bolt and base "locked together" because I had drawn the nuts in the same part. It could suggest making the nuts a separate part.
- `--look out.png` left no image when the build failed or was stopped.

**4. What I couldn't do**

- Keep the U-bolts drawn while the weld checks run. I added a `show_ubolts` switch, which is a workaround.
- Find a U-bolt in the catalogue, or a check for its clamping and slip on a tube. I did that by hand.
- I put the motor torque on the pilot bore, though the four screws really carry it. I didn't try a torque on the screw holes; an example for a bolted motor flange would help.

**5. The single most useful change**

Let strength and weld checks leave out named parts, e.g. `check weld_safety(face, without: [ubolt1, ubolt2]) >= 2`, and have the mesh failure message name the part to leave out.
