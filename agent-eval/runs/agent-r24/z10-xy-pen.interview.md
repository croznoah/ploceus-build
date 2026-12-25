# z10-xy-pen

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **`part x_brg[1]` outside a `for` (E0101).** The prompt says "`blade[3]` names one", so I assumed I could declare one that way. The error and its fix were clear. The docs should say "an index is only declared inside a `for`".
- **`depth 7` after `along` (E0106), and `through wall` with free placement (E0540).** Both were my slips, and both messages were good. E0540's text about `along` with `through wall` was already in the errors doc.
- **`for … { x_brg[i] with carriage }` (E0102).** This was only fallout from the failed `x_brg` parts, but it was reported as a syntax error: "unexpected `[` after this assembly line". It should say "`x_brg` was not built, see the error above".
- **`cut hole … at {z: 0} through` without `along` cut nothing (W0510).** The placement doc says that with `through` it removes "everything above and below it". Either that is wrong for a `hole`, or something else was going on. I added `along +z` and moved the start point in the same edit, so I don't know which one fixed it. The warning said only "`bores` does not change the part". It should give the span it tried to cut and the direction.
- **Post deflection of 1.99 mm.** This was my load model: I had left out the rods that hold the posts apart. The fix line said to make the post "1.88× deeper". It could also have said "`x_rod1` and `x_rod2` sit in this part; if they brace it, add `rests`".
- **Y motor locked in (W0577).** This was my design error, and the message was excellent: it gave the distance and the face that stopped it.

**2. Would a view or digest line have shown it?**
- Clamp screws came up through the middle of the drawing surface. No warning mentioned it, and I only noticed in the `x=0` section. The digest did say "`holder` sits over 2 of 2", but as a note about driver access.
- The digest or the motion notes showed the other problems.
- The studio render leaves out the reference parts, so motors, rods and belts were missing from the best-looking view. I saw no message saying so.

**3. Other confusing things**
- W0544 said the paper "sits in `bed` with its top only 1 mm above the rim". The bed has no rim, only 0.4 mm corner marks, so this looks like a false alarm.
- `std.sg90()` draws its output as a block as wide as the body, and its ears 10 mm thick. It does note that it is an outline, but I could not design a horn or mount around it, so I drew my own from memory.
- "`carriage` ranges -0 mm to 0 mm" is noise.
- The render header lists every part in capitals and takes up much of the image.
- Searching "smooth rod 8", "linear shaft" and "rubber feet" found nothing, with no suggestion to use a plain `cylinder`.

**4. What I could not write**
- A belt around two pulleys as one feature. I built each from boxes and cylinders, and its length is not calculated.
- A motor turning a pulley that pulls a carriage by belt. I had to write `follows carriage ratio 9`, which runs backwards from the real drive.
- The idler bolts through a slot. I did not try placing them there; I listed them as quoted text, so their length and fit are unchecked.

**5. The one change that would help most**
A `belt` feature: give it the pulleys, idler and clamp, and it draws the loop, reports the length to buy, drives the slide and checks clearance. For this kind of machine it would replace the most hand-worked geometry.
