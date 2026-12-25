# u07-frog

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should have said**
   - **Lip rounding:** `fillet edges(mouth, head) 1.5` failed with E0520: "two faces lie almost on each other here: move one shape at least 0.01 mm". That was unclear, because the failing face was `lips.tool2`, which the fillet made, not a shape of mine. It should say that the fillet itself failed, on which edge, and what else to try.
   - **Lip chamfer:** I tried this next and got E0904: "a fillet runs on across here". The fillet had just failed on those same edges, so the advice went in a circle. I didn't try its other suggestion, separate chamfers, and left the lips sharp.
   - **Brow rounding:** E0904 explained this one well: the crease crossed a seam between "pieces of head.side". The sculpt skill says to "join one, round the join", but doesn't mention that ellipsoids have hidden seams that can block this.
   - **Smile end:** I put a 4 mm sphere at the end of a 4 mm groove. One side failed and its mirror image built with a sliver. The hint about equal sizes was right, and the choice was mine.

2. **What would have shown them**
   - My first mouth looked like a frown. Only the front render showed it; no digest line did.
   - No view I used pointed out the ellipsoid seams as a fillet risk. The engineering view does draw lines on the head that look like them.
   - The build errors were what showed the fillet failures.

3. **Other confusing things**
   - The studio render left out the `reference` cards, and I saw no message about it. I made a scratch copy with the cards as a real part to judge the look.
   - W0670 kept reporting "827.59 g of solid PLA" after I had set `infill: 15`. It gave the 15% figure too, but still warned.
   - W0751 suggested 45-degree chamfers, which is little help for a sculpted figure.
   - `ploceus inspire frog` printed only a usage line, because it also needs an output file. My instructions list the command without its arguments.
   - The digest gave lines to water basins and outline hulls, while feature tables were cut for length.

4. **What I wanted but couldn't do**
   - Round the lips, and blend the brows into the head.
   - Show the reference cards in a studio render.

5. **Most helpful single change**
   - Make fillets work reliably where ellipsoids meet or are cut. For figures that matters most. Until then, the error should name a fallback that has been tried on that edge.
