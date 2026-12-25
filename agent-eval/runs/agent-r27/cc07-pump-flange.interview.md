# cc07-pump-flange

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **M12 holes also cut the pump plate corners.** I wrote `cut hole(d: dn_hole) on dn25.top at dn_pts through`, and `through` ran on past the 40 mm gap into the plate. No warning said so. It should say: "`m12` also cuts `plate`, 40 mm past `dn25`; use `through wall` or a depth".
- **Nut drawn in the wrong place (W0584).** The bolt was followed through a 13.5 mm hole but not through 13.9 or 14 mm. The message blamed the gasket: "make `gasket` clear it". It should say: "the d14 hole in `adapter` is too wide to count as an M12 hole, so the nut was put before it". The N0201 note did say this when `at` named the 14 mm hole itself. 14 mm is the usual flange hole for M12, so I had to accept a wrong picture.
- **O-ring warning (W0594).** It said the ring "buckles out of the groove" and offered `32x3`. It only compares the ring with the inner wall. With pressure inside, a face seal is normally sized to the outer wall, and this ring matched it exactly. The assembly doc gives only the inner-wall rule ("1 to 3 % shorter than the groove's inner wall"). Both should ask which side the pressure is on.
- **Groove floor.** `cut tube(… h:)` placed with `at` gave no `floor` face, while `depth:` with `on plate.bottom` did. E0641 said "cut away, or it ran out of the part", which was not the reason I could see. It should suggest the `on` form.
- **My own syntax slips.** I put `depth` after `at`, and used a plain tolerance on a flat face. Both error messages gave the right fix.

2. **Would a view have shown it?** Yes for the plate corners: the `--part adapter` iso-back and bottom views showed the notches, and that is how I found them. In the digest, "5 holes or loops through" was a hint, since nine were expected. The x=0 section and the assembled views showed the nut misplaced once nuts were drawn.

3. **Other confusing or missing things**
- E0646 said position is "of something round, and `adapter.m12` is not one". It was a hole pattern broken by the unwanted cut, so the message hid the real cause.
- `--section x=y` is refused. A diagonal cut would show both bolt circles here.
- The hardware search has nothing for `DN25 flange`, so I used sizes from memory.

4. **What I could not write**
- An M12 clearance hole of 14 mm: `hole(M12 clearance, d: 14)` is refused.
- A pipe flange by its standard size.
- The pressure side of an O-ring.

5. **Most helpful single change:** warn when a `through` cut crosses open space and cuts a second feature of the same part. That fault was silent and would have spoiled the part. Following bolts through wider holes comes next.
