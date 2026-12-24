# n04-inch-bracket

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the tool or doc should have said**
- **Inch drawing.** `ploceus drawing` has no units option, and the drawings doc never says so. I found out from the sheet's "DIMENSIONS IN MILLIMETRES". The doc should say: "Sheets and DXF are always in mm; inch output is not available."
- **U-shaped version.** `makeable` said "can be bent from sheet: 3.17 mm sheet, 3 bends" for 8 in webs only 2.5 in apart. I rejected it on my own judgement that the first web would hit the press brake; no tool confirmed that. It should warn: "legs 203 mm deep, 57 mm apart: the second bend may hit the brake". The shape has four bent strips, so "3 bends" also needs a word, perhaps "two in one line, counted once".
- **Face name.** I wrote `back.side(-y)` for the inside of a bent flange and got E0514. Its suggestion, `back.side(2)`, was right, though marked "not tried in time". The sheet doc should list the face names of a bent `stroke`.
- **Bend radius.** The sheet doc says `r` is "about `t`", but S235 at 3.18 mm needed 4.77 mm, 1.5 times `t`. The doc should give the ratio by steel and thickness.
- **Safety factor fix.** The advice was "make `bracket` about 1.53× deeper". The peak was at a bolt hole, where more bolts and stronger steel were what I used. It could suggest those when the peak is at a held hole.

**2. Would a view have shown it?**
- The drawing PNG showed the mm problem.
- The digest line for W0766 showed the radius problem.
- The structural note gave the peak's coordinates, which pointed to the top bolt.
- Nothing showed the brake collision. A view of the bend steps would.

**3. Other confusing points**
- "stopped refining at 16329 tets … peak stress may still …" was cut off, and I didn't open the detail. My 2.05 result barely passes, so the check line itself should say it isn't settled.
- `fixed` on bolt holes holds only the bore. The docs I read don't say how to model a bolt head or washer clamping the face, which may make the peak look worse or better than it is.
- `ploceus-cli/SKILL.md` doesn't exist, though `cli` is a `ploceus docs` topic. I had guessed the path.

**4. What I wanted but couldn't do**
- Export the drawing and DXF in inches.
- Write `80 lb`. The units list has no pounds, so I converted to 356 N.
- Name US steels such as A36 or A572 grade 50. The steel list I saw had only S235 and S355 as near matches, so the drawing says S355.

**5. The one change that would help most**

Add an inch setting for the design that carries through to the drawing, flat pattern and DXF. That was an explicit part of the request, and it's the part I couldn't deliver.
