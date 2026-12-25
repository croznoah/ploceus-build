# v07-hummingbird

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Hidden cuts:** I cut feather lines into the wing's underside, then added the coverts from the same base plane, which filled part of them back in. Nothing warned me. The digest still said `covert_edge … −7.9 mm³`. It should say something like "`coverts` fills 60% of `covert_edge`, cut earlier; move the cut after it".
- **`cut fit(stand, …)`:** it failed with "could not offset the faces: the faces at the corner (57.432, -0.55, 28.811) no longer meet once moved". The fix, "shell the main shape first", is about shells, and I had no shell. That corner was at a leaf, far from either socket. It should name the feature and suggest a simple socket cut, or offset only the faces near the receiving part.
- **`grow:` on a spline outline:** the error was clear, but came late. The params doc shows `grow:` for named outlines without saying there that splines are refused.
- **Loft on a path:** "the path bends tighter near…" was accurate and useful. The freeform doc could add a body-shaped example with a safe bend radius.
- **`tip_angle(base, with: a, b, …)`:** this was my syntax error. It was only reported as a `skip` that said "`tip_angle` measures one part". The message did show the list form, but this should be an error.
- **Rump crease:** a path arc meeting a straight run left a visible line on the body. I saw no warning.

2. **What would have shown them**
- A bottom view of `wing_l` showed the missing line, and a zoomed studio view showed the crease. The small whole-model views hid both.
- The ragged throat edge also needed a zoomed view, though `W0530` and the failed `single_solid` check pointed to it.

3. **Confusing or missing**
- The placement doc says `along` takes any vector, but I found no statement of where the outline's x and y then point. I built a test plate and worked it out.
- `W0530` reported "0 mm thick" for tiny slivers between engraved marks on a solid body. "Make it 1.2 mm or more" doesn't fit there; "move or drop this mark" would. It came back at a new spot after several fixes.
- `W0514` called the scale marks "in the air". That was right and helpful.
- My prompt listed `ploceus inspire "words" refs.png`. I left out the picture name and got only a usage line, then didn't retry.

4. **What I couldn't write**
- A mirrored part. I wrote both wings and both body halves out twice, with signs flipped. I found `mirror` for features, not for whole parts, though I only searched the docs by keyword.
- Engraving at an even depth on a lofted body. I got it by cutting a slightly fatter copy before adding the real body.
- An assembly-order check. I tested sliding the flower over the bill in a separate file, with its shape copied by hand.

5. **Most helpful single change:** add `part wing_r = mirror wing_l across y`, swapping the print side too. It would have removed about a third of the part code and the sign juggling. A close second is the warning for cuts that are later filled in.
