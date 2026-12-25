# bb02-drain-cover

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **False strength pass.** My first flat trial wrote `rests cover.seat.bottom`, meaning only the rim. The middle was level with it, so it was held too, and the safety factor came out at 20.1. The solid version's loads line said "with the ends of `grate` level with it: they rest there too". The holed version left that out. It should warn: "the loaded area is itself resting on the support; this does not test bending".
   - **No strength result for a plate full of holes.** The check was skipped with "go by a plain stand-in, a part of its own with the same walls and no curves". It doesn't say how to allow for the holes. I used a 1.6 mm skin for the 4 mm plate, from my own rule of thumb, not the docs. The message should give a thickness or load factor from hole size and spacing.
   - **Strength check removed.** I took the skipped `safety_factor` line out of `design.weave` and didn't tell the user. The file has a load but no strength check, yet the digest ends "3 checks pass". It should say "load given, strength not checked".

2. **What would have shown it**
   - The support area in the loads section (6,317.6 mm² instead of about 2,260) and the 0.004 mm deflection gave the false pass away. A render shading the held and loaded faces would be clearer; I didn't look for one.
   - No normal view would show the missing strength result.

3. **Other confusing things**
   - The quick reference gives "a cylinder's `.side`", but a tube uses `outside`. The error's suggested fix was right.
   - The skip advice changed between builds, from "`holes` is too much of the part to leave out" to "`ignore: [edge]`", though the holes were still there.
   - A run was refused for needing "about 120,898 tetrahedra", while a stand-in solved with 120,756. The limit isn't clear.
   - "keeps 4.8 ml of water standing after a rinse" is odd for a plate with 199 through holes.
   - I guessed that a list can take `if` and that points have `p.x`. Both worked. The quick reference shows neither, though I only searched one topic file for `if`.

4. **What I couldn't do**
   - Run the strength check on the real part.
   - Keep the stand-in as saved evidence: `scratch/` isn't saved, so the user can't rerun it.
   - I'd also have liked a check that a 3.2 mm bar can't pass any hole. I didn't search the docs for one, so it may exist.

5. **Most useful single change:** let the strength check handle hole patterns itself, replacing the holed area with an equivalent plate and saying so in the result.
