# Ploceus: to do

Rewritten 2026-12-19 as the full list for a complete kernel and language; status brought up to date 2026-12-21 (branch `todo-complete`). Earlier done work is in docs/design.md ("Progress"), agent-eval/FINDINGS.md and git history. Slicing and G-code are out of scope.

Ticked = implemented and tested (the test is named after the item). "(partial: ...)" = some of it is in, with what is missing.

## Rules every item follows

- **Agent first.** Every feature is something an agent can write in one line and read back as text. Each result is a fact, number or warning in the digest, with where it happens and what to change. Pictures only add to that. A failure that only shows up in a picture is a missing check.
- **Intent, not mechanics.** The agent says what it wants (`mate`, `printable`, `deflection(...) <= 1 mm`). The kernel works out the order, sizes and maths. The kit teaches tools and checks, never object recipes.
- **Fast.** An edit-build-digest loop under 1 s for typical designs, and under 3 s for heavy ones. Every simulation has a time budget, is cached by the geometry it reads, and starts with a fast reduced model. Slower, finer runs only happen when asked or when the fast one is unsure. Nothing runs past its budget silently: it says what it skipped.
- **Never wrong, rarely refused.** Valid geometry or a precise refusal with a fix that builds. Track refusals as closely as failures.
- **Checked by checks, not reviewers.** No second-model reviewer. Every agent failure becomes a check, a clearer error or a tool. Interview the agent, and use unseen prompts in every eval round.

---

## 1. Kernel robustness

- [x] Validate on every build and export: closed, manifold, oriented, no self-intersections, no slivers under tolerance. Each problem says which feature made it. A broken mesh is never exported silently. (ploceus-kernel `validate.rs`, ploceus-cli `export_gate.rs`)
- [ ] Loft fuzz case 422 (plane cutting a ruled loft along its seam needs an exact line) and g393 (marched curve end 3e-5 mm off) (partial: 422 builds, `fuzz_regressions::loft_regressions`; no test or record of g393 found)
- [ ] Near-coincident and tangent geometry: a dedicated fuzz family (faces 1e-5 to 1e-2 mm apart, tangent cylinders and spheres, grazing cuts) (partial: the family exists, `fuzz_families::near_coincident_and_tangent`, refusals ~4.5%; NEAR-TANGENT invalid bodies still open, see the last section)
- [ ] Spline against spline and loft against loft intersections: fuzz to 0 failures (partial: families in `fuzz_families.rs`, failures kept as known in `nightly_regressions.rs`; not 0, SPLINE-BOOLEAN F5 open)
- [ ] Hard fillet junctions: 4+ edges meeting at a vertex, fillets crossing earlier fillets, fillets that eat a whole face (partial: eaten faces and crossing fillets build, `kernel_blends::fillets_that_eat_a_whole_face_round_it_fully`, `fillets_crossing_earlier_fillets_and_bosses`; 6-edge corners refused with a fix; JUNCTION, TERMINATE and three-round vertex blends open)
- [x] Shells: thin fins between curved faces; a shell of a loft plus a spigot ("offset of edge could not be fitted") (`kernel_blends::shell_of_a_loft_with_flange_and_spigot`, `thin_fins_and_webs_between_round_faces_stay_solid`)
- [x] Pointed cone tips (`cone(d1: 12, d2: 0, h: 15)`) and any revolve whose slanted line reaches the axis (`kernel_blends::pointed_cones_*`, `revolve::pointed_cone_full_turn`)
- [ ] Standing fuzz targets: 100k random operations a night, 0 crashes, 0 hangs, 0 invalid solids. Every case that once failed kept as a regression test. (partial: `fuzz_nightly` runner, 100k-operation runs done and every failure kept in `nightly_regressions.rs`; not scheduled nightly, known failures not 0)
- [ ] Parameter-variation suite: every example swept across its parameter ranges, >99% valid, with each refusal explained (partial: `ploceus sweep-all`, last full run 2026-12-20 15556 points, 95.6% valid, 3.6% refused, 0.76% failed, corpus/history.tsv)
- [x] Hang protection: every kernel operation has a step or time cap and fails with a reason instead of spinning (ploceus-kernel `budget.rs`; every feature line has a time budget, ploceus-eval `validate.rs`)
- [x] STEP import: offset surfaces, splines above degree 7, sphere faces over a pole, files from SolidWorks, Fusion, Onshape and FreeCAD

