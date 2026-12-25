# v04-paper-towel-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message should say**
- **Selecting a feature's faces in a load.** `load 13 mm on bracket_r.ramp` pushed a feature made with `intersect`. Its "3 faces" included the flat sides of the arm, and later the stop as well. The reported force was 26–31 N, then 66–76 N once the stop was there. Pushing the hub tip gave 16 N. I had already told the user a push of "2–3 kg". The digest gave the area (1,965 mm², then 3,044 mm²) but not which faces. It should say: "ramp also covers the arm's side faces: name one face".
- **`flex_strain` gave unstable answers.** After small changes it went from 1.45% to "0.147, an estimate" marked FAIL, then to skips. An unfinished run should never be a FAIL. The advice was also circular: it said to add `fine: true`, and with that it stopped after 7.6 s "with 0% of the load on". I had to test a separate strip and swap the check for a stress check at a fixed force.
- **W0518, "`base` covers part of the opening of `flats`".** This was a false alarm: `flats` was an `intersect` that trims a hub and has no opening. I accepted the warning.
- **W0516, "joins … only along an edge: about 0 mm wide".** I think this was misleading. The arm ended 1 mm inside a 9 mm plate, and starting it at the plate's top face cleared the warning. It should name the two faces and the spot.
- **E0327.** `hole(4 wood screw countersunk)` is refused, though the catalogue sells that screw. The fix lists only M3 examples or `d: 3.4`. It should say `hole(d: 4.5, csk: 9)` for this screw.
- **E0202, "`plate` is a built-in name".** Clear, but the quick reference has no list of reserved names.

**2. Would a view have shown it?**
- The load problem: yes, a render with the loaded faces coloured. I didn't look for one or try `--highlight` on them.
- The sideways weakness was my omission. I had no sideways load on the sprung arm until the user asked. A digest line such as "no load case pushes `bracket_r` along x" would have caught it.
- W0516: a zoomed section at the joint might have settled it. I didn't make one.

**3. Other confusing or missing things**
- `--detail all` printed notes three times in one of my filtered outputs. My own overlapping `sed` ranges caused at least part of that. The output was long enough to be truncated.
- "deflection" is the largest movement anywhere on the part, here the thumb tab. I needed the movement at the hub.
- The motion check only spins the roll. Nothing in the digest says that loading and removing it past a bending arm was not checked.
- The N0703 note gave the paper roll as 3.49 kg, apparently using a default solid density. It should say which density it assumed.

**4. What I wanted but could not do, or did not find**
- Move a rigid roll along a tilted path against a springy arm and read the travel and force. I wrote a 2D Python script for that. I did not search the simulation docs for it first.
- Let a load come through contact, so the arm meets its stop and the roll shares the pull between the brackets. I split the loads by hand.
- Mirror a whole part into a left and right pair with its own print side. I searched the docs for "mirror" and my search returned nothing useful, so I wrote both parts out.

**5. The one change that would help most**
Make load selection visible and strict: list and draw the exact faces each load touches, and warn when a feature name takes in faces shared with other features. That error gave me wrong numbers that looked right, and I passed them on.
