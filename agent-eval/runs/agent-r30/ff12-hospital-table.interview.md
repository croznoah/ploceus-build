# ff12-hospital-table

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Whole-frame strength:** `assembly_safety` and `weld_safety` were skipped: "about 193,601 small pieces to solve, at most 60,000". The docs I read give no such limit, and a 3 mm tube frame passes it easily. The sims doc should state it and show a tube-frame example. The skip should name the parts using the most pieces.
- **Weak column foot:** `weld_safety` passed at 7.21 while the tube wall beside the weld was at 0.635. That figure came only from a side remark in `assembly_safety(beam)`: "`post` is nearer its limit". `weld_safety` should give the wall's figure too.
- **`accept W0645`:** I wrote `accept W0645 inner` and got "matches no warning this build reports", though that build listed W0645 for "weld inner to arm". It should say "this warning has no part name; write `accept W0645 "why"`". That form accepts all of them at once, including future ones.
- **W0645 on rounded tubes:** "make the bead smaller, or leave room for it" doesn't help with square tube. It should say to use a groove weld there, and how to write one.
- **W0521:** it said the M6 screws "cross a 30 mm gap", while N0201 said they were "held by an insert". I never found out why; the two should agree.
- **W0640:** it said "nothing holding the parts still" although `rests` lines were listed. It should say that `rests` on other parts doesn't hold the loaded part.

**2. Would a view or digest line have shown it?**
- **Weak foot:** no render showed it. A stress-coloured view of welded joints would.
- **Knob too short to clamp:** the section view at the knob showed the layout, but I found the fault by comparing the catalogue's "thread l 18 mm" with the wall and boss. No warning came up, partly because I had drawn my own longer stem. A line such as "knob thread ends 0.5 mm short of `inner`" would show it.
- **Separate knob solids:** the digest did say "2 SEPARATE SOLIDS", but only in the part line.

**3. What else was confusing or missing**
- Checks were skipped because "the time a build has for longer runs went on the other cases", with the advice "build again". I had to rebuild several times.
- `bore.top` failed because a cut box names its faces `floor` and `opening`.
- The catalogue has no braked castors, indexing plungers or rectangular tube caps.
- The digest is long: "over the budget of 8000".

**4. What I couldn't do**
- Put real rectangular tube in with one word, with its corner radii.
- Solve the welded frame as beams, with castors as supports.
- Check tipping with the castors swivelled the worst way. I did that by hand.
- Keep the joint stand-ins tied to the design. They are separate scratch files with retyped sizes and aren't saved, so they won't follow later edits.

There are also gaps I should have reported: I never solved the welds between the base crossbar and the legs, or those at the castor pads. No digest line listed them as unchecked.

**5. The single most useful change**
Add a beam or shell solver for welded tube frames, so one `check` covers the whole frame, its welds and the walls beside them, and lists any weld it didn't check.
