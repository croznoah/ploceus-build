# b01-hook

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should have said**
   - **Corner radii:** I wrote `r: [..]` for a path. E0323 said only "expected a length, got a list". It should add "for one radius per corner write `[x, y, z, r]`". The freeform doc does say this, but I hadn't read it first; the quick reference shows only `r: 18`.
   - **Sweep orientation:** my `rect(6, 10)` came out turned 90°. The doc says the outline's x is "the face's x where the path leaves the face straight out". It doesn't cover a path that starts in another direction, as mine did.
   - **Chamfering the sweep's ends:** E0904's fix talks about "the point inside that `spline(…)`", but I had written no spline. It should say that swept sides count as curved, and suggest an extruded polygon for a flat path.
   - **False stress peak:** the strength check failed at 1.17, with the peak at the edge of the `fixed` face. The fix said to make the hook "about 1.31× deeper". Thicker bars gave 0.90, 1.42 and 1.12. It should say "peak is at the edge of a support and may not be real", and suggest another way to hold the part.

2. **What would have shown them**
   - **Orientation:** the part's size line (6 mm in y, 64 mm tall) and the front view both showed it. My own check, `height >= 59.5`, passed at 64 mm because it had no upper limit.
   - **Stress:** the digest gave the peak's coordinates but didn't link them to the support. A stress picture with the held faces marked would have helped.

3. **Other confusing things**
   - W0751 reported 63° and 77° overhangs on sweep edges I had drawn at 45°. I switched to a polygon without finding out why.
   - One FEA skip said "check it without `fine: true` first", but I had never written `fine: true`.
   - The rail still got "let go where it is modelled, does not stay" after I marked it `fixed`.
   - E0640 says "`fixed` takes `on`", but the params section I read has no example of that.

4. **What I couldn't write**
   - I wanted to hold the hook at a small contact patch by position (`fixed … at` is refused). I got round it by holding the upper tip. I didn't try `rests` as the only support.
   - I'd have liked to give a flat centreline and a thickness and get a clean extruded bar. Instead I worked out 12 offset corners by hand.

5. **Most useful single change:** have the strength check recognise a peak at a support's edge, say so, and not advise thickening the part there. A documented way to model something hanging on a rail would go well with it.
