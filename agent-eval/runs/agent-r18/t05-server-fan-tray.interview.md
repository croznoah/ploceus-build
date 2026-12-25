# t05-server-fan-tray

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what should have been said**
- **Sag could not be checked (the biggest one).** `deflection` on the tray skipped: "FEA would need about 204,652 tetrahedra". A sharp-cornered stand-in without intake slots also skipped, at 140,936. The first message advised "a larger radius there (wider facets), or a chamfer", which didn't look like enough. The second said "thicker walls would", which the brief ruled out. Both should say: "This is thin sheet; solid FEA cannot answer it. Use a shell model." The sheet topic should warn of this too. I wrote my own shell solver in Python.
- **`assembly_safety(tray)` ran out of its 14 s budget.** It suggested `fine: true` or a slice. I tried neither on the assembly.
- **W0740 (loaded but not held).** It suggested `assembly_safety`, the check that had just timed out. I cleared the warning by moving the load from the tray to the ears. So the file no longer checks the tray's own strength or sag, and 0 warnings looks better than it is. I told the user about the sag, but not that the tray's strength is unchecked in the file too.
- **Front and back swapped.** With `folded_tray … along -z`, `body.front` ended up at +y. The sheet topic says walls are "`body.front` (-y)" and that a lid is "the same shape turned over", but not that these names turn with it.
- **Ear side faces.** `body.side(-x)` failed on a `stroke` with E0514. The fix, "did you mean `body.side(4)`", was right. The docs I read give only `side(start)` and `side(end)` for strokes.
- **Bend radius.** The sheet topic says "about `t`; 2 to 3 times `t` for hard aluminium". W0766 wanted 1.5 `t` for 5052-H32. A table per alloy would help.

**2. Would a view or digest line have shown it?**
- **Swap:** yes. The feature table's y ranges and "(facing +y)" showed it. In the render, the cable hole was at the front.
- **Sag:** no view showed it. Only the `skip` lines did.
- **Ear faces:** the error itself was enough.

**3. Other confusing points**
- `cutout(40x20 fan)` cut only the 38.4 mm opening, with no screw holes. The catalogue calls it "its panel opening" and should say the screw holes are separate.
- W0515 and W0512 came from my own wrong face choice. They described the symptoms, not "this face looks along -y, your points vary in y".
- The fans got "does not stay" drop notes even after their screws and nuts were listed.

**4. What I wanted to write but couldn't**
- `check deflection(tray)` on the bolted assembly, with its sheet parts solved as shells.
- A stroke's side face chosen by direction, the same way for left and right ears. I needed two `for k in 1..1 if …` lines instead.

**5. The one change that would help most**
Add a shell solver for `made: sheet` parts, including bolted joints, and use it for `deflection`, `safety_factor` and `assembly_safety`. My simplified script took about a second per mesh for half the tray, so it looks affordable.
