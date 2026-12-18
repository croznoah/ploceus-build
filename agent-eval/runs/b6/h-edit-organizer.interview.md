# h-edit-organizer

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what led to them**
   - **Phone slot face.** I wrote `on front.top` and assumed "top" meant upward. The skill says a feature's `top` is the end away from the face it grew from, and I knew that. I didn't apply it to a block grown sideways out of `-y`. I didn't think of the alternative (`front.side(+z)`) until the build rejected it.
   - **Fillet selection.** I first used `front.edges` without noticing that it includes the slot's rim. The build refused that, so I guessed `front.side(-y)`, which was also wrong. After that I used `body.edges`, which pulled in the rims of the compartment openings. The digest said "8 along side_cells, 4 along mid_cell" and I accepted it as a bonus. I did not mean to round the rims of the 2 mm walls.
   - **Phone fit.** I wrote "fits a phone up to about 85 mm wide" from memory and never made a `reference` phone. My own workflow says a fit counts as checked only when a reference part shows it. I also never probed the slot.
   - **A wrong wall figure.** I wrote "about 2.75 mm toward the pen compartments". The slot edge is 2.75 mm from the ledge's back face, and there is a 2 mm body wall beyond that, so the real figure is about 4.75 mm. I misread the coordinates and didn't recompute.
   - **Comments not updated.** I didn't update the requirements comments at the top of `design.panda` for the phone slot or the rounding.
   - **Thin rim.** I called the rim "soft tops" without a section. A 1.5 mm radius on both sides of a 2 mm wall leaves almost no flat top, and the part lost 0.09 mm of height.

2. **Did I see them?** The face error and the fillet refusal came from the build. The extra rim fillets and the 89.914 mm height were both in the digest, and I didn't question them. A section through a wall top would have shown the knife edge. The missing phone check would have been obvious if the digest had flagged that no reference part exists for a design with a "phone" feature.

3. **Confusing points**
   - The error text "`toward` points straight out of the face it is placed on (that face faces -y)" doesn't say that `front.top` itself faces -y.
   - `E0904` is printed as `warning[E0904]` but the fillet was not built, so the label understates it.
   - `front.edges` silently includes the slot rim. The skill does warn that a face's `.edges` includes rims, but not for an added block.

4. **The single most helpful change:** have the digest print the direction each face faces. For example, `front.top → faces -y, front.side(+z) → up`. That would have prevented the `front.top` mistake and made the fillet selection easier.
