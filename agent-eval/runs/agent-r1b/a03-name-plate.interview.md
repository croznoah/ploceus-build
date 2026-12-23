# a03-name-plate

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Face name:** I wrote `body.side(-y)` for the leaning front and got E0514, "`body` has no face `side(-y)`". Its fix was "did you mean `body.side(-z)` (tried: it builds)?". That is the underside, so following it would have put the name on the bottom. It should list the polygon's sides with their directions, e.g. "side(5) faces -y, tilted 20° toward +z". I got `side(5)` by counting outline points.
   - **Fillet list:** I separated edge sets with commas and got E0101. The fix, "several values go in a list", was clear and worked. The quick reference has no example of this.
   - **Name too wide:** at size 21 bold, the text was 179 mm wide on a 180 mm plate. Only my own width check failed; no built-in warning appeared. It should say "text comes within 0.4 mm of the face edge; size 18 leaves 13 mm".

2. **Would a view or digest line have shown it?**
   - **Width:** yes, the front view and the `name` line's x range (-89.56..89.56) both showed it.
   - **Face:** the digest gives a face's direction only after a feature is on it. Listing the faces on the `body` line would have helped.

3. **Other confusing points**
   - **`looks` / `seen:`:** I wrote the `seen:` text in the same command that made the final render, so before seeing that picture. It did match afterwards, but W0553 cleared anyway. The digest does say "visual match unverified".
   - **Support:** the 1.6 mm letter undersides are reported as "needs support", with no mention of how small the ledge is. My advice that they usually print acceptably was my judgement, not a tool result.
   - **`min_wall`:** it reported 31 mm on this solid wedge, which says nothing about letter stroke width.

4. **What I couldn't do:** I wanted the letters in a contrasting colour. I searched three docs for "color" and got no matches, so I left it to paint or the slicer. I didn't try a separate letters part, so I can't say the language prevents it.

5. **Most useful single change:** have E0514 list the available faces with their directions, and suggest the one closest to the direction asked for, not just one that builds.
