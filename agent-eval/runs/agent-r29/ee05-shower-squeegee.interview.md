# ee05-shower-squeegee

## Problems

A reviewer passed the design.

## Answer

**1. Problems and the messages behind them**
- **Nut pockets on the wrong side.** I drew the head with `polygon … along -y` and guessed that `.bottom` was the back, but it was the front. My notes say only that `.top`/`.bottom` are "the two flat outline faces". They should add that `.bottom` is at the start point and `.top` is at the far end of `along`. W0584 said "`body` is in its way there". It could have added: "`body.nuts` is on these axes, but opens on the other side".
- **Handle end would not round (E0904).** The fix line suggested `edges(face, feature)`. I tried `edges(handle.top, handle.side(1))` and got the same error at a corner of the same kind. It should say that no fillet works there and suggest cutting the end to shape, which is what I did.
- **Nut wording.** I guessed `nut: hex in body.nuts`. It gave no syntax error, but W0584 still told me to name a pocket in `nut:`. It should either reject that form or say how it was read.
- **Screw length (W0685).** It suggested only M4x18, which would stick out about 1.5 mm from the flat back. A deeper nut pocket was the better fix and was not offered.
- **Grip overhang.** The docs call `flat:` "a grip that lies on the bed while it prints", but my first flats still overhung at 68 degrees. A rule for how much to cut off would help.
- **My own mistakes.** I first held the body at the tip of the handle, which was unrealistic. I also miscounted a `stroke` side, although the docs explain the numbering.

**2. What showed them**
- A section at x=0 zoomed on a screw shows the nut side. My first section was too small to read, and W0584 pointed there first.
- The `loads` block showed the wrong hook face: "toward -y" instead of down.
- The overhang and the hook overlap appeared as W0751 and W0520, both with useful positions.

**3. Other confusing points**
- W0751 blamed `ease.face` on the bar. I think the chamfer had also caught the screw hole rims, because cutting the holes after it cleared the warning. The message could say so.
- `fits_bed` passes with 3 mm to spare each side and says nothing about a brim.

**4. What I could not do**
- Round the end of a lofted handle where its flat back meets the head's flat back.
- I also found no check for whether the hanger slips or lifts on wet glass, though I did not search the docs for one.

**5. The one change**
Name faces by direction on every extruded outline, and list them in the digest, for example "`plate.top` faces -y (back)". That would have prevented the nut pocket mistake.
