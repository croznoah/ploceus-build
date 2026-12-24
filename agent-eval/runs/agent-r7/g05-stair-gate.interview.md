# g05-stair-gate

## Problems

A reviewer passed the design.

## Answer

**1. Problems and the messages behind them**
- **FEA would not run on the full bracket.** This cost the most effort.
  - The skip message blamed small facets: "a larger radius there (wider facets), or a chamfer, meshes far coarser". Chamfering the tips only cut the lean estimate from about 217,000 to 158,000 tetrahedra, and it still skipped. Then the message changed to "its walls are thin for its size" but kept the same radius advice.
  - It should give the limit next to the estimate, name what drives the count, and suggest a slice if the profile repeats.
- **`fixed bracket.post_slots within x 44.9..45.1` picked the wrong area.** It matched only 26 mm², where I expected roughly 800. There was no warning. It should say "only 26 mm² matched; the face at x 45 belongs to …" if that is the cause, which I did not establish.
- **`post_slots.side` failed (E0641)** because a polygon cut has only `side(1)`, `side(2)` and so on. The message listed those but not which way each faces.
- **Zip ties gave W0577, "locked together".** The fix suggested opening the cut or splitting the part, which is wrong for a threaded strap. Marking the ties `soft` cleared it, but the message didn't suggest that.
- **My own errors:** the first tie shapes overlapped the bracket, and W0520 caught that correctly.

**2. What would have shown them**
- The `loads` block showed the 26 mm² area. A render with held and loaded faces coloured would have been clearer.
- The section at z=70 showed the tie path well.
- No view would have predicted the FEA skip.

**3. Other confusing points**
- "Safety factor at most 335" is easy to misread as good news. It is only an upper bound and proves nothing.
- With the strength checks removed, the build ends "4 checks pass" although loads are declared and strength is unproven. I removed those skipped checks and left a comment, which makes the final digest look cleaner than the evidence is. The digest should say "loads declared, strength not checked".
- N0303 says the tube "does not stay", although ties hold it.

**4. What I could not write**
- A zip tie threaded along a path, with its tension and holding strength.
- Friction, to check the bracket sliding down the post.
- A strength check on a repeating slice inside the main design. I used scratch files in `ideas/`, which are not saved, so the 4.9 result cannot be rerun from the delivered file.

**5. The single most useful change**
Let strength checks solve a repeating slice or symmetric half, for example `check safety_factor(bracket, slice: z 0..21) >= 3`, and have the skip message suggest it. That would keep the lean proof in the design, and might have let the pull case be solved. It never was: even its slice was too large.
