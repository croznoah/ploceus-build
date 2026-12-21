# n-toy-roll-edit

## Problems

A reviewer found these problems:
- judge: Raising the body broke one-piece printing: as modelled all four wheels fuse to the body (flat faces across the 0.4 mm gap when printed on its side; 4 W0577 warnings); Printed on its side, wheels w3 and w4 start 3.6 mm above the bed with 639 mm² of their underside over air; The designer left the toy unprintable and asked the user to choose, although sloped wheel faces and axle heads could have kept

## Answer

**1. What I assumed**
- **Raising the body:** I treated "rolls" as only a floor-clearance problem, so I lifted the body 3 mm and checked the height. I did not weigh it against the design's own "one print, sits on the bed as printed" requirement, which is in the comment at the top of the file. I didn't weigh a print-in-place alternative at all.
- **Warnings after the first build:** I assumed the W0577 text was a known limit of print-in-place and not something I could fix. It did suggest sloped faces, but I didn't try that.
- **`print: -y`:** I added it on the build's suggestion and didn't work out whether it could work. The second build showed fusion and air problems on wheels w3 and w4, and I still stopped there.
- **Handing the choice to you:** this was premature. I stopped after two builds and didn't try sloped wheel faces or sloped axle heads (for example 45° chamfers on the tyre inner faces and the heads).

**2. Did I see it?**
Yes, in the digest. I read the four W0577 warnings, including "prints on air" and "fuses to it". I wasn't looking for them: I judged the render, which looked fine, and I let the design requirement slip. A check like `check printable(...)` listed in my requirements would have made me treat the warnings as failures.

**3. Confusing or missing**
- The warning says "make a way in: a separate pin pushed in from the end, an open-sided (C-shaped) knuckle that snaps on…". This reads as a redesign suggestion, not a small edit. The cheaper fix, chamfering the gap faces, is only a clause in a long sentence.
- The same text also says "a toy car on its side, so its wheels can reach below the body". That led me to try `print: -y`, but it didn't say what geometry makes it work.
- Nothing warned me, when I raised the body, that this breaks "stand every part on the bed (z = 0)". I only found out after building.

**4. One change**
Make the W0577 fix concrete for this common case. For a wheel on an axle, it should say which faces to slope or chamfer, show a short worked example, and point to the skill that covers it. A "try this" line with chamfer sizes, and a pointer to the worked print-in-place example in `ploceus-assembly`, would have led me to a printable fix instead of a question.
