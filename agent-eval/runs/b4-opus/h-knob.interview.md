# h-knob

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what I assumed at the time**
   - **Which side the D-flat faced.** The shapes skill says "The flat is on the face's +y side", so I drew the reference shaft with its flat on +y. Because the hole was cut into `body.bottom`, the flat actually landed on −y, and the build warned that the shaft and knob overlapped. I hadn't considered that "+y of the face" might be flipped on a bottom face. I fixed it by moving the reference shaft's flat to −y; I didn't turn the bore with `spin`.
   - **The bottom chamfer.** I added it last and assumed it would be simple. It failed with E0904. I hadn't thought about the grooves cutting the bottom outline into many short arcs.
   - **Fillet order.** I rounded the top edge *before* cutting the grooves, even though the docs say "Round last". I was worried that a later fillet would also round every groove's rim. I didn't try `edges(body.top, body)` after the grooves, which might have worked. As a result the grooves cut through the rounded top edge.
   - **Skipping ploceus-edges.** I didn't load it, although the instructions say "Read `ploceus-edges` before your first fillet". That was my mistake.
   - **Groove circle diameter.** I set it to 34.4 instead of 35 because I guessed that points on the very edge might be rejected (E0519). I never tested that guess.
   - **Shaft flat size.** I assumed 4.6 mm without a source and told you to measure it.

2. **Whether I saw them**
   - The D-flat: yes. The bore's digest line `y -1.7..3.1` made it obvious.
   - The chamfer: yes, from the warning.
   - The grooves breaking the fillet: barely. The renders show it, but I accepted it without checking that this was what I wanted.

3. **What was confusing or missing**
   - **"The flat is on the face's +y side"** doesn't say what +y means on a bottom face, which is mirrored.
   - **The E0904 text**, "an edge that ends where two rounded edges meet at a sharp corner", didn't match my case. The edge I chose was the bottom outline after the groove cuts. Its suggested fix, "round the upright edges of a box first", doesn't apply to a cylinder.
   - **The reference flat cut's extent** was shown as `y -1.6..-1.6`, a range of zero width. That's a confusing way to show where a cut landed.
   - **Build time.** The prompt says builds take "milliseconds"; each one took about 15 s.
   - **Grip ridges.** No doc gives a direct way to make them. I used holes cut through on a circle of points, and had to work out for myself whether points near the edge would count as being on the face.

4. **The one change that would have helped most:** in the shapes doc, say clearly how directions map onto a bottom face (for example, "on a bottom face, +y stays +y and x is mirrored"). Better still, let the bore take a world direction for its flat, such as `flat_toward: -y`.
