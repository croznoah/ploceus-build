# h10-drone-arm

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message, doc or tool should have said**

- **Strength checks never ran on the lattice.** `safety_factor`, `deflection` and `natural_frequency` were all skipped: "FEA would need about 232,363 tetrahedra… thicker walls would".
  - Thicker walls are the wrong advice for a part meant to be light. It should offer another solver (voxel, shell or frame), or say early that thin lattices can't be solved.
  - The frequency skip said to put `fine: true` in the check's brackets. I did, and it still failed, now with "cap 120000". It should not suggest that when the estimate is already over the fine cap.
  - I wrote my own solver, and removed those three checks from the file. So the final "4 checks pass" contains no strength check; only a comment in the file says so.
- **Outline functions.** The docs show `key(grow: …)` for a named outline. `down(i, grow: …)` gave "`down` has no `grow`… it takes: i". It should say whether `grow` can be used with an outline that takes arguments, and how.
- **`if … then … else` inside a sum** gave "expected `)`… found `1`", with the fix "write `)` before this". That fix was no help. It should say whether conditionals exist and show the form.
- **`^`** gave "there is no power sign: write `x * x`". That doesn't help with a fractional power. It should name `pow` or `exp`, or say there is none.
- **W0751** counted window edges of 12 mm or less, held at both ends, as needing support. Its fix was a 45° chamfer. It should recognise bridges and give their span.

**2. Would a view or digest line have shown it?**

- The front view and the y=0 section showed the lattice and bridges well.
- Nothing showed the main design fault, the soft root where thin struts met the bolts. A deflection or stress picture, or a "where the bend comes from" line, would have. I found it with my own solver's displacement profile.
- W0530 did usefully point out the thin walls, with coordinates.

**3. Other confusing or missing things**

- The STL comes out centred and in print orientation. I found that only after my solver failed on it. The "wrote w/arm.stl" line should say so.
- `check material(PETG).E >= 9 GPa` fails without printing the actual value. I had to bracket E and yield with trial checks.
- I guessed `rotate 90`; the error named `spin 90`, which was clear.
- Some trouble was mine: an unrefined first solver, and runs that hit the CPU and memory limits.

**4. What I wanted but could not do**

- Inset a parametric triangle in one step. I wrote seven helper functions for it.
- Ask for a lattice or truss between two chords directly.
- Run stress, twist and buckling on thin struts. I didn't try the built-in `buckling` check or a torque load here, so I can't say how they would do.
- I never tried `ploceus optimize`; I assumed it would be no use without working strength checks.

**5. The single most helpful change**

Add a solver that handles thin-walled and lattice parts, with a picture of where the part bends. My rough voxel version took a few seconds per case at coarse resolution, so it looks feasible.
