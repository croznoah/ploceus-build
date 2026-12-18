# m-library

## Problems

A reviewer passed the design.

## Answer

1. **What I assumed.**
   - **Boss position.** I set the corner boss centres from the inner wall size and never checked their distance to the board's corner. In the first build the bosses (centres ±25.5, radius 2.75) overlapped the board corner at (25, 25). I wasn't weighing an alternative layout; I just didn't do the arithmetic.
   - **Tangent boss.** My fix put the boss exactly tangent to the cavity wall (30.5). That produced E0520, "zero thickness along an edge". I knew shapes must overlap, but I didn't apply it to my own number.
   - **Board holes.** The user said the board has M3 holes on a 42 mm square. I modelled the board as a plain box without those holes. So I never checked the posts' screws against the board.

2. **Did I see them?**
   - W0520 and E0520 told me about the overlap and the tangent boss. I had not spotted either in the render or the digest first.
   - The first digest's boss extent, `x -28..28` where I expected about ±28.5, was a hint I didn't read.
   - The z=15 section drew the bosses fused into the rounded wall corners, with small slivers left between them and the corner. I didn't comment on it.
   - A reference part with its own holes would have made the missing board holes visible.

3. **What was confusing or missing.**
   - I missed that `at cavity.corners(inset: …)` exists. The placement skill lists `win.corners(inset: 1.5)`, but I computed the positions by hand.
   - `check` can't say "clear of board by at least X". The gaps note only mentions pairs that touch or are within 10 mm, so the 1.4 mm clearance I quoted in my summary is my own arithmetic, not a digest value.
   - I wrote "about 1 mm" in my summary for the boss-to-board clearance; the arithmetic gives about 1.4 mm.
   - E0520's fix ("move one so they overlap by 0.1 mm or more") was clear. But a boss tangent to a wall is an easy, common mistake that nothing warns about earlier.

4. **Most useful single change.** Make corner-boss placement a one-liner, for example an `inset` option on `cavity.corners(...)`. The docs should show it in the screw-boss example. The build could also warn when a boss is almost tangent to a wall or to a reference part.
