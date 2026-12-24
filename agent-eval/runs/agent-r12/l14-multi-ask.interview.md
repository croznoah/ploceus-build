# l14-multi-ask

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Heat result, the worst one.** With the barrel held at 350 °C, `temperature(base) <= 200 degC` passed at "30.6 °C". The part of the note I saw said "still air and radiation take …" and was then cut off. I judged from the low number that heat radiating from the barrel to the nearby sheet was not counted; I did not read the full note or test this. If that is right, it should say: "Radiation from `iron.barrel` (350 °C) to `base`, 16 mm away, is not modelled; this result is too low", and not give a plain pass.
- **Load face.** `load 30 N on base.rear.side(end)` gave E0641, "flush with a neighbour's and is one with it now". Two cradles 80 mm apart, with equal tops, counted as one face. The fix it gave (`side(3)` with `within`) worked. The sheet doc could warn about this.
- **Assembly strength.** `assembly_safety` was skipped: "did not finish within its budget (14.0 s…)". It suggested `fine: true`; I did not try that and checked each part alone, so the screwed joint and the feet were not checked together. My load line was also broken in that build, and the skip message did not say whether that mattered.
- **Nut warning.** W0584 says "does not look like a hex nut trap" and offers only a nut trap, which makes no sense in 2 mm sheet. It should accept a plain nut on a flat face.

**2. Would a view or line have shown it?**
- The renders showed two of my own mistakes: nuts on the top side, and a strip under 3 mm wide beside the window. `makeable` passed that strip with "holes and strips wide enough".
- For heat, only the odd number gave it away. A line listing heat paths counted and left out would have shown it.

**3. Other confusing points**
- N0200 says the screws "go into nothing in the design", though a nut is listed on the same holes. Screw and nut are not matched up.
- The stick-on feet were judged as moulded parts, with a note about sink marks.
- The sheet doc describes adding a `stroke` for each bent side, but has no example of it, nor of a tab bent up out of a window.

**4. What I could not write**
- A direct "bend this edge up" or "bend a tab out of this plate". I worked out bend lines, overlaps and window sizes by hand.
- One hardware line for screw, both sheets and nut together.

**5. The most useful single change**
Make heat checks count radiation between parts, or refuse to pass when a very hot part faces another across a gap. A false pass on a 350 °C tool is the most dangerous result I saw.
