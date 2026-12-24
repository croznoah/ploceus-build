# g13-print-hinge-box

## Problems

A reviewer passed the design.

## Answer

The faults that reached a build were in the latch, and I fixed them before replying. One gap is still open: I never ran `check latched(lid.latch, box)`.

1. **Problems**
   - **Latch position:** I took `at` on `snap_hook` as the middle of the arm, but it is the front face, so the arm overhung its foot. W0516 said "joins the rest of `lid` only along an edge: about 0 mm wide". By the digest's coordinates about 0.9 mm overlapped, so that looks wrong. Its fix, "put it `on` that face", was no help because it already was. Better: "the arm overhangs `foot.top` by 0.9 mm at +y; `at` is the arm's front face". I only saw the snap-fit section as cut-off grep lines, so the docs may already say this.
   - **Latch strain:** my first limit of 0.02 was too loose, so 0.945% passed although PETG "allows 0.75% over and over". That deserves a warning for a latch.
   - **Latch motion:** the note said "moves freely, hits nothing", but my render at 179° shows the hook overlapping the ridge. The assembly doc promises "snaps past … passes through". I don't know why that line was missing.

2. **What would have shown them**
   - **Position:** the `latch` and `foot` y ranges in the digest, or a close-up section at x=0.
   - **Strain:** the text of the passing check.
   - **Snap:** only the section renders posed near 180°.

3. **Other confusing things**
   - `snap_strain(lid.latch) <= 0.007 (… is 0.00715` was marked pass. My limit was 0.0075, and the display cut it short.
   - The digest says the lid "holds 63.86 ml" of water, despite 67 holes through it.
   - "2.8 mm short of `body`" on `pivot_a` reads like a fault, but the pivot is correctly joined to `arms`.
   - The print-in-place hinge example "builds clean", but its round knuckles have steep undersides beside the webs. I added 45° undersides by judgement. The docs should say whether that is needed.
   - `latched` and `snap_strain` are missing from the quick reference's list of checks.

4. **What I couldn't write directly:** I found no ready-made print-in-place hinge or honeycomb fill. I worked out the knuckles, cones, sockets and hexagon rows by hand, though the language did allow all of it.

5. **Most useful single change:** a `print_hinge` shape that makes both halves, with cone pivots, gaps and 45° undersides. For existing features, I'd fix the motion note first, because "hits nothing" gives false confidence about a latch.
