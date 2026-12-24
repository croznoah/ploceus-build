# j04-tray-sheet

## Problems

A reviewer passed the design.

## Answer

The design built on the first try, with one warning and no errors, so these are mostly gaps rather than failures.

**1. Problems**
- **W0526 on the weld gap.** It said `short_walls` "stops 0.14 mm short of `sides`… without touching it". The fixes offered were to close the gap or to model "what goes in it as a `reference` part". Neither suits a folded corner. For a `made: sheet` part it should say: "open corner between two flanges, 0.14 mm: normal if welded; `accept` it". I had to accept the warning.
- **Finding the DXF export.** My grep of the skill files for "dxf" and "flat pattern" matched only `ploceus-drawings`. The real explanation is in `ploceus docs materials`, under "FLAT PATTERNS". `ploceus docs sheet` gave me nothing I noticed, but that output was truncated, so I can't say what it printed. The topic list in my instructions leaves out `ploceus-drawings` and never mentions `--dxf`.
- **Delivering the DXF.** The instructions say "Only .weave files… are saved", so I couldn't hand over the file the user asked for, only the command. They should say what to do when an export is requested.
- **K-factor.** The build doesn't print the value it used. I worked out about 0.36 from the blank size. The `wrote dxf/…` line should give the K-factor and bend allowance.

**2. Would a view or digest line have shown them?**
- The zoomed corner render showed the weld gap and the opening at its foot. No digest line gives the size of that opening. My "about 3 mm" was an estimate from the bend geometry, not a measurement.
- `d-flat.png` showed the blank and bends well, but the corner notches are too small to read at 1:5. A corner detail would help.
- Nothing showed the folding order or tool access. My note on that came from general knowledge, and the digest does list "the shop's own limits" as not checked.

**3. Other confusing points**
- `tray.ends … 1 hole or loop through` was clear, but "47 faces" for a simple tray suggests that coplanar faces from my overlapping features weren't merged. I didn't check this.
- I guessed how `stroke` maps its outline with `along +x`. The guess was right, but the quick reference explains only `along -y`.

**4. What I couldn't write**
I found no sheet-metal feature such as "base 300 × 200, flange up 25 on four sides, inside radius 1.5, corners open". I built the tray from two overlapping U-shaped strokes plus four boxes, and worked out the bend tangents and wall extensions by hand. I didn't search every topic for one.

**5. Most useful single change**
Add a `flange` feature with a corner option (open, butt or overlap) and automatic relief. It would remove the hand arithmetic and tell the checker that the corner gap is intended. The cheapest improvement is a `ploceus-sheet` skill with a folded tray example and the `--dxf` command.
