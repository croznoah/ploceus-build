# k09-bike-rack-weld

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages or docs should have said**
- **13 welded parts never finished building.** Both full builds stopped at the CPU limit with "running when it stopped: what holds the moving parts", though the design has no joints or `assembly`. Removing the `weld` lines didn't help. The message should name the part pair and the cause. My guess is the coped tubes sharing exact cylinder faces, but I never confirmed it. A version with solid tubes crashed with "This is a bug in spade", with no line or part named.
- **`weld` on a coped tube joint:** "there is no corner between `leg` and `rail` with room for a fillet". That is the standard tube joint. The docs should say it isn't supported, or show how to write it.
- **Strength checks were skipped.** "FEA would need about 409,332 tetrahedra" is honest, but the advice ("a larger radius there (wider facets), or a chamfer") doesn't help a tube frame. The docs do warn that a thin lattice may have no answer and suggest a stand-in, but my solid-bar stand-in was refused too.
- **Kernel errors pointed at the wrong place.** Changing `deck_back` from 215 to 205, along with small moves of a leg and a bar, broke `leg2`, whose own numbers hadn't changed. The real weakness seemed to be the long 3D `sweep`. Drawing it as cylinders plus short bends fixed it. "Move one shape by 0.01 mm" led me into 20 trial builds in two scans. The message should suggest splitting the sweep.
- **Equal tubes crossing:** "faces tangent there" gave a fix that works, moving one by 0.01 mm. The docs should have a recipe for this common case.

**2. Would a view or digest line have shown it?**
- Renders showed missing legs, but not why. For the 13-part version, no picture came out at all, so a render that skips checks would have helped.
- A digest line such as "rail.side is one fitted spline face, straight stretches included" would have exposed the sweep problem.
- No view showed the weak pannier load case. My own frame script found that. A stress line per tube would have shown it.

**3. Other confusing points**
- `part leg[i, j]` is refused, while `at [for i in 0..2, j in 0..3: …]` is allowed.
- `low_tab[[1, 1, 2, 2][n]]` gave "unknown name `low_tab`… did you mean `low_tab1`?". It should say that a computed index isn't accepted there.
- The fused weldment is labelled "machined", with a note on holding it "11 ways up". There is no `made: welded`.
- The digest ends "3 checks pass" with no reminder that a loaded rack has no strength check. I had removed the ones that couldn't run and put my results in a comment.

**4. What I couldn't write or do**
- Describe a tube frame by its centrelines, with automatic copes, welds and closed ends.
- Solve it as beams, with bolts that can pivot.
- Check the welds in the tool. The fatigue limit I used (Eurocode class 36) came from my own knowledge, not the tool or a source I looked up, so it deserves an independent check.

**5. The single most useful change**

Add a `frame` feature: centrelines plus a tube size, giving coped tubes, a beam solve in milliseconds, and `safety_factor` and `weld_fatigue` at every joint. It would have avoided nearly all the trouble here.
