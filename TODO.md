# Panda Build: to do

Rewritten 2026-12-19 as the full list for a complete kernel and language. Earlier done work is in PLAN.md ("Progress"), agent-eval/FINDINGS.md and git history. Slicing and G-code are out of scope.

## Rules every item follows

- **Agent first.** Every feature is something an agent can write in one line and read back as text. Each result is a fact, number or warning in the digest, with where it happens and what to change. Pictures only add to that. A failure that only shows up in a picture is a missing check.
- **Intent, not mechanics.** The agent says what it wants (`mate`, `printable`, `deflection(...) <= 1 mm`). The kernel works out the order, sizes and maths. The kit teaches tools and checks, never object recipes.
- **Fast.** An edit-build-digest loop under 1 s for typical designs, and under 3 s for heavy ones. Every simulation has a time budget, is cached by the geometry it reads, and starts with a fast reduced model. Slower, finer runs only happen when asked or when the fast one is unsure. Nothing runs past its budget silently: it says what it skipped.
- **Never wrong, rarely refused.** Valid geometry or a precise refusal with a fix that builds. Track refusals as closely as failures.
- **Checked by checks, not reviewers.** No second-model reviewer. Every agent failure becomes a check, a clearer error or a tool. Interview the agent, and use unseen prompts in every eval round.

---

## 1. Kernel robustness

- [ ] Validate on every build and export: closed, manifold, oriented, no self-intersections, no slivers under tolerance. Each problem says which feature made it. A broken mesh is never exported silently.
- [ ] Loft fuzz case 422 (plane cutting a ruled loft along its seam needs an exact line) and g393 (marched curve end 3e-5 mm off)
- [ ] Near-coincident and tangent geometry: a dedicated fuzz family (faces 1e-5 to 1e-2 mm apart, tangent cylinders and spheres, grazing cuts)
- [ ] Spline against spline and loft against loft intersections: fuzz to 0 failures
- [ ] Hard fillet junctions: 4+ edges meeting at a vertex, fillets crossing earlier fillets, fillets that eat a whole face
- [ ] Shells: thin fins between curved faces; a shell of a loft plus a spigot ("offset of edge could not be fitted")
- [ ] Pointed cone tips (`cone(d1: 12, d2: 0, h: 15)`) and any revolve whose slanted line reaches the axis
- [ ] Standing fuzz targets: 100k random operations a night, 0 crashes, 0 hangs, 0 invalid solids. Every case that once failed kept as a regression test.
- [ ] Parameter-variation suite: every example swept across its parameter ranges, >99% valid, with each refusal explained
- [ ] Hang protection: every kernel operation has a step or time cap and fails with a reason instead of spinning
- [x] STEP import: offset surfaces, splines above degree 7, sphere faces over a pole, files from SolidWorks, Fusion, Onshape and FreeCAD

## 2. Kernel speed

- [ ] Profile budget per corpus design and fail CI when any design regresses by more than 20%
- [ ] Left from speed round 2: torus-section roots (~12%), triangulation incircle tests (~12%), mass integration (~10%), link-time optimisation
- [ ] `fillet outside`: 51–62 s today. Make it fast and partial: round what it can, skip thread faces, keep to a time budget, list what it skipped.
- [ ] Modelled threads (~5 s): build once per size and pitch, then place copies
- [ ] Patterns: one boolean against the whole pattern, not n booleans
- [ ] Display meshing at view-dependent quality. Exact meshing only for export and checks.
- [ ] Incremental work inside booleans: reuse the intersection curves of faces neither side changed
- [ ] GPU (wgpu) renderer in the app and for agent pictures, so a picture costs milliseconds

## 3. Modelling: freeform and organic

- [ ] Features on freeform faces: `on body.side(2)` of a spline revolve (E0516), and `add sphere` on a spline body (eyes, ears, handles on organic bodies)
- [ ] Smooth blends between bodies (a head on a neck, a handle growing out of a curved body) with a G1/G2 choice
- [ ] Loft guide rails and spine curves. Split spline outlines in lofts.
- [ ] Variable fillets along an edge, and variable-thickness shells
- [ ] Wrapping and projecting onto curved faces: text, outlines, patterns (text round a cylinder, a logo on a dome)
- [ ] Patterns that follow a surface (scales, dimples, knurling, grip texture) without one boolean per copy
- [ ] Sculpting by intent: `bulge`, `pinch`, `twist`, `bend` on a body, applied as exact deformations where possible
- [ ] Organic tools first, then retest the cat phone stand and other looks-driven prompts

