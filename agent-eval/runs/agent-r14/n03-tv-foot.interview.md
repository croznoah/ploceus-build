# n03-tv-foot

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should have said**
- **Screws upside down.** I cut the screw holes from the top face, so the heads were drawn inside the TV. N0200 said the screws "go into nothing in the design (as screws into a wall should)", which sounds acceptable. It should say: "heads are at z 60, inside `tv`, pointing down; cut the holes on `channels.floor` to turn them."
- **Edge rounding, the biggest time sink.** Filleting every side edge worked but gave W0751 (needs support). Its fix, "chamfer the edge under it at 45 degrees", led nowhere: filleting only the upper edges and chamfering all the edges both failed with E0904. The chamfer's fix, "`rect(40, 40, r: 4)`", doesn't suit a polygon with splines. It should suggest what worked: extend the body below the base, fillet, then trim flat.
- **`hardware M4x{grip}`.** E0107 said it "needs a count like `x4`", but I had written `x2`. It should say the size can't contain a param.
- **`trim.top`.** I guessed the name; the face was `trim.opening`. E0514 listed the right names, so that was a quick fix.
- **My own mistakes.** I put a radius beside a spline, which the quick reference forbids. I also misplaced a brace and invented `into`. Those messages were clear.

**2. What would have shown it**
- The `--section x=-350` view showed the flipped screws at once. A digest line giving head position and direction would have too.
- W0751 and N0604 caught the overhang. No view would have predicted the E0904 failures.

**3. Other confusing points**
- N0305 said "`foot2` with `tv` on it falls over", though the TV stands on both feet. It judged one foot alone.
- `ploceus hardware M4 socket 35` found nothing, while `M4x35` did.
- The safety factor went 6.5, 4.33, 6.36 across nearly identical shapes, with no comment on whether the rounding or the mesh caused it.

**4. What I couldn't do**
- Round or chamfer only the upper edges of a spline outline.
- Tie screw length to a param.
- I found no way to state "this reference weighs 9 kg" in my brief search of the docs, so I sized a solid PLA stand-in to match.

**5. Most helpful single change**
Make fillets and chamfers work on part of an outline with sharp corners beside splines. Until then, put the "extend, fillet, trim" recipe in E0904 and W0751.

One caveat on the pass: my reading of "35 mm deep channel" is still a guess that no check can confirm.
