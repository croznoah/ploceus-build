# y07-rhino

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Strength check skipped.** The message blamed the walls: "its walls are thin for its size; leaving small details out does not get it there: thicker walls would". But the same design with cosmetic threads solved in under a second (55,376 elements against about 138,000). It should say: "the modelled threads take most of the elements; solve with them cosmetic". I had to strip the threads in a scratch copy and take the check out of the design, so the saved file doesn't prove its strength.
- **W0751 (needs support).** The gently sloping cavity ceiling, 12 mm wide, was counted as needing support, although the digest says the printer spans 20 mm. The lid's own `real: true` thread also set it off. The suggested fix, "chamfer the edge under it", suits neither. I accepted both by judgement. The rhino's accept also covers the jaw, which does need support.
- **E0102.** "unexpected `,` after this feature" came from giving two positions, each with its own `along`. It should say that one `along` serves all positions, so use two features.
- **E0341 (outline crosses itself).** It named the points but not their coordinates. Those would have shown at once that my roof slope was too big for the narrow rump.

**2. What would have shown them**
- The section at `x=-12` showed the over-thick roof that was costing sand space. The digest only gave the cavity volume; a "thickest wall" line would help.
- No view shows the element count or its cause. The digest could list it per feature.

**3. Confusing or missing**
- Searching the skills for "low poly" and "facet" found nothing useful. The sculpt skill says to build animals from `ellipsoid` and `sphere`, the opposite of this request.
- The loft docs say `ruled: true` keeps "straight sides", but not that a side is only flat when its matching edges are parallel. I worked that out from geometry.
- `inspire` returned two cat designs, one of them a phone stand. Neither helped with a faceted body.

**4. What I couldn't write**
- A solid from points and triangular faces. I used octagon slices with 45° corners, so the facets are mostly four-sided bands, not irregular triangles.
- I found no way to say "filled with sand" and have the total weight checked. I didn't search the docs thoroughly for it. I worked out the 340 g and 0.55 kg by hand.

**5. The single most useful change**
Add a `polyhedron(points, faces)` shape, with a short low-poly animal example in the sculpt skill.