## 4. Modelling: everyday features

- [ ] Arbitrary directions: `along` takes any vector or face normal. Radial copies (`at circle`) can face outward.
- [ ] Named points and segments in polygons and sketches, so faces don't shift when points are inserted
- [ ] `row(...)` with offsets from a face (`from: posts.top + 3.5`), not only centred
- [ ] One `along` law across several features
- [ ] Ribs and gussets by intent (`rib between floor and wall`), webs and bosses with automatic drafts and roots
- [ ] Teardrop and diamond holes for holes printed sideways
- [ ] Captive nuts: `hardware … nut:`, `nut_trap(side_load:, roof:)`. W0577 trying removal paths that slide and then drop. The "driver blocked" note only on holes a screw is driven from.
- [ ] Living hinges, compliant flexures and print-in-place joints as components with their rules built in
- [ ] Springs (compression, torsion, flat) and gear types beyond spur: helical, bevel, rack, worm, internal
- [ ] Lattice and gyroid fills as a feature (lightweight cores), meshed without huge B-reps

## 5. Language and edit stability

- [x] Stable references through topology changes: a face that splits or merges keeps its name or fails with "was split into a and b, pick one"
- [ ] `top`/`bottom` follow the way a feature grows, not the world. At least every error about a face says which way it points.
- [x] Recovery when an edit breaks later features: report the chain and suggest the smallest fix, and keep building everything not downstream
- [ ] Configurations and variants (`variant small { width: 40 }`), built and checked together
- [ ] Units and material on every quantity the simulations need (force, pressure, temperature, time)
- [x] An edit protocol by feature name in `panda mcp` (replace, insert after, delete) so agents never rewrite a file (`panda edit`, MCP `edit`: replace, insert-after/before, append, delete, rename with references, set)
- [x] Fix lines that fit the design: fillet and shell errors suggest a repair that was tried and builds, not a generic one (`panda_eval::fixes`: every applicable code fix is tried, marked `(tried: it builds)` or reworded)
- [x] Language reference stays under ~4k tokens as features grow. Long tails move to `panda docs` topics. (budget test in `panda-cli` docs)

## 6. Assemblies

