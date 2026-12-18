# m-brackets

## Problems

A reviewer found these problems:
- judge: Diagonal brace starts at y=4 but wall plate ends at y=2.5: 1.5 mm gap along the whole brace, so the brace is not connected to the wall plate and does not triangulate/support the arm (only hangs from the arm underside)

## Answer

1. **What I assumed.** The brace sits 1.5 mm off the wall plate (y=4 against a plate face at y=2.5). My comment, "5 thick", and my brace points both treated the plate as running y 0..5. But the first feature is centred on the origin, so the plate runs y −2.5..2.5. I did use that centring for the arm (`depth/2 - 2.5`), then wrote the brace in a wall-at-zero frame. I never weighed the alternative of placing the brace `on plate.side(+y)`. I took the free-placement polygon route and did the coordinates by hand, which is the thing the instructions warn against.

2. **Did I see it?** No, though the signs were there.
   - The first build gave `W0511 brace is not connected to the rest of the part`. I fixed the arm height and the warning disappeared. The brace was now touching the arm, so the connectivity check passed. I took that as proof the brace was fine and never asked whether it touched the plate.
   - The digest said y −2.5..97.5, which should have reminded me of the centred plate.
   - The side section showed a thin sliver between the brace and plate, but I didn't zoom in or probe it.
   - A probe at (x=0, y=3.2, z=30) would have shown empty space. So would any per-feature report saying "touches plate: no, 1.5 mm gap".

3. **Confusing or missing.**
   - The W0511 check accepts a feature that touches anything, so one connection to the arm hides a gap at the plate.
   - The "single solid" result gives false comfort when each piece is attached somewhere but not where the load goes.
   - The docs say a free-placed polygon uses part coordinates but never warn that a centred first feature leaves y=0 in the middle of it.
   - Nothing told me that `at {x: 70}` on a component line would shift it. I tried it and it worked.

4. **Most helpful change.** Have the digest report, for each `add` feature, which other features it actually touches and the closest gap to any it was meant to join. In practice that is "brace touches arm; nearest gap to plate 1.5 mm". A second option is to make the docs steer side-profile ribs and braces to `on <face>` placement instead of hand-computed coordinates.
