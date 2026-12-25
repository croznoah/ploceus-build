# v01-toothpaste-squeezer

## Problems

A reviewer passed the design.

## Answer

**Correction first:** I told you the key was checked for a 1.8 N·m twist, and that is wrong. The load is 60 N at 15 to 22 mm from the axis, about 1.1 N·m. The 2.66 margin belongs to that. At 1.8 N·m it would be roughly 1.6, below my own limit of 2. The comment in the file has the same mistake.

**1. Problems, and what the tools should say**
- **Twist load:** the digest says "the loads add up to 60 N toward -z". It should add the moment, e.g. "1.1 N·m about the hinge axis".
- **Notched grip:** my second fillet took the straight sides but skipped the rounded corners. The build had 0 warnings. It should say "fillet stops at `grip.round(2)`; add it to continue".
- **Fillet E0520:** it gave the largest radius that fits, which was useful. It could also say "or leave out `grip.side(6)`", with the edge list to write.
- **Feature name in a loop:** I guessed `cheek_{if …}`. E0101 only repeated the general form of a feature line. It should say names can't be computed and show how to repeat a feature.
- **Level bore, W0753:** it offered only "turn the part" or "make it 10 mm or less". It should also suggest a sloped roof, which is what I used.

**2. What would have shown them**
- **Notches:** the ordinary iso render did. The `soft` line hinted at it with "10 edges … part of the … outlines".
- **Twist:** no line I saw gave the moment.
- **Grip hitting a table:** a right view at `--pose key=90` would show it. The grip reaches 22 mm from an axis 17 mm up, so it can't turn fully with the frame on a table. I noticed this and should have told you.

**3. Confusing or missing**
- "moves freely, hits nothing" covers only the modelled parts, not the table or the tube.
- `slot` is a reserved feature name. I learned that by chance from a docs search, after I had used it. The quick reference should list such names.

**4. What I wanted but didn't have**
- A load written as a torque, such as `load 1.8 N*m on key.grip`. I didn't search the docs for one, so it may exist.
- A flexible tube that winds onto the key. I left the tube out and never tried a reference part, so its fit is unchecked.

**5. Most useful single change**
Print the moment about the hinge axis for every load on a turning part. That would have exposed the wrong strength claim, which was the most serious error here.
