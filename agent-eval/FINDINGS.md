# Agent-testing findings

Problems found while preparing and running the agent tests, and what was done about each.

## Before the first model run (found while verifying the skills)

| # | area | finding | status |
|---|---|---|---|
| 1 | parser | `at {x: -12}, {x: 12}` (comma list without brackets) is rejected. Recovery then desyncs and reports false errors on later, correct lines (`through` / `tip` "does not start an item"). Cascading false errors are the worst case for an agent. | fixed: comma lists after `at` are legal; recovery skips brackets opened on the broken line and treats a mid-line `}` as a stray, with a specific "`}` has no matching `{`" error; tests added |
| 2 | kernel | Names of faces merged by a union (`leg.side(+y)` flush with `base.side(+y)`) were dropped by the next boolean, so placing on them gave a false E0515. | fixed: `FaceData.merged` carried through `split_face`; test `merged_face_names_survive_later_booleans` |
| 3 | diagnostics | E0515 on an added feature's `bottom` (the face it stands on) says "a later feature removed it". It should say the face is inside the part and point to `.top`. | fixed, test added |
| 4 | digest | `side(+y)` is printed as `side(y)`: the `+` is lost when rendering expressions. | fixed, test added |
| 5 | kernel | Two cylinders crossing at right angles (cross-drilled holes) give E0520. This is common in real parts and needs the quartic intersection (planned for the NURBS stage). | fixed: exact section curves (`Curve::Section`, a cylinder or cone parameterised by its angle, height from the other quadric); `tests/sections.rs`; crosshole task now graded |
| 6 | harness | Two built-in skills (`doctor`, `plugin-authoring`) are still listed to the agent after `CLAUDE_CODE_DISABLE_BUNDLED_SKILLS=1`. | minor, left |

## Model runs (Sonnet 5.5, effort medium, through the subscription)

| run | tasks | result | notes |
|---|---|---|---|
| pilot | plate | 1/1 | write, one build with 0 errors, reply: 4 s, 3 turns |
| v1 | 5 tier-1 | 5/5 by grade, but 4 never built | the agent writes the file and builds in one shell command (`cat > f <<E ... panda build`), which the panda-only shell refused; it then wrote with the Write tool and stopped, saying it could not build |
| v2 | 6 tier-1, twice | 12/12 | after a Tools note in the outline (write with Write/Edit; the shell runs one `panda` command). Every run: one build, 0 errors |
| v3 | 5 tier-2 | 5/5 | harder placement (side faces, faces of added features, rows, cascading edits) and one case the kernel cannot build yet |
| v4 | all 11, after the fixes below | 11/11 | $0.30 total; 8 s, 6 turns, 29k tokens in (mostly cache reads), 950 out per task on average |

| # | area | finding from the runs | status |
|---|---|---|---|
| 7 | outline | the agent's habit is to write and build in one shell command; the tool rules must be stated | fixed: Tools section in the outline |
| 8 | language | the rail task needed six points written out by hand (`-2.5*pitch` ... `2.5*pitch`), the longest line of any run | fixed: `row(n, pitch)` and `grid(nx, ny, px, py)` point sets; v4 rail used `row(6, 20)` |
| 9 | diagnostics | E0520's hint for crossing cylinders said "align the features with the part axes" (they were aligned); the agent spent a build swapping the cut order | fixed: "two round features cross each other, like cross-drilled holes" and "reordering ... will not avoid it. Leave this feature out and tell the user"; v4 stopped after one build (9 turns, was 13) |
| 10 | skills | shapes + placement are loaded together for anything beyond a plate (in one turn, in parallel). Simple tasks and edits load none. No run read panda-params, and panda-errors only once | keep as is; revisit if tasks grow |
| 11 | behaviour | never rendered, never used `panda check`, never hit a syntax error in 23+ runs; all designs parametric with sensible ranges; edits were minimal (3 precise Edit calls) | - |

## Second round: kernel and language growth, guided by the harness

New in the kernel: exact section curves (quadric against cylinder/cone: cross holes, slanted cuts, Steinmetz solids); dome arcs in revolve (sphere faces framed so their poles stay off the face; full turns built as 120-degree sectors); rolling-ball corners (staged fillets: one edge per corner first, the rest followed through the new round corners); tool chaining for blends; spheres in the coaxial intersector; sphere and torus bulges in `bounds`. New in the language: features on round faces (`on shaft.side at {angle: 90, z: 10}`, `around(n)`), `tilt <angle> toward <dir>`, free placement `at {x, y, z} along <dir>`, `sphere(d:)`, `dome(d:, h:)`.

