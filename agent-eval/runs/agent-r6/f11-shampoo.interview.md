# f11-shampoo

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Mirrored lip landed beyond the cup, leaving two solids.** The quick reference shows `mirror y` but not what it mirrors about. It should say "about the middle of the body, not world y=0", if that is the rule; I inferred it from the result.
- **Strength runs often didn't finish.** One skip said "fails the same way on every build". Later, a build skipped the check, but the render straight after solved the same file with 102,144 tetrahedra. The tilt case never solved on the full model, so I tested a simplified copy and removed that case from the file. The message should name the features to simplify and offer a coarse answer with an error range.
- **Safety factor of 1.21.** The peak was at the corner of my `fixed … within` patch, so I judged it unreliable. The tool should say "peak is at the edge of a support".
- **`load 2.5 mm on holder.lip_a` gave 1.446 kN and 601 MPa.** I think it moved all the lip's faces rigidly, and my `fixed holder.cup` probably also held faces merged with the clip. The docs should explain both.
- **Missing sleeve stops and lead-in funnel.** These were my design errors, not the docs'.

2. **What showed them**
- The digest's "2 SEPARATE SOLIDS" and the lips' y range showed the mirror fault clearly.
- The top section at z=12 showed the missing funnel and stops. I spotted the funnel first and the stops only later. No digest line mentioned either.

3. **Other confusion**
- In sections, the sleeve was partly red and partly speckled white, like a gap. `probe` said it was solid there.
- Scratch `.weave` files in `t/` were saved into the design folder, so I had to delete them.
- My search of the docs for "TPU" found nothing, though the material works.

4. **What I couldn't do**
- I found no direct check for a C-clip snapping over a rail: push-on force, strain and pull-off. `snap_strain` is described for `snap_hook` only.
- I found no slip check that counts a squeezed soft sleeve. `moves` takes `friction:`, but I didn't try it, so slip resistance rests on my hand calculation and an assumed friction value.

5. **Most useful single change**
Add a clip-on-rail check that takes the rail, sleeve friction and load, and reports slip margin, snap force and strain.
