# u29-screwdriver-handle

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what I assumed**
- **`around z count 6` (E0106):** I guessed the syntax. I had grepped the docs and seen `at around(6, …)` on round faces, but nothing for turning a free-standing sweep around an axis. I then wrote six nearly identical flute lines without trying `at around(6)` or reading further.
- **Spline touching the axis (E0520):** I put the last polygon point just after the spline and assumed the segment to the axis was straight. In fact the spline runs on to the next listed point. The quick reference did warn "no spline/slant touching axis", but I missed that its own example has a straight point in between.
- **Thin letters:** I chose size 5 to suit the flat. The grep showing the stroke advice ran in the same call as the build, so I saw it too late.
- **Label slid down:** I assumed the text would stay put. I knew missing coordinates default to the face centre, but forgot that lengthening the box moves that centre.
- **Hole check:** I first used `width >= 6`, which measured the 31.6 mm length, so it passed without testing anything. The corrected check then failed at "6 mm" against 6, and I added a 0.01 tolerance.
- **Accepted warnings:** I judged the small overhangs printable; no print or slicer confirms that. One W0751 accept covers three separate places, so it could also hide a new one.
- **Not fully checked:** after the second round I didn't rebuild at other sizes, though I widened the length range to 105–130. I told you that only the final sizes were built.

**2. Did I see them?**
- The label shift was obvious in the zoomed render, as was the step at the end of the flat. The thin strokes came from the warning, not the picture.
- The useless width check showed only in the digest value.
- The four-view renders were too small to judge the letters or the crown. The crown still looks slightly faceted in outline, and I didn't look closer or mention it.

**3. Confusing or missing**
- "`around` is not a clause" lists the clauses but doesn't suggest `at around(6)` or say how to repeat a free shape.
- "keep the smooth part of the outline off the axis" doesn't say that a spline continues to the next point.
- "`visible` is not evaluated yet", although my instructions list `visible(part.face)` as a check.
- "FAIL depth(handle.hang) >= hang_d (depth(handle.hang) is 6 mm)" hides the rounding that caused the failure.
- W0750 says "nothing under it and no wall to grow from", yet the letter is fused to the flat behind it.

**4. Most helpful single change**
A documented way to repeat any feature around an axis, with a fluted-handle example, and an E0106 message that points to it. It would have saved a failed build and six duplicated lines.
