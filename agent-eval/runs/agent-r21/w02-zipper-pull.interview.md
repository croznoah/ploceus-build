# w02-zipper-pull

## Problems

A reviewer passed the design.

## Answer

I didn't open any topic docs, only the quick reference in my instructions, so some of this may be covered there.

**1. Problems**
- **Wrong face name (E0641).** I wrote `pull.hole.bore` for a hole made with `cut cylinder`. The reference says "a hole's wall `.bore`, a cylinder's `.side`", which is ambiguous for a cut cylinder. It should say "`.bore` only for `hole(...)`; a cut cylinder's wall is `.side`", or accept both. The error listed the right name, so the fix was quick.
- **Sliver after rounding (W0598).** I had drawn the ring's outline as a spline through points on a circle. The message named the faces, but its fix ("give them the same value… or move one 0.05 mm") didn't suit a spline. It could say "this outline is a spline; use a cylinder plus a neck, and fillet the join". I guessed at the cause and rebuilt it that way, which cleared the warning.
- **Chamfer on the cord slot (E0904).** All four edges of a rectangular opening failed. The suggested fix, chamfering only two, would have left sharp edges against the cord. It could add "or use a rounded `slot`", which is what worked.
- **Bottom fillet needing support.** N0604 explained this well. The reference could say up front: "chamfer the bed side, fillet the top".

**2. What would have shown them**
- The digest already showed the support area and the sliver. It also gave the width as 44.015 mm instead of 44, a small clue that the spline wasn't a true circle.
- No view would have shown the face name error. The render without the chamfer did show the square slot mouth.
- N0101 pointed out that nothing was modelled in the pocket. I never modelled the knot or cord, so their fit is my estimate. I should have told you that in my reply.

**3. Other confusing points**
- PETG yield "in the peak's direction" was 45 MPa in one build and 37.4 in the next. I can see that it depends on direction, but the safety factor rose from 9.38 to 10.9 after a small slot change, with no explanation of how much came from the slot and how much from the mesh or the held face.
- "stopped refining" doesn't say whether the result can still be trusted.
- `render` repeats the errors `build` has just printed.

**4. What I couldn't write**
- A chamfer round all four edges of a rectangular opening.
- I also wanted a tangent arc in an outline and a simple cord-and-knot reference part. I didn't search for either, so they may exist.

**5. Most useful single change**
Make chamfers and fillets work round a complete rectangular opening. Until then, have E0904 suggest a rounded slot.
