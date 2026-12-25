# z06-pulley-wall

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Bend radius.** The sheet topic says "`r` the inside of the bends (about `t`; 2 to 3 times `t` for hard aluminium)". The build wanted 4.5 mm for 3 mm S235 and 5.1 mm for S355. I designed around 3 mm and had to move the pin, ears and holes twice. The doc should give a minimum radius per material and thickness, and so should `ploceus docs materials`.
- **Faces of a turned `revolve`.** `body.side(-y)` failed with E0514, although the face is flat and faces -y. The fix, "did you mean `body.side(5)` (tried: it builds)?", was very good. The docs I read did not say that a revolve's faces are numbered by profile segment.
- **Joined strength check.** `assembly_safety` said "`sheave_a` comes off: nothing ends up holding it", although a bearing and an axle hold it. I had modelled the bearing as a `reference` and also listed it as `hardware`. I never learned whether that, the 0.05 mm seat clearance or the split sheave was the cause. The message should name the contact that failed and its gap.
- **Load on two parts.** The quick reference shows `load 80 N on tray.pad_l.top, tray.pad_r.top` but does not say that all the faces must be on one part. E0641 did say so clearly.
- **Corner radii.** E0341 added both radii against the 15 mm side, although one corner turned only slightly. It should give the largest radius that fits.

**2. Would a view or digest line have shown it?**
- The `loads` block showed two things: `side(2)` was only a 33 mm² strip, and a load on `round(3)` "drags on it and does not push into it". I read that second note but kept the load, so the sheave's 12× margin rests on an imperfect load.
- No render I made showed the weak bracket. A stress-coloured picture would have. I did not check whether one exists.

**3. Confusing or missing**
- Checks changed between `skip` and an answer when I rebuilt unchanged files. "build again and it goes on with this one" explains it, but I ended up running builds in a loop of three.
- "the machine's load 8 on 8 cores: the machine was not busy" reads as a contradiction.
- `--highlight` with two faces gave me no picture. I had sent its output to `/dev/null`, so I may have hidden the reason.
- The catalogue search found nothing for "8x60 din 571 coach screw", so the wall screws are only quoted text and their strength is unchecked.

**4. What I could not do**
- Solve bracket, bolt, fork, bearing and sheave together within the time limit. I worked out the bolt forces by hand and typed them in as separate load cases.
- Say "a rope wraps this groove with tension T" and have the load follow from it.
- Get the pull on each wall screw as a result. The 500 N in my reply is my own hand estimate, and I should have said so there.

**5. The one change that would help most**

Make loads pass through pins, bearings and bolts by simple statics, with each joint's force printed in the digest. Each part could then be checked alone, quickly, without hand-made load cases.
