# h-hexkeys

## Problems

A reviewer passed the design.

## Answer

Candidly, no big error showed up in the build, but I did less checking than the instructions asked for. I made these assumptions without testing them:

**1. What I assumed**
- **No hex hole, no keys modelled.** I used round holes sized to the across-corners width plus 0.4 mm. I assumed a loose round hole is good enough and did not weigh a hex hole, though a hex pocket would hold the keys better.
- **I never modelled the keys.** The instructions say to build a `reference` part at the real size for whatever the design holds. I assumed holes at computed diameters were enough, so I skipped it and so never got the build's overlap warnings (W0520).
- **Hole depth and spacing are guesses.** I assumed 24 mm depth and 3 mm webs without checking real key arm lengths or bend radii. I also did not check whether the short arms of neighbouring keys collide above the block. I called the stand "stable" and the keys "firm" without testing either.
- **I skipped a skill.** I did not load `ploceus-placement` before placing features off-centre. It happened to work.

**2. Did I see it?**
- **Not noticed.** The digest and my one section view looked fine, so nothing flagged the points above.
- **Seen but not followed up.** The section showed thin vertical lines at x≈3 and x≈81, which are probably the rounded-corner edges. I did not investigate them.
- **What would have shown the problems.** A reference model of the keys would have made the fit and collisions visible. A top view of the hole layout and a probe of the webs would also have helped.

**3. Confusing or missing**
- **Hex shape.** There is nothing in the shapes table for a hex hole or pocket. I had to convert across-flats to a round hole by hand.
- **Digest numbers.** It gives each hole's extent but not the wall left between holes or to the edges, so I computed those myself.
- **Reference parts.** The instructions mention `reference` parts, but `ploceus-shapes` has no example of one.

**4. Single most useful change**
Add a `hex(af: …)` hole or pocket shape. A digest line reporting the minimum wall between cuts would be a close second.
