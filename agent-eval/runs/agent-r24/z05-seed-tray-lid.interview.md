# z05-seed-tray-lid

## Problems

A reviewer passed the design.

## Answer

The first build had 8 warnings and 2 failed checks. Some of that was my own geometry, not the tools.

**1. Problems and messages**
- **Thin corners (W0530, 0.63 mm):** I gave the skirt and dome corners radii that didn't share a centre. The message gave the right place, but its fix, "make it 1.2 mm or more", didn't give the cause. It could say: "the inner and outer corner radii don't match; use inner = outer - wall".
- **Corner overhang (W0751, 65°, then 51°):** this had the same cause. The fix said "chamfer the edge under it at 45 degrees". But this was a ruled loft, and the errors doc lists chamfers along such loft outlines as skipped. For lofts it should say: "the corner radius should shrink by as much as the outline moves in".
- **Blocked screwdriver (W0522):** it warned about an obstacle 124.5 mm away, though a short hex key fits. It also flagged the nut side, while the matching note said "no matter if the head is held there and its nut is what you turn". It should give the free length and compare it with common tools. I accepted both warnings.
- **Elephant foot (W0755):** this one was clear, and its suggested line was nearly ready to paste.

**2. What would have shown them**
The digest did show them, with coordinates. A zoomed section through a corner at z = 10 would have made the thin wall obvious. I didn't render one. An automatic picture of the thinnest spot would help.

**3. Confusing or missing**
- My search found no clear or translucent material, and no advice on printing for clarity.
- I found no statement that a loft of off-centre polygons keeps their coordinates. I guessed, and it worked.
- The quick reference shows `for` in lists, but not inside `polygon(...)`. I guessed that too.
- The retainer's ear is only 0.1 mm from its stop post when shut. The digest listed that gap only in a general note, with no comment on whether it was meant as a stop.

**4. What I wanted to write**
- A ring-sector shape for vent openings. I worked out 22 points instead.
- A shell of a stepped, tapered body with an even wall. I wrote matching inner and outer lofts by hand. I didn't try `shell` on the loft, so it may already work.
- A "split this part here with a bolted flange" feature.

**5. The one change**
Add an outline offset for lofts that adjusts the corner radii itself, such as `inset(outline, 1.6)`. It would have prevented the thin corners and most of the overhang trouble.
