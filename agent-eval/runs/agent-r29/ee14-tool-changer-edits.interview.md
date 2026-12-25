# ee14-tool-changer-edits

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what was missing or unclear**
- **Faces of a tube.** I wrote `wall.side` on a `tube`; its faces are `outside, bore, bottom, top`. The quick reference only says "a cylinder's `.side`". The error was good, but it came six times for one cause. Let `.side` work on a tube, or list tube faces in the reference.
- **Floor of a slanted cut.** `edges(wedge.floor, hub.side)` failed with "matches no sharp edges of the part". The face was called `wedge.opening`, which I only learned from another warning. The error should list the faces of `wedge` that touch `hub`.
- **Ball catch.** The digest said "in a d4 hole, level with the face", but its 0.9 mm collar stood proud and the ball ran into the ring wall. No warning came. It should say "collar stands 0.9 mm proud; ball overlaps `ring` by 0.8 mm".
- **Fitting hole.** The catalogue prints `cut hole(PC6-01 push fitting) on body.top`. Placed with `at … along`, it failed with "how deep? this cut has no depth", though the catalogue knows the 8 mm thread. It should use that.
- **Cable gland.** `M12x1.5 tap` was "unknown hole spec". Drilling 10.5 mm then gave W0588, "too small … it goes in a d12.2 hole". There is no way to say the gland screws into a thread, so I had to accept the warning.
- **O-ring.** I chose the wrong size. W0594 caught it clearly and named the right diameter.
- **`ignore:` list.** "`tool` does not build without `root`, `mark`…: how deep?" blamed the ignore list, but the cause was the failed `air_out` feature.

2. **Would a view have shown it?**
- The ball catch: yes, a zoomed section at z=4.5 did. No digest line did.
- The 0.04 mm fillet rub: the `motion:` note showed it, as "snaps past `tool`". For two rigid metal parts that wording sounds harmless.
- The rest were naming or syntax problems that a picture would not show.

3. **Other confusing things**
- Strength checks came and went between builds: "did not finish within its budget … the machine was busy". The tool's lug check passed, was skipped, then passed again.
- `accept W0577 tool.lugs` worked in one build and "matches no warning this build reports" in the next, then the warning returned.
- `ploceus render` with full checks hit the 90 s limit and gave no picture. I made a copy without checks. A documented `--no-checks` would help, if there isn't one already.
- `assembly_safety(tool)` passed while saying `master` "is nearer its limit, at 2.91: check it too". The check should report the lowest part.
- Without `--detail`, long notes were cut off, including the bill of materials.

4. **What I could not write or do**
- Give the ring a clamping force from its tightening torque; I worked that out by hand.
- Ask how far a point moves in an assembly under load, or how much it rattles from play. I combined `joint_gap`, a one-piece stand-in and my own Python calculation. So the wobble figures are not a check in the design file.
- Check that something is blocked. I wanted "the ring cannot pass 3° with the pin in" as a passing check, but only had `sequence` checks that fail, in a scratch file.
- Use a catalogue pogo pin or index plunger; there are none.

5. **The single most useful change**
Add an assembly movement check, such as `check play(tool, at: {z: -179}, load: 3 kg toward +x) <= 0.2 mm`, that includes gaps, contact and clamping force. That was the user's direct question, and the tools could not answer it in one step. A matching `check blocked("ring=3")` would come next.
