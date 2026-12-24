# m12-truck-crate-feet

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Overstretched foam passed.** The first end-on jolt check said `pass`, but its bracket read "stretched 43.2% at most, pe35 takes 41.4% once: it cracks or stays bent". The summary still said "0 warnings". That should be a warning naming the load case and the place.
- **Foam stiffness.** `pefoam` is listed at 0.001 GPa. I replaced it with 0.22 MPa from general knowledge, and the jolt travel went from 2.58 to 13 mm. Neither the table nor the check says which foam density or how much squeeze the figure is for. It should, and should say that real foam does not follow one straight-line stiffness.
- **`modulus`.** I guessed the word before reading the materials page, which lists `E`. The E0623 message gave the full list, but "did you mean `E`?" would be quicker. Checks also still showed `pass` in that build, using the stock stiffness. They should be marked "not valid until fixed".
- **`made: cut`.** My cushion is three glued blocks, so W0768 was fair. Its fix, "take it through, or say `made: machined`", never mentions gluing up separate pieces.

**2. What would have shown it**
The check line did show the overstretch, but only in brackets. No render I made showed it. A view of the squeezed shape, coloured by stretch, would have. The section view showed the 30 mm gap between the walls, but not that they were too short.

**3. Confusing or missing**
- "see W0570" appears in the motion notes, but no W0570 was printed. The details were under N0593.
- N0593 says the instrument "runs into" the upper cushions, although they leave with the lid. I found no way to state the order, but did not search the assembly docs for one.
- After I removed `made: cut`, N0760 still called the part "85 mm sheet".
- My search of the topic docs for foam, cushion and crate found almost nothing useful on packaging.

**4. What I could not do**
- Describe one part as glued from several cut pieces, with a cut list. I wrote that list by hand. Separate parts might have worked, but I did not try them.
- Give foam a measured squeeze curve. I saw no such setting.
- I worked out the bounce frequency by hand. I did not try `natural_frequency` or `survives_drop`, so I can't say whether they suit this.

**5. The one change**
Make any `flex` check warn when the material is stretched past what it recovers from, even if the distance limit passes. Next would be a short packaging foam section with squeeze curves and a worked example.