## 2. Kernel speed

- [x] Profile budget per corpus design and fail CI when any design regresses by more than 20% (`ploceus bench`, ploceus-cli `bench_budget.rs`; timing fails on the second machine, see below)
- [ ] Left from speed round 2: torus-section roots (~12%), triangulation incircle tests (~12%), mass integration (~10%), link-time optimisation (partial: torus roots by bracketed Newton and faster mass integration landed; incircle tests not done; no `lto` in Cargo.toml)
- [x] `fillet outside`: 51–62 s today. Make it fast and partial: round what it can, skip thread faces, keep to a time budget, list what it skipped. (`round_budget::thread_edges_are_left_as_modelled_and_the_budget_is_kept`, 5 s budget, untried edges in W0524; still load-dependent, SLOW below)
- [x] Modelled threads (~5 s): build once per size and pitch, then place copies (`speed_paths::a_thread_is_modelled_once_per_size_and_placed_anywhere`)
- [x] Patterns: one boolean against the whole pattern, not n booleans (`speed_paths::a_pattern_is_one_tool_with_its_copies_side_by_side`)
- [x] Display meshing at view-dependent quality. Exact meshing only for export and checks. (ploceus-kernel `display.rs`)
- [x] Incremental work inside booleans: reuse the intersection curves of faces neither side changed (`pair_cache::unchanged_face_pairs_come_from_the_cache_with_the_same_result`)
- [x] GPU (wgpu) renderer in the app and for agent pictures, so a picture costs milliseconds (ploceus-render, `tests/backends.rs`; ui uses it)

## 3. Modelling: freeform and organic

- [x] Features on freeform faces: `on body.side(2)` of a spline revolve (E0516), and `add sphere` on a spline body (eyes, ears, handles on organic bodies) (`organic_spheres::spheres_on_spline_bodies`, `organic_features::spots_on_a_revolved_spline`)
- [x] Smooth blends between bodies (a head on a neck, a handle growing out of a curved body) with a G1/G2 choice (`blend_g2::a_head_blended_into_its_neck`, `a_spout_blended_into_a_revolved_spline`)
- [x] Loft guide rails and spine curves. Split spline outlines in lofts. (`loft_spine.rs`, `loft_splines::a_smooth_run_split_to_match_a_square`)
- [x] Variable fillets along an edge, and variable-thickness shells (`law(...)`: `everyday::a_law_with_fixed_ends_ignores_which_edges_it_rounds`, `shell_law.rs`)
- [ ] Wrapping and projecting onto curved faces: text, outlines, patterns (text round a cylinder, a logo on a dome) (partial: text round cylinders, revolved spline and loft sides, a badge on a dome, `sculpt_texture.rs`, `text_free_face.rs`; leftovers on freeform faces, see the last section)
- [ ] Patterns that follow a surface (scales, dimples, knurling, grip texture) without one boolean per copy (partial: dimples, bumps, straight and diamond knurl as one cut, `sculpt_texture::a_golf_ball_of_dimples_is_one_cut`, `knurl_diamond.rs`; diamond knurl leftovers and slow knob, see the last section)
- [x] Sculpting by intent: `bulge`, `pinch`, `twist`, `bend` on a body, applied as exact deformations where possible (`sculpt_texture::a_bent_strap_keeps_its_volume...`, `a_twist_keeps_the_volume_and_a_bulge_matches_its_closed_form`)
- [ ] Organic tools first, then retest the cat phone stand and other looks-driven prompts (partial: tools are in; no retest of the cat stand since, last seen failing on looks)

