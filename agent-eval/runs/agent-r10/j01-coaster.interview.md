# j01-coaster

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Corner radii (the only error):** I put two 0.6 mm radii at the ends of a 0.6 mm side. E0341 was clear and its fix was right. It could also give the numbers: "0.6 + 0.6 needs 1.2 mm, the side is 0.6". The quick reference only says "`[x, y, r: 3]` rounds that corner". It should add that a side must be at least as long as its two radii together.
   - **Water check without a unit:** I wrote `water_held(coaster[4]) >= 10`, meaning ml. It was accepted without comment, and the result was in mm³ ("0 mm³ (0 ml)"). As 10 mm³, it would have passed on almost any puddle. It should say: "no unit given, read as 10 mm³; write `10 ml`". The quick reference lists `water_held(a)` with no unit.

2. **Would a view or digest line have shown it?**
   - **Radii:** no render was needed, as the error named the points.
   - **Unit:** only the "0 mm³ (0 ml)" in the check line hinted at it.
   - **Play and groove capacity:** no digest line gave the 1 mm stacking play or the 4 ml below the hexagon tops. I worked both out by hand. The section view confirmed there was a gap, but not its size.

3. **Confusing or noisy**
   - After the dish failed, W0556 and W0526 followed from it. "may only come from `coaster1.dish` failing" was helpful, but they still counted as 2 warnings.
   - The good build still says `middle` is "2 mm short of `tiles`", though the dish joins them and the gap is intended.
   - Four identical coasters repeat the same part block and print note four times. "4 identical" would do.
   - The source says `coaster[4]` and the digest says `coaster4`. I switched to the digest's name for `--part` without testing whether the other works.
   - N0702 suggests "a drain hole", which is wrong for something meant to hold drips.

4. **What I wanted to write**
   - A honeycomb point set, such as `at hexgrid(pitch: 13, within: 42)`. I used lists of radii and angles instead, which are hard to read. I didn't search the docs for a built-in one or for a filter in `for` lists, so one may exist.
   - Water held below a given height, and sideways play between two parts.
   - I also wrote the hexagon outline twice. That was my doing: the quick reference shows `let` for reusing a shape.

5. **Most useful change:** a honeycomb point set clipped to a circle or outline, shown in the quick reference. Hexagon patterns are a common request, and this was the clumsiest part of the file. Next would be a warning when a volume check has no unit.
