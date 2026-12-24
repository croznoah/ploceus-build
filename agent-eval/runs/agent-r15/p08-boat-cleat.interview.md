# p08-boat-cleat

## Problems

A reviewer passed the design.

## Answer

The first two problems were partly my misreading, but the tools could have caught them.

**1. Problems, and what the message should say**
- **Wrong support face.** I wrote `rests plate.body.bottom` on a `stroke … along -y`, where `.bottom` is a side edge, not the underside. The build solved it without a warning. It should say: "`rests` face looks +y, but the part stands on z=0; did you mean `body.side(1)`?" The same naming led to my E0532 fillet error, which only said "matches no sharp edges". The quick reference explains this for `polygon`, but not beside `stroke`, and the sheet doc's bracket recipe doesn't mention it.
- **Sunken bolt heads.** I started the holes at `z: -1`, so the heads were drawn inside the plate. No warning came. It should say: "head is 5 mm below the plate's top face".
- **Misleading W0581.** For the cleat screws it said "the hole in `deck` ends 11 mm below the head… make the hole in `deck` deeper". The deck had no hole there. It should say "the screw runs into solid `deck`".
- **`accept` and `makeable` disagree.** I accepted W0769 for the drilled pilots, but `check makeable` still failed on the same finding. I took `plate` out of that check, which weakens it. The check should honour the acceptance, or the message should say how to mark a hole as drilled.
- **Unused param.** `rope_h` drives nothing, and I saw no message about it. I only disclosed it in my reply.

**2. What would have shown them**
- **Support face:** the loads section did, with "rests on plate.body.bottom … facing +y". I missed it on the first build.
- **Bolt heads:** the y=0 section and front view did. "11 mm from the face it goes in at" was a clue too, but a cryptic one.
- **Unused param:** no view or line that I saw.

**3. Other confusing or missing things**
- **316 yield:** it is listed as 290 MPa, while I used 205 as the sheet minimum. The table should say whether its figures are typical or minimum.
- **Stress at bolt holes:** "stopped refining… peak stress may still change" left the deciding number unsettled, with no advice on modelling a clamped bolt.
- **Holes near bends:** the doc says `2.5 t + r`. My 5 mm trial had front holes about 12.7 mm from the bend, against 17.5 mm by that rule, and I saw no warning. I didn't investigate.
- **Flat length:** the digest doesn't state the bend allowance it used. I had to work it out.

**4. What I couldn't write**
- A drilled or tapped hole marked as a second operation in a sheet part.
- A bolt support that clamps under its washer, rather than a fully fixed bore.
- A rope load that turns at a fairlead. I entered the force components by hand.
- A catalogue cam cleat or fairlead, so the cleat's sizes are guesses.

**5. The single most useful change**

Warn when a `rests` or `fixed` face doesn't point the way its name suggests. The wrong support still gave believable stress figures, so it is easy to miss.
