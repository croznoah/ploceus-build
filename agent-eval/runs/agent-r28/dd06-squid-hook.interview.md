# dd06-squid-hook

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message should have said**

- **Mantle, fins and head (E0520).** My first build gave 12 errors, nearly all the same failure at (22.988, 0, 89.806).
  - The error blamed `squid.head`, and the fix said "change the size there a little (a fillet of 1.25 instead of 1.2)". There was no fillet, and that point is up by the fins, not the head.
  - I think the cause was the fins' flat face lying exactly on the loft's widest line. Moving the fins 3 mm cleared it, but I changed other lines in the same build, so I can't be sure.
  - The useful clue was the W0598 sliver warning on `fins`, but it came last and said "may only come from `squid.head` failing", which points the wrong way. It should say: "`fins.bottom` lies on the mantle's widest line; move it 0.5 mm or more. The later failures probably come from this."
- **`rests` with FEA.** Adding the wall made the solve run out of budget. The message suggested `fine: true` or "a slice of the part", but didn't show how to write a slice. I never got a result with the wall included.
- **`ignore:`.** It was refused because "a load or support of case jackets is on a feature that `ignore:` leaves out", followed by every ignored feature. I had asked only for case `grab`. I guess the clash was `rests squid.back` touching those arms, but the message should name the exact line and feature.
- **Safety factor 0.** At `arm_d` 25.5 a bad mesh gave "peak unbounded MPa" and the advice "make `squid` about 44721× deeper". That should be "no result: bad mesh", not a FAIL with a design fix. 25.3 and 25.8 gave no answer for the check either, so I chose 25.2 partly because it solved.
- **Deflection.** I removed my 2 mm check after it failed without the wall and could not be solved with it. My reply gave the movements but should have said I dropped that check.

**2. Would a view or digest line have shown it?**

- **Fins:** the W0598 line did, but it was buried. A zoomed render might have helped; I didn't try one.
- **Arms too thin:** the `structural:` note showed this clearly.
- **Bad mesh:** the detailed N0600 note did, with "min dihedral 0.02 deg", but it also said "results are still valid".

**3. Other confusing or missing things**

- `flat.floor` was refused because it "is where the cut comes out of the part". For a cut `along -y` from a free point, the docs I read didn't say which end is the floor.
- The first digest was very long because the same error was repeated for each later feature, and the list was printed twice. I then filtered the output with grep, so I may have missed some notes.
- `fits_bed` passed at 224.9 mm long on a 220 x 220 x 250 bed. I assume it tried another pose, but the pass line didn't say so, even though the part has `print: +y`.

**4. What I couldn't write or do**

- Make a wall contact that solves on a full organic part.
- Put ball ends on the hook tips without support. I used fillets instead, which look fine.

**5. The single most helpful change**

Make FEA reliable on organic shapes with `rests`: simplify small facets automatically, and report a bad mesh as "no result", never as a safety factor. That took more of my builds than anything else.
