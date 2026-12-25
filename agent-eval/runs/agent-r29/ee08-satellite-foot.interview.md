# ee08-satellite-foot

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

- **Memory crash.** My first full build, with one `assembly_safety` and three `weld_safety` checks, died with "memory allocation of 41879040 bytes failed". It named no check. The shell's advice to keep slow checks until the end helped, but the build should skip the check and say "`assembly_safety(socket)` needs about N GB: leave out these parts".
- **Weld checks not run.** The skip said "did not finish within its budget (7.4 s...)" and advised `fine: true`. I tried that on one check alone and it stopped at 7.1 s, so the advice was wrong here. "Ask it of a slice of the part" doesn't say how. I had to cut the model down by hand, and the strength checks are not in the delivered file.
- **Uneven results.** `assembly_safety(socket)` passed in a steel-only file, but was skipped in the full design with mats, slabs, mast and dish. The message should say which parts were included and what they cost.
- **Indexed parts in welds.** `weld side[i] to side[if i == 4 then 1 else i + 1] butt` gave "unknown name `side`", although `weld gusset_x[i] to socket` works. My guess is that the computed index is the problem. The message should say so; its suggested fix, `side2`, led to another error by its own account.
- **W0645 on round tube.** For a flat gusset on a 60 mm tube it said 362.8 of 378.6 mm "has no room for a 4 mm bead". That is an ordinary weld in practice. It was one reason I changed to a square socket.
- **Gusset direction.** With `along [-s, c, 0]`, opposite gussets landed in the same place. The placement doc says an outline's x "lies level", and the part I read didn't say which way it points.

**2. What would have shown it**

- W0520 and the x/y ranges in the digest showed the gusset overlap at once.
- The `weld_safety` failure (0.315) exposed the poor first centre joint. Its list of the other welds' values was useful.
- No view would have shown the solver limits. A cost estimate per check in the digest would have.

**3. Confusing or missing**

- Welded steel parts are called "machined", with notes such as "held 2 ways up".
- Rubber mats got filament lengths and print plates while I had them as TPU.
- W0740 kept saying strength "is not checked yet" when the check was in another file or had been skipped.
- The hardware search found no steel angle, and "square tube" returned only aluminium.

**4. What I could not do**

- Declare angle or square steel tube as stock and get a cut list with mitres. I drew the profiles by hand.
- Use a built-in check for wind tipping and sliding with ballast. I found `tip_angle(..., case:)` and `stays_put` in the docs but didn't try them; I used my own formulas, so those two passes only test my arithmetic.
- Keep the full strength checks in `design.weave`.

I also left the socket-to-centre-plate weld undeclared, because the arms hide most of that joint, and I should have told the user.

**5. Most useful single change**

Make strength checks on welded frames finish reliably, for example with beam or shell elements for thin sections, leaving out parts that carry no load. Failing that, add a built-in way to check one joint as a slice.