- [ ] Mating: `mate lid.rim to base.rim`, `align pcb.mount to box.pilots`, `pcb on box.posts.top`. Parts placed by their relation, not by hand.
- [ ] Joint types beyond hinge and slide: ball, screw (lead), gear pairs, cams, belts, and coupled joints
- [ ] `check assembles(a, b)`: an insertion path exists, with multi-step paths (slide, then drop, then rotate)
- [ ] Assembly order: the sequence in which parts and fasteners go in, with tool access checked at each step
- [ ] Tolerance stack-up along a chain of parts: worst case and statistical
- [ ] `seated`/`clearance(featureA, featureB)` for parts meant to touch (a lid on a rim should not fail `gap >= 0.2`)
- [ ] `check moves` and the automatic hold check agree on screwed parts ("`screw` with `desk` on it falls over")
- [ ] A made part floating above what it should stand on gets a warning (W0548 covers reference parts only)
- [ ] Snap fits: the hook's arm, catch and holding-face coordinates in the digest; `check latched(...)`; say why a contact counts as a collision (W0570) rather than a snap
- [ ] Cable routing with a rigid plug that has to turn a corner (W0554 models only the passage's cross-section)
- [ ] Parts library: connector sizes, 28BYJ-48, board thicknesses, all from published drawings only

## 7. Simulation

Every simulation reports in the digest (a number, where it peaks, pass or fail against a `check`). Each has a time budget and is cached by the geometry and loads it reads. The fast model runs first and says its assumptions.

### Structural
- [ ] Loads and supports in the language: `load 20 N at hook.tip toward -z`, `fixed wall.back`, `pressure 0.2 MPa on tank.inside`, plus self-weight
- [ ] Fast reduced models: beams, plates and shells found from the geometry (arms, ribs, walls, hooks), deflection and stress in milliseconds
- [ ] Linear static FEA: from-scratch tetrahedral mesher on the B-rep, quadratic tets, sparse solver on all cores, adaptive refinement where stress peaks. Default budget 2 s.
- [ ] `check deflection(part, at: …) <= 1 mm`, `check stress(part) <= material.yield / 2`, `check safety_factor(part) >= 2`
- [ ] Stress concentrations at sharp inside corners, with the fillet that brings them down
- [ ] Printed-material behaviour: strength across layers lower than along them (orthotropic), set by the part's print orientation. Material table for PLA, PETG, ABS, ASA, TPU, nylon, CF blends.
- [ ] Snap-fit strain and force (insert and release), living-hinge strain, compliant mechanism deflection
- [ ] Fastener pull-out and bearing in plastic, heat-set inserts, thread stripping
- [ ] Buckling of thin walls and columns (linear eigenvalue)
- [ ] Fatigue for parts that flex repeatedly (cycles to failure from a material S-N table)
- [ ] Creep under constant load (shelves, hooks, clamps) over a stated time

### Motion and dynamics
- [ ] Dynamic rigid bodies with momentum (falls, bounces, tumbling, rolling), beyond the quasi-static engine
- [ ] Mechanism kinematics: drive one joint and trace the rest (linkages, gears, cams), with ranges, dead points and collisions over the cycle
- [ ] Forces through mechanisms: torque at the input for a load at the output, joint reaction forces
- [ ] Springs, motors and friction in motion runs
- [ ] Contact and wear points: where parts rub over a cycle and how far

### Thermal and fluids
- [ ] Steady heat conduction: hot spots near motors, LEDs, boards in enclosures; `check temperature(part) <= material.softening - 10`
- [ ] Glass-transition and heat-deflection checks against the material (a PLA part in a car, near a heated bed, holding a hot drink)
- [ ] Airflow through enclosures and ducts: fast network model of openings and fans first, optional coarse CFD later
- [ ] Water: flow paths, drainage time, where water pools, beyond `water_held`
- [ ] Thermal expansion between parts of different materials (fits that bind or loosen)

### Properties already partly there
- [ ] Extend tip-over and standing water to moving parts and loaded states
- [ ] Heavy-solid warning (an 800 g solid head was visible only in the bill of materials)
- [ ] Centre of mass, inertia and balance reported for parts that spin or swing

## 8. Printing, design side (no slicing)

- [ ] `printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG }` read by every check that depends on it (W0530 no longer assumes 0.4 mm)
- [x] Print orientation per part (`print: -y` or automatic, picked for supports, strength direction and bed area) and used by export
- [ ] Overhang, bridge and unsupported-island analysis on the exact geometry, at the chosen orientation, with the faces named (done: analysis, faces named, a turn-the-part fix that builds, and for a ledge a brace line (the inside edge chamfered at 45 degrees) offered only when it was built and checked to clear it; left: a brace for ledges where that chamfer does not fit (an arm flush with its stem needs the rib/gusset feature from section 4), buildable shape fixes for sloped overhangs, islands and long bridges, and a teardrop fix for level holes, which needs the teardrop shape from section 4)
- [x] Clearances and hole sizes from the printer and material (fits that work as printed)
- [x] First-layer checks: sharp bottom edges, elephant-foot-sensitive fits, small contact areas on the bed
- [x] Export: 3MF in print pose, parts laid out on one or more plates, per-part material and colour, the `single_solid` and manifold checks passing first
- [x] Material and mass estimate per part (no print-time estimate, which needs a slicer)

## 9. Agent loop

- [x] Every check result, simulation and refusal in one digest format with stable codes, so agents learn one shape (notes now get their code where they are found: `Note::new`, N0999 retired)
- [x] Digest size budget: summarise past a limit and let the agent ask for detail by feature
- [ ] Looks-driven prompts: a renderer good enough to judge looks (soft light, ground shadow, filament colours). Make `looks(...)` hard to skip on a vibe request without a reviewer model.
- [ ] Replace the heuristics in W0549 and the requirement-comment keyword match with a better signal (a held device's own sockets)
- [ ] Grommet-style judgment (a cap that must go on over cables): watch for a pattern before adding a check
- [ ] `panda sweep` and `panda optimize` extended to simulation results (minimise mass with `deflection <= 1 mm`)

## 10. Validation

- [ ] Fresh unseen agent prompts each round, on Sonnet and Opus. Full re-run of the held-out and large multi-part sets after each kernel or language round.
- [ ] 1,000+ real-world parametric designs as a corpus, all building, all valid, all within their time budget
- [ ] Simulation checked against closed forms (beam, plate, pressure vessel, conduction) and against a reference FEA solver on a set of parts
- [ ] Representative physical prints for the fits, snaps, hinges and loads the checks claim, with results logged against the predictions
- [ ] Refusal-rate tracking next to failure rate, so robustness never comes from refusing more
