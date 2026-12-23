# a12-cat-drawer

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Slot direction:** I wrote `slot(4.5, 11)` for an upright slot and got E0325. Its fix, "write slot(length, width)", is right but incomplete. It should add: "to stand it upright, write `slot(11, 4.5) … spin 90`".
   - **Missing face name:** `latch.arm.side(-y)` failed with "a later feature removed it", yet `arm.side(1)` was still there, facing -y. It should say why the direction name stopped working. The suggested replacement was correct.
   - **Wrong suggestion:** for `catch.tab.side(+y)`, E0641 offered `side(2)`, which "faces -y tilted 36.9°". I needed the tilted rear face, `side(4)`. It should list the faces nearest the direction asked for.
   - **Stiff arm:** at 3 mm all checks passed, but I worked out by hand that release needed about 19 N. The digest gave movement at the tip, not at the barb. My `deflection(latch) <= 12 mm` check doesn't prove release either.

2. **Would a view or line have shown it?** The errors were already in the digest. No view I made showed the stiffness. A line such as "barb moves 3.8 mm, needs 6 mm to clear" would have.

3. **Confusing or missing**
   - The strength result says "round that edge" inside a `pass`, so it's unclear whether action is needed. I left those edges sharp and should have told you.
   - "2 separate pieces (two arms or legs share the load)" seems to describe the gap under the barb's undercut, not two legs.
   - N0103 says "material PLA" although both parts are PETG.
   - `render` reprinted the whole digest after `build`, which buried the new information.
   - I wrote the first draft in the same batch as the outlines doc lookup, so I hadn't read it yet. That was my doing.

4. **What I couldn't do:** I found no way to check that the arm bends, snaps past the catch on closing and releases when pressed. The motion check only slid the latch between its stops as a rigid part. I didn't search all the docs for one.

5. **Most useful change:** a snap-latch check that takes the arm, catch and press point, then reports release force, closing force, clearance and peak strain.
