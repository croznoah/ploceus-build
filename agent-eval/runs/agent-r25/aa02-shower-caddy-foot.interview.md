# aa02-shower-caddy-foot

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Repeat syntax.** I wrote `ribs_r = repeat ribs 8 around z`, a guess on my part. The quick reference gives only the fragment `repeat 6 around z`, not a whole line. E0106 said "`ribs` is not a clause" and listed every clause. It should say: "`repeat` goes at the end of the feature's own line: `ribs = add box(…) at {…} repeat 8 around z`".
- **Foot standing on a floor.** With `rests`, both strength checks were skipped, for the main case too: "nothing holds `foot` in case drag". Yet a note below gave an FEA result for main, safety factor 1.05. The check should report main and skip only drag. W0640's fix was clear, but the docs I read had no example of a foot that is pressed down and pushed sideways. I switched to `fixed` on the sole. That assumes it never slides, and I should have told the user.
- **Load area.** I first loaded the whole bore floor (244 mm²), but the tube's end is only about 126 mm². Nothing pointed this out. The final load, on the disc's 163 mm² flange, is still somewhat generous.

**2. What would have shown them**
- The load line already prints the area. Adding "the tube touches only 126 mm² of this" would have caught the third.
- The section view showed the thin tube end on rubber, but not the pressure. A pressure plot would.
- No render would help with the first two.

**3. Confusing or missing**
- N0604 suggested printing the foot "lying on its +y side", which is poor advice for a round, flared foot with a flat sole.
- N0593 gives the overlap as "77.311 mm³". Squeeze per side and push-on force would be more useful.
- The dark sole's grooves were nearly invisible in the default bottom view. Studio style showed them.
- Some check results were cut off with "[more: --detail all]".

**4. What I couldn't do**
- Check grip on wet tile, the main request. I found no check for it, though I only searched the docs by keyword.
- State "print 4" as a quantity. I found no way in a brief search, so it is only in the description and my reply.

**5. Most helpful single change**
Add a worked "rubber foot on a tube" example: real contact area, `rests` with weight plus a sideways push, press-fit force, and a slip check with a stated friction value.
