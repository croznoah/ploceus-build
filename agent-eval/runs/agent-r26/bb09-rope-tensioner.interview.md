# bb09-rope-tensioner

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what each message should say**
   - **Material name:** `material PA-CF` gave "expected `{` to start the part's features, found `-`". It should say "write `pacf`". The digest itself prints "PA-CF".
   - **Chamfer on the teeth:** E0520 said "the largest chamfer that fits there is just under 0.81 mm", then that 0.8, 0.6 and 0.35 "do not build either". It should say no size works on this edge and suggest a loft, which is what I used.
   - **Shoulder screw as a part:** W0585 said it "snaps onto `base` past a 0.86 mm catch" and advised thinning the base. It should recognise a thread in a tapped hole and point to a `hardware` line.
   - **Shoulder screw as hardware:** the digest only said "in a d10.2 hole right through". It should report thread engagement in the tapped base. I worked that out by hand.

2. **Would a view or digest line have shown them?**
   - The first three were syntax, kernel and interpretation problems, so no render would have helped.
   - For the screw, the x=0 section drew the shoulder but showed the tapped hole below it as apparently empty. I didn't follow that up. A line such as "M8 thread: 13.25 mm in `base.taps`" would settle it.

3. **Confusing or missing**
   - `height` on a load "matters when it shakes or leans". I couldn't tell whether it adds a bending moment in a static check, so I wrote separate torque lines.
   - `ploceus hardware --help` answered "ploceus has no command `hardware`", though the command works.
   - The catalogue found nothing for "torsion spring rod 10", so I looped over 120 springs. The entries don't state left or right hand.

4. **What I couldn't do**
   - I found no left-hand option for `helix` or the torsion springs, so I drew both coils as splines through 59 points.
   - I found no check for rope grip, self-locking or release under load. Those rest on my geometry and assumptions, not a simulation.
   - The pivot screws' strength is also a hand calculation. I didn't try `assembly_safety` on them.

5. **Most useful single change:** make `hardware` follow a screw through every part it passes, then report thread engagement, clashes and bending strength. In this design the pivot screws carry the whole load, and no check covered them.
