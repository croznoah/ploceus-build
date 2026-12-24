# n11-heat-ssr

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what should have been said**
- **Custom paste material (E0108, then E0101).** The sims doc says "give it `material copper_board from g10 { conductivity: 10 W/m/K }`". I read that as part of the `part` line, but it is a line of its own at the top level. The E0108 fix listed part modifiers and never mentioned this. It should say: "define it on its own line above the part, then write `part paste material thermal_paste {`".
- **Temperature limit with arithmetic (check skipped).** I wrote `(80 - paste_drop) * 1 degC` and got "compare it with a temperature (degC)". It should say why that expression isn't a temperature and show a form that works, perhaps `80 degC - 0.7 K`. I didn't try that form; I hard-coded 77 degC instead.
- **Paste left out of the heat solve.** The doc says "a pad or paste is a part of its own", but the solver dropped my 0.1 mm film as thinner than a cell. The doc should state that limit, and the solver should treat thin films as a joint resistance. I worked out the paste's temperature drop by hand.

**2. Would a view or digest line have shown it?**
- The digest did show the skipped check and the dropped paste. The paste note came near the end, while the temperature check simply said `pass`. That line should say "paste not included".
- No render would have helped with any of the three. I didn't try a temperature picture or look for one.

**3. Other confusing or missing things**
- The solver reported walls "8.3 mm apart", but the real gap is 7.7 mm. 8.3 is four 2.07 mm cells, so I suspect rounding to the grid. The digest should warn about that, because fin gaps matter here.
- The "bare metal" assumption was cut off behind `[more: --detail all]`. It affects the answer, so it belongs in the short line.
- "fine FEA of `sink` … gave no result", followed by a second run of 11.7 s, was unclear. The final safety factor was 2756, so a simple estimate would have been enough.

**4. What I couldn't write**
- An anodised or painted finish. The doc says it "sheds more", but I found no emissivity setting in the material properties listed. I estimated its effect by hand.
- A contact resistance for the joint between relay and sink; I found no line for one.
- A catalogue relay: `solid state relay` found nothing, so I assumed the hole spacing.

**5. The most useful single change**
Let heat designs state surface finish and joint resistance directly, for example `finish: anodised` and `joint relay_base, sink 0.3 K/W`. Add a worked example of a finned, fan-free heatsink that uses both.
