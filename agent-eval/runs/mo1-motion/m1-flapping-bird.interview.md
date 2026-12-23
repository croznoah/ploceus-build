# m1-flapping-bird

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message should have said**
- **Cuts into the curved bird body (E0520).** `bird.relief` gave only kernel text ("edge 8 is used by 1 coedges"), with no fix. It should say "cuts into a revolved spline often fail; make that stretch straight". For `bird.lugs`, "move one shape by 0.01 mm or more" didn't help: I moved the lugs 0.1 mm and it failed at nearly the same spot. A single crossbar worked, but I never learned the cause.
- **"`bird` does not move" (E0576).** I had written `bird with pushrod`, and the push rod did move. The suggested fix, "drop `on bird`", would have pinned the wings to the frame. I switched to `on pushrod` while also fixing the body, so I can't say whether the broken body caused it. The message should name the reason and suggest the moving parent.
- **Skipped checks.** My bob check gave "unknown shape or function `top`", though `top` is a documented check. It should say if subtracting two measurements isn't allowed. The crank strength check passed, then was skipped after a small chamfer change because FEA ran out of time.
- **Elephant-foot warnings (W0755).** Fixing one often raised another. The suggested 0.4 mm chamfer led to a 0.0006 mm sliver warning (W0598); 0.5 mm cleared it on the disc.
- **Bird screw (W0581/W0582).** It said the screw was too long and also bit too little. Reversing the direction of the cuts fixed it, so the message should say which side it takes the head to be on.

**2. What would have shown them**
- The `skip` lines did show the skipped checks, but the last line said only "0 errors, 0 warnings; 6 checks pass". It should add "2 not run".
- The section view showed the screw's position. A view marking the failed edge would have helped with the lugs.

**3. Other confusing points**
- Long docs and digests were cut in the middle ("…truncated…"), so I read the assembly doc twice.
- The digest says several pivot screws bite "into nothing in the design", though I drew undersized holes for their threads. They were plain `cut cylinder`, which may be why. I left that note unresolved and should have told you.
- `assembly_order` passed, but in a different order from the one I gave you. The tool didn't check mine.

**4. What I wanted but couldn't do**
- Mirror a whole part. I found only feature mirroring, so I wrote the left wing out by hand.
- Compare two poses in one check.
- See from the digest whether the motion check includes screw heads. I worked out those clearances by hand.

**5. The single most useful change**
Make boolean errors on curved bodies name the two faces involved and offer a fix that has been tried. Those errors cost me the most rebuilds.
