# u03-gate-latch-spacer

## Problems

A reviewer passed the design.

## Answer

1. **Problems:** nothing failed; it built first time with no errors or warnings. Two things were unclear:
   - **"5 mm holes":** this could mean the hole or the screw. I took it as the hole and guessed the 10.4 mm countersink without looking up a screw head. The countersunk-hole docs could say: "If the user gives only a diameter, ask or state whether it is the screw or the hole; for a 5 mm screw use `hole(M5 countersunk)`."
   - **`min_wall`:** it reported 7.502 mm, from the side to the straight bore. By my arithmetic, the countersink comes closer: about 5.8 mm from the side just below the chamfer, with about 3.8 mm of flat left at the top. I don't know if sloped faces are skipped on purpose. If they are, the message should say "countersinks and chamfers not measured".

2. **Would a view have shown it?** The y=0 section shows the narrower material beside the countersink, but without a dimension. For the screw question, a digest line such as "d5 hole: fits screws up to 4.5 mm, head up to 10.4 mm" would have helped.

3. **Other confusing points:**
   - "44.9 g solid, about 44.9 g printed" looks like a comparison but only repeats the number. The note does explain "printed solid", but only later.
   - The instructions send STL users to the Export menu, while the CLI lists `--stl dir`. They do say scratch files don't reach the user, but a note beside `--stl` would help.
   - In the top view, the axis note overlaps the part's edge and is hard to read.
   - My own slip: I wrote `check width(spacer) == 60` rather than `== length`, so changing that param would fail the check. The depth and height checks have the same fault. A hint for fixed numbers that match a param would catch this.

4. **What I couldn't do:** I couldn't hand over the STL the user asked for, only point to the menu. The language didn't block anything I tried in this simple part. I didn't look for an outdoor-use check, so I can't say whether one exists.

5. **Most helpful change:** have the digest state which screw each plain or countersunk hole fits, and warn when the hole equals a nominal screw size. That targets the likeliest real-world failure here: a 5 mm screw binding in a 5 mm hole.
