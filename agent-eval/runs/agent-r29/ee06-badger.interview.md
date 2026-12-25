# ee06-badger

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**

- **Multicolour printing isn't covered.** I searched the skills for "multicolor", "inlay" and "3mf" and found no recipe for one object in several colours. The docs should say: build the shape in one part, use `cut fit(other, 0)` in the next, and export in assembled positions.
- **3MF export separates the colours.** The log says "laid out on the 220 x 220 x 250 mm bed in print pose". It doesn't warn that parts sharing faces were pulled apart. `--as-modelled` fixes this, but I only found it in `ploceus docs printing`, not in the command help I read. I didn't know whether the app's Export menu offers it, so I recommended STEP.
- **W0577 assumes a mechanism.** It says to "keep every gap between them at least 0.3 mm", which is wrong for fused colours. It should offer "meant to fuse: accept this".
- **"NOT FINISHED" gave advice that didn't help.** "Run the same build again first... the rest goes on from there" got me no further: overlaps were worked out again, and it stopped at the same step. It should name the slow pair of parts and the shared curved faces.
- **`fit(black, 0.02)` ran out of memory** with a raw allocation error instead of a Ploceus message.
- **The path bend error (E0520) took three tries.** It gave the radius at one point, but not a path that would work. A `path` with `r: 21` fixed it.

**2. What would have shown it**

- **Export:** a picture of the plate, or a line such as "4 touching parts were separated".
- **Slow checks:** time per pair of parts. I had to build pairs separately to find out.
- **Bad joins:** the ordinary top view showed the open neck and tail ends clearly. No digest line I read pointed to them.

**3. Other confusing points**

- An all-`reference` design gives "nothing to render". With one made part added, studio style silently left the reference parts out.
- "What holds the moving parts" ran on a design with no moving parts.
- `blend a to b` is documented for "a head on a neck", but both of my body blends were refused (E0904).
- My own STEP file, imported back as one part, gave E0598: faces overlapping by 0.04 mm. I took that as tolerance and didn't tell the user. I also never tested the STEP file in a slicer.

**4. What I wanted but couldn't do**

- Split one finished shape into colour regions.
- Join several shapes into one named tool, then cut or intersect with it.
- Render without running the checks.
- Smoothly blend several rounded forms.

**5. The one change that would help most**

Add colour regions within a part, for example `color "jet black" in stripes`, exported as one 3MF object with several assembled parts. That would remove the zero-gap cuts, the locking warnings, most of the slow checks and the export trap.
