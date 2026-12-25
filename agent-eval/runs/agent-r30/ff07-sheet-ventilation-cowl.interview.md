# ff07-sheet-ventilation-cowl

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

- **Hood would not unfold.** The note said "it closes on itself: leave a gap where it is to be joined". It named no faces, and the gap was already there. The cause seems to be that the two mitred skirts lie in one plane. I redrew the corner without overlaps and also moved the front skirts out 0.05 mm. That offset is a workaround left in the design, and I didn't test the redraw without it. The message should name the loop of faces, or coplanar flanges should be treated as separate.
- **Spigot has no flat pattern.** The note said "1778 mm² of it does not follow from the rest over a whole bend". It should say whether tabs bent off a rolled tube are supported at all. The sheet doc never mentions rolled parts. I made the blank by hand, with a bend factor I inferred from the cheek's pattern.
- **False strength pass.** The normal run gave mirrored cheeks 1.02 and 3.09, and the 3.09 was reported as a plain pass. The fine run gave 1.05 and 1.12. The digest should warn when the mesh is too coarse, or when identical parts disagree.
- **Joined strength never ran.** First, `tight:` was refused because the screws go into a wall that isn't modelled. Without it, meshing the hood "ran out of time". I fell back to checking the cheeks alone. The docs should say whether rivets count as joints and how to handle wall screws and thin sheet.
- **`for … p in wall_screws` with `within`** gave "expected `)` … found `z`". My guess is that the record is pasted in as text. Looping over plain numbers worked.
- **`spin 22.5 repeat 8 around y`** turned each tab about its own axis. The docs do say so, but an example of offsetting a ring would help.

**2. What would have shown them**

- The first four-view render showed the misplaced tabs at once.
- The flat-pattern line showed both unfolding failures, but not where they were.
- For the false pass, only the difference between the two cheeks gave it away. A stress plot with the mesh size might help.

**3. Other confusing points**

- `makeable` passes while saying "no flat pattern". For bent sheet, that should be a warning.
- W0519 said "nothing gets through it (water, air, a cable)" about rivet holes.
- W0526 flagged an intentional mitre as a gap.
- Rivets took their position from where the hole's cut started, so they floated until I moved the start onto the face. I didn't see that documented.
- Wall screws are drawn floating in front of the holes.

**4. What I couldn't write**

- A bend or flange on a chosen edge, with automatic mitre and relief.
- A rolled tube with tabs that unfolds.
- Joined lists (`concat` doesn't exist).
- A round washer clamp area. I used a square of equal area.
- Coach screws, which aren't in the catalogue.

**5. The one change**

Add a sheet `flange` feature: pick an edge, length and angle, and get the bend, mitre, relief and flat pattern. Most of my hood work was building that by hand.
