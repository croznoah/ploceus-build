# i02-fridge-magnet

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **`edges(a, b, c)`:** I used it to mean "the outer edges of these faces", but it means "where these meet". The quick reference shows `edges(base.top, cavity)` without saying so. The E0532 fix did explain it, and I should have checked the edges docs, which I never opened. The message could go further: "To round the outline of several faces write `fillet [a.top.edges, b.top.edges] 2`". I guessed that list form, and it worked.
- **`chamfer edges(seat) 0.3`:** this also took the pocket's floor edge, leaving material in the corner where the magnet sits. The only warning was W0520 (parts overlap), which blamed placement and said it "may only come from `cactus.soft` failing". That was wrong: my chamfer caused it. It should say "`lead` added material at the floor of `seat`; for the mouth only, use `seat.opening.edges`".
- **E0520 on the 2 mm fillet:** it says "the largest fillet that fits there is just under 1 mm", then that 0.95 and 0.6 "do not build either". Those read as contradictory. The useful advice was missing: round each piece before joining the next. "Round last" in the instructions pointed me the other way.

**2. What would have shown it**
- **Chamfer:** the digest line did: "on 2 edges (1 along `trunk`, 1 along `seat`)", −0.1 mm³. "Adds 1.4 mm³ at the floor" would have been much clearer. I didn't spot it in the section view.
- **Fillets:** the errors already showed these. A render would have added little.

**3. Other confusing points**
- The x=0 section showed the pocket apparently empty, though the magnet was in the model. A label or a drawn magnet would help.
- The hardware search offers `cut hole(10x3 disc magnet)`, but its output doesn't give the hole's diameter, depth or fit. I had already written my own pocket in the same call, so I never tried it.

**4. What I couldn't write**
One fillet over the whole joined front outline, with arms and trunk at different heights. I had to reorder the features and make the arms thinner.

**5. Most helpful single change**
Make the fillet errors suggest a tested feature order, such as "round `trunk` before adding `arm_l`", and add that exception to "Round last".
