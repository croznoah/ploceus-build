# p01-tamper

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should have said**
   - **Set screw not tensioned (the big one).** `assembly_safety` gave 4.02 at `base_d` 58 and 1.22 at 57, though that size hardly affects the joint. `tight: 1500 N` and `tight: 1000 N` gave identical results with no complaint. The sims doc says "screws through one part into another are found and tightened", with no exception for set screws. It should say: "0 screws tightened: M6x25 set screw is not modelled as clamping; `tight:` has no effect". A result like that shouldn't count as a pass.
   - **Failure advice.** "spread the load over more screws or a larger washer" sent me to try M8, which didn't help. It should have said that no screw was holding the joint.
   - **Wrong face hint.** E0641 suggested `side(2)`, which was the small chamfer; the rim was `side(3)`. E0646 then said "has no one size across: only something round does", though that face is round, just conical. It should say so and name the cylindrical faces.
   - **My own slips.** I left the name off a chamfer line and reused `seat` as a feature name. Both messages were clear.

2. **What would have shown it**
   - No render would have. The section showed the stud looking correct.
   - The clue was a missing phrase. My headed-screw test printed "1 screw tightened to 1500 N"; the set screw version only said "pressed with 1419 N, 30% of that slipping". A "0 screws tightened" there would have shown it at once.
   - In that test, a section view showed the screw upside down. The digest had it only as a note: "bites into nothing in the design". That should be a warning, with "head is at the wrong end?".

3. **Other confusing or missing things**
   - `tight:` is explained in the sims doc, but not beside `assembly_safety` in the params doc.
   - The set screw note gives the thread held in the base, but not in the insert.
   - W0760 reported a corner "93.6 mm" deep on a 58 mm part and suggested `fillet(19 mm)`. "Held 2 ways up" also reads like milling, not turning.
   - N0604 suggests printing the handle on its side without mentioning that a round handle would then need supports.

4. **What I couldn't do**
   - Model a tensioned stud between a tapped hole and an insert. I had to use a headed screw in a scratch file, so the final file doesn't check the joint.
   - Say the base is turned on a lathe; I found no such option in what I read.
   - Check total height by adding two heights (C0206).

5. **The one change that would help most:** have `assembly_safety` model studs and set screws as clamping, and always list which fasteners it tightened and to what force. Until then, it should refuse to pass when a listed fastener was ignored.
