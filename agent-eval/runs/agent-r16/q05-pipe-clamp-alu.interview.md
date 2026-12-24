# q05-pipe-clamp-alu

## Problems

A reviewer passed the design.

## Answer

**1 and 2. Problems, and what would have shown them**

- **Screw tension.** `assembly_safety` first passed with "4 screws tightened to 1224 N (assumed: snug in plastic…)", although these are M8 screws in aluminium.
  - That gave the pipe 6.7. At 7500 N it was 1.77, a fail.
  - The default should depend on screw size and the threaded material, or give a warning: "tension assumed; set `tight:`".
  - The normal digest cut this text off behind "[more: --detail all]". It belongs on the check line.
- **Slip.** The same result said `pipe` on `bottom` was "sliding" in the `along` case, yet the check passed. It should say that the check covers stress only and name a check for grip. I worked out the grip by hand and did not try `check moves`.
- **Fillet on the wrong edges.** `fillet edges(foot.top, block) 1` also rounded edges on the front and back, where the two shapes are flush. There was no warning. The drawing showed it ("6x R1"). A digest line such as "fillet: 6 edges, at…" would have shown it sooner.
- **Half-round seat.** E0646 said `bottom.seat` "has no one size across: only something round does". It should suggest `bottom.seat.side` and say whether a fit like H9 works on part of a bore. I switched to a profile tolerance without testing H9 on `.side`.
- **Washers.** In the section render they seem to float about one washer thickness above the block. I should have mentioned that in my reply.

**3. Other confusing points**
- The docs' load example uses `wheel.tyre.side`, but a `tube` calls that face `outside`. E0641 listed the right names, so the fix was quick.
- `tight:` is explained in the sims doc, but not beside `assembly_safety` in the params doc.

**4. What I could not write**
- A thread depth separate from the drill depth, or a drawing note such as "break sharp edges 0.3". I found neither in a quick search of the docs, so the user has to add both by hand.
- A tightening torque. I converted 10 N·m to 6250 N myself. I also saw no way to give the clamp screws and frame bolts different tensions.

**5. The one change that would help most**

Let the `hardware` line take a torque, for example `torque: 10 N*m`. Use it for each screw's tension in `assembly_safety`, report slip as its own pass or fail, and print it on the drawing. Without a torque, warn that the tension is a guess.
