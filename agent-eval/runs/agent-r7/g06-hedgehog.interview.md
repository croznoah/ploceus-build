# g06-hedgehog

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the message should have said**
   - **Pencil colours (E0108):** I picked a colour from a list by index. The message, "`color` takes a filament colour or a hex colour in quotes", didn't say that expressions aren't allowed. It should say "must be written out, not computed" and show how to vary colour in a loop, if that's possible.
   - **`print: nose.bottom`:** it said "has no flat face `nose.bottom`", though part `nose` had a feature `nose` with a flat bottom. Renaming the feature to `ball` fixed it. I suspect a name clash between part and feature, but didn't isolate it. If so, the message should say that.
   - **Hole chamfers (E0520, E0904):** 4 of 15 failed on the curved back. One fix said "try a smaller size", which I didn't try. The other suggested `ruled: true` for a loft, but there was no loft. I dropped all the chamfers. A tested recipe for easing tilted holes in an ellipsoid would help.
   - **Neck fillet (E0904):** the fix was specific, but I left the crease because it suited the face.
   - **Overhang (W0751):** "chamfer the edge under it" doesn't suit a round socket roof. It should suggest a teardrop roof or say when a small span can bridge.

2. **What would have shown them**
   - The build errors showed the first four, and W0751 showed the overhang with its location.
   - The first studio render showed the snout looking like an open tube, which no digest line mentioned.

3. **Confusing or missing**
   - Studio renders left out the `reference` pencils without saying so, and here they are the spines.
   - "not built yet" can mean unsupported or skipped after another failure.
   - `check looks` accepts any `seen:` text. I wrote mine before viewing that build's render. I also called the face "front", but the tool's front view shows the animal's side.
   - My instructions list `ploceus inspire` without its required `out.png`, so my call only printed the usage text.
   - Fifteen near-identical pencil entries cluttered the digest.

4. **What I couldn't do**
   - Colour the pencils from a list, show them in a studio render without editing a copy, or chamfer every hole in one line.
   - Tilting holes two ways at once meant writing out the trigonometry. A "fan from this point" placement would replace it.

5. **Most useful single change:** show reference parts in studio renders, or add a flag for it and print a line when they are hidden.
