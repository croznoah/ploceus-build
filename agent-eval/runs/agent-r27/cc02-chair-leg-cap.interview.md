# cc02-chair-leg-cap

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Strength result jumped.** `safety_factor(cap)` went from 1.25 to 0.647 after I added a small root fillet, lifted the ribs off the foot and thickened the plug floor. The peak moved to the rim of the fixed bottom, "at a face that is held". That looks to me like an artefact of the rigid support, but I didn't prove it. The message should say when a peak at a held edge may not be real, and give the stress away from it.
   - **Wrong kind of fix.** For a squashed rubber pad it said "make `cap` about 1.53× deeper in the direction it bends" and "print it on its side". It should recognise compression and suggest more bearing area or a thinner pad.
   - **Two yields.** The materials list says TPU is 8.0 MPa, but the FEA used about 4.6 "in the peak's direction". My rim-pressure check used 8, so its pass at 5.4 MPa is weaker evidence than it looks. The list should show both values.
   - **Name clash (E0205).** My mistake, and the message was clear.

2. **Would a view have shown it?** A stress plot on a section would have helped with the first two. The loads digest did show the load spread over all of `foot.top` (288.2 mm²), while the tube rim covers only 111 mm².

3. **Other confusion**
   - "fine FEA: the quick one could not answer" doesn't say why, or whether results from the two can be compared. I was comparing variants across both.
   - The note about 2.1 ml of standing water is noise for a plug inside a tube.

4. **What I couldn't write.** I found no way to load only the tube's footprint on a face. `within` takes a stretch, not a ring. I used a scratch copy with a steel leg instead. There the cap scored 1.49 against my 1.5 limit, a narrow fail. I told you "about 1.5", and should have said it missed, and that this check isn't in `design.weave`. The 0.5 mm squash came from the even-load model, not the tube model.

5. **Best single change.** Allow a load through a touching part's real contact area, such as `load 600 N on cap.foot.top under leg`, with results that flag peaks at held edges.