| run | tasks | result | notes |
|---|---|---|---|
| v7-round | crosshole, collar, pinshaft, manifold | 4/4 | radial and cross holes; one first-build error (a tube's round face is `outside`, not `side`) |
| v8-tilt | angled, penholder, collar | 3/3 | all first build |
| v9-corners | puck, cover, knob, fillet, enclosure | 5/5 | all first build; `fillet body.edges 3` now gives ball corners |
| v10-spheres | ballknob, dimples, shaft, flange | 4/4 | all first build |
| x1 (ungraded probes) | enclosure, pulley, hinge, handle, gusset | built, with workarounds | see 12-16 |
| x2 (probes again) | pulley, hinge, handle | built | handle 1 build (was 5), hinge 2 (was 5), pulley 2 (was 11) |
| v11-full | all 26 graded | 26/26 | every task on its first build; $0.98 |

| # | area | finding | status |
|---|---|---|---|
| 12 | language | `d * tan(a)` and `pi * d` were "plain numbers", not lengths: the agent hard-coded tan 20° | fixed: a pure number times a bare one stays bare |
| 13 | language | no way to place a shape lying sideways at a free point: hinge knuckles and a handle bar were hacked through faces (failed placements, negative heights) | fixed: `at {x, y, z} along +x` |
| 14 | kernel | a bar as thick as the post it starts on: its end disc poked 8e-8 mm out of the post and the boolean could not classify faces; the agent used d 11.98 | fixed: such features start exactly on the axis plane |
| 15 | diagnostics | a tube's round face is `outside`; `body.side` was answered with "its faces are: outside, bore, …" | improved: "did you mean `body.outside`?" (role synonyms side/outer/inner/wall/hole/base) |
| 16 | digest | `side(-x)` printed as `side(-+x)` | fixed |
| 17 | kernel | known limits from the fuzzer (2000 pairs, 1655 chain steps): 2 pairs where a rounded box and a lying cylinder are tangent along a line ("edges cross"), 2 pairs and 1 chain where tangent contact leaves a lens the mesher cannot close | open; tangent stacks, rare in designs |
| 18 | skills | the edges skill said `fillet body.top.edges 2` on a box gives E0904; after the section-curve work it builds with mitred corners | fixed in the skill and outline |

## Third round: shell, mitred corners

New: `shell` (exact face offsets: planes move, cylinders, cones, spheres and tori change radius, edges and corners re-solved on the moved faces); mitred blends where neighbouring edges turn the other way (tools run on past the corner, with a small run-out past the faces so no blend surface ends tangent to a trimming plane, and are trimmed on the plane halving the corner); a faster, overlap-aware section-curve meeting test (26 s → 0.1 s on one fillet).

| run | tasks | result | notes |
|---|---|---|---|
| v12-shell | shellcase, cup, shelllid | 3/3 | all first build; each loaded `panda-shell` |
| x3 (probes) | bottle, vent lid, phone stand, pipe flange, control knob | all built | bottle: revolve + shell, first build; knob: shell failed twice (see 19), worked round; stand: fillet failed (see 20) |
| x4 (probes again) | knob, stand, bottle | built | knob shelled the domed body directly (19 fixed); stand built with fewer fillets (21) |
| v13-full | all 29 graded | 29/29 | every task on its first build; $1.09 |

| # | area | finding | status |
|---|---|---|---|
| 19 | kernel | shelling a cylinder with a dome on top: arcs kept their old end angles after the faces moved | fixed: circle ends re-projected from the moved corners |
| 20 | kernel | `fillet base.bottom.edges 1` after cutting a rectangular slot: the slot's rim corners turn inward, tools met along a line ("zero thickness") | fixed: mitred tools; also boss feet and sharp pocket floors; test `mitred_blends_round_rectangular_openings_and_bosses` |
| 21 | kernel | "round every outside edge by 1 mm" on a stand whose plates are flush with the base: the merged side face makes `base.edges` include the leaning plate's top edges, and corners mixing inside and outside edges fail | open: needs general vertex blends |
| 22 | naming | inside of a dome after `shell` was only `walls.side` | fixed: inside faces are also named `floor`/`ceiling` by which way they look |
| 23 | language | a tilted plate sank by its width times tan(tilt) instead of its thickness, poking out under a thin base | fixed: sag uses the reach along the lean |
| 24 | kernel | shell walls as thick as a rounding (`rounded_box(…, r: 2)` with `shell … 2`) need a sharp inside corner, a topology change | open, refused with a clear fix ("make the walls thinner than 2 mm, or the rounding bigger") |

## Fourth round: everyday parts

Probes x5 (funnel, wall hook, gear, cable clip, desk tray), x6 (mug, heatsink, V-pulley, shelf bracket, hinge) and x7 (mug, pulley again) drove these changes:

| # | area | finding | status |
|---|---|---|---|
| 25 | naming | an arm grown out of `body.side(+y)` called its upper side `side(+x)` (its own frame) | fixed: flat sides of a feature are named by the world direction they face |
| 26 | shapes | gear teeth drawn as straight-sided polygons (no way to make involutes) | fixed: `gear(teeth:, module:, h:)`, involute flanks as arcs through three involute points (area within 0.03% of the exact involute) |
| 27 | kernel | shell walls as thick as a rounded_box's corner radius were refused | fixed: upright roundings no bigger than the walls become sharp inside corners (other small roundings still refused with a fix) |
| 28 | language | a funnel built by hand as a revolved ring got its sloping wall thickness wrong | fixed: `shell a, b 1.5` opens several faces; a revolve's flat ends are also `top` and `bottom`; the skill says to revolve solid then shell |
| 29 | kernel | a D-flat or slab cutting a cone off its axis was refused ("a cone meets a plane off their common axis") | fixed: hyperbola and parabola sections, broken where they run off to infinity |
| 30 | kernel | a mug handle (torus) could not join the mug's side ("a cylinder meets a torus off their common axis") | fixed: quartic section curves, two pairs of roots on either side of the quartic's middle turning point; volumes match integration to 1e-9 |
| 31 | language | a half-ring handle could only start at +x | fixed: `revolve(…, start: -90)`; table of where turns begin per axis in panda-outlines |
| 32 | language | `pocket(inset: 3)` on a cylinder's top cut a square through the walls | fixed: pockets follow round faces and rounded corners |
| 33 | kernel | a 1 mm fillet on both edges of a 2 mm rim leaves nothing between them (a full round) | open: the agent rounded the outer edge only |

| run | tasks | result | notes |
|---|---|---|---|
| v14/v15/v16 | spurgear, hook, funnel, sharpbox, mug | 5/5 | all first build |
| v17-full | all 34 graded | 34/34 | every task on its first build; $1.30 |

## Fifth round: loose prompts, edits, and looking at the result

New sets: `tasks_hard.json` (18 tasks: 15 loose one-liners such as "a soap dish" or "a knob for a 6 mm D-shaft", and 3 multi-step edit sessions), graded by generic number checks plus an Opus judge that renders, cuts open and probes the design. `tasks_holdout.json` (8 tasks) is not tuned against.

Baseline (hb0, old kit): Sonnet 12/18, Opus 17/18. Neither model rendered once: the system prompt told them to trust the digest instead. The failures, grouped by cause rather than by object:

| # | root cause | seen in | fix (general, not per object) |
|---|---|---|---|
| 34 | the agent never looks at what it built, so orientation mistakes (a phone slot leaning forward, ports on the mirrored side) pass every numeric check | h-edit-organizer, h-rpi | workflow rewritten: list explicit and implied requirements, build, render and Read the picture, cut it open, probe, check every item, then reply; render and probe documented in the outline |
| 35 | parts could not be placed: the docs said every part is built at the origin, and `at {z: …}` on a first feature was silently dropped | h-gears (both models), lids in every box task | a first feature keeps the height `at` gives; parts are placed where they are assembled; renders draw the assembly, each part in its own colour (`--apart` for side by side) |
| 36 | nothing reported two parts filling the same space | h-gears | build warning W0520 with the overlap's volume and extent |
| 37 | a coordinate off the face in `on … at {…}` was silently dropped | (probe) | warning W0512 |
| 38 | a slot or box could not be turned on a face, and gears could not be phased to mesh | h-gears | `spin <angle>` turns any feature about its own axis |
| 39 | sizes of the real objects a design holds were guessed (an SD box smaller than an SD card, a D-flat too shallow, Pi mounting holes centred) | h-sdbox, h-knob, h-rpi | `reference` parts: model the bought object at its real size and place features from it; collisions with it are W0520; the workflow says to derive sizes from what the design must fit |
| 40 | implied requirements missed (a lid with nothing holding it on) | h-edit-enclosure | the requirements step names joins, mounting, stability and printability explicitly |
| 41 | a block added against a rounded box whose bottom edges were already filleted failed ("a torus meets a plane off their common axis"); any flat face crossing a fillet's corner did | h-edit-organizer (Sonnet) | kernel: plane–torus sections in closed form (on each tube circle the plane cuts at two tube angles); volumes match independent integration to 2e-5 mm³; test `flat_faces_meet_fillet_corners` |
| 42 | a `cut` placed without `on` went down from its point while an `add` went up | (probe) | a cut without `on` now removes the shape standing at its point, like an add; `through` runs both ways |
| 43 | Opus modelled the soap, the drawer front and the cables as reference parts, as the new docs suggest, and the grader counted them as parts | h-soapdish, h-drawerpull, h-cableclip (Opus) | grader: reference parts are left out of measurements (marked in `--json`) |

| 44 | Sonnet rendered once and declared success; it missed a hand gap too narrow for fingers, a screw behind the hook's lip, and a hole running out of the block's end | h-mug, h-hook, h-hexkeys (Sonnet) | workflow: write the requirement list into design.panda as comments, then check it item by item with evidence before replying; a few general design rules (room for hands, a straight path for the screwdriver, material around holes, wall thickness, print clearance) |
| 45 | a blind cut that breaks out through another face went unnoticed | h-hexkeys | digest notes it on the feature's line: `also opens through body.side(+x)` |
| 46 | while editing, Opus left `on posts.top` inside a `//` comment; the unplaced cut quietly drilled the floor at the origin | h-rpi (Opus) | warning W0513: a feature after the first with no `on`, `at` or `along` |
| 47 | "round all outside edges" on blocks rounded one by one left notches, and fillets on both sides of a 3 mm wall met | h-edit-organizer | panda-edges teaches round-last (sharp blocks, join, one fillet); the zero-thickness error now explains the thin wall and the radius that fits. Still open in the kernel: blends between a plane and a tilted cylinder, and fillets of different sizes meeting at a corner |

| run | set | model | result | renders / task | notes |
|---|---|---|---|---|---|
| hb0-sonnet | hard | Sonnet | 12/18 | 0 | old kit: "check the digest instead of rendering" |
| hb0-opus | hard | Opus | 17/18 | 0 | |
| hb1-sonnet | hard | Sonnet | 16/18 | 1.3 | new workflow, placement, overlap warning |
| hb1-opus | hard | Opus | 15/18 (18/18 on checks once reference parts are left out) | 2.2 | |
| v18-reg | graded 34 | Sonnet | 34/34 | | no regression from placement changes |
| hb2-sonnet | hard | Sonnet | 12/18 | 1.3 | renders once, checks shallowly (finding 44) |
| hb2-opus | hard | Opus | 17/18 | 1.9 | the one failure is finding 46 |
| hb3-sonnet | hard x2 | Sonnet | 32/36 | | requirement list written into design.panda |
| hb3-opus | hard | Opus | 18/18 | | |
| holdout | held-out 8 | Sonnet | 5/8 | | never tuned against; misses are its own stated specs not checked |
| holdout | held-out 8 | Opus | 8/8 | | |
| b1 | 5 hard tasks | Sonnet | 2/5 | | interviews: findings 49–53 |
| b2 | 5 hard tasks | Sonnet | 5/5 | | after fixes 48–57; interviews: findings 58–61 |
| b3 | 5 other hard tasks | Sonnet | 4/5 | | interviews: findings 62–65 |
| v19-reg | graded 34 | Sonnet | 34/34 | | after findings 48–65: no regression from the new digest |
| b4-opus | 5 hard tasks | Opus | 5/5 | | interviews: findings 66–71 |
| b5 | 5 hard tasks | Sonnet | 4/5 | | funnel spout too wide for the neck: findings 72–74 |
| b6 | 6 hard tasks | Sonnet | 5/6 | | soap dish does not drain: findings 75–78 |
| hb5-sonnet | hard 18 | Sonnet | 17/18 | | no review step; Pi connectors mirrored: findings 79–80 |
| b7 | 4 hard tasks | Sonnet | 3/4 | | Pi again: findings 81–83 |
| b8 | 3 edit tasks | Sonnet | 2/3 | | corners left sharp: findings 84–85 |
| hb6-sonnet | hard 18 | Sonnet | **18/18** | | final run of this round, no review step |
| hb6-opus | hard 18 | Opus | **18/18** | | |
| holdout2 | held-out 8 | Sonnet | 6/8 | | never tuned against (was 5/8). Misses: baffle gaps 13.5 mm square to the slope; pegboard pegs with no upturned tip |
| v20-reg | graded 34 | Sonnet | 34/34 | | the collar was first marked failed because it modelled its shaft as a reference part; the grader now skips reference parts, as the hard-set grader already did |
| hb4-sonnet-review | hard x2 | Sonnet + in-loop reviewer | 30/36 | | a second model reviewing renders found real problems in a third of tasks but did not lift the pass rate |

## Sixth round: asking the agents, and mining the transcripts

Method changed on the user's suggestion: small batches (five tasks), every agent interviewed after its run (`--interview all`: a read-only resume of the same session asking what it believed, whether it looked, what in the docs or tools confused it, and the one change that would have helped), reasoning summaries recorded (`showThinkingSummaries`), and a subagent that walked all 131 earlier transcripts for error codes, guessed syntax, retry loops and wrong beliefs. Reasoning summaries turned out to be thin (29 non-empty in 131 sessions); the interviews and the error-code statistics carried the signal.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 48 | `M2.5` (in the hole table) did not parse | 8 errors in 7 sessions, every Pi run | the lexer reads `M<digits>.<digits>` as one word |
| 49 | nothing said what a screw threads into: a lid's screws crossed a 12 mm air gap to the posts and the agent never noticed | b1 enclosure interview ("a digest line saying what is under each fastener hole") | the digest has a `screws:` note per clearance hole: where the screw first bites, through how much of its own part, and any gap |
| 50 | a screw no screwdriver can reach (behind a hook's tip) | h-hook failures in hb2 and hb4 | W0522: the part itself stands straight out from its own screw hole. On all past designs it fires on exactly the two hooks the judge failed |
| 51 | points given once for a feature on two faces were used on both: x4 holes, two on top of the other two; the agent believed two were in the air | b1 enclosure interview, 4 runs | W0514 (copies of a cut that cut nothing), W0515 (copies on top of copies, with the fix: leave out `at` for one per face) |
| 52 | no documented way to draw a shape from the side (a stand, a wedge); a side outline placed `along` came out upside down for two of four directions, and a cut along +x was mirrored | b1 phone-stand interview; 3 Opus phone stands looped 3–5 builds | a side outline keeps its second coordinate up (+z) whichever way it runs; `panda-outlines` has a "Shapes drawn from the side" recipe; a polygon's flat side that alone faces an axis is also named by it (`side(-y)`) |
| 53 | `face.edges` silently includes rims of holes cut into the face; a tilted cut had no `opening` to fillet; only 21 of 131 sessions loaded `panda-edges` | ~25 fillet errors in ~15 sessions; edit-organizer 8–14 builds | the digest breaks a blend's edges down by neighbour (`8 along body, 1 along mount`); `edges(body.top, body)` is the outline alone; tilted cuts keep their rim; the round-last rule and the rim rule are in system.md itself |
| 54 | natural spellings rejected: `reference phone {`, `cut box(…, depth:)`, `size.w`, `corner(+x+y)` (documented!) | 7, 3, 2 and 4 errors | all accepted; a feature placed on a rounded corner sits in the middle of its arc (it used to land at angle 0, inside the body) |
| 55 | fix lines that misled: E0103 offered unbuilt items, E0106 unbuilt clauses, `depth` as a clause got a list instead of "inside the parentheses", kernel errors printed Rust debug structs | subagent survey | fix lines list only what is built, size words get "goes inside the shape's parentheses", kernel points print as `(x, y, z)` with a "change the size a little" hint for near-tangent rebuild failures |
| 56 | a `through` cut placed along a direction from outside the body stopped short of the far side | probe | the cutter reaches past the body from any start point |
| 57 | noise: W0511 on multi-piece reference parts, W0520 between two reference parts, W0520 on meshed gears (0.003–0.008 mm³) | 3+3 sessions | quiet for reference parts; overlaps under 0.01 mm³ are not reported |

Batch b2 (Sonnet, the five tasks that failed most often: phone stand, hook, organizer, enclosure edit, Pi): **5/5**. Its interviews, asked the same four questions, converged on one thing:

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 58 | the agent cannot tell where a feature landed or which way its sizes ran on a side face; it only finds out by rendering, if at all | 4 of 5 b2 interviews ("which number is horizontal", "each feature's own x/y/z extent", "each hole's axis and entry face") | every digest line ends with the feature's world box `[x …, y …, z …]` (a cut's clipped to the part); the placement skill has a measured table of how `box(w, d, h)` lands on top and side faces |
| 59 | screws through a lid crossed a 12 mm gap to short posts; a note was not enough ("make it a W-code that counts against 0 warnings") | b2 enclosure interview; every enclosure run since hb1 | W0521 when a joining screw crosses 2 mm or more of air before biting. It also fired on the example and start file I wrote: the sensor box's lid screws now go into corner bosses (volume checked against a closed form) |
| 60 | E0519 "no wall behind this face, use `through`" when the point was simply off the face | b2 Pi interview; 9 errors in the survey | the message gives the point and the part's extent, and says how to make a notch that opens at the rim |
| 61 | `on [a.top, b.top]` was refused | b2 enclosure interview | a list of faces places the feature on each |

Batch b3 (Sonnet, five tasks not used in b1/b2: gears, SD box, knob, hex keys, bracket edit): **4/5**. The knob failed on the meaning of "across flat" (the flat placed at half the across-flat size from the centre). Interviews:

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 62 | the volume column (the part's running total) is read as the feature's own volume | b3 bracket, b1 Pi, two earlier interviews, the transcript survey | each feature line shows its own change, `+452 mm³` / `−40 mm³`; the total stays on the part's line. Extents come from the faces the feature left (a cutter's overshoot no longer shows) |
| 63 | "0 errors, 0 warnings" reads as "the design works"; nothing says what was tested | b3 gears and SD box | a `checked:` note: what the build tested (valid solids, N pairs of parts for overlap) and what it did not (fit to anything not modelled, strength, printability, whether it does its job) |
| 64 | common mechanical features had to be built by hand, and the hand-built one carried the knowledge error: a D-shaft bore, a hex nut trap | b3 knob (fail), b3 hex keys | `hole(d: 6, flat: 4.5)` with the datasheet meaning of across-flat in the docs and the flat's offset in the digest; `hex(af:)` and `hex(M3 nut)` (nut table, 0.3 clearance). Volumes checked against closed forms |
| 65 | the wall-screw note read like a warning | b3 bracket | reworded: "go into nothing in the design (as screws into a wall should)" |

Batch b4 (Opus, Pi, knob, enclosure edit, phone stand, cable clip): **5/5**. Interviews:

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 66 | a build took 15 s ("the docs say milliseconds"): 24 holes through a filleted top. Profiling showed point-in-face tests and curve–curve meetings re-solving the same section-curve points thousands of times | b4 knob interview | the kernel caches each face's sampled boundary for containment tests, each section curve's samples for curve meetings, and evaluates bounds samples once; the feature loop reuses volumes it already measured. 14.8 s → 2.25 s on that design, the test suite 9.3 s → 1.8 s, fuzz unchanged |
| 67 | `reference part desk` was accepted silently; the reference syntax was nowhere in system.md | b4 cable clip and Pi | E0108 for anything after a part's name but `reference` and `material`, with the right form; the system.md example now has a reference board |
| 68 | the system.md example itself was wrong: its lid sat inside the box's floor and its screws crossed a 12 mm gap | found while adding the reference board | the example places the lid, adds corner bosses for the lid screws, rounds last, and builds with 0 warnings and 3 pairs checked |
| 69 | "a fillet of 1.5 may be too big" / "a wall or rib there" when the fillet actually ran into a boss | b4 enclosure, b2 organizer | when a blend has no room, the fix names the two features that are too close and the gap it needs |
| 70 | where a shape's axes go on a bottom face, what `tilt` pivots about, whether outlines take expressions, how points multiply over faces: each guessed | b4 knob, phone stand, enclosure | stated in the skills, with measured examples |
| 71 | a cut that left one flat face showed a zero-width extent (`y -1.6..-1.6`) | b4 knob | flat axes take the cutter's reach |

Batch b5 (Sonnet, mug, planter, brick, funnel, pencil cup): **4/5**. The funnel's spout was as wide as the *outside* of the bottle neck, so it could not go in. Its own list read "spout fits a bottle neck (outer 28 mm…)", and its reply said "I did not check the fit against a real bottle, since no bottle is modelled": it had read the advice to model the bottle and treated it as optional. All five interviews asked for the same missing thing: the build reported overlaps but never how parts meet (touching? how far apart?).

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 72 | a fit was "checked" by comparing remembered numbers, often the wrong pair (spout outside vs neck outside) | b5 funnel; b5 pencil cup chose 80 x 100 mm with nothing inside | workflow: an item about fitting something counts as checked only when that object is a `reference` part and the build shows the fit; the reference part is where you say which of its sizes you meet |
| 73 | contact and clearance between parts were unmeasured: "rests on its feet", "the studs grip" were claims from a picture | b5 planter, brick, mug | every build reports `gaps between parts:` which parts touch, in how many places and where (`pot touches saucer in 3 places: [...]`), and the closest distance for parts within 10 mm. Measured on the meshes with a bounding-volume tree; under 10 ms on these designs |
| 74 | `pocket` on a hex top cut a rectangle out through four sides, silently; on a cone it cut out through the taper | b5 pencil cup, planter | pocket follows any straight-sided outline (mitred inset); W0523 when a pocket breaks out through a side, with `shell` as the fix |

Batch b6 (Sonnet, funnel, pencil cup, hook, soap dish, drawer pull, organizer edit): **5/6**. The funnel now models the bottle and passes. The soap dish failed on use: slots through a flat base drain onto the counter and pool. Its own list had no drainage item, because the workflow's prompts covered fit, screws, stability and printing but not what happens in use.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 75 | the requirement list covered how the object fits, not how it is used | b6 soap dish | workflow step 1: walk through one use start to finish (what goes in, where it comes out, with a path that stays open where it sits; what moves, carries load, what a hand does) |
| 76 | the face a feature went on did not say which way it points: `front.top` of a block laid along −y faces −y | b6 organizer edit; b6 hook (which side a countersink opens on) | feature lines add `(facing -y)` when the face's name does not already say its direction |
| 77 | screws through a bought part's holes (from behind a drawer front) were not traced | b6 drawer pull | a reference part's screw holes are traced from both ends; the note reports the end that bites into the design |
| 78 | E0904 (a blend the kernel cannot build yet) was a warning although the fillet was left out | b6 organizer edit | now an error |

Full hard set hb5 (Sonnet, no review step): **17/18**. The one failure was the Pi 4 case: the agent placed the Ethernet and USB jacks from memory, mirrored, and modelled no connectors. The two edit tasks passed but took about 40 turns each. The organizer agent spent most of its turns working out coordinates for a phone leaning in its tilted slot.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 79 | a part could not be placed relative to another part, so anything resting on or in the design (a phone in a slot, a lid on a box, a board on posts) was placed by computed coordinates, by trial | hb5 organizer edit (9 builds, coordinates edited 4 times) | a part's first feature can go `on` a face of a part written above it (`ph = box(…) on stand.slot.floor`); it leans with that face and follows it when sizes change. Tilted faces read `(facing +z tilted 15° toward +y)` |
| 80 | bought-part layouts (connector positions) come from memory with no check | hb5 Pi | not fixable by wording: needs a library of verified standard parts. Proposed to the user; not built, since unverified dimensions would only make the guesses look authoritative |

Batch b7 (Sonnet, organizer edit, phone stand, Pi, cable clip): **3/4**. The organizer agent used `on organizer.phone_slot.floor` for its phone. The Pi failed again on mirrored connectors (finding 80).

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 81 | an opening placed `at board.usb` went to the connector's base point, not its centre, so wall openings had to be computed by hand from datasheet offsets | b7 Pi ("I had to do the offset arithmetic myself; that is where the sign error came in") | `at <feature>` uses each copy's axis point on a face square to its axis (holes under a lid, unchanged) and its centre on any other face (an opening in a side wall). Docs: give reference parts their connectors as named features and place openings from them |
| 82 | agents did not know a part can stand on a sloped polygon face | b7 phone stand | placement skill: any face works, `on stand.body.side(3)` |
| 83 | "not built yet" blend errors did not say where; `feature.edges` silently included edges along neighbouring features | b7 organizer | E0904 names the corner's position and faces; the edges skill says `.edges` includes junction edges and how to leave them out |

Batch b8 (Sonnet, the three edit tasks): **2/3**. The organizer edit took 27 turns (42 in hb5) and the bracket 14 (17). The enclosure edit failed: it left two outside corners sharp after being asked to round all outside edges.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 84 | face names follow placement, so a block added on a side face has `top` facing sideways and its real top called `side(+z)`; agents put features on the wrong face and W0514 said only "in the air" | b8 organizer, b8 enclosure | `feature.facing(+z)` names a face by the way it faces, from the faces still in the part; when none faces that way the error lists each face's direction. W0514 gives each missed copy's start and direction, and suggests `facing` |
| 85 | nothing showed an outside corner left sharp after rounding: "round all outside edges" was checked by eye | b8 enclosure (failed), b8 organizer | for a part with fillets or chamfers, the build lists the sharp outside edges that run into a round, with where they are. On the failed organizer it lists exactly the two corners the judge found; most finished designs list none |

Final runs of this round: the hard set passed 18/18 with both Sonnet and Opus, without the review step (hb4 with review: 30/36). The held-out set went from 5/8 to 6/8 with Sonnet. Both held-out misses are judgements about how the object works (a baffle gap measured square to the slope; pegs that lever out under load), the same class as finding 75. Agents now list use steps, but they do not yet reason about forces and flow from them.

Still open, by cause:
- Remembered product dimensions (Pi 4 ports placed as on a Pi 3B+): every failed Pi run, and the reference board is built from the same memory so the collision check cannot catch it. Needs either verified standard parts or a way for the agent to look up a datasheet.
- Near-tangent fillet rebuilds fail for a few radius pairs (`rounded_box r12` + fillet 1.2); neighbouring sizes build. Kernel tolerance work.
- How the object works under load and flow (pegs that lever out of a pegboard, a gap measured square to a slope): the walk-through step names these, but nothing checks them. Candidate tools: a load-path or tip-over check, and gap measurement along a direction.
- Edit tasks still take 14–46 turns, mostly fillet selection on combined bodies; the sharp-edge note (finding 85) is the newest help there and has had only one batch.
- Judgement: a phone slot too deep, a lip too tall. The requirement list catches some; a measurement of "what stands above the phone's resting line" would be a tool answer.

## Seventh round: stepping back (architecture), intent-level operations, components

Old Panda against this one, on the logged sessions: old median 319 s and 15.5 model calls per request; new designs median 22 s and 9 calls, edits about 23 s and 11 calls. In 53 edit sessions, fillet and chamfer errors (E0520, E0904) were 54% of all diagnostics, and the build-render-read check loop cost about 11 calls a session. The user's measure (2026-12-18): turn count does not matter as long as the run is straightforward and right; judge runs by correctness and wasted work (failed builds, the same error again, rework).

Changes tried:
- `fillet outside 2` (and `chamfer outside`): the kernel rounds every sharp outside edge but hole rims, finds an order that builds (all at once; else it sets aside the outline the kernel names, using the face it says has no room; outlines set aside get the largest of 1, 1/2, 1/4 of the size that builds), and lists what it left sharp, grouped by reason (W0524). On seven finished agent designs it replaced the hand-picked fillet lines with one line each; the thin-wall cases round the rim smaller instead of failing.
- Components: `component standoff(h, d: 7) { … }` used as a shape (`add standoff(h: 6) on cav.floor at corners(60, 40)`), cut (`cut vent() on body.side(+x)`), or as a part's first line (part families). Faces are reached through the feature: `posts.top`, `posts.bore`, `posts.bore.floor`. Built once per set of arguments. `use "lib/common.panda"` brings in another file's components; a library's error is shown at the `use` line with its own line number.
- `panda build --look`: one call for digest and views. Reverted as the documented workflow, see 86.

Varied edit set (tasks_edits.json, 8 tasks: resize, move, add, remove, pattern change, mirrored variant, part family, profile change, a loose "it snapped there" fix). Batch ed1 (Sonnet): 6/8 right (one listed fail was a too-strict volume check; the judge passed its root fillet), every run straightforward: no failed builds, 8 to 17 turns, 10 to 33 s.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 86 | with `build --look` the views were a by-product of building, and agents stopped looking at them: 2 looks in 21 renders (hb6 and b8, with `panda render out.png`: about one look per render). Their replies say "I didn't open look.png". An instruction added to the tool's output ("Read look.png now") changed nothing: models treat instructions inside tool results as data | ed1, ed2 | the workflow is back to an explicit `panda render design.panda view.png` and Read, after every change. `--look` stays in the tool but is not taught. Saving a call is not worth losing the look |
| 87 | the head side of a countersunk hole was implicit (the face the hole was placed on), and the agent kept the original face, the wall side | ed1 and ed2 shelf ("I read 'flush' as countersink the face the holes start on") | the digest line says `screw heads on the +y side, screws pointing -y` |
| 88 | an opening through a wall was checked as a hole in the wall only; what stands behind it inside (a post 2.5 mm behind a jack hole) was not seen | ed1 ports | the digest line says what stands close behind an opening through a wall: `` `posts` is 5.1 mm in from the outside, behind the opening `` (the agent proposed exactly this in its interview) |
| 89 | back on an explicit `panda render` step, agents in multi-step edits mostly did not render at all (ed3: 0 renders on 4 of 8 tasks) and still did not look when they did. Neither "render, then Read" nor a by-product image gets looked at reliably: the agent must decide to look, and on a small edit it decides not to | ed3 (7/8; the shelf failed a third time, its agent "rendered a section but never opened view.png") | the build is an MCP tool (`kit/panda_mcp.py`) whose result holds the digest and the picture together, as the Panda app's own agent loop would return them: the model sees the views at every build without deciding to. Smoke test: shelf passed, 4 builds, 4 looks |
| 90 | the digest stated the wrong head side in plain words, and the agent read it as confirmation: information does not correct a belief already held. What helps is a contradiction stated as a problem | ed3 shelf interview ("I read it as confirmation that the countersink was done") | W0525: screws into nothing in the design go into a surface lying flat on the face they come out of; when the part itself reaches past that face, the surface would run into the part, so the heads are on the wrong side |

With the build tool, batch ed4 (Sonnet, varied edits): **8/8**, looks = builds on every task, no failed builds. Big-design set big1 (5 multi-part tasks): **3/5**. Four of five agents loaded `panda-components` unasked; part families, a shared socket plug, and a `lib/common.panda` library all built first or second time.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 91 | the connection check (W0511) is satisfied by touching anything, so a brace touching the arm but stopping 1.5 mm short of the wall plate passed as joined. The miss came from a hand coordinate written as if the plate ran from y = 0 (it is centred) | big1 brackets ("one connection to the arm hides a gap at the plate") | W0526: an added shape placed by coordinates (not `on` a face) that comes within 3 mm of another added feature through air without touching it is reported with the gap and where. Through-material distances (a baffle and the far side of its wall) do not count. On all earlier finished designs it fires only on this one |
| 92 | "2 mm of material around a hole" was a rule in the prompt with nothing checking it; the agent picked a smaller pad to save weight and wrote "M2 holes keep material around them" without measuring | big1 quad (0.47 mm webs) | W0527: for screw holes, the thinnest sideways web from the hole's walls to another face (not the faces it was drilled through, not faces square to its axis) under 1 mm. Fires on the quad and on the bracket's countersinks (0.3 mm from the plate edge, which the judge missed); silent on the other finished designs |

Batch big2: **4/5** (brackets and quad frame now pass, W0526 and W0527 not needed by them this time: both agents built the joints right). Regression ed5: **8/8**.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 93 | with several held objects (pen, card, phone) the agent modelled none as reference parts and never compared its slot (80 mm) with the card (90 mm) written in its own header; "not checked: fit to anything not modelled" read as optional | big2 desk system | the digest lists the hollows that nothing modelled sits in, with their sizes (`card_holder.slot` 80 x 10.2 x 30 mm), next to the advice to compare or add a reference part. Silent once a reference part sits in the hollow |

Batch big3: **4/5** (the desk system passes; it compared the slot with the card).

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 94 | for through holes the head-depth check (E0522) compared the counterbore with the hole's length, which is the whole part, so a counterbore deeper than a 2.4 mm lid passed and the screws had no seat | big3 two boxes | W0528: after the cut, a countersunk or counterbored hole whose seat face is gone (the head went through) is reported with the plate's thickness and the head's depth |

Batch big4: **5/5**. Held-out set holdout3 (never tuned against): **6/8**, as before. Both misses are again how the object works (dice tower without baffles to tumble the dice; pegboard pegs straight, so the load levers them out), the open class of finding 75: nothing in the build reasons about load or flow yet.

Still open after this round:
- How an object works under load and flow (finding 75): the only failures left on the held-out set. A tool answer (a tip-over or pull-out check, a path for falling or flowing things) rather than more prompt.
- `fit(part, clearance)` and screw joints: not needed by any failure so far.
- Remembered product dimensions (finding 80) still want a verified parts library.

Reference parts are now drawn as a gray see-through ghost (as in the old app) and skipped by `--stl`. Check run ref1/ref1b: knob and desk system pass; the Pi case failed on remembered Pi 4 hole and connector positions (finding 80 again: the agent left the board's holes off the reference part and used a centred `corners()` for an off-centre pattern), not on the new look. No agent mentioned the ghosting as confusing.

## Round 5: assemblies, sketches, mirror (2026-12-18)

New in the language: `mirror x|y|z|[x, y]|face` on any feature (a true mirror image, exact volume), `assembly { lid hinge -x at {…} range [0, 110] }` and `slide` joints checked through their range with exact booleans (W0570 with the first contact angle and where), `--pose lid=90` renders and the build tool's `pose`, `cut fit(part, clearance)` cavities, `hardware M3x12 countersunk x4 at lid.screws` checked for count (W0580), screws too long for a blind hole (W0581) and too little thread (W0582), a bill of materials in the digest, and constrained sketches (`sketch side { a = point(0, 0, fixed) … length(a, b, 40) … outline(…) }`, solved by Levenberg-Marquardt, W0590 names the points still free, E0595 names contradicting constraints). The harness now runs tasks in parallel (`--jobs 4`): a 4-task batch takes under a minute of wall time.

Batch asm1 (Sonnet, new tasks_assembly.json): **3/4**, 24–45 s each. The drawer, dock (`fit`) and screwed case (hardware lines) pass; every agent loaded panda-assembly when the task called for it.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 95 | a pin fused to both box knuckles inside a closed bore on the lid: the two printed parts can never be put together, and nothing in the build said so; the agent read "moves freely" and "0 overlap" as proof | asm1 hinged box (interview: "a check whether lid can be separated from box would have flagged it immediately") | W0577: parts whose boxes meet are tested for a straight way apart along ±x, ±y, ±z (rays from samples just inside each surface, both ways); none → "locked together, printed separately they cannot be put together", with the print-in-place alternative. 0.26 s on the hinged box, silent on the drawer, dock, case and fit designs |
| 96 | "not connected" fired for a hinge knuckle added before the arm that joins it; the agent learnt to wave warnings off and with them the real problem | asm1 hinged box interview | W0511 is dropped when a later feature joins the feature to the part's first solid (near misses, W0526, stay: the gap is still there) |
| 97 | no worked example of a hinge that can be assembled | asm1 interview | panda-assembly carries a hinge that builds with 0 warnings and opens to 110° (separate pin, knuckles clear of the back wall, arms below the lid) |

Batch asm2 (Sonnet, after 95–97): **4/4**, 16–32 s each, no failed builds: the hinged box (separate pin, moves freely to 110°), a glasses case (hinge to 100°), a two-step drawer edit (deeper, divider, still slides 80 mm) and a shelf bracket with a 40° brace (worked out with `polygon` coordinates rather than a `sketch`: either is fine).

## Round 6: freeform shapes, STEP (2026-12-18)

New: `sweep`, `loft`, smooth `spline` outlines, `draft`, `thread` (panda-freeform skill), general surface intersection, NURBS faces, STEP/3MF export (every example and agent design is a valid solid in OpenCascade).

Batch ff1 (Sonnet, tasks_freeform.json): **3/4**:
- The mug (a swept handle) passed in 23 s.
- The vase (a revolve, which is fine) passed in 13 s.
- The soap dish with draft added in a second step passed in 31 s.
- The bottle failed after 9 builds, 3 of them with errors.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 98 | The skill called cosmetic threads what printed parts "usually want", and called the modelled thread slow, "use it only when it must be printed". The agent put a plain cylinder where a cap has to screw on. | ff1 bottle (interview: "I treated cosmetic as the default instead of a choice to justify") | The skill now chooses by how the thread comes to exist: tapped, cut with a die or formed by a screw → cosmetic; mates with another printed part → `real: true`. It states that cutting through a real thread works, and asks the agent to say which kind it chose and why. The digest now says `(cosmetic: no helix)`. |
| 99 | A ruled loft through 3 outlines was one spline face per side, so a cylinder cut along its straight band coincided with a spline. The boolean could not see that and failed ("no intersection curve"). | ff1 bottle, reproduced in 4 lines | Loft sides that are exactly planes, cylinders or cones are given those forms: `splines::analytic_forms` checks the faces and their edges against the exact surfaces. A ruled loft is now a face per band, because it creases at every outline. The cut now leaves the volume unchanged, and equal-circle and circle-to-circle lofts match exact cylinder and cone volumes. |
| 100 | The refusal to shell a loft said "leave it solid", which does not help with a hollow bottle | ff1 bottle | The fix line and the skill now say to cut an inset loft (a verified example with 2 mm walls and floor), or to use `draft` for tapered boxes and cylinders, which can be shelled. |

Batch ff2 (after 98–100): **2/2, no failed builds**.
- The bottle again: a real M20 thread, the mouth cut through it, an inset loft for the hollow. It took 2 builds and $0.08, against 9 builds and $0.31 before.
- A new jar with a screw-on lid: real threads on both parts with 1 mm of clearance, 2 builds.

Still open:
- Offsets, shells and fillets on spline faces.
- A tapered rounded rectangle lofted between unequal corner radii has slanted cone corners, which stay splines.
- Modelled threads take about 3–5 s.

## Round 7: checks on every build (2026-12-18)

New checks that run on every build. Overhangs and supports are left to the slicer.
- **W0530:** walls under 0.8 mm (two lines of a 0.4 mm nozzle). It is measured straight in from each face against a nearly parallel opposite face, so wedge tips, threads and gear teeth are not counted. The thinnest spot is re-measured on the exact surfaces.
- **W0531 / W0532:** threads on two parts that share an axis but will not screw together: different pitch, one modelled and one cosmetic, internal smaller than external, under 0.3 mm of clearance, or so loose the flanks barely overlap. A pair that fits gets a note with its clearance.
- **Measures for `check` lines:** `volume(part)` and `volume(part.feature)` (with an `ml` unit), `width`, `depth`, `height`, `min_wall` and `gap`. Each prints its value whether it passes or fails. The agent's step 1 now turns every measurable requirement into a `check` line, so edits re-test it.

Across all 697 designs, W0530 fires on 10, and every one is real. Examples:
- a pilot hole 0.4 mm above the bottom of the box;
- a cable channel 0.5 mm above the base of a phone stand;
- a USB cutout leaving 0.4 mm of skin under the top of a Pi case;
- two near-zero slivers left by fillets.

The wall check takes 10–100 ms a build.

Speed (found while testing the threads):
- **The locked-parts check (W0577)** cast exact rays against every face. On helical thread faces that took 12 s, and over 5 minutes for threads 0.1 mm apart. It now casts rays against the mesh, and the agent's jar and lid went from 23 s to 5.5 s. On the multi-part designs it fires on the same true cases (the fused hinge pin, the Pi cases, the organizers). It no longer fires on 3 false ones: a gear and a collar that slide onto a shaft, and a clip on a cable bundle, where exact rays grazed a bore that the shaft fills exactly. Pairs joined by mating threads are exempt, since they come apart by unscrewing.
- **The part-overlap check** now runs its exact boolean only when the meshes of the two parts cross, or one lies inside the other. The 34 overlap warnings across the corpus are unchanged, and the whole corpus builds in 127 s, down from 157 s.

Batch ck1 (Sonnet, tasks_checks.json): **3/3, no failed builds**:
- a hexagonal pen cup holding 400 ml;
- a compact SD-card tray;
- a two-step spice-jar edit: loosen the lid's fit and make the jar taller.

Every agent wrote `check` lines without being asked (`volume(cup.cavity) >= 400 ml`, `min_wall(…) >= 1.6`). The jar edit loosened the thread to 1.3 mm of clearance, and the pair note confirms it.

## Round 8: general fillets (2026-12-18)

Merged the fillet subagent's branch (5 commits). It adds general rolling-ball fillets and chamfers on any edge between any two faces, sizes that vary along a chain (`fillet … 1..4`), and exact blend surfaces where the ball runs round a circle or along a line. The full test suite passes (201 tests); the corpus warnings are unchanged and it builds in 129 s.

Batch fl1 (Sonnet, tasks_fillets.json): **2/3**:
- A lamp base (rounded cone rims): passed on the first build.
- An L bracket edit (an inside fillet, then chamfered outside edges): passed.
- A soap dish lofted from a rounded rect to a rounder rect, with every outside edge softened, then a tapered rounding: **failed**.
  - The cause is a kernel gap. On a loft whose outlines differ in shape, the lines between side faces lean, so the ball has to touch past the end of a side face. That is not built yet, so 16 edges stayed sharp (W0524).
  - The skill named only the rect-to-circle case, so the agent thought its loft was safe.
  - Its tapered retry built a 0.02 mm sliver with no error.
  - Sent back to the fillet subagent as round 2, together with a clearer W0524 and checked workarounds.
