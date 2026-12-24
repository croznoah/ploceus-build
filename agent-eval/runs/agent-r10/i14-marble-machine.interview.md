# i14-marble-machine

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Exit floor, E0520:** "a plane meets a spline surface off their common axis". The sweep was straight with a flat-sided outline, so "spline surface" made no sense to me. The fix said "Leave this feature out and tell the user", which was wrong: ending the outline 0.5 mm short of the panel's back face built. I think the coincident faces were the cause, but I didn't isolate it. It should say "this side lies in the same plane as `plate.bottom`; move it 0.1 mm or more".
- **Marbles bypassed at the inlet, two pinched in one pocket, marbles thrown out:** no message covered these. `cycle(wheel)` said "moves freely, hits nothing", which is true only of marbles held where I drew them. It should add "loose parts were not simulated".
- **Ramp 1 blocked by a wall 4 mm too high:** this was my formula error, and nothing reported it.
- **STL export:** files come out in print pose and re-centred, which ruined my first simulation run. The `--stl` help line I read doesn't say so. I had also discarded the build output, so I may have missed a note.
- **W0591:** "matches no warning this build reports… (the warnings this build reports: W0755)" reads as a contradiction. It should say "W0755 is reported on the whole part; drop `.plate`".

**2. Would a view have shown it?**
- The front view did show the wall crossing ramp 1, and I missed it.
- A z = 25 section shows the inlet corner, but not that a marble parks there.
- The pinch and the thrown marbles needed motion over time.

**3. Confusing or missing**
- `inspire` for a marble run returned a spool and a phone stand.
- Render titles list every part with its hex colour and take up much of the image. Reference marbles are faint ghosts despite their `color`, and didn't appear in the studio view.
- Some notes were noise here: water left in the wheel, shaking "at 600 rpm" on a hand crank, and the same sharp-edge note for each pin.
- The panel's 7.7 mm bend appeared only inside a long note.

**4. What I couldn't do**
- I found no way to run loose balls through a mechanism while a joint turns. I wrote about 100 lines of C instead. I never tried `lands`; its docs describe a dropped part and mention no moving joint.
- I'd also have liked an STL export in assembled position.

**5. The one change that would help most**
Add a check that runs loose parts with a driven joint, such as `check circulates(marbles, drive: wheel, speed: 12 rpm, for: 30 s)`. It should report where parts stop, jam or leave, because the worst faults here all passed a clean build.
