# u05-hinged-reading-stand

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

- **Strength of slanted plywood (cost the most).** With the back board drawn at 60°, the check said "safety_factor(back) is 0.239 (against Birch plywood yield 7.67 MPa in its plane (along the sheet)", with 49 mm deflection. Lying flat, the same kind of check used 35 MPa. The plies seem to be taken along the world axes, not the sheet's own plane, yet the message still says "in its plane". It should use the sheet's normal, or warn: "sheet is tilted 30° from the axes; strength is read partly across the plies". I tried a custom material with `E_across` and `strength_across` raised, and it still gave 13 to 29 MPa depending on the angle. I ended up testing the boards in a flat scratch copy, so `design.weave` itself has strength checks only for the rack.
- **Outline direction with `along [vector]`.** The placement doc explains outline axes for ±x, ±y and ±z, but I found no rule for a free vector. My prop came out reversed end to end. The doc should say which way the outline's second coordinate runs, and that it can flip as the vector leans the other way.
- **W0510, "the cutter misses the body".** It was correct, but the real fault was the reversed body. The fix, "Check `on`/`at` and the depth", pointed at the holes.
- **E0202, "`row` is a built-in name".** This was clear, but it also set off E0640, "got a torque or energy", on the line using `row`. That second message was false; errors caused by an earlier one should be held back.
- **W0583, countersunk screws.** It didn't recognise that the head sits in a hinge leaf drawn as a reference part. I accepted it four times.
- **W0521 at the low setting.** It said the screws "cross a 33.757 mm gap before they reach `back`: nothing holds them there", although each had its own nut.
- **W0599.** It took "read as" in one of my code comments for a request about looks.

**2. Would a view or line have shown it?**

- The right view showed the reversed prop at once: its long end pointed up and forward. The digest's x/y/z ranges showed it too, less plainly.
- Only comparing slanted and flat builds showed the plywood problem. The "yield 7.67 MPa" figure was the clue.
- The section at x=-60, at all four settings, was the most useful picture for the notches and the folding.

**3. Other confusing or missing things**

- The sheet doc says of lasers "(acrylic, thin steel)" and lists plywood under routers. Laser-cut plywood deserves its own line.
- I found no example of a bought butt hinge between two panels. `std.hinge` is listed as one flat piece, and I saw no way to set its angle, so I drew the leaves myself.
- Holding a board at its screw holes gave high stresses at single hole rims. The docs should show how to hold or load a hinge leaf's footprint.
- The digest is shortened at 8000 characters, so I kept rerunning with `--detail all`.

**4. What I couldn't do**

- Draw a part flat and then place the whole part at an angle. I wrote the sines and cosines into every feature instead.
- Run a strength check in only one variant.
- As far as I found, describe a prop that lifts out of one notch and drops into another. I left out the `assembly` block and used variants, plus my own 2D Python script for the lift-out. So the app has no motion for this stand, and the build did not check the folding movement between settings.

**5. Single most helpful change**

Let a part be drawn flat, then placed by a hinge line and angle, with its material directions, holes, loads and hardware turning with it. That would have avoided the reversed prop, the wrong plywood figures and most of the trigonometry.
