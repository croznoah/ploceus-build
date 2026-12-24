# h01-wall-spacer

## Problems

A reviewer passed the design.

## Answer

1. **Problems:** there was one, a failed first build. I wrote `load 1000 N on spacer.body.top along -z`, and loads take `toward`. This was mostly my slip, because the quick reference shows `load 60 N on wheel.tyre.side toward +y`. But shapes use `along -z` for a direction, so the two are easy to mix up. E0110 was clear enough to fix it in one go, though its fix is a general list of load options. It should say: "write `toward -z` instead of `along -z`".

2. **Would a view have shown it?** No, nothing was built to render. The error line in the digest showed it straight away. The final renders and digest showed no faults.

3. **Confusing or misleading:**
   - N0604 says "lying on its -x side (`print: -x`) the layers run along it". For a squeezed disc that is poor advice: it would stand on its curved edge, and layers pressed together aren't the weak case. The note should tell squeezing from pulling, and not suggest a round side as the bed face.
   - N0600 says "pulls the layers apart at 1.09 MPa" on a part that is only being squeezed. This may come from the rigid `fixed` face, but the note doesn't explain it.
   - "Model oriented as used" conflicts with the simplest way to draw this part, lying flat. I modelled it flat and said so in a comment. The guidance could allow that for simple spacers and washers.
   - Some check lines were cut off at "[more: --detail all]", partway through the solver's caveats.
   - After the failed build, `render` printed the whole error again.

4. **What I couldn't do:** nothing blocked me. I would have liked a one-line way to say "M6 screw clamps this", with a typical clamp force. I picked 1000 N myself, and I didn't search the docs for such a feature, so it may exist.

5. **Most helpful single change:** accept `along` as another word for `toward` in load lines, or have E0110 give the corrected line. That would have avoided or shortened the only failed build.
