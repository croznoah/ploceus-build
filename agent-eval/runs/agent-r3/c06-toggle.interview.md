# c06-toggle

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**

- **Link with open eyes.** I wrote `stroke([cx, cz], [dx, dz], w: 15, round: true)` and expected round ends beyond the pins. The body ended at the pin centres, so both bores were half open. The reference says only "`round: true` its ends". It should say whether the length includes the round ends: "the ends stop at the points; extend them by w/2 to put an eye round a pin". The build gave no warning about it. It should say: "`link.bore_c` breaks out of the side of `link`: only half its wall is left".
- **Link strength advice.** The failed check said "make `link` about 1.17× deeper", which was the wrong cause. It should have mentioned the open bore.
- **Hinge range on a moving part.** I wrote `range [0, 94]` meaning the handle's angle to the table, but it is relative to the arm. The docs should say "with `on <part>`, the range is relative to that part". The note does say "`handle on arm` moves 0° to 94°", but the handle's angle to the ground would help too.
- **Frame strength skipped.** The message suggested "a larger radius there (wider facets), or a chamfer" for the pin bores, whose size is fixed by the rod. `fine: true` did not help either. I had to make a simplified copy by hand.
- **`base.top.outer_edges` (E0308).** I guessed the name. The error said it does not exist but did not list what does.
- **Handle print warning (W0750).** The first fix was `print: -x`, standing the handle on end. The useful advice, cutting a flat, was in the next warning.

**2. What would have shown it**

- **Link:** the `y=0` section showed it, though I noticed it only after the strength check failed. The digest also had it: the link was 15.7 mm tall for pins 16 mm apart, and its line lacked "2 holes or loops through". `--part link` would have shown it at once.
- **Range:** the posed front view showed the handle well short of upright.
- **Ears hitting the frame:** W0720 caught this well, with angle, depth and place.

**3. Other confusing or missing things**

- W0720 says "`arm` runs into `work`", but the contact was probably the pad, which rides with the arm. The point it gave, (78.1, 0, 17.8), is at the pad's edge. It should name the pad, and I had to accept a warning on `arm` when the pad is marked `soft`.
- "locked together" (W0577) came from modelling the screw and its nuts as one reference part. The fix proposed notching the arm. It should suggest making the nuts a separate part.
- The `loft` docs I read did not say which way a section's second number points after `along -x`. I guessed it.
- My broad `grep` of the assembly doc printed far more than I needed. A short toggle or over-centre example would have saved that.

**4. What I could not write**

- A symmetry support for a half model: `rests` only pushes and `fixed` is too stiff.
- A simplified shape used only for the strength check.
- As far as I found, a direct check that the clamp stays locked under load. I relied on geometry and the "turns back at 0.2°" note. I saw `holds_at` in the docs but did not try it.

**5. The one change**

Warn whenever a hole meant for a pin breaks out through the side of its part, and say how much wall is left. That was the most serious fault here, and `single_solid` and the default build did not flag it.
