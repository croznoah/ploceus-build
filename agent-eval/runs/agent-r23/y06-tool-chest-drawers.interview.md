# y06-tool-chest-drawers

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the tool should have said**
   - **Hinge leaves faced the wrong way on my first try.** The assembly doc says a leaf "goes out along its +x from the pin", but not where +x points after `along +y` or `along -z`. I needed `spin 90` on both. Add an example with a lid on a box; the current one only has two level boards.
   - **`if k == 2 { tabs = … }` inside a part** gave "every feature line is `if = <shape or operation> …`". It should say that `if` can't wrap features. My next try, a filtered list that came out empty, gave "this feature has no placement"; it should say "the list is empty when k = 1".
   - **W0769** says "a strip 2.9 mm wide … warps or burns away". The cause was a screw hole near an edge, which it didn't name. A 3.2 mm hole centred on a 9 mm board's edge can never leave the 4.5 mm it asks for. The sheet doc should give the smallest edge distance for screws.
   - **`assembly_safety`** skipped all three checks ("134,151 small pieces … at most 60,000"). I checked single boards instead, so the screwed joints were never tested.
   - **Lid strength** went from 6.0 to 0.59 with a sheet 0.2 mm thicker. The result should be marked as doubtful when one mesh spot causes it.
   - **`assembly_order`** failed on the catalogue's own hinge leaves. It passed only on a scratch copy without lid, hinges or pegs, made before the last 1 mm changes.

2. **What showed them**
   - W0520 and W0570 caught the hinge error, and a zoomed section confirmed the fix.
   - A render would not show the other problems. For the lid, only building at several thicknesses did.

3. **Confusing or missing**
   - N0300 first said the drawer stops at 0 mm on the runner. Later it said "past 0 mm it runs on 2 to 5 mm until `dr_front1` meets `back`", though the front should still meet the runner. I neither looked into it nor told the user.
   - N0305 said each side panel "tips over if tilted 1.8 deg", as if it stood alone. I estimated tipping of the whole chest by hand.
   - `accept` on the second, identical runner gave W0591, because the warning is reported for only one of them.

4. **What I couldn't write**
   - Optional features inside a loop.
   - A cord that limits the lid's angle.
   - I also didn't find a documented way to check lifting a drawer over its pegs, so that rests on my arithmetic.

5. **Most useful change:** make `assembly_safety` work on slotted, screwed plywood by simplifying corner reliefs and screw holes itself.