## 4. Modelling: everyday features

- [x] Arbitrary directions: `along` takes any vector or face normal. Radial copies (`at circle`) can face outward. (`everyday::along_takes_any_vector`, `radial_copies_face_outward`)
- [x] Named points and segments in polygons and sketches, so faces don't shift when points are inserted (`everyday::named_points_keep_their_faces_when_points_are_inserted`)
- [x] `row(...)` with offsets from a face (`from: posts.top + 3.5`), not only centred (`everyday::rows_start_a_distance_from_a_face`)
- [x] One `along` law across several features (`everyday::one_law_shared_by_two_features_agrees_where_they_meet`)
- [x] Ribs and gussets by intent (`rib between floor and wall`), webs and bosses with automatic drafts and roots (`everyday.rs`, `rib_draft.rs`, `roots_auto.rs`)
- [x] Teardrop and diamond holes for holes printed sideways (`everyday::teardrop_and_diamond_holes_have_their_closed_forms`)
- [x] Captive nuts: `hardware … nut:`, `nut_trap(side_load:, roof:)`. W0577 trying removal paths that slide and then drop. The "driver blocked" note only on holes a screw is driven from. (`mechanisms::screws_into_captive_nuts`, `slides_then_lifts_out`, `hardware_r2.rs`)
- [x] Living hinges, compliant flexures and print-in-place joints as components with their rules built in (`mechanisms::living_hinge_sized_by_material`, `flexure_reports_stiffness`, `print_in_place_pin`)
- [x] Springs (compression, torsion, flat) and gear types beyond spur: helical, bevel, rack, worm, internal (`mechanisms.rs`; fillets on helical gears still fail, see the last section)
- [x] Lattice and gyroid fills as a feature (lightweight cores), meshed without huge B-reps (`mechanisms::gyroid_core_volume`, `cored_part_exports_a_closed_mesh`)

## 5. Language and edit stability

- [x] Stable references through topology changes: a face that splits or merges keeps its name or fails with "was split into a and b, pick one"
- [x] `top`/`bottom` follow the way a feature grows, not the world. At least every error about a face says which way it points. (`face_directions.rs`)
- [x] Recovery when an edit breaks later features: report the chain and suggest the smallest fix, and keep building everything not downstream
- [x] Configurations and variants (`variant small { width: 40 }`), built and checked together (`variants.rs`)
- [x] Units and material on every quantity the simulations need (force, pressure, temperature, time) (`units_materials.rs`)
- [x] An edit protocol by feature name in `ploceus mcp` (replace, insert after, delete) so agents never rewrite a file (`ploceus edit`, MCP `edit`: replace, insert-after/before, append, delete, rename with references, set)
- [x] Fix lines that fit the design: fillet and shell errors suggest a repair that was tried and builds, not a generic one (`ploceus_eval::fixes`: every applicable code fix is tried, marked `(tried: it builds)` or reworded)
- [x] Language reference stays under ~4k tokens as features grow. Long tails move to `ploceus docs` topics. (budget test in `ploceus-cli` docs)

## 6. Assemblies

