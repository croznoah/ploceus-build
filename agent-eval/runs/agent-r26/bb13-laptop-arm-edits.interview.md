# bb13-laptop-arm-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**

- **Print-in-place export (the worst one).** N0302 said the parts "print together, already assembled", while N0603 said "the parts take 3 plates… export writes one 3MF per plate". Following the second ruins the design. Interlocked parts should go on one plate in their modelled positions, or N0302 should warn: "3MF and STL separate these; use STEP or `--as-modelled`". The assembly doc's "Printed in place" section, as far as I read it, says nothing about export. I found this only by unzipping the 3MF.
- **Bolt collision.** The crossing bolt's tip stuck about 1 mm into the tray rail when folded, yet `sequence` said "nothing runs into anything". The doc does say hardware isn't seen by a gap or motion check, but the pass line should repeat it: "bolts not checked".
- **`fit(part.feature)`.** E0328 said "`front_foot_bar.bar` is not a `port` that was built". The feature was built; it just wasn't a port. It should say "`fit` takes a whole part or a port".
- **`print:` on a face.** E0108 said there is "no flat face `front_leg1.boss.bottom` to lie on (… faces -x)". It didn't say why a face it could find was refused. I still don't know.
- **`fixed tray.seat[notch]`.** E0309 said "no feature `seat`", though `seat[1]` to `seat[5]` existed. It should say an index here must be a plain number, if that is the rule. The strength check still ran without that support and printed a failing 0.747. It should have been skipped.
- **`tip_angle` when posed.** With feet a fraction of a millimetre out of level, it gave -36° where level feet had given about 15°. It should say "stands on 2 of 4 feet; the others are 0.04 mm up", or allow a tolerance.
- **`assembly_safety`.** It passed at 6.94 with the leg "pressed with 1.16 N", so the leg was barely tested. That deserves a warning. The first build skipped the same checks for time, and a later build passed them.

**2. Would a view or digest line have shown it?**

- **Bolt:** yes, a section through the bolt in the folded pose. I first saw the tip in an unfolded section.
- **Export:** the N0603 line showed it. A picture of each export plate would have been clearer.
- **My screen error:** the side view showed the first version's screen leaning toward the user. I missed that and quoted a tipping angle that was too high. That was my mistake, not the tool's.
- **Weak leg support in the solve:** only the "1.16 N" in the check line.

**3. Other confusing points**

- `print: auto` stood the front legs on end, 229 mm tall on 216 mm² of bed, although it is described as picking for "support, strength and bed contact". The build then warned about that kind of footing when I had it on `-z`.
- W0752 called `bar_room` "the slot `laptop` slides along". It wasn't; the laptop only had a lift-off joint.
- N0306 "wheels:" described a folding stand's frames as wheels.
- The digest is long, so I filtered it with `grep`. Once that hid a build that had failed completely.

**4. What I couldn't write**

- `print:` chosen by a condition inside a `for`, or a mirrored copy of a whole part. I wrote the left and right legs out separately.
- A named pose, such as "standing at notch 3", for checks, loads and renders. I worked out the joint angles in Python and pasted them in.
- Loads in a posed state. I turned the force directions by hand.
- A closed loop that rests in a choice of notches. I solved that geometry myself, outside the language.

**5. The single most useful change**

Make export respect print-in-place: parts that N0302 says print together should go into one 3MF, on one plate, in position. As it stands, a design that passes every check can export as files that can't be used. Named poses would be my second choice.
