# y04-kitchen-scraper

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**

- **Fillet around an outline with rounded corners.** I listed `core.side(3)` to `core.side(8)`, and `soft` was built on "6 edges (12, 6.7, 2.5 ... part of the `core.top` outline)", which left short, broken strips. The arcs made by `r:` are separate faces, `round(n)`. I guessed that name from `blade.round(1)` in a stress message. The quick reference mentions only `side(1)`. The digest should say: "the arcs between these sides were left out: add `core.round(4)`…".
- **E0904, "would reach outside the part (to (70.30, 18.90, 1.00))".** The location was useful, but the fixes weren't. The real cause was the outline meeting the blade's side at a slant. It should say: "make the outline meet that side square".
- **E0520 on `root`.** "the largest fillet that fits there is just under 1 mm" pointed to a smaller radius. The real cause was that `edges(core, blade.top)` included edges where the core and blade sides are flush. It should name those edges and suggest leaving them out.
- **E0520 on `soft`.** It suggested one fillet at one size. Two radii adding up to less than the 3 mm step also worked, and it could say so.
- **`flex_strain`.** The full part gave an estimate, "time ran out with 65% of the load on", which counted as a pass. After small fillet changes it gave no answer, even with `fine: true`. An estimate from an unfinished run shouldn't read as a plain pass.
- **Cutting load.** My first setup clamped the thin edge and gave a safety factor of 0.707. That was my modelling mistake. The docs I read had no example for a hand-held tool pressed on a board.

**2. Would a view have shown it?**

- The top view showed the broken fillet strips, and the `soft` digest line listed the short lengths.
- A zoom at (70, 18, 1) would probably have shown the slanted corner. I didn't make one before fixing it.
- No render would show the overstretched rim. The strength check and the slice test found it.

**3. Other confusing points**

- The materials table lists polypropylene at "60 C" under "the warmest it is used", yet `keeps_shape` passes it at 70 °C using 85 °C. Both may be valid, but the difference needs explaining.
- Polypropylene defaults to "moulded", so `printable` failed until I added `made: printed`. The message was clear, but the default surprised me in a tool used largely for printing.
- W0513 said `core` "is not placed", though the origin was what I intended.
- `flex_strain(strip) <= 0.03` passed at 1.67% while its own text said "it will not last many times". That deserves a separate note or a repeated-bending check.

**4. What I couldn't do**

- Select a whole run of an outline, such as "core's outline from side 3 to side 8, arcs included".
- Offset an outline on only some of its sides. I worked out the inner outline with trigonometry.
- Get a finished large-bend result for the full, filleted part. I used a slice instead.

I also didn't find a way to write a thickness that tapers towards a curved rim, but I didn't search the docs thoroughly for one.

**5. The single most useful change**

Add a selector for a continuous run of outline edges, arcs included, for example `edges(core.side(3..8), blade.top)`. Have the fillet message name any arcs left out. That would have saved most of my failed fillet attempts.
