# p06-led-grow

## Problems

A reviewer passed the design.

## Answer

1. **Problems I ran into**
   - **Parameter with a unit:** I wrote `heat {led_heat} W on led.les` and got "expected `:` after the coordinate name, found `}`". That reads the braces as a point and doesn't help. It should say: "a param with a unit is written `heat led_heat * 1 W on …`". I guessed that form. The heat docs I read only show literal numbers.
   - **Blind tapped holes:** my first version had M3 threads 6 mm deep in an 8 mm base. The build passed with "7 holes a drill makes". Nothing I saw mentioned the drill point or the extra depth a tap needs. I caught this myself and thickened the base. A note could say: "6 mm of thread needs about 8 mm of drilling plus the point; 1.3 mm is left".

2. **Would a view or digest line have shown it?**
   - **Syntax error:** no, nothing was built. Only the message could help.
   - **Tapped hole:** a section through the hole shows the thin floor, but not the drill point or tap run-out. The `min_wall` line gave 2 mm there, without the point. The `making:` note is the best place for it.

3. **Confusing or missing**
   - "raise max_cells for detail" doesn't say where or how to write it.
   - "walls 0.8 mm or more" sits beside a measured `min_wall` of 2 mm. It could be a limit or a measurement.
   - The visible part of the heat note didn't say whether the model accounts for a flat base with fins facing up. That matters without a fan. The line was cut off, and I didn't open `--detail`.
   - The quick reference omits `body.edges(along: z)`. I first guessed a wrong form, then wrote out four face pairs, and only saw the short form in the edges doc in that same call.

4. **What I couldn't do**
   - `ploceus hardware COB LED` found nothing, so I drew the LED by hand and guessed its thickness and light-emitting circle. A catalogue entry with hole spacing might also have settled the 23 mm question, which I had to leave with the user.
   - I didn't find a ready check that screw heads stay clear of the light-emitting area, so I worked that out by hand. I didn't search the docs for one.

5. **Most useful single change:** accept params directly in unit lines (`heat led_heat W`), or at least have the error give the exact working form. The same docs section should show one example with a param.
