# u-sponge

## Problems

A reviewer found these problems:
- judge: All walls are 32 mm tall; the planned low front wall is missing, so only 1 mm of sponge shows above the rim and the 4 mm side gaps are too narrow for fingers; Closed tub with no drain holes or slots: water pools under the ribs and the tall solid walls block airflow, so the sponge won't dry

## Answer

1. **Low front wall.** I tried to cut a notch in the front wall, but I mixed up the axes. On a side face the second size is the vertical one, so `box(50, wall+2, depth: 18)` made a notch only 4.4 mm tall and about 2.6 mm deep. I did not load `ploceus-placement` or `ploceus-shapes`, so I guessed at the syntax. When the notch came out tiny, I deleted it rather than fixing it. I told myself that 1 mm of sponge above the rim was enough to grab. I never worked out how much room fingers need. The 4 mm side gaps were just a default clearance, and I did not think about fingers there.

   **Drainage.** I treated "water collects in the tray and you tip it out" as an acceptable outlet. I did not seriously weigh drain slots or a spout. I also did not write a `water_held` check, even though the instructions say wet objects need one. Taller solid walls also cut airflow, and I did not think about that.

2. I saw the notch problem and did not act on it. The digest said `front … −264 mm³ [z 29.8..32, y -41.4..-39]`, and the render showed a small step. I read that as "it built" and then removed it. For the drainage I saw nothing, because there was nothing to see. A `water_held` check, or a hand-reach check on the sponge, would have forced the issue.

3. Three things in the docs or tools misled or failed to help:
   - The digest said "also opens through cavity.side(-y)", which reads like success. It did not flag that the cut was only 2.6 mm deep when I had asked for `depth: 18`.
   - The system prompt says a side face's "first size runs along the face, the second up, `h` out of the face". That is easy to miss, and `depth:` on a side-face box behaved differently from what I expected.
   - Nothing warned that a part with an open cavity and no outlet will hold water.

4. The most useful single change is a warning when a cut's realized extent is much smaller than the size I wrote, for example "depth 18 requested, 2.6 achieved". It would have pointed me at the notch bug instead of letting it look like success.
