# cc13-marble-lift-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what was missing or wrong**

- **Helix sweep turns its outline.** The docs say of `helix`: "The outline's +x points away from the axis and its +y **down** the axis". With a polygon outline, the section turned as it climbed. The build gave no warning about that, and in the d 37 test it said "0 errors, 0 warnings". Either fix it or say: "only round outlines keep their attitude; for an auger, twist a section". My first symptom was overlap warnings, whose fix text ("move one, or make room") pointed the wrong way.
- **Cuts in a twisted body fail.** The message was "boolean produced an invalid body: edge 53 is used by 1 coedges… Euler–Poincaré fails". It gave no fix. A blind socket failed five ways. A full-length keyway worked, then failed again when I mirrored the screw, until I tried a start angle of 200. It should name the likely cause (a cut into twisted faces) and suggest something to try. I don't know the real cause.
- **`at joint` failed** with "`at` needs a value". `joint` was a list built with `[for …]`. The message doesn't say whether the name or the list was the trouble. I changed both, so I still don't know.
- **Tilted `along` flips the axes.** `along [0, 0.12, 1]` ran the outline's x and y opposite to the world's, while `along [0, -0.13, 1]` did not. I didn't find this in the parts of the docs I read. The digest should print where the outline's x and y point.
- **The marble jam was mostly my miss.** I had doubts about the entrance, and my first reply only said to test it. The tools also passed it: "moves freely, hits nothing" covers the screw, not a loose marble.

**2. Would a view or digest line have shown it?**

- Helix: yes, a section at y=0 showed it at once. The digest's x range (-36 to 34 for a 37 mm screw) showed it too.
- Flipped channels: yes, the iso view and the z=33 section. The only failed check was a thin wall.
- Jam: no still view shows it. I wrote my own contact simulation in C.

**3. Other confusing things**

- W0577 said the screw halves were "locked together" when the real fault was the failed socket. It did add "may only come from `screw_up.socket` failing", which helped.
- "NOT FINISHED: stopped after 85 s of processor time" came up twice, both times with a broken screw. Strength checks were also skipped when time ran out, and one passed on a later build after I changed what was held.
- `--detail all` is very long. I had to filter it with grep.

**4. What I wanted but couldn't do**

- Drop several loose marbles into a turning screw and check that they come out. `lands` handles one part let go with everything still. I didn't read the sims topic in full, so something there may come closer.
- Write a one-line auger with a chosen section and hand.
- Mirror a whole finished part. I only saw `mirror x` for copies and didn't look further.

**5. The one change that would help most**

A check for loose parts in a moving mechanism, such as `check carries(marble, by: screw_up, to: track)`, reporting where a part gets pinched. It could have caught the jam before you did. Next would be a proper auger shape that survives later cuts.
