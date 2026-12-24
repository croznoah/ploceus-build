# s03-remote-cover

## Problems

A reviewer passed the design.

## Answer

**1. Problems I hit**
- **W0526, "`tabs` stops 0.2 mm short of `plate`":** the next feature, `roots`, already joined them, and `single_solid` passed. It should say "joined through `roots`; the slit beside it is 0.2 mm" or stay quiet. I merged the two shapes to clear it.
- **W0570, "it never comes free past a catch":** at 6° the clip's lower arm still rubbed the ledge. The fix says to make room or "limit `range`". It should add that the range may end too early. I changed both the arm's shape and the range.
- **W0751:** the fix was to chamfer or slope at 45°, which a 1.1 mm tab in a 1.5 mm slot has no room for. It could say when small supports are reasonable. I accepted the warning.
- **`flex_strain`:** the result moved between 1.74% and 1.86% when only the slot spacing changed, so that looks like mesh scatter. Against a 2% limit, it should print an uncertainty.

**2. Would a view have shown them?**
- The zoomed section at y=0 showed the clip and ledge well, but only closed. I never rendered the open pose, which would have helped with W0570.
- The section at y=9 showed the tab was joined to the plate.
- No view shows the biggest risk, which is that six dimensions are guesses.

**3. Confusing or missing**
- The snap-fit docs say arms across the layers "take far less (PLA under 1%)". My clip prints that way, but the check line said "PETG takes 2% over and over" and cut off just after the print direction. I didn't open the full line, so I don't know whether 2% allows for layers. I should have checked and told the user.
- The `snap hooks:` note never appeared for my hand-drawn clip.
- `ploceus inspire battery cover` began with what look like phone stands.

**4. What I couldn't do**
- `snap_hook`, as documented, makes a straight arm. I wanted a U-shaped clip with a thumb release, so I worked out a 16-point outline by hand.
- I found no way to mark a parameter as a guess that the digest would list. I used comments.
- I wanted a second load, pressing on the middle, with different supports. The instructions say a `loadcase` "keeps the `fixed` lines", and mine held the whole underside. I skipped it and told the user.

**5. The one change**
Add a U-shaped release clip to `snap_hook`, with its strain judged for the print direction. Battery covers commonly use one, and it was the hardest part here to get right.
