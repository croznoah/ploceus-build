# p10-shelf-params

## Problems

A reviewer passed the design.

## Answer

**1. Problems met**
- **Contact with the oak.** `assembly_safety` said "`rod1` on `shelf` pressed with 238632 N, not slipping" under about 390 N of load, and still passed. The rod has 0.25 mm of clearance all round, so I suspect the gap was treated as contact, but I did not prove it. It should warn: "contact force is 600 times the load; do not trust this result".
- **Wrong part judged.** `assembly_safety(plate)` gave 3.5 for the steel frame, while the rods were at 1.74. The name suggests the whole assembly. It should say "plate only; lowest in the assembly: rod1, 1.74".
- **Passes with failed loads.** When my load lines had errors, the check still passed, at 484 and 14.1, on self-weight alone. It should be skipped: "a load line failed".
- **Wood screw hole.** `hole(6 wood screw countersunk)` gave E0327. The fix lists M sizes or `d:`, but not `csk:`, which was what I needed. `ploceus hardware 6 wood screw` could print the hole line, as it does for wood inserts.
- **`depth` after `at`.** E0106 was clear and its fix worked. The mistake was mine.

**2. What would have shown them**
- The contact force was in the check line, but the short digest cut that line off. A line comparing applied load with contact force and wall reactions would have shown it at once.
- A stress-coloured render, or a table of the lowest margin per part, would have shown the rods governing.
- My `--section x=250 --view left` render showed only plain oak, because "+X half removed" leaves the cut facing away from that view. I did not redo it, so I never saw the rod and bore in section. The tool should turn the view or warn.

**3. Other confusing points**
- W0519 warned that "nothing gets through it (water, air, a cable)" about a set-screw hole that had its `hardware` line.
- `shelf_w * depth * shelf_t * 0.76 g/cm3` failed because params without units are plain numbers. E0319 named the mass and density, but not that cause.
- The first build stopped at the 90 s processor limit. Resuming from finished simulations worked well.

**4. What I could not find a way to do**
- Leave the shelf out of the solve. `reference` did not do it, so I built a steel-only copy in `scratch/`.
- Put one load across two welded parts (E0641).
- Read the pull on each screw, or the sag of the welded frame. I used hand formulas, and the 60% share for the screws nearest each rod is my estimate.

**5. The one change**
Make `assembly_safety` report the lowest margin of every part, with applied loads against reactions, and refuse to pass when they do not balance or a load line failed.
