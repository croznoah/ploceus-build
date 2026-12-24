# m05-gear-clock

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Negative loop range.** `for i in -8..8: up[i] = cut …` gave "expected `=` after the feature name, found `[`", with the fix "every feature line is `up = <shape or operation> …`". I guessed the negative start was the cause, changed to `1..17`, renamed the features in the same edit, and it built. So I never isolated which change fixed it. The message should name the real cause, for example "a loop that numbers features must start at 0 or more" or "`up` is reserved", whichever is true.
- **D-bore flat on the wrong side.** I put the shaft flats at the bottom and the bores came out with flats at the top. The shapes doc does say "The flat is on the face's +y side; turn it with `spin`", but I only saw that line in a grep and didn't work out what it means on a face looking along y. W0520 caught the overlap, but its fix was generic. It could say "the flats face opposite ways: `spin 180`".
- **W0755 on the knob bore.** One build said a chamfer "does not clear it (checked on a copy)". After I widened the bore, the next said "chamfer the bottom edge … (not tried in time)". That chamfer then caused a W0598 sliver. A shallow counterbore worked.
- **Strength checks.** `assembly_safety(case)` and `safety_factor(case)` never gave a result, and the arbor's torsion check didn't either. I removed them and used rough hand estimates, which I told the user.
- **A result that changed between builds.** The hour hand, unchanged, went from 2.47 (pass) to 1.97 (FAIL) on a rebuild, because a different mesh was used. The digest should say that the figure moved and by how much.

2. **Would a view have shown it?**
- **Flats:** a section through the stub at y=-31 would have. The digest's bore line gives "flat 3.2 from centre" but not the direction. "flat faces +z" would have settled it.
- **Loop and solver problems:** no view would have helped.

3. **Confusing or missing**
- "FEA did not run … build again and it goes on from there": I did that for the arbor, and the next build said it needed about 162,614 tetrahedra, more than the budget allows. It should have said so the first time.
- W0740 reported the twist case as "loaded in case `twist` (0 N)", though it was a 0.6 N*m torque.
- My chained command hit the CPU limit and the later renders were lost. The limit is documented, but the build doesn't warn how much CPU time the FEA will take.
- The motion check covers 3 turns by default, in which the hour wheel turns only 90°. The note says so clearly, but only in the `--detail` text.

4. **What I couldn't do**
- Give the raised numbers their own colour within the dial part. I found no way to do it, though I only searched the docs with grep.
- Get a torsion result for a simple stepped shaft with a gear on it.
- Get a tipping figure. I didn't find a check for it in a quick search, and estimated about 3 N by hand.

5. **Most helpful single change:** make strength checks dependable on ordinary printed parts. Simplify small details such as slots and gear teeth away from the load automatically, add a torsion formula for shafts, and give the same answer on every build. That took the most rework here, and it left the case and the arbor without a computed result.
