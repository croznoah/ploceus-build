# z03-spacer-tube

## Problems

A reviewer passed the design.

## Answer

1. **Problems, in order**
   - **Load case in a loop:** I wrote `loadcase clamp[i] {` inside a `for`. The error was "expected `{` to start the load case, found `[`", with no fix line. It should say: "a load case name takes no number; write one per part, e.g. `loadcase clamp_a`". The quick reference says repeats work "at the top level" but not which statements can take `[i]`. I hadn't opened the `params` topic, so it may be covered there.
   - **Name clash:** I named a param and a feature both `bore`. That was my slip, and E0205 was clear. The E0310 after it was only a knock-on and could be folded into the first. The quick reference could say that params and features can't share a name.
   - **Safety factor:** this was the unclear one. The tube is in plain compression, yet the result said "by beam bending" and also "too stubby for beam theory". The fix, "deeper in the direction it bends… or add a rib along it", makes no sense for a spacer. By hand, 27 kN over the 179.7 mm² end face is about 150 MPa, or a factor of about 1.56 in S235. The tool gave 1.34 and 1.18, and I can't explain why the longer tube came out that much worse. I changed to S355 on those numbers without doing this sum, so the change may not have been needed. My reply should have said so.

2. **Would a view have shown it?** No render would have helped with any of these. The digest did print the load and the face area ("227.6 mm²", then "179.7 mm²"). A line such as "average compression 150 MPa" beside them would have exposed the doubtful factor.

3. **Also confusing**
   - `material steel` silently means S235. The part line says only "steel", and the grade appears further down in the notes.
   - Each `render` prints the build errors and failed checks again, so one mistake appeared three times in one call.

4. **What I couldn't write:** a numbered load case in the same loop as its part. I also know of no check for plain clamping, such as average stress on a face, but I didn't search the docs for one.

5. **Most useful single change:** make `safety_factor` recognise a short part in pure compression, report force over area, and drop the bending and rib advice there.
