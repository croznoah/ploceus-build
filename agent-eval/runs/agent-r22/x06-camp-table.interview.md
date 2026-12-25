# x06-camp-table

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the tools should have said**
- **Contact while folding:** `check sequence` was the most useful tool here. It found the packer hitting frame 1's feet, brace 2's hinge knuckle hitting frame 1's rail, and a 0.04 mm rounding overlap. But it stops at the first collision, so each one cost a rebuild. It should list the first collision in every step.
- **`max` in a sequence:** `flap1=max` was refused with "`flap1=128.089` is outside its range 0..128.089°". That is a rounding bug. The docs show `max` for `pose:` but don't say whether `sequence` takes it. I got round it by making the brace angle a round number.
- **Indexed names:** `flap[1]` works in `assembly` and in `bottom(leg[2], …)`, but inside the sequence string it gave "`flap[1]` has no joint". It should say "write `flap1` here", or accept both.
- **W0570:** its suggested fix was marked "not tried in time". The warnings stayed until the whole sequence passed, so they mostly repeated what the sequence check said.
- **E0205:** "`for k` has the same name as something else in the design" doesn't say what or where. I think it was the feature `k` in the same part.
- **Hinge bolts:** nothing checked the nuts. The digest says the M5x16 "bites into nothing in the design", and the 12.3 mm stack it gives leaves out the hinge leaf. By my sum the bolt ends about 0.7 mm short of the thin nut's far face. I should have told you that in my reply, and didn't.
- **Leg strength:** the 1.07 result rested on held bolt holes, so I can't tell how much was a local peak. I got it to pass with wider legs and by halving the lean load per frame, which is an assumption no check tested.

**2. What would have shown them**
- The folded pose cut at `y=60` would probably have shown the knuckle in the rail. I only cut it at `y=-78`.
- A digest line for the folded pose giving overall thickness and the smallest gap between each pair of parts would have shown most of it.

**3. Confusing or missing**
- `std.hinge` comes flat, and I found no documented way to pose it or move its leaves separately. The catalogue doesn't give the closed gap or say whether the holes are countersunk.
- W0528 is right for thin sheet, but its fixes don't include letting the cone run on into the wood behind.
- A load case used only for `tip_angle` still raised W0640 and then W0740, so I added supports just to quiet them.
- The catalogue found nothing for "knurled nut". My 20 mm limit comes from the model's clearance, not from a data sheet.

**4. What I couldn't write**
- A working hinge in one line: two leaves, a pin, an angle, and which part each leaf is bolted to. I drew every leaf and knuckle by hand, which is about half the file.
- As far as I found, a direct check on the folded pack's total thickness. I checked the lowest point of frame 2 instead.

**5. The one change that would help most**
A jointed catalogue hinge, such as `hinge 60x60 between top.board.bottom, leg.body.side(+x)`, that makes the leaves, holes, joint and bolt check, and reports the closed gap.
