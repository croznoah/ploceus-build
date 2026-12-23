# b12-chess-knight

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **First head (crossed outlines), W0524:** `fillet outside` left 19 edges sharp. The fix talks about "edges along the sides of a loft or sweep", but mine came from `intersect`ed `polygon`/`spline` outlines. It should say: "edges where two curved extrusions cross can't be rounded; use a loft with rounded outlines". The freeform doc should say so too. I hadn't read the edges doc.
- **Nose fillet, E0904:** the mouth cut had broken the edge. The message named both features but not the fix that worked: "put this fillet before `mouth`". "Round last" in the instructions points the other way.
- **Mane fillet, E0904:** it blamed the corner with `base`. I assumed the sharp corners between lobes would fail too and gave up without testing. It should list every blocking corner.
- **W0518:** "covers part of the opening of `plan`" was a false alarm, as `plan` was an `intersect`, not an opening.
- **W0751:** it flagged "45 deg from upright (45 prints)", which contradicts itself. Show decimals or add a tolerance.

**2. What showed them**
- The first four-view studio render showed the facets, and W0524 listed the edges.
- W0530 caught the 0.18 mm lip, and the zoomed render showed it clearly.
- The digest's "1 mm³" removed by `soft` was a clue that the fillet did almost nothing.

**3. Confusing or missing**
- View grids have no labels. My knight faces +x, so its face is in `right` and its profile in `front`. My `looks` text uses "front" and "side" the ordinary way, so it doesn't match those view names.
- `seen:` is only my word. I wrote it from the previous render, before viewing that version, and nothing caught that.
- The instructions list `ploceus inspire` without its required output file, so my call only printed the usage text.
- I guessed which way a loft's local x and y point with `along +x`. The freeform doc doesn't say; I didn't check the placement doc.

**4. What I couldn't do**
- Round the crossed outlines of the first head.
- I also wanted a soft blend where the head, neck and ears meet, but didn't try one.

**5. Most useful change**
Make fillets work across sharp corners between curved faces. Until then, have the error name the feature that broke the edge and suggest moving the fillet before it.
