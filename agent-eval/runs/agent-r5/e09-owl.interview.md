# e09-owl

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

- **Neck fillet (E0904).** I wrote `fillet edges(belly, head) 8` between two ellipsoids, as the sculpt doc's tortoise does. It failed with "fillets that meet at a sharp corner", but there is no corner there. The fix, "start from a rounded_box", doesn't suit an animal. It should say: "this blend between two ellipsoids can't be built; try another radius, move the piece, or cover the join with a third ellipsoid." I only tried one radius, then covered the join with a ruff.
- **Mid-air islands (W0750).** It said "nothing under it and no wall to grow from" at spots on top of the solid base. I probed three spots around two of the listed places, and all were inside the owl. I think the warning is false there, but I didn't probe every island. It should ignore spots resting on the part's own top face, or print what it found just below.
- **Strength check skipped.** This took four more builds to clear:
  - `ignore: [plume]` gave "no feature of that name". It should say "`plume` is a loop: write `plume[0]`…".
  - The next message suggested `ignore: [head]`. I added `belly` as well and got "`belly` is what `owl` starts from, so it cannot be left out". The docs lines I read don't mention that rule.
- **Eye ring overhang (W0751).** The warning was right. I accepted it and left the supports to the user.

**2. What would have shown them**

- **Islands:** the x=-52 section showed solid owl on solid base. A zoomed section at the listed point, printed with the warning, would settle it.
- **Overhangs:** the digest line showed them well.
- **Upright flex:** the FAIL line (3.34 mm) showed it, but only once the check could run.
- **Fillet:** no view would have helped.

**3. Other confusing things**

- "observation recorded, visual match unverified" doesn't say whether anything is left to do.
- `mass` passed at 938 g solid, while the print is about 227 g at 15% infill. The check can give false comfort for something meant to be heavy. W0670 itself suggested adding that check.
- `chamfer tongue.side(+x).edges(top)` gave "`along` takes an axis x, y or z". It could suggest `edges(tongue.top, tongue.side(+x))`.
- With `ignore`, the strength result describes a simplified part. The digest says so, but my reply to you should have said it too: the 0.1 mm figure is for the upright, base, tongue and rib without the owl.

**4. What I couldn't do**

- Blend the head into the body smoothly.
- Place feathers directly on an ellipsoid. I worked out each position with a square-root formula. The docs do show `on body.side wrap` on a sphere, but I didn't try it here.
- Check that leaning books don't slide or tip the bookend at its real printed weight. I found no ready check for that, though I didn't search all the docs.

**5. The one change**

Make strength checks on sculpted parts run without hand-picked `ignore` lists: leave decoration out automatically, or print a complete, working `ignore: [...]` line to paste. It cost the most builds, and the check, once it ran, led to the one real structural improvement, the rib.
