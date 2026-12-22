# u35-moka-handle

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Fillet lists.** I wrote `fillet edges(a, b), edges(c, d) 5`, then `fillet lug.top.edges, lug.bottom.edges soft`. Both gave only `E0101 expected a value, found ","`, with no fix line. It should say: "to round several edge sets, put them in brackets: `fillet [a.edges, b.edges] 1.5`". The edges doc has that form, but I hadn't read it before writing. The prompt's quick reference shows neither this nor the failing form.
- **Lug crease.** `lug.top.edges` also rounded the edge where the grip joins, leaving a notch. N0111 did report "sharp outside edges running into the rounds", with coordinates, but only as a note. It could add: "the round on `lug` was cut before `grip` joined it; leave out that edge or round after joining".
- **Load point.** I put the load on the grip's planned centreline, 4.8 mm off the surface. E0641 was clear and gave the nearest point.
- **FEA.** The skip message said to use `fine: true`. That then gave up after 0.5 s: "would need about 112,882 tetrahedra". The first message had already estimated 166,738, so it could have warned that fine might not fit either. The fine message suggests "a larger radius there", which doesn't suit a smooth loft that is already round.
- **Path length.** `at:` on a loft along a path needs distances along the path, but I found no path length in the digest. I worked it out by hand, and my first version broke at `drop = 85` (E0574, which was clear).

**2. What would have shown them**
- The right view and the top view showed the lug crease, as did N0111.
- Only building at other parameter values showed the scaling failure.
- A "path length 117.4 mm" part on the `grip` digest line would have helped with the stations.
- No view would have helped with the syntax errors or FEA.

**3. Other confusing points**
- W0750's fix, "join it to the part below (a rib or post under it)", and W0751's, "chamfer the edge under it at 45 degrees", don't suit a grip rounded all over. "Accept and print on supports" would.
- W0754 (small bed contact) came and went with small size changes. The main design reports "0 mm² on the bed" but gets no W0754, while variants with 13–20 mm² do. That looks backwards.
- `accept W0750` becomes a W0591 warning at sizes where W0750 doesn't occur, which is awkward for a parametric file.
- Build time varied: `drop = 105` took 15.6 s in one version and 4.3 s in a later one. `drop = 112` printed nothing within my 40 s limit, so I don't know why. I narrowed the range to 105 instead of finding out.

**4. What I couldn't do**
- Get a computed stress for the curved handle. I replaced the two skipped checks with a hand bending formula, so the file's strength check is only arithmetic at the screw hole.
- Give loft stations as fractions of the path. I saw no such option in the part of the doc I read.

**5. Single most useful change**
Make FEA work on smooth lofted parts, with a coarser mesh that ignores small surface facets. Handles and grips are common, and strength was the one thing I couldn't properly check here.