- [x] Mating: `mate lid.rim to base.rim`, `align pcb.mount to box.pilots`, `pcb on box.posts.top`. Parts placed by their relation, not by hand. (`assemblies::a_lid_mated_to_a_rim...`, `a_board_on_posts_and_aligned_to_their_holes_is_fully_located`)
- [x] Joint types beyond hinge and slide: ball, screw (lead), gear pairs, cams, belts, and coupled joints (`assemblies.rs`: gear, belt, cam, screw, ball tests)
- [x] `check assembles(a, b)`: an insertion path exists, with multi-step paths (slide, then drop, then rotate) (`assemblies::a_block_under_a_roof_finds_a_hatch_round_a_corner_in_three_moves`, `a_bar_turns_to_pass_a_slot`)
- [x] Assembly order: the sequence in which parts and fasteners go in, with tool access checked at each step (`assemblies::the_order_puts_the_screws_in_before_the_lid_that_covers_them`, `a_screw_the_driver_cannot_reach...`)
- [x] Tolerance stack-up along a chain of parts: worst case and statistical (`assemblies::a_stack_up_adds_each_length_s_tolerance_worst_case_and_statistically`)
- [x] `seated`/`clearance(featureA, featureB)` for parts meant to touch (a lid on a rim should not fail `gap >= 0.2`) (`assemblies_b::a_lid_on_its_rim_is_seated...`)
- [x] `check moves` and the automatic hold check agree on screwed parts ("`screw` with `desk` on it falls over") (`assemblies_b::screwed_parts_are_held_by_their_screws_in_check_moves`)
- [x] A made part floating above what it should stand on gets a warning (W0548 covers reference parts only) (`assemblies_b::a_made_part_modelled_above_where_it_rests_is_a_warning`)
- [x] Snap fits: the hook's arm, catch and holding-face coordinates in the digest; `check latched(...)`; say why a contact counts as a collision (W0570) rather than a snap (`assemblies_b::a_snap_hook_says_where_it_is...`, `latched_needs_the_catch_behind_the_ledge`, `a_collision_says_why_it_is_not_a_snap`)
- [x] Cable routing with a rigid plug that has to turn a corner (W0554 models only the passage's cross-section) (`assemblies_b::a_rigid_plug_must_turn_the_corners_of_a_closed_passage`)
- [x] Parts library: connector sizes, 28BYJ-48, board thicknesses, all from published drawings only (`assemblies_b::connectors_have_their_drawings_sizes`, `stepper_28byj48_has_its_drawings_sizes`, `stdparts.rs`)

## 7. Simulation

Every simulation reports in the digest (a number, where it peaks, pass or fail against a `check`). Each has a time budget and is cached by the geometry and loads it reads. The fast model runs first and says its assumptions.

### Structural
- [x] Loads and supports in the language: `load 20 N at hook.tip toward -z`, `fixed wall.back`, `pressure 0.2 MPa on tank.inside`, plus self-weight (`loads.rs`)
- [x] Fast reduced models: beams, plates and shells found from the geometry (arms, ribs, walls, hooks), deflection and stress in milliseconds (`structural::the_cantilever_hook_matches_beam_theory`, `the_clamped_plate_matches_roark`, ploceus-sim `reduced.rs`)
- [ ] Linear static FEA: from-scratch tetrahedral mesher on the B-rep, quadratic tets, sparse solver on all cores, adaptive refinement where stress peaks. Default budget 2 s. (partial: all of it in ploceus-sim, `fea_closed_forms.rs`, `fea_reference.rs`, `fea_verify_unseen::adaptive_refinement_does_not_chase_tessellation_facets`; the first mesh is not sized from the part and parts with many small rounds do not converge in budget, see the last section)
- [x] `check deflection(part, at: …) <= 1 mm`, `check stress(part) <= material.yield / 2`, `check safety_factor(part) >= 2` (`structural.rs`)
- [x] Stress concentrations at sharp inside corners, with the fillet that brings them down (`structural::a_sharp_step_warns_with_the_fillet_that_fixes_it`)
- [x] Printed-material behaviour: strength across layers lower than along them (orthotropic), set by the part's print orientation. Material table for PLA, PETG, ABS, ASA, TPU, nylon, CF blends. (`structural::print_orientation_changes_the_strength`, `materials_are_one_table`)
- [x] Snap-fit strain and force (insert and release), living-hinge strain, compliant mechanism deflection (`structural::snap_hinge_screws_and_bolts`)
- [x] Fastener pull-out and bearing in plastic, heat-set inserts, thread stripping (ploceus-sim `fasteners.rs`, `structural::snap_hinge_screws_and_bolts`)
- [x] Buckling of thin walls and columns (linear eigenvalue) (ploceus-sim `buckling_closed_forms.rs`, `structural::the_column_matches_euler`)
- [x] Fatigue for parts that flex repeatedly (cycles to failure from a material S-N table) (`structural::fatigue_and_creep_read_cycles_and_time`)
- [x] Creep under constant load (shelves, hooks, clamps) over a stated time (same test)

### Motion and dynamics
- [x] Dynamic rigid bodies with momentum (falls, bounces, tumbling, rolling), beyond the quasi-static engine (ploceus-sim `dynamics.rs`; results still depend on its time budget, see the last section)
- [x] Mechanism kinematics: drive one joint and trace the rest (linkages, gears, cams), with ranges, dead points and collisions over the cycle (`check cycle`, `loops.rs`, ploceus-sim `kinematics.rs`)
- [x] Forces through mechanisms: torque at the input for a load at the output, joint reaction forces (`check drive_torque`, `sim_other::a_lid_on_a_hinge_balance_holding_torque_and_drive`)
- [x] Springs, motors and friction in motion runs (`holds_at(spring:, friction:)`, `drive_time(motor:)`, same test)
- [x] Contact and wear points: where parts rub over a cycle and how far (`check wear`, ploceus-sim `wear.rs`)

### Thermal and fluids
- [x] Steady heat conduction: hot spots near motors, LEDs, boards in enclosures; `check temperature(part) <= material.softening - 10` (ploceus-sim `thermal.rs`, `sim_other::heat_in_a_block_rises_about_in_proportion_to_the_power`)
- [x] Glass-transition and heat-deflection checks against the material (a PLA part in a car, near a heated bed, holding a hot drink) (`check keeps_shape`, `sim_other::keeps_shape_knows_the_environment_presets`)
- [x] Airflow through enclosures and ducts: fast network model of openings and fans first, optional coarse CFD later (ploceus-sim `airflow.rs`, `airflow_cfd.rs`)
- [x] Water: flow paths, drainage time, where water pools, beyond `water_held` (ploceus-sim `water.rs`, `sim_other::a_tray_drains_through_its_hole_about_as_torricelli_says`)
- [x] Thermal expansion between parts of different materials (fits that bind or loosen) (ploceus-sim `expansion.rs`, `sim_other::a_steel_axle_in_a_pla_bore_binds...`)

### Properties already partly there
- [x] Extend tip-over and standing water to moving parts and loaded states (`sim_other::tip_angle_follows_the_pose_and_the_load_case`, `water_held(pose:)`)
- [x] Heavy-solid warning (an 800 g solid head was visible only in the bill of materials) (W0670, `sim_other::a_heavy_solid_block_is_told_to_hollow_out_unless_its_weight_is_wanted`)
- [x] Centre of mass, inertia and balance reported for parts that spin or swing (`sim_other::a_wheel_with_its_mass_off_the_axle_is_unbalanced_by_m_times_e`)

## 8. Printing, design side (no slicing)

- [x] `printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG }` read by every check that depends on it (W0530 no longer assumes 0.4 mm) (`printer.rs`)
- [x] Print orientation per part (`print: -y` or automatic, picked for supports, strength direction and bed area) and used by export
- [x] Overhang, bridge and unsupported-island analysis on the exact geometry, at the chosen orientation, with the faces named, and fix lines that build: turn the part, chamfer or rib brace for ledges and sloped arms, a post under an island, ribs splitting a long bridge, a teardrop for level holes (`print_fixes.rs`, `printing.rs`)
- [x] Clearances and hole sizes from the printer and material (fits that work as printed)
- [x] First-layer checks: sharp bottom edges, elephant-foot-sensitive fits, small contact areas on the bed
- [x] Export: 3MF in print pose, parts laid out on one or more plates, per-part material and colour, the `single_solid` and manifold checks passing first
- [x] Material and mass estimate per part (no print-time estimate, which needs a slicer)

## 9. Agent loop

- [x] Every check result, simulation and refusal in one digest format with stable codes, so agents learn one shape (notes now get their code where they are found: `Note::new`, N0999 retired)
- [x] Digest size budget: summarise past a limit and let the agent ask for detail by feature
- [ ] Looks-driven prompts: a renderer good enough to judge looks (soft light, ground shadow, filament colours). Make `looks(...)` hard to skip on a vibe request without a reviewer model. (partial: renderer with studio light, ground shadow and filament colours, W0599 for an unstated look, `looks.rs`, `looks_runs.rs`; not shown that it is good enough: the cat stand still failed on looks)
- [x] Replace the heuristics in W0549 and the requirement-comment keyword match with a better signal (a held device's own sockets) (`held_sockets.rs`)
- [x] Grommet-style judgment (a cap that must go on over cables): watch for a pattern before adding a check (`installs::a_cap_with_a_closed_slot_cannot_go_on_over_cables_in_place`)
- [x] `ploceus sweep` and `ploceus optimize` extended to simulation results (minimise mass with `deflection <= 1 mm`) (ploceus-cli `optimize.rs`)

## 10. Validation

- [ ] Fresh unseen agent prompts each round, on Sonnet and Opus. Full re-run of the held-out and large multi-part sets after each kernel or language round. (partial: unseen rounds u1-u6, recent ones on Opus 5.5 medium only; held-out and multi-part sets not re-run after every round)
- [ ] 1,000+ real-world parametric designs as a corpus, all building, all valid, all within their time budget (partial: 1028 designs in corpus/manifest.tsv; last recorded run 2026-12-20: 1000 of 1021 valid, 16 refused, 5 failed; unrecorded merge-gate runs on 2026-12-21: 1021 of 1028 valid, 3 refused (all must-refuse), 4 failed (the MESH-CROSS defects), 0 timeouts; 25 designs over 3 s in the last recorded run; next run should use --record)
- [x] Simulation checked against closed forms (beam, plate, pressure vessel, conduction) and against a reference FEA solver on a set of parts (ploceus-sim `fea_closed_forms.rs`, `fea_reference.rs`; the reference is a separate Python T10 solver in tools/fea_reference, not an established package)
- [ ] Representative physical prints for the fits, snaps, hinges and loads the checks claim, with results logged against the predictions (partial: coupons, predictions and the compare command in corpus/physical; nothing printed yet)
- [x] Refusal-rate tracking next to failure rate, so robustness never comes from refusing more (corpus/history.tsv, ploceus-kernel `refusal_rate.rs`)

## Open after the December 2026 push

Kernel failure families still open (docs/failure-families.md, ranked; reproducers in docs/failure-families/):
- MESH-CROSS: meshes of two curved faces cross at their section (4 corpus designs known-defect, 20 sweep points). `mesh-crossing-cross-hole-pin.weave`, `mesh-crossing-penholder.weave`, `mesh-crossing-succulent.weave`, `mesh-fold-flat-spline-revolve.weave`; two seqfuzz `fillet outside` cases in `seqfuzz_known`
- TERMINATE (E0904): a blend through a sharp corner between curved faces; partly fixed, the crease of two earlier rounds and the mug handle still refused. `blend-terminate-mug-handle.weave`, `blend-trace-mug-handle-crease.weave`
- NARROW: a blend wider than the face beside it, no overflow. `narrow-seqfuzz-102.weave`, `narrow-seqfuzz-127.weave`, `overflow-earlier-round-*.weave`
- TOUCH-BLEND: rim case fixed; dividers flush with the rim still refused. `blends-meet-*.weave`
- JUNCTION: blends meeting at a vertex. `junction-reaches-outside-organizer.weave`, `junction-tool-step-hook.weave`
- NEAR-TANGENT booleans give an invalid body. `near-tangent-feeder-posts.weave`, `near-tangent-seq11-hole.weave`
- MESH-OPEN: holes in the mesh of trimmed blend and spline faces. `mesh-open-knob-pointer.weave`, `mesh-open-napkin.weave`, `mesh-open-spline-fairing.weave`
- HANDLE-TOUCH: zero thickness where a revolved handle meets a cylinder (likely a false refusal). `touch-mug-handle-sweep.weave`, `touch-mug-handle-attempt.weave`
- SHELL-ROUND: shell walls as thick as a rounded edge (sweep only, 18 points)
- REBUILD-FACE: "a hole lies outside every boundary". `rebuild-face-lamp.weave`
- CUSP: fillet across a tangent closing gap, no fix. `cusp-organizer.weave`
- SLOW: 25 corpus designs over 3 s; `fillet outside` results depend on machine load (budget by clock, not work)
- PARSE-NOFIX: E0101 parse errors with no fix line (`h-mug`, `e-bracket-slot`, `h-edit-bracket.2` attempts)
- Kernel fuzz families F1, F2, F4-F7 (NURBS-BLEND, NURBS-COINCIDENT, JUNCTION-RIGID, SPLINE-BOOLEAN, CLASSIFY-DISAGREE, workload refusals); F3 fixed

Found since the triage:
- Fillets on helical gears.
- Partial-outline fillets (rounding only part of an outline).
- Vertex blends where three rounds meet: u26 whale `fillet outside` with a well.
- FEA: the first mesh is not sized from the part.
- FEA on parts with many small rounds (a 160 x 30 x 12 beam rounded 1 mm all round) does not answer in budget.
- Diamond knurl and text on freeform faces: leftovers from lim-surface-features (diamond_knurl_knob 6-13.5 s in the sweep).

Simulation and checks:
- Retention model doubt: the u25 hex bin with 1 kg added (scratch copy) is reported as staying on (settling 2.87 mm), while the eval judge argued a loaded bin on short pegs and one 45° hand-release clip would tip off. Check against a hand calculation.
- The dynamics solver still reports partial results when its time budget runs out (FEA, thermal and CFD were made deterministic; dynamics was not).

Tests:
- 5-6 tests fail only on the second machine (macOS M1, scripts/remote): `bench_budget` timing, the dev-tool script tests (`dev_tool`, `dev_tools`, `debug_tools::bisect_script_*`), `drawing::a_cylinder_seen_from_the_side_has_its_outline`, `tetmesh::thin_walled_hollow_box_gets_elements_through_the_wall`. Investigate before trusting remote results for those.
- Load-sensitive: `fea_fillets::an_l_bracket_rounded_all_round_answers_from_a_converged_solve` fails under heavy load (passes alone).

UI leftovers:
- Tutorial illustrations are pre-recorded samples.
- "→" renders as a missing glyph.
- The motion card lets you drag loop members directly.
- Hardware placement positions are not exposed by ploceus-eval's `Model`.
- Earlier builds in the builds strip show only their log (geometry freed).

Process notes for agents:
- Workflow worktrees branch from `master`, which is behind `todo-complete`: start branches from `todo-complete`.
- Limit concurrent implementers (~4) and run the full suite and corpus once per batch (the laptop hit load 48 with 9 agents).
- scripts/remote runs one job at a time, and the remote disk is ~95% full.
- Four stale agent worktrees from 2026-12-19 under .claude/worktrees/agent-* each hold one unmerged commit (render sawtooth fix, boolean curve-meeting speedup, zero-thickness set-aside, round ear fillet). Check whether their work landed by other commits before deleting them.

Eval status:
- Unseen rounds u5 (3/4 pass) and u6 (2/4 pass); every verified issue from both fixed. Next: round 3 on unseen prompts (Opus 5.5 medium), then the combined review PDF (agent-eval/review_pdf.py).
