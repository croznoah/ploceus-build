# h14-crank-fan

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Ribs 1.6 mm short of the ring (my arithmetic).** Nothing reported it. The body was still one solid, so `single_solid` passed. `W0526` ("`boss` stops 2.91 mm short of `lugs`") did fire for the cover, but I saw no such warning for `body.ribs`. It should say: "`ribs` stops 1.6 mm short of `ring`".
- **Strength failure.** It first said "make `body` about 1.63× deeper… or add a rib along it". The useful clue, 49.2 mm of deflection, was only in a separate `N0600` note. The FAIL line should include the deflection and say which section is bending.
- **`cut pocket(inset: 2.5)` on a tapered outline with rounded corners.** `W0523` says a pocket "goes straight down from its face's outline, so where the sides lean in it cuts through them". My sides didn't lean along the depth; the outline itself tapered. I guessed that the inset wasn't following the outline and drew the inner one by hand. The message should say what shape the pocket took.
- **`tip_angle(body)` gave 6.5°.** I think it tipped the body on its own base and ignored the feet, but the line doesn't say. I dropped the check and estimated by hand. It should name the parts and the footprint it used.
- **`box(x:, y:, z:)` with `spin 45`** was refused (`E0329`). The fix line was clear, but the quick reference should mention the limit.
- **`W0527`, "only 0.86 mm of material is left".** I couldn't tell which edge it measured to. It should name the other feature.

**2. Would a view or digest line have shown it?**
- Rib gap: a front view zoomed to the top of the rib should have. I didn't make one, and at normal size I missed it.
- Weak frame: yes, the deflection in `N0600`.
- Bad pocket: a section at about z=99 probably would. The thin-wall warning did point to it.

**3. Confusing or missing**
- "nothing stops it at 0° or 90°" for the feet: the stop screws are declared as hardware, but the note doesn't say that hardware isn't counted as a stop.
- `hardware M3x12 socket x2 at body.stops`: "length not checked (`body.stops` is a plain d2.6 hole…; cut it `hole(M3 tap)`". After I did that, it said "`body.stops` is the hole it threads into". The first fix just led to a second message.
- The section at x=58 drew that screw without its 3 mm of exposed shank. I found no way to say "left proud".
- `skip safety_factor(body)`: FEA ran out of time because "the machine was busy". It ran on the next build.
- `ploceus search fan` found nothing, and `inspire "hand fan propeller"` returned two phone stands. "No match" would be better.
- Builds print a lot of notes even when I only need the failures.

**4. What I couldn't write**
- A screw that stands proud and acts as a stop.
- A folded-size check for the whole assembly. I worked out the 57 mm by hand and didn't look for a way to check it.
- An airflow or cranking-effort check for a printed fan. I found `airflow(case)` for vents and `drive_torque` for load cases, but nothing for blades.

**5. The single most useful change**
Warn whenever an added feature ends within about 3 mm of another feature of the same part without touching it, even if the part is still one solid. That was the most serious fault here, and only the strength check exposed it, indirectly.
