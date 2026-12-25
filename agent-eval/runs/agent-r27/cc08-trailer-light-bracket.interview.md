# cc08-trailer-light-bracket

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Naming faces on a `stroke`.** This was the main one. I wrote `body.side(+x)` for the inner face of the flange and got "`body` has no face `side(+x)`". The arm's end also faces +x, so I suspect the name was ambiguous, not missing. `side(-y)` did work. The suggested fix, `side(end)` "(not tried in time, so build it to check)", was the wrong face. The message should list every face pointing that way, with its position: "side(+x) fits two: side(5) at x 5, side(end) at x 90".
- **My wrong guess, `side(3)`, was accepted.** It turned out to be the arm's end at x = 90. The holes still came out in the flange, but the bolt heads floated at the tip. W0685 then said the bolt was "84.2 mm too short" and offered an M6x110, "(tried: it builds)". Following that would have been wrong. It should say: "the bolt head sits on a face 85 mm from the metal it clamps; wrong face?"
- **Bolted joint test.** The instructions say a scratch file takes the parts with `include`. That also brought in the `reference` frame, which overlapped my steel copy. `assembly_safety` was skipped because no screw had "its head on one of `bracket`, `rail`", though I had written that hardware line. I got round it by editing a copy with `sed`.

**2. Would a view or line have shown it?**
- Yes for the floating bolts: the top view showed them clearly, and N0201 said "94 mm from the face it goes in at".
- For face names, the feature table shows "(facing +x)" and coordinates, but only after a hole builds. I saw no list of the stroke's faces before that.

**3. Other confusing or missing things**
- The sheet doc explains `folded_tray` faces, but its `stroke` bracket entry says nothing about face numbers.
- The digest was cut at 8000 characters, while long mesh notes took up much of it.

**4. What I couldn't do**
- Pick a stroke face by leg and side, such as "inside of leg 1".
- Swap a reference part for a solid one in a test file.
- I also typed the light's weight twice, as `light_kg` and as `weighs 0.6 kg`. I never tried `weighs` with a param, so that may be my omission. My advice to change only `light_kg` leaves the other figure stale.

**5. Best single change**
Make E0514 list all matching faces with their positions, and document `stroke` face numbering with one labelled L-bracket example.
