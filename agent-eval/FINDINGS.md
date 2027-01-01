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
| v1 | 5 tier-1 | 5/5 by grade, but 4 never built | the agent writes the file and builds in one shell command (`cat > f <<E ... ploceus build`), which the ploceus-only shell refused; it then wrote with the Write tool and stopped, saying it could not build |
| v2 | 6 tier-1, twice | 12/12 | after a Tools note in the outline (write with Write/Edit; the shell runs one `ploceus` command). Every run: one build, 0 errors |
| v3 | 5 tier-2 | 5/5 | harder placement (side faces, faces of added features, rows, cascading edits) and one case the kernel cannot build yet |
| v4 | all 11, after the fixes below | 11/11 | $0.30 total; 8 s, 6 turns, 29k tokens in (mostly cache reads), 950 out per task on average |

| # | area | finding from the runs | status |
|---|---|---|---|
| 7 | outline | the agent's habit is to write and build in one shell command; the tool rules must be stated | fixed: Tools section in the outline |
| 8 | language | the rail task needed six points written out by hand (`-2.5*pitch` ... `2.5*pitch`), the longest line of any run | fixed: `row(n, pitch)` and `grid(nx, ny, px, py)` point sets; v4 rail used `row(6, 20)` |
| 9 | diagnostics | E0520's hint for crossing cylinders said "align the features with the part axes" (they were aligned); the agent spent a build swapping the cut order | fixed: "two round features cross each other, like cross-drilled holes" and "reordering ... will not avoid it. Leave this feature out and tell the user"; v4 stopped after one build (9 turns, was 13) |
| 10 | skills | shapes + placement are loaded together for anything beyond a plate (in one turn, in parallel). Simple tasks and edits load none. No run read ploceus-params, and ploceus-errors only once | keep as is; revisit if tasks grow |
| 11 | behaviour | never rendered, never used `ploceus check`, never hit a syntax error in 23+ runs; all designs parametric with sensible ranges; edits were minimal (3 precise Edit calls) | - |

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
| v12-shell | shellcase, cup, shelllid | 3/3 | all first build; each loaded `ploceus-shell` |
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
| 31 | language | a half-ring handle could only start at +x | fixed: `revolve(…, start: -90)`; table of where turns begin per axis in ploceus-outlines |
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

| 44 | Sonnet rendered once and declared success; it missed a hand gap too narrow for fingers, a screw behind the hook's lip, and a hole running out of the block's end | h-mug, h-hook, h-hexkeys (Sonnet) | workflow: write the requirement list into design.weave as comments, then check it item by item with evidence before replying; a few general design rules (room for hands, a straight path for the screwdriver, material around holes, wall thickness, print clearance) |
| 45 | a blind cut that breaks out through another face went unnoticed | h-hexkeys | digest notes it on the feature's line: `also opens through body.side(+x)` |
| 46 | while editing, Opus left `on posts.top` inside a `//` comment; the unplaced cut quietly drilled the floor at the origin | h-rpi (Opus) | warning W0513: a feature after the first with no `on`, `at` or `along` |
| 47 | "round all outside edges" on blocks rounded one by one left notches, and fillets on both sides of a 3 mm wall met | h-edit-organizer | ploceus-edges teaches round-last (sharp blocks, join, one fillet); the zero-thickness error now explains the thin wall and the radius that fits. Still open in the kernel: blends between a plane and a tilted cylinder, and fillets of different sizes meeting at a corner |

| run | set | model | result | renders / task | notes |
|---|---|---|---|---|---|
| hb0-sonnet | hard | Sonnet | 12/18 | 0 | old kit: "check the digest instead of rendering" |
| hb0-opus | hard | Opus | 17/18 | 0 | |
| hb1-sonnet | hard | Sonnet | 16/18 | 1.3 | new workflow, placement, overlap warning |
| hb1-opus | hard | Opus | 15/18 (18/18 on checks once reference parts are left out) | 2.2 | |
| v18-reg | graded 34 | Sonnet | 34/34 | | no regression from placement changes |
| hb2-sonnet | hard | Sonnet | 12/18 | 1.3 | renders once, checks shallowly (finding 44) |
| hb2-opus | hard | Opus | 17/18 | 1.9 | the one failure is finding 46 |
| hb3-sonnet | hard x2 | Sonnet | 32/36 | | requirement list written into design.weave |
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
| 52 | no documented way to draw a shape from the side (a stand, a wedge); a side outline placed `along` came out upside down for two of four directions, and a cut along +x was mirrored | b1 phone-stand interview; 3 Opus phone stands looped 3–5 builds | a side outline keeps its second coordinate up (+z) whichever way it runs; `ploceus-outlines` has a "Shapes drawn from the side" recipe; a polygon's flat side that alone faces an axis is also named by it (`side(-y)`) |
| 53 | `face.edges` silently includes rims of holes cut into the face; a tilted cut had no `opening` to fillet; only 21 of 131 sessions loaded `ploceus-edges` | ~25 fillet errors in ~15 sessions; edit-organizer 8–14 builds | the digest breaks a blend's edges down by neighbour (`8 along body, 1 along mount`); `edges(body.top, body)` is the outline alone; tilted cuts keep their rim; the round-last rule and the rim rule are in system.md itself |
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

Old Ploceus against this one, on the logged sessions: old median 319 s and 15.5 model calls per request; new designs median 22 s and 9 calls, edits about 23 s and 11 calls. In 53 edit sessions, fillet and chamfer errors (E0520, E0904) were 54% of all diagnostics, and the build-render-read check loop cost about 11 calls a session. The user's measure (2026-12-18): turn count does not matter as long as the run is straightforward and right; judge runs by correctness and wasted work (failed builds, the same error again, rework).

Changes tried:
- `fillet outside 2` (and `chamfer outside`): the kernel rounds every sharp outside edge but hole rims, finds an order that builds (all at once; else it sets aside the outline the kernel names, using the face it says has no room; outlines set aside get the largest of 1, 1/2, 1/4 of the size that builds), and lists what it left sharp, grouped by reason (W0524). On seven finished agent designs it replaced the hand-picked fillet lines with one line each; the thin-wall cases round the rim smaller instead of failing.
- Components: `component standoff(h, d: 7) { … }` used as a shape (`add standoff(h: 6) on cav.floor at corners(60, 40)`), cut (`cut vent() on body.side(+x)`), or as a part's first line (part families). Faces are reached through the feature: `posts.top`, `posts.bore`, `posts.bore.floor`. Built once per set of arguments. `use "lib/common.weave"` brings in another file's components; a library's error is shown at the `use` line with its own line number.
- `ploceus build --look`: one call for digest and views. Reverted as the documented workflow, see 86.

Varied edit set (tasks_edits.json, 8 tasks: resize, move, add, remove, pattern change, mirrored variant, part family, profile change, a loose "it snapped there" fix). Batch ed1 (Sonnet): 6/8 right (one listed fail was a too-strict volume check; the judge passed its root fillet), every run straightforward: no failed builds, 8 to 17 turns, 10 to 33 s.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 86 | with `build --look` the views were a by-product of building, and agents stopped looking at them: 2 looks in 21 renders (hb6 and b8, with `ploceus render out.png`: about one look per render). Their replies say "I didn't open look.png". An instruction added to the tool's output ("Read look.png now") changed nothing: models treat instructions inside tool results as data | ed1, ed2 | the workflow is back to an explicit `ploceus render design.weave view.png` and Read, after every change. `--look` stays in the tool but is not taught. Saving a call is not worth losing the look |
| 87 | the head side of a countersunk hole was implicit (the face the hole was placed on), and the agent kept the original face, the wall side | ed1 and ed2 shelf ("I read 'flush' as countersink the face the holes start on") | the digest line says `screw heads on the +y side, screws pointing -y` |
| 88 | an opening through a wall was checked as a hole in the wall only; what stands behind it inside (a post 2.5 mm behind a jack hole) was not seen | ed1 ports | the digest line says what stands close behind an opening through a wall: `` `posts` is 5.1 mm in from the outside, behind the opening `` (the agent proposed exactly this in its interview) |
| 89 | back on an explicit `ploceus render` step, agents in multi-step edits mostly did not render at all (ed3: 0 renders on 4 of 8 tasks) and still did not look when they did. Neither "render, then Read" nor a by-product image gets looked at reliably: the agent must decide to look, and on a small edit it decides not to | ed3 (7/8; the shelf failed a third time, its agent "rendered a section but never opened view.png") | the build is an MCP tool (`kit/ploceus_mcp.py`) whose result holds the digest and the picture together, as the Ploceus app's own agent loop would return them: the model sees the views at every build without deciding to. Smoke test: shelf passed, 4 builds, 4 looks |
| 90 | the digest stated the wrong head side in plain words, and the agent read it as confirmation: information does not correct a belief already held. What helps is a contradiction stated as a problem | ed3 shelf interview ("I read it as confirmation that the countersink was done") | W0525: screws into nothing in the design go into a surface lying flat on the face they come out of; when the part itself reaches past that face, the surface would run into the part, so the heads are on the wrong side |

With the build tool, batch ed4 (Sonnet, varied edits): **8/8**, looks = builds on every task, no failed builds. Big-design set big1 (5 multi-part tasks): **3/5**. Four of five agents loaded `ploceus-components` unasked; part families, a shared socket plug, and a `lib/common.weave` library all built first or second time.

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

Batch asm1 (Sonnet, new tasks_assembly.json): **3/4**, 24–45 s each. The drawer, dock (`fit`) and screwed case (hardware lines) pass; every agent loaded ploceus-assembly when the task called for it.

| # | root cause | evidence | fix (general) |
|---|---|---|---|
| 95 | a pin fused to both box knuckles inside a closed bore on the lid: the two printed parts can never be put together, and nothing in the build said so; the agent read "moves freely" and "0 overlap" as proof | asm1 hinged box (interview: "a check whether lid can be separated from box would have flagged it immediately") | W0577: parts whose boxes meet are tested for a straight way apart along ±x, ±y, ±z (rays from samples just inside each surface, both ways); none → "locked together, printed separately they cannot be put together", with the print-in-place alternative. 0.26 s on the hinged box, silent on the drawer, dock, case and fit designs |
| 96 | "not connected" fired for a hinge knuckle added before the arm that joins it; the agent learnt to wave warnings off and with them the real problem | asm1 hinged box interview | W0511 is dropped when a later feature joins the feature to the part's first solid (near misses, W0526, stay: the gap is still there) |
| 97 | no worked example of a hinge that can be assembled | asm1 interview | ploceus-assembly carries a hinge that builds with 0 warnings and opens to 110° (separate pin, knuckles clear of the back wall, arms below the lid) |

Batch asm2 (Sonnet, after 95–97): **4/4**, 16–32 s each, no failed builds: the hinged box (separate pin, moves freely to 110°), a glasses case (hinge to 100°), a two-step drawer edit (deeper, divider, still slides 80 mm) and a shelf bracket with a 40° brace (worked out with `polygon` coordinates rather than a `sketch`: either is fine).

## Round 6: freeform shapes, STEP (2026-12-18)

New: `sweep`, `loft`, smooth `spline` outlines, `draft`, `thread` (ploceus-freeform skill), general surface intersection, NURBS faces, STEP/3MF export (every example and agent design is a valid solid in OpenCascade).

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

## Round 9: how it behaves in use (2026-12-18)

The held-out failures were all about use: a soap dish that keeps water, and pegs that lever out of a pegboard. New measures for `check` lines:
- **`tip_angle(part, with: …)`:** how far the part can be tilted before it falls over, standing on its lowest points, with what it holds counted in. It is exact for a lone plate (atan(35/2.5)).
- **`water_held(part)`:** the water left standing after a rinse from above. It uses a height map from above and a priority flood out to the edges. Water in a through-hole stays when the part sits flat on a counter, and runs away through a gap under the part, or freely when the part is held up by another (a dish hung on a sink rim).

Batch use1 (Sonnet, tasks_use.json): no agent wrote either check, even though step 1 named them. A mention in a long prompt is skipped, so the build now reports both by itself, like the other build checks:
- **Water:** each part's line in the digest says "keeps N ml of water standing after a rinse (D mm deep)". It is a fact, not a warning: right for a cup, wrong for a soap dish. On a separate note line it fired on 372 designs (every open box).
- **Stability:** a note when a standing part tips at under 5° alone, or under 10° with a reference object resting on it. It names the edge it falls over. Hooks and parts held up by others are left out. It fires on no design in the corpus.
- **Cost:** the height maps are drawn by rasterising mesh triangles rather than casting rays, about 25 times faster than rays.

Batch use2, the same tasks: **3/3**:
- The sponge holder went from keeping 239 ml (failed in use1) to 1.6 ml: the agent added drain slots and raised it.
- The use1 soap dish actually drained into the sink. The first version of the check treated it as sitting on a counter; fixed, since a part held up by another lets holes drain.

Not covered: things that lever out under load (pegs), and paths of falling objects (the dice tower's baffles). Load and strength need simulation, which is "Later".

## Round 10: merges, fillets round 2 (2026-12-18)

Merged into the working tree (uncommitted): the app wiring, the standard parts library, the freeform gaps, text and STEP import, shells on spline faces, and fillets round 2. 259 tests pass.

Fillets round 2: balls now roll across the leaning lines between loft side faces. The round 1 soap dish (fl1) now rounds all 24 edges.

Batch fl2 (the same tasks): **2/3**. The dish failed again, for a new reason:
- The agent tapered only the straight part of the long top edges (`1..4`). It built, but the rest of that outline could no longer be rounded, because a chain ending on a slanted seam is not built.
- The digest said "on 2 edges", which reads as the whole side.

Sent back as fillets round 3:
- spline surfaces extended past their domain, so partial chains and sharp corners on curved sides build;
- the digest says how much of the outline a fillet covers;
- an up-front refusal while a case is not built.

`min_wall` used to discard its exact measurement when the mesh first guess was more than 10% off. On ruled lofts that guess is about 9% off, so `min_wall` read 1.455 mm for a wall OpenCascade measures at 1.600. It now keeps the exact figure when it is measured at the same spot. The W0530 warnings across the corpus are unchanged (the same 10).

Speed pass merged:
- The corpus builds in 75 s, down from 160 s on the same loaded machine. Every design's digest is identical, and the subagent also found the STEP and 3MF exports byte-identical.
- The shelled bottle builds in 2.0 s, down from 14 s; the jar and lid in 2.0 s, down from 23 s at the start of round 7.
- The main changes:
  - each part is measured once;
  - face integrals are memoised by exact content;
  - booleans, mass properties and wall checks run on up to 8 threads, with results kept in input order (bit-identical to `PLOCEUS_THREADS=1`).
- A spline-projection shortcut kept the digests identical, but the OpenCascade oracle found open edges in a 3MF mesh, so it was reverted.

Incremental rebuilds:
- Each part is cached under a key made of:
  - the file's text up to the end of that part;
  - every component, sketch and `use`d file;
  - the names of all parts;
  - the name, size and time of every other file in the folder (STEP imports, fonts).
- The whole design is also cached under a key of all its text.
- `ploceus mcp` used to start a new `ploceus` process for the digest and another for the picture, so every `build` call evaluated the design twice. It now runs both in its own process, and the second is a cache hit. A panic is reported as output and doesn't end the server.
- Jar and lid through MCP: the first build takes 2.1 s, down from 4.0 s. Unchanged it takes 0.2 s; with the last part edited, 1.6 s (it was 4.5 s).
- The checks across parts (thread fit, walls, water, overlaps) still run on every changed build.
- The test `rebuild_cache` compares cached digests with fresh ones over the corpus. For each design it tries:
  - the design unchanged;
  - an edit after the last part;
  - an edit inside the last part;
  - the original again.
- The part as built after each feature line is kept too, so an edit inside a part rebuilds from the changed line. With the jar lid edited at its end, a build takes 1.0 s (it was 1.6 s). `rebuild_cache` now also adds a comment after the last part's first feature line. All corpus designs match fresh builds for all three edits (590 s run).

Fillets round 3 merged:
- Spline surfaces can be extended past their edges, with C2 continuity, and the boolean treats the extension as the same surface.
- A partial fillet on a loft outline followed by the rest of the outline now builds.
- The digest says how much of an outline a blend covers.
- Sharp corners between curved sides fail with an error that names the corner.
- Corpus volumes are unchanged; 263 tests pass.

Batch fl3: **2/3**.
- The dish now builds with every edge rounded.
- It failed on the step where the 4 mm end of the `1..4` taper meets the 1 mm rest, and the agent shipped it. The step was only a digest note ("notes read as fine"), and nothing can taper a whole outline.
- Root cause: sizes are given per chain, so any two chains have to be matched by hand. Sent as round 4:
  - sizes as a field over space (`1..4 along x`), so every set of edges agrees where they meet;
  - the step becomes a warning;
  - full rounds.

Motion checks merged: `moves` and `lands`. 271 tests pass and corpus digests are unchanged.

Batch mo1 (hook, dice tower, tub caddy): **1/3**.
- No agent wrote `moves` or `lands`, and none modelled the board or the die.
- I rewrote step 1's list of checks as a list keyed by how the object is used: stands, gets wet, hangs or sits on pegs, something passes through, holds an object. The examples avoid the test objects.

Batch mo2 (the motion tasks plus the use tasks): **4/6**. The use tasks all pass (no regression); the hook and tower fail again.
- The agents now model the reference parts (board, die), but they still write only `single_solid` and `min_wall`, and read the passing checks as success.
- This is the same lesson as with water and tipping. The motion agent's round 2: the build drops floating reference parts and moves held parts with what rests on them, reporting facts and warnings. It also warns about features joined only along an edge.

Fillets round 4 merged:
- Sizes follow position: `fillet edges 1..4 along x`. Each ball's radius is the law evaluated at the ball's own centre, so blends agree wherever they meet.
- A step between blends is now warning W0533. In the corpus it fires on 2 designs, both real steps.
- 275 tests pass.

Batch fl4: **3/3**. The dish, which failed in fl1, fl2 and fl3, passes with `taper = fillet edges(body.top, body) 1..4 along x`, then `fillet outside 1.5`: 0 warnings, 1.6 s.

Multi-file designs merged:
- `include "parts/x.weave" (overrides) as name at …`, and `use` now also brings in params and lets.
- Corpus digests are unchanged; 282 tests pass; the app builds and its tests pass.
- The water fact no longer counts pools under a lid or cover: 405 → 377 facts across the corpus, all removed ones lidded boxes or enclosures.

Batches fi1 and fi2 (tasks_files.json; a `start_dir` option in run.py starts from a folder):
- **Gears edited across files:** PASS.
- **Desk system:** first named its assembly `desk.weave`, copying the skill's example name `enclosure.weave`. The skill now says to keep `design.weave` as the assembly, and the re-run passed.
- **Splitting an enclosure:** split correctly both times. Both then placed a 12 mm cable hole into the floor and a mounting tab, and shipped it.
- The interviews point at two general gaps:
  - a `through` cut that opens both walls isn't reported;
  - an opening blocked by other material isn't warned about.

Multi-file, round 2 (after the user asked whether agents get it):
- **Agents take to the format.** No include or use errors in 9 runs; part files build alone. They copied the skill's example name for the assembly: fixed in the skill.
- **Splits put every param in params.weave,** and positions were copied as numbers between files.
  - The skill now has a "What goes where" section: shared sizes only; place by faces; never copy a number another file can tell you.
  - New `sockets[2]`: one copy of a repeated feature, in placements, `at`, edges, and an include's `on`.
- **The cache is keyed by value:** editing `lid_t` in params.weave rebuilds only the lid; a comment rebuilds nothing. The whole-corpus cache check passes.
- **fi3: 2/3.**
  - The desk system's new edit step (space the sockets 10 mm further apart) passed. The agent tied modules to sockets through shared `let`s, so they moved with the sockets.
  - The split-edit agent again misplaced a 12 mm cable hole. Two root causes:
    - `through wall` took the deepest of its five sample rays, and a ray running along the floor made it cut the whole box length. Rays far deeper than the median are now ignored.
    - A cut breaking into a boss was only "also opens through bosses.side[4]". It is now W0517.
- **The `through` note now fires only when one copy cuts separate pieces of material:** 10 corpus designs (8 cross-drilled bores, all intended), down from 53 with the first rule.
- **Motion round 2 merged:** 69 corpus digests change, all new facts or the "checked:" line; 291 tests.

fi4–fi6 (enclosure split and edit, re-run after each fix):
- **W0518 added:** material added across an opening cut earlier.
  - 8 corpus designs, all real on inspection: feet under drain slots, hinge blocks 0.5 mm into a box's opening, tower trays across exits.
  - Material added inside the cut's own room (dividers, D-flats) and faces merged with the face a feature stands on are excluded.
- **The agent saw W0518 and still shipped, with a note.**
  - The system prompt now says a warning means the part won't work. If the request as written cannot work, build the nearest version that does and say what changed and why.
  - fi6: the agent then moved the hole and explained.
- **Two judge harness bugs:**
  - It never saw the agent's reply, so it read a well-explained deviation as silent.
  - Its first command chained `cd; ls; for …` and was refused; it then reviewed from source only.
  - It now gets the reply, with instructions to check claims rather than trust them, plus a note to run ploceus commands one at a time. Denials are kept in the verdict.
  - Re-judged: it rendered, and failed the move for a correct reason. The hole could have moved along y, clear of the tab. The task stays failed: a fair result.
- **Other fi6 tasks:** gears and desk pass. The desk's socket-spacing edit step holds.

Boolean robustness round merged:
- **Fuzz at 3000:** pairs 10 → 0 failures, chains 2 → 0, blends 1 → 0, round 1 → 0. The new loft fuzz has 1 open case (422).
- **Corpus:** 56 digests change. 48 have fewer faces, from merging faces on one curved surface. h-edit-enclosure's wrong "locked together" is now the true 6744.66 mm³ overlap, which OpenCascade agrees with. The rest are mesh-measured positions.
- **Merging curved faces made a lip's end ring border the bore it carries on,** so W0518 tested the wrong thing. W0518 now steps off the shared edge into the opening and asks whether that lands on the added face: a cap, not a rim. This dropped 3 false tower warnings; the feet over drains and the hinge-box overhang remain.
- **Checks:** 302 tests pass; OpenCascade oracle on 16 changed designs: all valid, STEP error ≤ 7.6e-9.
- **Cost:** about 3% more CPU over the corpus (the subagent's measurement), from the tangent-stack checks.

## New cases, small batches (2026-12-19)

tasks_new.json: 21 cases. Simple (spacer, wall plate, coasters), complex (fan duct, battery box, screwdriver rack, vent phone mount, magnet box), vague ("something cute to hold a succulent", "my desk is a mess", "a gift for a coffee lover", a pattern lampshade, a marble run, a fidget toy), and edits (a rod bracket, a stacking tray, a battery block, a pen cup changed step by step, the dice tower made taller, an LED and SD slot added to the split pcb_enclosure). Batches of 4–8 at once on Sonnet medium, each traced with tools/trace.py (reasoning, edits, what each build said) and interviewed on failure.

- **nb1, 1/4.**
  - Fan duct:
    - a free `cut loft(…) at {z: 4}` went down while every other free cut goes up. It is fixed.
    - The screw holes came out through the sloped funnel, so no nut or head could seat. This is now W0529.
  - Succulent:
    - the drain hole sat flat on the saucer floor. This is now W0519: an opening that comes out against another part, unless that part reaches into it.
    - W0518 fired on ears overhanging the rim by 2 mm, and the agent shrank the ears to silence it. W0518 now needs the cap to cover 4% or more of that one opening.
    - It looked plain. The prompt now says looks are requirements, judged from the views.
  - Rod edit: the opening faced sideways. The starting file had the bracket lying on its back. It was redrawn with +z up, and the prompt says to model things the way up they are used.
- **nb2, 7/7,** including the three nb1 failures.
- **nb3, 7/8.**
  - Lamp: no cord way or socket seat. The prompt now says parts that sit on others are located, and powered things get a cord path.
  - A sphere's feature extent missed its bulge, now fixed. A sphere given a point is now centred there even as a first feature.
  - The gaps note hid a bulb 25 mm inside its shade. Parts nested inside another's box are now reported at any distance.
  - W0526 fired on the slot of a vent clip. It is skipped when a reference part fills the gap.
- **nb4, 5/6.**
  - Fidget spinner: printed in place, but the ring floated 2.4 mm up over flat 0.4 mm gaps. No support check was added (the slicer's job). Instead, the W0577 fix and ploceus-assembly now say how to print parts in place: on the bed or on 45° faces, a V-ridge rather than flat flanges.
  - Marble run passed without the marble ever being tested. It touched the end wall, and only reference parts touching nothing were dropped. Now any reference part that cannot stand level where it is (on a slope, or with nothing under its foot) is let go. Balls roll, at friction 0.02. The marble now rolls 153 mm down all three ramps to the basin.
- **Rebuild cache bug found by the new pcb_enclosure:** a part placed on another part's face in the same file came back stale after a shared value changed. Parts are now keyed on the parts they read.
- **Judge leniency:** looks are judged generously. The pen cup's "woven" look is a grid of raised tiles, and it passed.
- **nb5, 5/6.**
  - Marble run (re-run): the agent read the new drop note ("rolls 150 mm… comes to rest on `run.tray`") and quoted it as its check.
  - Fidget: failed again on print in place. This time it was a judge point about grip.
- **nb6, 3/5.**
  - Fidget failed a third time. The agent read W0577 as "expected for print in place" and dismissed it, even though the fix text listed exactly its faults.
    - Root cause: W0577 never said what was wrong with this print.
    - It now measures the print and says what fails: underside lying flat over the other part across < 1 mm (fuses), and a part held off the bed with underside over nothing (prints on air). The counts are given in mm².
    - A part standing on the bed prints its own overhangs, as any part does: still the slicer's job.
  - Hinged-lid edit: the snap catch could not close (flat hook on a flat ridge, a short stiff arm). The hinge sweep had said "moves freely, hits nothing".
    - Root cause: 36 steps over 110° moved the lid's front 4 mm per step, so the 0.6 mm hook jumped the ridge.
    - The sweep now steps 0.25 mm of travel near the modelled pose. A catch passed there, free on both sides, is reported as a snap with its depth.
    - Pairs that snap apart are not "locked" (W0577).
    - ploceus-assembly now has snap-fit sizing: lead-in, holding face, arm length from strain (L ≥ √(75·t·y) for PLA), and overlap.
  - Gearbox passes, but the agent argued away W0521 ("screws cross a 4.5 mm gap before reaching the motor"), and it was right.
    - The motor's M3 holes are modelled at 3 mm, and the screw probe ran just inside the screw's radius, down the hole.
    - The probe now runs just outside the radius: a hole of the screw's size is threaded, and a clearance hole (3.2 mm and up for M3) still lets it through.
- **nb7, 4/4** (fidget and hinge edit included).
  - The snap cover still drew W0577, because a cover pushed on has no joint line. The agent: "a snap-fit ridge always counts as interlocked… the warning stays no matter what".
    - Locked pairs are now pushed off along each axis. If only a thin catch is passed (under about 1 mm deep, from the shared solid's volume over area), they snap: a note, not W0577.
  - W0526 fired on the cover's inner ridge, 0.5 mm above the skirt's rim. That gap runs along the part's own surface. Gaps with material just beside them are no longer near-misses.
  - Tests: tests/fits.rs covers a snap cover, a spinner floating over flat gaps, a hinged hook snap, a marble rolling down a ramp, and screws into a threaded hole.
- **nb8, 2/4.**
  - Pill box (seven print-in-place lids): the agent saw the measured W0577 and left it. It had two instructions that pulled against each other ("place each part where it is assembled" and "model print-in-place parts as printed"), and no worked hinge to follow.
    - The system prompt now makes print in place the one exception.
    - ploceus-assembly has a print-in-place hinged box, built and checked: the lid lies open on the bed, the axis sits at half of box plus lid height, the lid turns 180° clear, and the parts are 0.4 mm apart.
    - A clean print-in-place pair is now a note, not W0577. Small round faces (a pin and its bore, up to 6 mm radius) bridge and are not counted as fusing.
    - `gap()` is settled on the exact faces nearest the mesh's answer: a 0.4 mm gap round a pin reads 0.4, not 0.397.
  - Snap cover: square hooks, and the agent never loaded ploceus-assembly. The skill index now names snaps and print in place, and the snap note points to the recipe.
  - Corpus: W0519 fired on openings facing the reference part they exist for (a Pi's USB port, a rod under a set screw, cables in a clip). Only made parts block now.
  - W0529 fired on a hole whose rim the agent had filleted. A head bridges a rounded rim: the face must be sloped at 0.65d and at 1.5d.
  - W0577 with a bought part now says the bought part cannot be put in place, not "print them together".
- **nb9, 2/5.** Pill box and tray lid pass. Three snap cases fail on the hook itself: no release slope, hooks near the arm's root (the arm below them adds no flex), 4 to 35% strain.
  - The judge computes strain by hand each time; agents do not. Snaps keep failing, so the language now makes them.
    - `snap_hook(w:, overlap:)` is an arm and hook drawn as one side profile, placed `on` a face, `toward` the way the hook points.
    - It has a lead-in ramp (30°), a holding face (90°, or `release:` 45 to 60), and a free length worked out to keep the strain within 2%. A shorter `l:` is refused with the strain it would have.
  - Catch depth is now measured across the push (rays through the shared solid square to the motion), not estimated from volume over area: a hook through a wall reads 0.5 mm when 0.3 of its 0.8 overlap is clearance.
  - A lid sliding off over 8 mm of wall was missed, because only 6 mm near the pose was sampled finely. Now 15 mm, in 0.375 mm steps.
  - Catch depth stops as soon as it is too deep to bend. A test of coincident boxes had gone from 0.33 s to 37 s; it is now 2.2 s.
  - tests/fits.rs builds every complete design in the skill docs (it found a broken sketch example), checks that the hinged box builds clean, and checks snap_hook sizing.
- **nb10, 2/5** (first batch with `snap_hook`). Magnet box and enclosure hinge pass.
  - Both snap agents picked up `snap_hook` unprompted and sized it right (1.9% strain). Both failed on the same point: the task said "comes off by hand", and a square holding face only opens by pushing each hook in through a 2 mm window.
    - Docs: `release: 45` to `60` is for anything opened by hand, with a lip or notch to pull on. The worked lid in ploceus-assembly now does that.
    - The digest line now says how it opens: `holds: opens only by pushing the hook back`, or `pulls off by hand (50 degree holding face)`.
  - The skill-example test now fails on warnings too. That caught the worked lid's window clipping the sloped face, the hinged box's knuckles sitting 0.5 mm off the back wall, and the sweep example's spring standing inside its mug.
  - Toy bus: the body sits on the floor level with the wheels, so it slides instead of rolling. This is the second toy to do it.
    - New note, `wheels:`: parts on level hinges that reach the floor, and whether anything else reaches it too ("it rests on that and slides").
  - W0526 now only fires when the two faces face each other across air. A ridge's underside beside a skirt's rim (both facing down) is not a near-miss.
- **nb11, 4/5.** Snap cover and enclosure snap now pass (`snap_hook` with a sloped release). Soap dish (simple) and rocket pencil holder (vibe) pass first time.
  - Toy roll edit failed, and the trace shows sound reasoning. The agent lifted the body 4 mm so only the wheels touch the floor, saw W0577 "prints on air", and said putting the body back on the bed makes it drag again. It was right; the fix (print it on its side) could not be said.
    - `print: -y` on a part (parsed before, never used) now names the side on the bed. The print-in-place checks turn the pair that way first, and parts printed together must agree.
    - The agent wrote `check min_z(body) >= 3`, which was skipped as "not evaluated yet". Now there are `bottom(part)` and `top(part)` measures, and an unknown measure lists the real ones.
- **nb12, 2/4.** Bird feeder (vibe) and drawer unit (complex, 19 turns) pass.
  - Fan edit on the enclosure (48 turns, errors on 4 builds in a row): every stumble was ours.
    - Regression: the new `print:` parser refused `print: flipped`, which the enclosure and 26 other designs use. It is kept as upside down (+z on the bed).
    - `at fan.body.holes` was refused. A standard part's holes belong to the part (`fan.holes`), but the agent reached them through the feature that made the part. Both spellings work now.
    - W0582 said a screw into a steel nut was short of thread "in plastic". Into metal (density > 2.5) about 0.6·d of thread holds.
    - The agent wanted the fan to lift off with the lid and had no way to say so, so the lid's slide ran into the fan. Now `fan with lid` in the assembly carries a part through another's motion, checked as one piece, and `pose` moves both.
  - Toy roll edit, second failure. This time the agent used `print: -y`, so that change was understood. Wheels lying flat over the body then fuse, which is correct.
    - The agent then decided the warnings "probably" existed before its edit. They did not: the start design built clean.
    - `ploceus mcp` now builds `design.weave` as it starts. That records the starting problems and warms the rebuild cache.
    - Every build marks problems that were not there at the build before, `warning[W0577] (new)`, and counts them on the first line (`4 new since the last build`, `4 gone`).
  - Speed subagent merged: nine of its ten commits; its shared coarse mesh, which measured no gain, touched my motion changes. Corpus 172 s → 122 s CPU, 0 digests differ.
- **nb13, 3/4.** Toy roll edit passes on its third try: the agent saw its warnings were new and fixed them. Drawer edit on an agent-built design passes, and so does the mountain bookend (vibe).
  - Fan edit: 23 turns, no errors (48 before). It failed on fastening: M3 screws bite 1.5 mm into a tapped lid.
  - The agent reasoned that "the grille rides with the lid" but never loaded ploceus-assembly, so it did not find `with`.
    - W0570, when the parts touch where modelled, now says "as soon as it moves (they touch where modelled)", and its fix names `grille with lid`.
    - W0582's fix now offers going through with a nut in a trap (`cut hex(M3 nut)`).
- **nb14, 3/4.** Fan edit passes (30 turns, its builds clean from the third on). Coat hook (simple) and handlebar camera mount (complex) pass.
  - Cat phone stand failed on design (a cable hole straight down through a solid base). Its trace shows the flailing: five builds nudging a tilted reference phone into its slot by hand-worked coordinates.
    - New: `part phone reference dropped { … }`. Model it roughly above its place; the build drops it onto the parts written before it and moves it where it rests (`dropped:` note), so every later check sees it there. It is an error if it starts inside something, a warning if it lands on nothing.
    - Writing the test found a real bug: a cut placed by coordinates leaned the opposite way to an add with the same `tilt … toward`. The angle was negated for every cut, but only cuts on a face (or `along`) drill downward; one at a point stands up like an add.
    - The locked-parts check (W0577) tried only x, y and z. It now also tries each part's own axes, so a phone leaning in its slot comes out along its length.
- **nb15, 2/4.** Double-hook edit and tablet holder (vibe) pass.
  - Cat stand: the agent used `dropped` at once (no hand placement this time). It modelled the phone upright over a slot leaning 25°, so the phone landed on the slot's mouth and fell back against the cat's back, never entering the slot. The agent read "rests on `cat.back`, `cat.body`" and called that stable.
    - The judge said the slot leaned the wrong way; it does not (checked: an on-face cut's bottom goes toward the direction, as documented).
    - The `dropped:` note now gives the lowest point's height, to compare with the slot floor.
    - The docs say to drop it leaning as the slot leans, its foot in the mouth, and to read what it rests on.
  - Cable grommet: a design-judgment miss (a closed slot in the cap, so it cannot go on over cables), not a language problem.
- **nb16, 3/4.** Spice shelf (simple), bar-mount shim (edit) and self-watering planter (vibe) pass first time.
  - Cat stand failed a third time on the same design point the judge raised in nb14: the cable hole goes straight down, where the table crushes the cable. That is a fact the build can see.
    - New W0543: a cut that opens through the underside a part stands on, walled in all round at the floor (no groove to an edge), is shut by the table: a crushed cable, or water that cannot drain. Screw holes are left out.
    - It flags the nb14 and nb16 stands, not nb15, which runs its cable out the back.
- **Kit rule (user, 2026-12-19): teach tools, not designs.** The kit gives the agent the language, verification, renders and build checks. It does not teach how to make particular objects.
  - Removed: the full Raspberry Pi 4 case (now a three-line use of `at pi.holes` and `at pi.usb_c`), the phone-stand profile (now a neutral T section), the toy-car "print it on its side" tip, the phone-in-a-leaning-slot advice for `dropped`, and a battery-cover example.
  - Kept: mechanism examples (hinges, the snap lid, the print-in-place hinged box, the captured ring's V-ridge), short syntax examples on generic boxes and lids, and the general requirements process in the system prompt.
  - Design-judgment misses are now answered with checks that report the fact (W0543: an opening the floor shuts), not with tips.
- **Interview after nb16's cat stand** (the user's rule: ask the agent why, and fix the language and tools, not add tips):
  - The agent knew it should model the phone and skipped it; "0 errors, 0 warnings felt like a pass even though nothing tested the use". The empty-hollow note and "Not checked: … add the phone" were there, but buried in the notes.
    - Fix: an `untested:` line directly under the build headline names each hollow with nothing modelled in it.
  - It dropped a rounding because W0524 said a face "is only 0.05 mm wide" and gave no cause.
    - Fix: a face under 0.5 mm wide now gets a fix that calls it a sliver from a feature overhanging or almost lining up with another, and says to move the feature.
  - It guessed whether `along` points are measured from the `at` point.
    - Fix: the docs say so, with a worked point.
  - Its request for a worked phone-stand example was declined on purpose: teach tools, not designs.
  - W0543 was narrowed in two steps:
    - as first written, it fired on about 200 corpus designs (gear bores, knob recesses, shell walls);
    - it now fires only for a passage from the underside up to a reference part (a cable route to a device).
- **nb17, 2/4.** Key holder (simple) and spice-shelf edit (two rows, tip-proof) pass.
  - Both failures were about use, not the language: the junk organizer's earbuds case sits 8 mm under the rim with 2.5 mm around it; the cat stand's phone sits flat on its USB port.
  - Interviews:
    - "I wrote the `untested` note off as optional".
    - "nothing measures how far an object sits below the rim".
    - "nothing modelled the plug".
  - Both are facts the build can compute, so they are now checks, not tips:
    - W0544: a reference part set in a hollow open above it, which fingers cannot get beside to lift out (about 15 mm beside it or 10 mm standing proud, on two opposite sides). Parts with mounting holes (screwed) and parts in the air (falling) are skipped. It fires on no corpus design.
    - `port(w, h)`, a small language addition: a socket a plug goes into, cut into a reference part. W0545 fires when a made part sits in the plug's room (3 mm round, 20 mm out).
- **Fresh-eyes probe (Sonnet subagent, docs and tool output only, five designs, notes as it went).** Its top problems, and what changed:
  1. `box(w, d, h)` means different axes under `along` and on side faces: a 60 mm bar went into z, and a tab hung below the part. **`box(x:, y:, z:)`** now gives sizes along the world axes however the box is placed; a tilted placement gives error E0329.
  2. Collision and lock warnings gave a box or an average point: two symmetric contacts averaged to x 0, where there was nothing. **W0570, W0577 and snap notes now name each contact by the features that meet and where.** W0570 gives the full span ("to 2.63 mm, free again after"). W0577 says which way out gets furthest and what stops it there, and its fix no longer mentions a toy car.
  3. A hand-made detent read as both a snap and W0570. **Bug: catch depth sampled points just outside a thin contact and measured 34 mm across to the other contact.** Only inside points are sampled now, and the detent reads as a snap.
  4. Errors were followed by a normal-looking digest. **A `partial:` line now follows the headline when there are errors.**
  5. `on tabs.top at tabs` made 16 holes. **Each point now goes on the faces it lies within** (one hole per tab); the docs' own two-ears example said four.
  - It also flagged the `untested` nag on a groove filled by the lid: other made parts now count as filling a hollow.
- **nb18, 0/3** (cat stand, junk organizer, charge dock), all about use, and every interview said the notes were "optional".
  - **W0546:** a hollow open to the top with nothing modelled in it and no `check` naming it is now a warning. A reference part in it, or a check (`check volume(mug.cavity) >= 350 ml`), clears it. Parts on joints are skipped (a lid printed open).
  - Bug: some checks were merged to one report per part, so only one of five empty pockets showed. W0543, W0545 and W0546 now point at the feature's own line.
  - **No agent used `port`.** A check that would force it (W0547: a passage to a device with no port) fired on 60 corpus designs, mostly drains, clip throats and set screws, so it was dropped. `port` stays opt-in.
- **nb19, 1/3.**
  - Junk organizer passes: W0546 made the agent model the earbuds case and the pad, then make room to reach them.
  - Cat stand and charge dock fail on the plug again. The dock interview: "USB-C plug reaches its bottom port" was in its own requirements list, but nothing turned it into a check, so it skipped `port` "to save effort".
    - Agents turn into `check` lines only the requirements that have a check function.
    - New **`check plugs_in(phone.usb)`**, which uses the same plug room as W0545. Given something that is not a port, it says how to write one.
  - W0577 for a bought part now also says what stops it lifting out ("moved up it stops after 3.71 mm: `board.sd` against `case.body`"), not only the way it gets furthest (often sideways).
  - Corpus (c20): 317 tests; the expected new W0546s; W0577 text; 7 W0515s and 3 W0528s gone (bogus copies that the point-to-face pairing removed).
- **nb20, 0/3.** Not one agent used `port` or `plugs_in`, though system.md names them. Two interviews: "My instructions said to give the socket as a `port`… and I skipped both", and "I told myself the phone was only a rough reference".
  - A line in the prompt does not reach an agent once it has a plan. The build has to notice. New warnings:
    - **W0549**: the design's own requirement comments say charging, USB-C or a power lead, but no `port` is modelled.
    - **W0548**: a reference part is modelled 1–15 mm above where it settles straight below it. The dock agent "left 6 mm for the plug" and nothing held the phone there, so every check on it was off.
- **Second fresh-eyes probe and two outside audits** (Fable 5.2, Astra 6.3). Kept what reproduced:
  - Failed checks were reported as "0 errors, 0 warnings" with exit 0, and `ploceus check` printed `ok`. Now the headline says "1 of 2 checks FAILED", the exit code is 1, `check` says it ran none, and the MCP tracker counts failed checks.
  - Partial builds now refuse to export unless `--allow-partial`, and renders say PARTIAL MODEL.
  - `single_solid` counted a sealed hollow as a second solid.
  - Clearer errors: an indented line read as a continuation; `torus`, `rotate`, `extrude` and `union` translated.
  - New warnings:
    - W0550: a depth together with `through`. Narrowed to where material past the depth gets cut: 118 corpus hits down to 2.
    - W0551: `facing()` matching several faces.
  - Capacity: `volume(part.cavity)` is the room a cut made, not what it holds. The mug example now uses `water_held`.
- **nb21, 2/3.** Charge dock and junk-organizer phone edit PASS. All three agents modelled a `port` and `check plugs_in` (W0549 did what the prompt line had not). Cat stand failed on looks ("a box with horns"). The interview: nothing in the build tests appearance, so a page of passes felt finished.
  - New **`check looks("…")`**: a look goal, drawn above every render ("LOOK FOR: …") and counted as "to judge in the picture".
  - `cone(d:)` now says a cone has a diameter at each end.
- **nb22, 1/3.** Rocket passes.
  - Cat stand: `plugs_in` passed with the plug pointing into the desk. The table the design stands on now blocks a plug.
  - Toy car: the body rested on the floor beside its wheels. New note listing what stands on the table. The print-in-place doc ("every part on the bed") was rewritten: keep the pose of use, print on a side.
- **nb23, 1/3.** Lamp passes.
  - Toy car repeated the mistake with the note in front of it: notes are skimmed. Now **W0552**: parts touching the table along a line (wheels) while another rests flat beside them.
  - Cat agent "treated `check looks(...)` as a note to myself and never judged the picture". Now **W0553** until `seen: "front: …; side: …"` says what the views show.
- **nb24, 2/3.** Toy car and succulent pass; both look agents wrote real `seen:` lines.
  - Cat stand reads as a cat now, but hides 28% of the screen and the plug room was 20 mm.
  - New measure **`visible(phone.body.side(-y))`**: percent seen straight on, and what covers the rest. It measures 72.8% on that design, the judge said about 72%.
  - Plug room now 30 mm by default, and `port(w, h, plug: 40)` sets it per device.
- **nb25, 1/3.** Tablet stand passes.
  - The cat stand wrote no `looks` this time.
  - The charge dock's cable left through a closed 9 mm tunnel. New **W0554**: from the end of each plug the build searches a 2 mm grid for a way out for a 4 mm cable, past everything modelled. It warns when there is none, or only through a tunnel closed all round that a plug cannot pass. It uses mesh BVHs and adds well under a second. Corpus: 1 hit, that dock.
- **nb26, 1/3.** Headphone stand passes.
  - The dock agent wrote `port(…, plug: 10)` to pass its own check: `plug:` may now only lengthen (E0323).
  - The cat agent read W0549 as optional: it now says the requirement is untested and not to claim it.
  - W0577 fired on a phone in a tilted slot: removal now also tries every feature's axes.
- **nb27, 2/3.** **Charge dock passes** with real plug room; the junk-organizer phone edit passes.
  - Cat stand: "cable can reach bottom port" was missed by W0549's keywords (now: a cable or plug with a port or socket).
  - Its `seen:` honestly said "wide low block with two round eyes…" and it still called that a cat. Judging looks against a goal is the one thing checks cannot do.
  - The user ruled out an independent reviewer model: looks stay with tools (features on freeform faces) and the agent's own `seen:` step.
- **Where this round ended.** Plug, cable, screen, wheel and hovering-part failures are each caught by a check now. The tasks that failed on them pass (dock, organizer edit, toy car). The cat stand still fails on looks.

- **bench1/bench2: workbench (F) against the prompt-only design workflow (E).** Sonnet, the 8 transfer briefs, two repetitions per arm, 16 runs each.

  | | E | F |
  |---|---|---|
  | Judge pass | 11/16 | 14/16 |
  | Engineering checks | 16/16 | 16/16 |
  | Turns | 149 | 107 |
  | Cost | $1.74 | $1.68 |
  | Mean time | 27.4 s | 27.1 s |
  | Builds with errors | 8 | 2 |
  | Runs with references | 5 | 14 (the other 2 were level 0) |
  | Concepts compared | 2 | 8 (every level-2 run) |
  | Completion-gate retries | – | 4 |

  - Blind Opus pairwise votes, each pair shown in both orders: F 16, E 10, ties 6. F won roller, stopper and reader. Ray, cellar, kettle and sail split. Napkin was mostly a tie.
  - Both arms failed roller twice: the fork arms reach the wheel's contact line. Both arms failed ray twice: the spine does not blend into a tail. F also passed reader, which E failed.
  - Retries:
    - Reader: the gate caught a skipped check, and the agent replaced it with a real measure.
    - Ray and stopper: the concept heuristic wrongly rejected valid comparisons. It compared only the front and side outlines, so it missed flat forms that differ in plan, with a threshold relative to the whole canvas. It now uses the product view too, against an 8% ink-relative threshold (identical 0.00, near-duplicate 0.07, real alternatives 0.12–0.29).
  - Sail sent `concepts: "null"` meaning "build the file", then two dummy cubes. Empty or stringified `concepts` are now normalized. One run called a nonexistent `shell` tool, so the prompt now gives the full tool name.
  - Costs had double-counted resumed sessions: the CLI reports a running total. With that fixed, F costs about 4% less than E. Before the fix it appeared 20% more.

- **opus1/opus2: one loop (G) against workbench stages (F).** Opus, the 8 transfer briefs, two repetitions per arm, 16 runs each.

  | | F | G |
  |---|---|---|
  | Judge pass | 16/16 | 15/16 |
  | Engineering checks | 16/16 | 16/16 |
  | Turns | 94 | 139 |
  | Cost | $3.87 | $4.80 |
  | Mean time | 42 s | 51 s |
  | Tokens | 2.0 M | 3.0 M |
  | Runs comparing concepts | 10 | 0 |
  | `ploceus-form` skill loads | – | 3 |
  | Stop-hook blocks | – | 0 |

  - Blind Opus pairwise votes, both orders: F 14, G 11, ties 7. F won cellar and stopper 4–0. G won sail 3–1 and roller and napkin mildly. Ray and kettle split.
  - G's agents almost never opened `/references`. The one form note that fired (cellar) was ignored. Even with the skill loaded, none compared concepts.
  - G instead wrote a first draft at once and spent its extra turns on `sed` and Python fix-ups, several of them syntax errors (fillet edge selectors, polygon corner radii). F's two injected example scripts act as working syntax templates.
  - The Stop hook never had to block in either repetition. Agents ended on a clean, seen revision anyway. As a mechanism it is simpler than F's resume-and-retry, but it had nothing to do here.
  - Lesson: up-front context for a need you know about (every new product benefits from working examples) is cheaper than hoping the agent looks it up. Claude Code also loads CLAUDE.md up front and leaves only unknown needs to search. F stays the desktop default.
  - G was then removed, along with variants A–D and the in-loop reviewer experiments (`--review`, `--visual-critic`). F is the one workflow.

- **mf: one file, many files, or split on demand.** Opus, `tasks_mf.json` (pill box 2 parts, enclosure pair 4, drawer cabinet 4–6, desk organizer 5–9; 2–3 steps each, the later ones edits across parts), two repetitions per arm, 8 runs each. Arms: S one file (a note in the prompt), D the kit as it was (the agent decides), M always multi-file from the first version, X one file and then `ploceus split` before the edit steps.

  | | S | D | M | X |
  |---|---|---|---|---|
  | Judge pass | 8/8 | 8/8 | 7/8, plus 1 timeout | 8/8 |
  | Mean cost per task | $0.96 | $1.14 | $1.05 | $0.83 |
  | Mean time per task | 187 s | 220 s | 194 s | 158 s |
  | Cost of the first step | $0.54 | $0.63 | $0.65 | $0.47 |
  | Cost per edit step | $0.31 | $0.35 | $0.26 | $0.25 |
  | Builds with errors | 0 | 2 | 11 | 1 |
  | Files at the end | 1 | 1.1 | 4.6 | 7.2 |

  - M was the only arm with a failure or a timeout, and the most expensive on the desk ($2.01 and 372 s against $1.25–1.83). One first step ran past 900 s; another run's clip tray had finger notches down to the floor, so clips slide out. None of M's build errors were about files (no E0201, E0563, E0565 or E0567): they were fillets and placements, written in more places at once.
  - Edits cost no more in split files: M and X were the cheapest per edit step. X agents edited projects split by the tool with no file errors and kept the files.
  - D never split on its own: 0 of 8, with 5–9 parts, over the old "three or four parts" threshold. `ploceus-files` loaded once. The rule was not being followed.
  - Files cost no build time: five designs built within 4% before and after `ploceus split`.
  - Reviewed by hand (renders, probes): one miss the judge passed, an X cabinet whose drawer fronts stand 3.3 mm proud of the frame after "fronts flush". S and D's gate "FAIL"s were the concept-comparison gate on "enclosure", not the designs.
  - Noise: S and X run the same first step, and its cost differs by 15%; gaps under about 20% are ties.
  - Decision: designs are written in one file; files are a refactoring, not a layout the agent chooses. `ploceus split design.weave` moves each part to `parts/`, what two or more files read to `params.weave`, a reference part to the file of the part it stands for, and checks and `require`s of one part to that part's file; it builds before and after and writes nothing if a part changes (341 of 341 corpus designs that build). The kit says to split when the user wants separate files or past about ten parts, never by hand. Not tested: 20–30 part designs, where files might pay off for context.
  - Also: W0565 became E0565. A bare `include` (no values, no placement) takes the copy the design has; a line asking for other values after a bare line built it is an error, since the result depended on line order.
  - S, D and M runs, the arm notes and the harness's `--kit-note` and `--split-after` were then removed; X's runs stay in `runs/mf-X`.

## Finding 101: parts that go on over something already in place (grommet-style judgment, 2026-12-20)

TODO 9.5 said to watch for this pattern before adding a check. Mined: every `results.json` judge note and interview in `agent-eval/runs/` (132 runs), and the designs of the tasks where a part must go on over, round or past something already there (cables, rods, pipes, bars, slats, plugs): grommets, cable clips and guides, rod and handlebar clamps, vent clips, tub and desk-edge hooks, collars, docks.

| # | Run, task | What went wrong | Same class? |
|---|---|---|---|
| 1 | nb15 n-cable-grommet (fail) | The cap's cable slot is closed all round: it cannot go on over cables already through the hole, and each plug must be threaded through a 14 mm slot. Interview: "I did not walk through how someone actually uses it"; asked for `check installable(cap, over: cables)`. | yes |
| 2 | nb1 n-rod-edit (fail) | "Lift the rod out from above": the ring's opening was cut facing out of the wall, so the rod comes out sideways, not up. The bracket goes on round a rod already in place only through an opening facing the right way. | yes |
| 3 | nb25, nb26 n-charge-dock (fail) | The cable leaves through a tunnel closed all round: a cable has a plug at its other end, so it cannot be threaded through or laid in. | yes; already a check (W0554, W0558) |
| 4 | hb6-opus h-cableclip (pass, judge minor) | Solid ribs: cables must squeeze through a 3.4 mm mouth. | yes (a clip that must flex) |
| – | nb14 n-bar-mount, nb16 n-bar-shim, nb6 n-desk-clamp, nb3/nb5 n-vent-mount, mo1/mo2 m-tub-caddy, u5 flip-spout collar | Split clamps, open hooks and push-on collars were all designed right; no judge note on fitting. | no failure |

Two independent failures (1, 2) in different tasks and rounds, a third of the same kind already caught by a check (3), and one minor (4): the pattern recurs, so it is now a check, not a tip.

- **`check installs_over(cap, cables)`** (C0120, `crates/ploceus-eval/src/installs.rs`). What is in place is taken as running on past its ends along its length (a cable has a plug at each end, a pipe or rod is fixed), so the part cannot be threaded over an end; moving along that length changes nothing, so the part goes on only by a straight move square to it. Both parts are projected along the length; for 72 directions, a cell of the in-place shadow is in the way when the part's shadow lies behind it in that direction. The width in the way across the direction is how far the opening would have to flex: none passes ("goes on through its opening facing +y"), a little fails with the flex named ("0.6 mm too narrow, so it goes on only if it flexes that much"), more fails with the fix (open it to its edge there, split it, hinge it). `opening: +z` asks for a particular side (the rod lifted out upward); `along: z` gives the length when what is in place is not plainly long and thin. One cell (0.05–0.5 mm) of clearance is allowed, so what only touches as modelled is not in the way.
- It differs from `assembles` on purpose: `assembles` treats every part as finite, so the nb15 cap slides off the end of the modelled cable bundle and passes. The test file keeps that contrast.
- Tested on reconstructions of cases 1 and 2 and a clip like case 4 (`crates/ploceus-eval/tests/installs.rs`): the closed-slot cap fails with the whole bundle width in the way, the edge-open cap passes through +y and fails when asked for -y, the 3.4 mm clip mouth on a 4 mm cable fails by about 0.6 mm and passes at 4.4 mm, and the nb1 bracket passes facing +z and fails `opening: +y`.
- Not done: turning a part on (a hinged cap swung shut), and judging whether a needed `installs_over` was written. Watch criteria for a build-time warning (no `check` written): a reference part that is long and thin (5x), passing through a hollow of a made part closed all round square to it, in a design whose requirements or names say cable, cord, wire, rod, pipe or bar. Add it only if a third failure shows the agent did not write the check when it was taught.

## Unseen round u5 (Opus 5.5, medium; 2026-12-20)

Four unseen prompts (`tasks_unseen5.json`): a monitor-top shelf under a load limit with an edit, a sleepy-owl key hook judged on looks, a scissor lift that must reach two heights, a cable comb reworked into two clip-on halves. 3/4 passed (scissor lift failed: the requested sliding slot was turned into an open rail to clear W0752). $4.63 agent, $1.01 judge. Renders and prompts: `review/u5-unseen-5.pdf` (`review_pdf.py`).

Every transcript was read (reasoning and tool calls), and every suspected tool problem reproduced on a minimal design and verified by a second agent. 24 were real, almost none visible in the pass rate:

- Time: fine FEA hung for minutes on a 0.8 mm fillet (mesh crease protection), ignoring its budget, with no output — 380 s of one run. Background builds are killed by the sandbox, which the shell tool never said.
- Wrong numbers: the FEA singularity filter took a point-load spike for a sharp inside edge and reported SF 890 (79 is right); `width()` of a repeated cut measured the span of all copies, so a per-slot fit check passed falsely; hollow notes sized several pockets as one.
- Misleading diagnostics that cost builds: W0755 fired when the gap already exceeded the flare, reported one edge per build, and offered a fix it knew did not clear it (12 builds and a whole retry prompt); E0520 blamed a face's width, not the earlier chamfer; E0514 suggested an unrelated face; E0575 rejected the documented loop-closing joint line; E0576 suggested moving the ground.
- Silent: `top(..., pose:)`, `probe --pose`, `build --pose` and unknown named arguments were ignored; print warnings vanished when a part had no `print:` line (a 42.6 mm bridge went unreported).
- Pressure to drop requirements: the clean-gate nudge said only "fix them", with no way to keep a justified warning; the agent traded away the requested slot.

Fixed in six branches (`todo/r1-*`, merged at eb3f05f): W0755/W0752 reworked with tried combined fixes; per-design print strictness; FEA deadline everywhere and a fixed point-load patch; per-copy measures and argument validation; `pose:` on measures with closed loops solved (`loops::solve_at`), and in render/probe; CLI options validated; endless references in `assembles`; settle notes skip fixtures and wall hardware; `accept <code> <target> "reason"` keeps a justified warning as a listed note; the shell tool states its limits and the nudge keeps the request binding. Still partial: fine FEA refuses (fast, with the face named) on 0.8–1 mm fillets — being fixed next with the other remaining refusals.


## Unseen round u6 (u6-unseen-6, Opus 5.5 medium): 2/4 pass

Prompts: u23 plant trellis (pass), u24 lamp arm (fail), u25 hex bin wall (fail), u26 whale tape dispenser (pass). $3.71 agent + $1.10 judge. Trace review: 22 verified Ploceus issues, 2 refuted.

- Lamp arm: the cable groove cut through the head pivot into the M4 bolt hole, and M4x20 bolts stopped short of their nuts. Nothing flagged either: min_wall measured only the first of four parts, plain-hole bolts got no length check, coaxial nut traps were not linked without `nut:`, W0570 showed one collision interval, and no check looked at cuts into bolt walls.
- Hex bins: a loaded bin on short pegs and one 45° hand-release clip would tip off the wall. The comes-loose check (W0541) silently did not run, and a load on a part held only by another part was accepted silently; `check latched` misreported a failed hook and could not target one copy.
- Trellis: build FEA could not solve a flat 360 mm part in its 2 s budget and told the agent to "build again when the machine is less busy" (wrong; CPU-bound). No bed-fit warning against the assumed printer. The agent gave a correct hand calculation and said so.
- Whale: `fillet outside` silently left the main outline edges sharp; W0524 listed only 4 small edges; a fillet beside a notch left a 0 mm fin and was kept; cuts after a failed base reported W0510; E0904's fix led into E0341.
- Agent behaviour: piping builds through head/tail/grep hid problems (twice); deleting a skipped check to get a clean build.

Fixed in four branches (`todo/r2-*`, merged at c50feb2..efd47f3): a flat-plate reduced model (in-plane and out-of-plane loads, holes as supports) answers the trellis in under 1 s (11.9 MPa); honest out-of-time text with the `fine: true` line; a section bound for branching parts; W0630 bed fit against the assumed printer; min_wall over every part; plain-hole bolt length and automatic nut-trap linking; W0731 cut into a bolt wall; every collision interval listed; W0541 runs on held parts and loads on held parts are reported; latched on copies and lists; build output with problems first and a summary last; W0524 complete and longest first; fin refusal E0700; skipped cuts after a failed base; tried E0341 rewrites. Still open: rounding where three rounds meet (whale with a well), and the retention model reports a 1 kg-loaded hex bin as staying on, which disagrees with the judge.

## Unseen round u7 (u7-unseen-7, Opus 5.6 medium): 6/6 pass

Prompts: u27 hose manifold, u28 cam clamp, u29 screwdriver handle, u30 thermostat case, u31 Geneva drive, u32 shelf bracket edit. $5.53 agent + $2.06 judge. Every trace was read for commands that failed and detours, although all six passed.

- Language friction, one rejected build each: `;` between load lines, features begun on the `part … {` line, `accept` inside a part, `accept W0520 arm` for a warning on a pair, `around z count 6` (there was no way to turn copies of a free shape about an axis).
- Checks: `height(post) >= 20.0000004` failed at 20 mm; `visible(part.face)` was documented but skipped as "not evaluated yet".
- Wrong or misleading messages: an E0321 fix tried as `w::`; E0205 called a `let` a parameter; W0511 for what stood on a failed feature; W0750/W0751 for raised letters fused to an upright flat; W0570 called a 0.06 mm contact "7 mm deep"; DRIVER BLOCKED for a head held in a T-slot.
- Kernel: E0904 at corners of curved outlines in three of six designs (cam, Geneva star, shelf brace), a 170 mm outline left sharp by `fillet outside`, a radius refused next to a smooth run (E0341).
- Speed: builds of 3 to 9.5 s in four designs; the shelf bracket ran into the CPU limit with fine FEA.
- Docs: agents looked for `/docs/ploceus-syntax`, and the quick reference did not say that a `spline(…)` runs on to the next listed point.

Fixed: all the language, check, message and docs items above (`crates/ploceus-eval/tests/agent_findings.rs`); `repeat 6 around z` is new; builds are 1.4 to 4 times faster with the same digests. The interview now asks only about the language, tools and docs. Kernel items: see docs/failure-families.md.

## Unseen round u8 (u8-unseen-8, Opus 5.6 medium): 5/5 pass

Prompts: u33 umbrella hook, u34 cable chain, u35 moka pot handle, u36 planetary winder, u37 ESP weather box. $4.47 agent + $1.93 judge; 9 to 23 turns. Every trace and interview was read, although all five passed.

- Wrong results: a countersink or counterbore on a hole placed `along` a direction with `through` was silently left out; `spin` on a free cut turned the other way from an added shape; a planet gear was checked as if fused to its carrier, so a correct planetary set was reported as colliding.
- Documented but broken: `hardware M3 heat-set insert x4 at …` failed (E0107) and stopped the build; screws into inserts were called unheld; `port(w, h, depth:)` was refused; a gear with `chamfer:` could not be used in a joint's ratio.
- Misleading messages: W0570 called a 0.35 mm snap catch 8 mm deep; W0515 on a `mirror` of a shape off its origin; W0510 did not say that a cut placed by `at` alone reaches up; W0751 advised chamfering an edge on a round grip that has none.
- Missing: gears had no way to be given play, so every printed pair touched. `backlash:` is new on `gear`, `bevel_gear`, `ring_gear` and `rack`.
- Speed: the moka handle took 5.3 s (54 s at one parameter value) because a long spline side was meshed as finely everywhere as at its tightest bend; now about 1 s. The winder's motion check was killed after 88 s of CPU; now 1.8 s.

Fixed, with tests in `crates/ploceus-eval/tests/agent_findings.rs`: all of the above. Left: W0591 for an `accept` that matches only at some parameter values, repeated warnings grouped over copies, a time limit on the motion check that says what it skipped, joints on repeated parts.

Open after u8: `u1-unseen/u6-tape-dispenser` passed in round 1 and no longer builds (E0520 at `frame.soft`, a 1.5 mm fillet on `base.top.edges`; already broken at 3fe4e79, not bisected further). The corpus did not catch it because the unseen rounds' designs are not in it: add them. NURBS copies of plain shapes nearly touching (as in some STEP files) still fail booleans that the plain shapes pass; recognising flat and round NURBS faces on import would cover most.

## Motion round mo1 (mo1-motion, Opus 5.6 medium): 7/8 pass

Prompts (`tasks_motion2.json`): m1 flapping bird, m2 wipers, m3 rack door, m4 gripper, m5 worm turntable, m6 orrery, m7 screw jack, m8 walking toy; each needs gears, linkages, racks, screws or cams that drive one another. $11.68 agent + $4.79 judge. Every trace and interview was read. It ran on the rewritten motion code (`drive.rs`: one input moves a whole train; `continuous`; stops on driven parts limit their driver); what follows is what it still got wrong.

- Time, the biggest cost: in m5, m6 and m8 builds were killed at the 90 s CPU limit with nothing printed, and the agents spent most of their calls bisecting their own designs. Causes: a pair of gears that clash was measured exactly at 149 positions; two sleeves on one axis likewise; parts with more than one gear had no shortcut.
- Wrong solid, silent: `cut cone(…)` and `intersect cone(…)` placed by `at` alone went down from the point (the docs say up), so only the 0.25 mm the cutter sticks out by was cut. It cost m5 a search, took all the teeth off a gear in m6 (its fail), and three designs in `corpus/new` had it unnoticed.
- Wrong answers: `check meshes` passed on the gear with no teeth; a linkage behind a reduction gear "does not return to its start"; a wheel with three gears was checked against the wrong one; W0731 for a bore's own mouth; a motor's own shaft as a collision.
- Refused, though it was meant to work: `on` and `gear` a part that is `with` another; `with` a part that is itself carried; a slide in a linkage without a range, which the docs said to leave out; `PI`; `param x = 80 deg in 60..90`.
- One mistake told many times: teeth that clash as W0520, W0570 and W0710; elephant foot once a part (34 lines on one design); every line that uses a `let` with an error.
- Misleading: W0521 "an 11 mm gap" for tap holes 1 mm to the side of their screws; W0710 "check the centre distance" when a hub ran into the teeth.

Fixed, with tests in `drives.rs` and `agent_findings.rs`: all of the above. Cold motion checks: turntable 25 s to 0.2 s, orrery (with its teeth) 45 s to 0.3 s, the walker with a hub too wide from killed at 100 s to a 5 s build that names the hub.

Left: fine FEA on several parts adds up past the tool's limit; E0520 on curved bodies without a cause; no `check` for how far a part can slide along its own axis (a shaft with 4 mm of end play "moves freely"); no solid backing option for a bevel gear; thread friction is not in `drive_torque`; W0755's chamfer sometimes does not fit (E0520, E0904).

## Motion round mo2 (mo2-motion-again, Opus 5.6 medium): the three that struggled, again

m5 turntable, m6 orrery and m8 walker on the build with mo1's fixes. 3/3 pass (m8 on a second grading: the first judge's $1 ran out before its verdict, which `run.py` counted as a fail; it now gets $2 and says so). $4.33 agent + $2.97 judge. m5 took 10 turns and m6 8, neither with a killed build; m8 had four.

What it turned up, now fixed (`gear_chamfer.rs`, `drives.rs`, `looks.rs`):

- `gear(teeth: 72, chamfer: 0.3)` and other gears with many teeth: E0520 "the drafted corner could not be fitted", with a hint to use the size that had just failed. The two arcs of a flank meet at 3e-5 rad, where the corner's last rounding error is 1e-7 mm along the tooth; the corner is now solved down to rounding there.
- "moves freely, hits nothing" for `continuous` did not say how much was looked at (up to three turns of the input, 30° of a table behind a 36:1 worm). Both agents claimed more than that. The note now says it, with the `range` that covers the whole turn.
- m8's killed builds, two causes. A bevel gear inside a `component` was no gear to `gear` or `check meshes`, and the motion check then ran on a guessed ratio; a component that starts with a gear now gives its part that gear, and motion is not checked while a ratio is unknown. And a gear turned through one that stands still (a design half written) was measured exactly at every step; a clash between parts with many faces that comes again and again is now told from about ten: killed at 90 s of processor time to a 5.6 s build.
- W0583 on a countersunk hole inside a component, which is one; `^` was answered with "remove it".
- A gear that failed to build was also "not made with a gear shape" (E0713).
- W0599 called a turntable a figure, for a shaft's `tail` and a crank's `nose`.
- Docs: a worked worm and wheel (its module is `module * cos(lead)`), a planet round a still sun, no line for what is fixed to the base.

Done after the round, each from a trace above:

- A build that comes to the shell's processor-time limit says so before it is ended (exit 124): what was running and for how long, what took longest, which checks and stages were not looked at, and the digest of what was done. A call past the wall-clock limit is asked to end first, so a build gets the same last word.
- `gear` works between a part on a turning carrier and one off it (planets, a compound train round a still gear). The orrery's seven ratios, worked out by hand in the run, come out the same from the teeth.
- `check assembly_order` finds parts that only go in together. The walker's order, which had none, now has its long shaft with seven parts on it going in as one piece.

Left: `check top(…)` takes no feature inside a component; teeth that align themselves; `min_wall` measures tooth flanks; no smallest gap over a whole cycle; `crank.grip.side(-z)` lists the faces but not `grip.side toward -z`.

## Agent rounds r1 to r3 (agent-r1, agent-r1b, agent-r2, agent-r3; Opus 5.6 medium, 2026-12-22 and 23)

New prompts from a door shim to a geared blower, each designer interviewed afterwards, the designs judged by eye from pictures (no judge model). Runs in `runs/agent-r*`. What was added to the language is in the skills; the tests are in `agent_wishes.rs`.

| Round | Passed | Mean time | Agent cost |
|---|---|---|---|
| r2 (16 runs) | 16/16 | 281 s | $14.31 |
| r3 (14 runs, new prompts) | 14/14 | 218 s | $13.16 |

What r3 turned up, now fixed:

- Wrong answers. `range [0, 90 deg]` was read as 1.57 degrees, as was any end worked out from an angle, with no word about it. Two `let`s that need each other gave a part that did not build and "0 errors". A cam that rides `with` a shaft pushed with the shaft's outline. A hole out through the side of its part was not said. "0 mm² on the bed" for a flat foot with a round side 0.035 mm below it.
- Could not be written: an ellipsoid; text that fits a width or has two lines; a load given as a distance; a strength check without lettering and small rounds; `hole(1/4-20 clearance)`; two loops in one list; a pose worked out from values.
- Not what was meant: `stroke(…, round: true)` rounded its ends inside the end points (three arms too short).
- Refused, though it was meant to work: a fillet where a ball or ellipsoid joins another body. 9 of 60 random joins built, now 46. The blend joined two pieces of one smooth surface at the vertex, though the ball crosses their seam elsewhere; the face test cut a curved seam short by its chord; and a ball's seams grazed the join (its pole now points into the body).
- Said too much or wrongly: dozens of dead points for a cam that stands still; a safety factor of "at most 44999987876984"; "(1 accepted)" for a `soft` part.

Left: a fillet whose contact line crosses a seam that its edge does not (14 of the 60 joins); legs of ellipsoids sometimes give "could not decide whether a face is inside"; W0685 reads the way a screw runs from its bore and gets a `cut cylinder` wrong; no proof that a split clamp grips; a worm's screwed-in path in `assembly_order`; the inner face of a freely placed pocket is `opening`, on a face it is `floor`.

## Agent round r4 (agent-r4, Opus 5.6 medium, 2026-12-23): 14/14 pass

New prompts again, from a flanged spacer to a gravity battery dispenser and a pump housing; judged by eye, every designer interviewed. Mean 210 s, $11.73 ($0.84 each). Slowest: the dispenser (740 s, $2.43), a folding laptop stand (445 s), the pump housing (349 s); in all three the time went on strength checks that gave no answer.

What it turned up, now fixed (`agent_wishes.rs`):

- Wrong solid, silent: an outline with `spin` or `tilt` laid along a direction was cut as the mirror image of what `add` puts there, and any outline `along -z` was mirrored.
- Wrong answers: tension across the layers was read off the rim of a rigid clamp, where stress has no finite value, while the peak beside it was judged by its section. `accept W0570` on a part took in every later collision of that part.
- No answer: strength of a part that `rests` on a wall ran out of time (each round of what touches solved to eight digits: now two until it settles, and 30 s without an answer is 15 to 20 s with one); the most elements a fine run may start from was set before the solver got faster (6,000 per second, now 10,000); details too fine to solve had to be named one refusal at a time, and are now left out by the build, which says so.
- Refused, though it was meant to work: `ignore: [taps]`, `load` on a face flush with its neighbour's, one `let` name in two parts, `side(+z)` of a box, `on` a part that stands still.
- Missing: a remainder (`%`).
- Misleading: "stopped at -20°" for a stop met well past the end of the range; "it needs a tapped hole" at a tapped hole; "goes into nothing" for the screws of a design with one part; standing water in a spacer's bore; "the cutter misses the body" without saying where either is; "stands out" (from the wall) taken for a look; a smaller fillet offered last.

Left: snap-on clips and detents have no check of their own (push-on force, how it clicks); a jar thread with 45 degree flanks; servo horns in the catalogue; isolation of vibration; the play of a wobbling hinge.

## Agent round r5 (agent-r5, Opus 5.6 medium, 2026-12-23): 14/14 pass

New prompts from shelf pins to a 1:12 winch, an iris box and a follow focus; judged by eye, every designer interviewed. Mean 289 s, $11.93 ($0.85 each), slower than r4 because of strength checks without an answer: about half of the versions of the bike hook had none, and its designer kept changing the shape to get one.

What it turned up, now fixed (`agent_wishes.rs`, `mesh_tidy.rs`):

- Wrong solid, silent: a cut on some slanted faces came out mirrored against the same `add`; a free-standing `cut revolve(angle:)` turned the other way from the docs.
- No answer: rounds that run out to nothing (two fillets meeting at zero width) made the stress mesh double its triangles every round. The surface is now tidied before meshing (slivers merged, zero-width horns blunted by at most 0.15 mm, for the analysis only) and a mesh that runs away is stopped early. Every `fine: true` version of the hook answers in 8 to 19 s (20 to 88 s or never before).
- Wrong answers: a stress peak just outside a clamp's patch failed parts that hold (0.31 where the part's own is 1.93); `deflection(at:)` off the part passed on the part's largest movement; `is 2 mm` failing `<= 2 mm`.
- Refused, though it was meant to work: `[x, y, r: 3]`, `.15`, `ceil`, `floor`, `toward [0, 1, -1]`, a load line indented deeper, `for i in 1..3: rib[i] = …`, `ignore` of a feature made in a loop.
- Not to be seen: screws and nuts were missing from the pictures, so designers worked out by hand whether a bolt reaches its nut. `render` now draws them.
- Said twice or against itself: "first bite into …" for a screw whose nut is named on the next line; the same line for five trays alike.

Left: a check for ratchets and pawls, and for how hard a clip goes on and comes off; a bolt's whole stack in one line; a moulded pin as a joint's stop; a named outline and one's own functions; a tilted working frame; a warning when a cut breaks through a wall it was not aimed at.

## Agent round r6 (agent-r6, Opus 5.6 medium, 2026-12-23): 14/14 pass

New prompts from small everyday parts to a printed differential; judged by eye, every designer interviewed. Mean 327 s, median 226 s, $13.46 ($0.96 each). Slowest: the differential (1,417 s), whose motion check took more processor time than one build may have, so its designer never saw what ran into what.

What it turned up, now fixed (`agent_wishes.rs`):

- No answer: strength of thin-walled parts (a funnel, a bird feeder, a strainer) needed more elements than the time allows, and the message blamed small rounds. A coarser second try (elements up to two walls across) answers; it reads up to 16% high against a fine solve on the parts compared. The analysis mesh of a cone that runs to a small tip was too coarse at its wide end, by a flat triangle across the funnel's bowl; exported meshes were right.
- Too slow: the motion check of meshed gears looked at every step exactly. It now asks only where something other than teeth is near: 268 s of processor time became 53 s, and a build cut short says what it had found.
- Could not be written: a function; an outline used twice, or grown for its pocket; motion that stops and goes (a Geneva drive); a value in text; copies turned about a point.
- Silent: a second `at` on one line replaced the first.

Left: a check for a clip pushed on a round bar, and for whether a clamp or wedge slips; ratchets and pawls; a tilted working frame; loads handed from part to part through an assembly; the net force and torque of a load case in its note.

## Agent round r7 (agent-r7, Opus 5.6 medium, 2026-12-23): 14/14 pass

New prompts from a curtain ring to an orrery; judged by eye, every designer interviewed. Mean 209 s, slowest 460 s, $12.42 ($0.89 each), against 327 s in r6.

What it turned up, now fixed (`agent_wishes.rs`, `dynamics/mesh.rs`):

- Wrong pass, dangerous: a vent was counted at its full size though a baffle just behind it left far less room. An LED driver's case passed its cooling check; it is 96.5 °C on the board, over the 85 °C asked for. A vent now counts at its narrowest section.
- Wrong failure: `check cycle` found a collision 4.3 mm deep in free space. Where a mesh has a sliver folded over, the nearest surface does not say which side a point is on; there the check now counts the surface crossed on the way out.
- Missed: a latch that snaps in the last 3 degrees of its hinge's range fell between two steps.
- False warnings: nuts in pockets placed by hand (W0685, W0584), bridges measured the long way (W0752), a screwdriver path for a hex head in its trap (W0522), a clamp's `nose` and `ear` taken for a figure (W0599), a `reference fixed` pole let go (N0303).
- Suggestions that do not work: a load line with `on` twice, a round face without its direction, a 1 mm screw, a gear chamfer too large for ten teeth, a move for one side of a ring of holes.

Left: a check for ratchets; a clip pushed on a round bar; friction (does a clamp slip); an answer for the strength of a deck with many holes; variants that switch parts on and off; whether a thing floats; `studio` pictures leave out `reference` parts without a word; W0526 on a knuckle that a later web joins; engraved letters listed as basins.

## Agent round r8 (agent-r8, Opus 5.6 medium, 2026-12-23): 14/14 pass

New prompts from a wall spacer to a hand-cranked fan, for the first time with a STEP file to build round, several files, bolted joints and arms that bend far; judged by eye, every designer interviewed. Mean 362 s, median 317 s, slowest 741 s, $14.95 ($1.07 each), against 209 s in r7: the difference is simulations waited for, and builds lost to them.

What it turned up, now fixed (`studies.rs`, `natural_guesses.rs`):

- Wrong answer: `assembly_safety` pressed a sunk bolt's head on the part's outer face, not on the floor of its counterbore. A bolted shelf read 0.25 to 0.43 where it is 2.2 to 5.3, and its designer made the joint heavier for nothing.
- No answer: most arms and covers that bend far, bolted parts and natural frequencies ran out of time. Of 38 saved versions of the parts that had none, all clips, covers, shelves and cranes now answer within their budget. A run cut short late gives an estimate, or its straight-line figure.
- Lost builds: an agent's shell gives a command 90 s of processor time on all threads together, and a `fine: true` run could use it up, so the whole build was stopped. Such a run now ends in time to leave a whole digest.
- Solved again and again: a study's answer lived only as long as its command, so each build and each picture waited for it anew. It is now kept on disk, by all it read and by the program that solved it (6.4 s, then 0.05 s).
- Several files: functions, lists and loop names did not reach the files that use them, and loads on included parts were not solved.
- Refused, though it was a fair guess: `pow`, `if … then … else`, `body.top.z`, `x.face[2]`, `along` in a load, `tube(d:)`, `length:`.
- Said wrongly: "nothing holds the parts" after a `fixed` line with a misspelt face; an imported solid "not placed"; layers "crossed" by a load that presses them together; `fine: true` advised where the fine run has no answer either; leaving out the hollow of a hollow part.
- New: W0645, a load on the faces that are held.

Left: no strength for thin lattices and hollow figures (130,000 elements and more), nor for TPU pressed far; washers are not counted in a screw's length (W0581); nuts said in two notes; airflow openings listed twice; a check that a bar or bolt blocks a part (`blocked(lid, when: …)`); a spring clip pushed on a bar; a split snap pin; glue and tape as joints; a tilted group of features; areas of one part in another colour; string and cable.

## Agent rounds r9, r10 and r11 (Opus 5.6 medium, 2026-12-24): 14/14 pass each

New prompts for the materials, making, weld, shaking and drawing work: sheet metal, plywood, machined and welded parts, soft rubber, heat sinks, a marble machine, edits of older designs; judged by eye, every designer interviewed.

| Round | Mean | Median | Slowest | Cost |
|---|---|---|---|---|
| r9 | 202 s | 180 s | 530 s | $9.00 |
| r10 | 261 s | 170 s | 1,188 s (marble machine) | $12.21 |
| r11 | 183 s | 146 s | 457 s | $9.96 |

r8 was 362 s and $14.95. What they turned up, now fixed:

- Wrong answers: torques were skipped by the detailed stress solve; a wooden board counted as strong across its grain as along it; the strain at a leg's root beside a slit read 0.9 % for 6 %; close fins in still air were cooled too well, and parts that only touch passed heat as if they were one; a ring standing in water held 15 ml it lets go; a weight on a bracket shook as if it lay flat (1,780 Hz for 754).
- No answer: welded tube frames had none within the time; seven of seven checks now answer.
- Could not be written: a folded tray, a router-cut opening, a honeycomb of points, the height of a weight (all four in `LANGUAGE_LOG.md`).
- False warnings: a bracket `fixed` to a wall "hovers" over the pipe it holds (W0556); a relief hole into a bore much wider than the screw in it (W0731). Copies that run into each other were "in the air" (W0514).
- Drawings: the depth of a counterbore was short by its chamfer; countersinks on both ends, and thread callouts.
- Files: designers wrote DXF and STL files the user never gets. The prompt now says what the Export menu gives.
- The guides: a new one for sheet, laser and router parts (`ploceus-sheet`); every example fenced as `weave` is now built by a test, which found one with its motor 4 mm in the air.

Left: strength of hinge and lid assemblies with many small parts (say which are costly, `only: [..]`); engraving and vents that make the mesh heavy; a check for snap-in clips and O-ring seals; notes, section views and stock faces on drawings; vibration mounts; loose balls with a driven joint.

## Agent round r12 (agent-r12, Opus 5.6 medium, 2026-12-24): 14/14 pass

New prompts from a pet tag to a trailer hitch step; judged by eye, every designer interviewed. Mean 163 s, median 176 s, slowest 320 s, $9.60 ($0.69 each).

What it turned up, now fixed (`round_twelve.rs`, `thin_sheet.rs`, `thermal.rs`, `layer.rs`):

- Wrong pass, dangerous: heat that glows from one part to another was not counted, so a sheet 16 mm off a 350 °C barrel read 30.6 °C. Parts now radiate at each other. Following the rays costs time: a build with a heat check on parts that face each other takes about 0.1 s longer.
- No answer: the strength of thin bent sheet. A part of one thickness all over is now solved as a sheet. A turned handle and a clip that had no answer in this round now have one; the handle's designer had given up on it, and it is too weak for its own checks (2.1 and 1.2 against 3).
- Could not be written: a sum or a loop's name in text, `if` in a list or a loop, how many screws from a param, an included file turned over with its joints. All in `LANGUAGE_LOG.md`.
- Refused, though it was a fair guess: `ratio lead / 360`; a tolerance on a bore with a set screw or a slit in it; `z:` on a circle of points.
- `chamfer body.top.edges` also takes the rims of the holes, and the error did not say so. It now leads with the outline alone.
- False warnings: hollows that open downward hold no water (N0101), a part lying flat on another (W0755), a nut on a plain face (W0584), `eye` in a name (W0599), "drive these first" for screws through a fan. Notes that say the same of many copies are now one.
- Hidden: a collision with a rigid part was folded into the note about a soft one.

Left: a duct of lofted walls has no strength answer, only a bound; the message for a build cut short does not name the check it was at; weld beads are not drawn; `fixed` on the wall of a folded tray holds only its edge faces.

## Agent round r13 (agent-r13, Opus 5.6 medium, 2026-12-24): 14/14 pass

New prompts from a glass marker to a welded jig cart and a gear clock; judged by eye, every designer interviewed. Mean 258 s, median 256 s, slowest 557 s, $12.55 ($0.90 each). The designs were longer than in r12 (163 s), and more of the time went to strength answers that did not come or changed.

What it turned up, now fixed (`round_thirteen.rs`):

- Wrong pass: two equal loads against each other on one face cancel, and the check held with nothing on the part (now W0648). A bend past what the material takes once also passed (W0649).
- Unsteady: the same part read 2.47, then 1.97, as a quick run had more or less time by how busy the machine was. How long it may take no longer hangs on that.
- No answer: a welded frame of 13 tubes (over 12 parts was refused, and it ran out of time). Its tubes are now one layer of elements, and thin joined parts are worked out at once instead of step by step: 7 s, all checks answered. For a welded tee the peak was 86 MPa where a fine solid mesh gives 188; it is 177 now.
- Ended by the system: two `fine: true` runs asked for more than the 4 GB an agent's shell has. The solver now asks what it may have first, and waits or takes the slower way.
- Could not be written: a loop with two counters, one load on several faces, named sides in `datum`, `tolerance` and `finish`, `h:` on an outline of one's own.
- Wrong shape: a plate tilted in the air came out thicker than written.
- False warnings: set screws and threaded rods longer than their hole, a lock nut in its own trap, `made:` advice for a grade already used, infill on steel, swept tubes that "cannot be welded".
- Strength results name the faces at the peak.

Left: a strength answer for a whole clock case with its gears (some 200,000 elements); the peak next to a face that is held is too high, and only said to be there; a quick answer for thin trays is about 15% low against a fine one; tubes bent on a sweep do not weld; a cut list and an assembly drawing for frames; glued halves; a tolerance on a slot; a point part way along a body.

## Agent round r14 (agent-r14, Opus 5.6 medium, 2026-12-24): 14/14 pass

Mean 244 s, median 172 s, slowest 711 s (two owl bookends whose strength checks never finished); $11.85, about $0.85 each. Every
design judged from its pictures: 14 good, with one wish that could not be met (a US shop's bracket asked for with inch drawings).

Fixed after it, wrong answers first:

- **Buckling** answered for the wrong case: a strut pushed in one case and pulled in the other read "not loaded in compression".
  Pulled cases are told apart early (a bound, "at least", in a second instead of a time-out) and the worst pressed case is given.
- **"Locked together"** of a finger 0.01 mm loose in its bore with a slot milled in it: samples on sliver triangles stepped out of
  the part instead of into it. All copies are named in one warning; no printing advice for machined parts.
- **A clamp's own thread** was not counted: a screw through one jaw into the other, tapped, jaw "held nothing" (W0730), while a note
  said where it bit. A screw drawn in its own tapped hole was a collision (W0520).
- **"0 mm² on the bed"** for a flat-bottomed owl: its toes' facets dipped 0.02 mm below the flat.
- **A lever that follows in steps** "turned back at -47°": the fit between samples overshot.
- Curved parts too fine to mesh get a last try with their smallest facets merged.

New in the language (LANGUAGE_LOG.md): `drawing inch`, US units, `3/8 inch`, a nut and washers on a bolt's end, O-rings that follow
their groove and say whether they seal, set screws that go in until they press.

Messages that sent designers the wrong way, rewritten: E0107 (a size from a param), E0575 (which two steps), E0904, W0751 (two
contradictory remarks), W0599 (machine words: ear, eye, nose), limits that are no temperature, where `fine: true` goes.

Open: emissivity and finish of a material of one's own, thin paste as a resistance; cords over sheaves; a snap tongue cut in a wall;
pinned hinges; the force of a clip round a bar; stock angle with a cut list; a mirrored copy of a part; two flex checks share their
time without saying so; of two very detailed parts one strength check may need a second build. Every agent writes to the same `/tmp`
in the harness: one overwrote another's file once.

## Agent round r15 (agent-r15, Opus 5.6 medium, 2026-12-24): 14/14 pass

Mean 268 s, median 261 s, slowest 624 s (a glazed koi dish with a heat check); $13.53, about $0.97 each. Every design judged from four
views: 14 good. Several designers doubted a number the build gave them, and three times they were right.

Fixed after it, wrong answers first (`round_fifteen.rs`, `files.rs`):

- **A loose rod in a bore took 240,000 N** from a shelf of books: the coarse mesh of the hole pinched it. Gaps between parts are now
  measured on the true surfaces: 193 N, as by hand, and the build went from 41 s to 5 s.
- **A support whose feature had failed became no support**, without a word. A load or support line that cannot be read now leaves the
  check unanswered and says which line.
- **Temperatures hung on the grid**: a dish read 55 °C or 82 °C as it was made 6 mm wider, since a thin air gap counted as one cell or
  none. Gaps and thin walls count at their true width now: 71 to 75 °C at every size, as on fine grids.
  The koi dish of this round passed its own limit of 65 °C on the old answer (63.8 °C); it reads 76 °C under the tealight now, so that
  pass was wrong.
- **A loft of 12 waves lost 16% of its volume**: its ends were taken for circles.
- **A face held together with its level neighbour** (a flexure's hub and its arms) held everything: W0641 says so.
- A section seen from the other side showed nothing cut; the half nearer to the viewer is now taken away.
- `require force / volume <= 20` passed: a leftover unit is not compared with a plain number any more.

New in the language (LANGUAGE_LOG.md): `param belt = 9 mm in [9, 15]`, a list of parts in `assembles`, and before the round `contact`,
`finish:`, `weighs`, `and` / `or`.

Messages that sent designers the wrong way, rewritten: an unnamed `fillet` line, `heat {param} W`, names of an included file (add `use`),
W0519 on tapped holes, W0581, W0753, W0577 for a bayonet, `tight:` with nothing to tighten, "stands on the table" for a guide on a stone.

Open: joints that move in steps (press, turn, lift) and an assembly order given by the designer; named resting positions; `made: turned`;
infill for one part; a wood screw's fix without `csk:`; sides offered that a cut has removed (partly done); heads drawn sunk without a
warning; N0591 "no longer needed" when the motion check did not finish; a drill point in blind tapped holes.

## Agent round r16 (agent-r16, Opus 5.6 medium, 2026-12-24): 14/14 pass

Mean 222 s, median 219 s, slowest 449 s (a stool of slotted plywood); $12.51, about $0.89 each. Every design judged from four views: 14 good.
The reports after each were again the best source: most name an answer that was wrong or silent.

Fixed after it, wrong answers first (`round_sixteen.rs`):

- **A sun shield's heat counted as heat in the box** it stands round, since its middle is in there. A part warms the box when most of it is inside.
- **A screw in aluminium was taken as tightened like one in plastic** (1,224 N for an M8). The guess now goes by the metal, and it stands on
  the check's own line, not in the bracket the digest leaves out.
- **A screw head sunk into the face against the wall** passed clean (W0525 now, where `rests` says which face that is).
- **A load along a bore's wall** said nothing; its line now says that it pulls there as a thread or glue does, and to name the shoulder.
- **`tip_angle(seat)` passed at 87°** for a seat standing on four legs: it now says it is of the seat alone, and how to ask for the stool.
- **A cable gland left its hole open** in the airflow. A gland or a blind plug closes it.
- **The transmission angle of a slider** was measured to a point the slide has nowhere; it is against the slide now.
- `nut:` and `washer:` on something that is no bolt were dropped without a word (W0584).
- `use "design.weave"` gave errors for that file's own loads, which stay behind.
- **A smooth run inside a polygon was first tested as a closed loop of its own** and refused as "crosses itself" (E0573) for waves on a board.
- Overhangs of under 2 mm² in all are no longer warned about (W0751).
- W0527 for the pocket of a screw's own head; W0519 on holes that a hardware line fills.

Language: `height` on a force, `ignore:` on the bending, ringing, shaking and joint checks, `tilt` of 0 or less. No new words.

Open: `assembly_order()` finds no way for parts that go in with their joint turned (it says so now); a slotted assembly of four parts is too much
for `assembly_safety`; no check of a gear's teeth, a lead screw or a press-fit peg with ribs; slots on two sides of a box reported as one opening;
`assembles` through a way that a third part blocks.

### What 308 designs of 16 rounds use

Counted before trimming the guides. No design wrote any of: `dome`, `rib`/`gusset`/`web`, `bend`, `twist`, `bulge`, `pinch`, `dimples`, `bumps`,
`gyroid`, `lattice`, `spring`, `torsion_spring`, `flat_spring`, `living_hinge`, `flexure`, `pin_joint`, `hexgrid`; the checks `stackup`,
`thermal_fit`, `wear`, `survives_drop`, `stays_put`, `drain_time`, `water_left`, `drive_time`, `heating_time`, `cooling_time`, `heat_stress`,
`heat_deflection`, `shake_distance`, `spare_material`, `joint_gap`, `assembly_stress`, `buckling`, `bearing`, `strip_torque`, `hinge_strain`,
`overhang_area`, `printed_mass`, `filament`; the lines `sketch`, `catalog`, `drawing`. Doubles nobody needs: `block` and `plate` for `box`,
`rounded_plate` for `rounded_box`, `gusset` for `rib`. The guides now teach one of each; the others still work.

## Agent round r17 (agent-r17, Opus 5.6 medium, 2026-12-24): 10/10 pass, with the shorter guides

10/10 passed and judged good by eye: mean 176 s, median 146 s, $7.15 in all. Failed builds 7 of 39 (18%; r14 29%, r15 31%, r16 33%),
six of ten first builds clean (r16 5 of 14). Other prompts and only ten of them: it shows that the shorter guides did no harm, not that
they made the difference. No design wrote `block`, `plate`, `rounded_plate` or `gusset`.

Fixed:
- **Round sides cut off level hung below the flat** by up to 2.5 times the mesh's tolerance (0.12 mm at 0.05): inner points of a face were
  kept clear of its outline by one scale for the whole face, and points added later hardly at all. The otter was said to stand on 0.3 mm² of
  bed (W0754, W0751), and the point was in the STL.
- A screw was matched with an insert of its size at the far end of the post (W0582, "use a screw 87 mm longer").
- **A strength solve that ran out of time was run again** for the next check on the same part, and the build was stopped at the app's 90 s of
  processor time before its heat checks (which take 2 s). A failure was remembered only when a helper thread had met it, and only for just as
  long a try. The time a solve is given now also counts the half as long again that it may run over.
- W0644 for the bevelled end of a rod held by that end: an outside edge.
- A floor of honeycomb "kept 705 ml of water standing".
- With several load cases, the worst is named at the start of the line, not at its end where it is cut off. (An agent took the 0.0149 N of a
  sideways knock for the 40 N case and called the pass false. It was right: 40.9 N came through in that case.)
- W0740 on a jointed part said that loads are not carried across joints; `assembly_safety` does that, and the fix now says so.

Open: `heat_safety` does not tell the stress of blocked growth from the load's; no check that a ratchet holds; no cam force; strength of
large thin slotted boxes (over 140,000 elements); E0641 blames a later feature when the holes never cut anything; no pan-head wood screw or
plain rod in the catalogue; hand-drawn nuts are needed for a motion check to see them.

## Agent round r18 (agent-r18, Opus 5.6 medium, 2026-12-24): 14/14 pass, mechanisms and thin sheet

14/14 passed and judged good by eye: mean 243 s, median 234 s, $14.62. Failed builds 22 of 64 (34%), eight of 14 first builds clean.
A harder set than r17 on purpose (ratchet handle, scissor jack, sprung arm, seeder, rack tray). 15 of the 22 failed builds are of the jack, the arm and the dry box.

Fixed:
- **`let n = 2 * 3` as the count of a `for` was read as 2**, without a word. Found while looking into E0303 for `let n = floor((length - 10) / 8)`,
  which was refused. Both are worked out now.
- **The first part of a long guide was lost.** The shell gave the last 20,000 bytes of what a command printed, so `cat` of the params or assembly
  guide lost its start (six of 14 agents). What is no build now keeps its start, up to 36,000 bytes, and says how to read on.
- **No strength for a folded tray with 90 slots and holes.** Sheet is solved in one layer of elements, but was let have only 45,000 of them, for
  the time a solid takes; it is about five times as fast. 120,000 now: 0.35 mm of sag in 2.3 s. Its map of sizes was too coarse as well.
- A nut (`nut: lock`) on a fork wider than 25 mm sat behind the near ear.
- `let y` in a `for` took the place of the axis in `print: -y`; the message offered what was written.
- The design's own functions in a text (`"{force(60)} N"`); a check made of them is said as written, not as 300 characters of formula.
- W0599 (a figure with no look) for a latch's ears and cheeks and a seeder's tail; W0731 (a split hole) for the room a roll turns in.
- N0301 "strains it about 0%" beside N0307 with the real figure; a pin standing out of a blind hole was only "in a d4.1 hole".
- A lid that `rests` on its rim also rested on its ribs, which end level with it: the safety factor of 12.4 was wrong for what was meant. The
  `loads` lines now name what else ends in that face.
- Messages: W0570 and W0720 say what to do with a snap arm that is meant to bend; `round`, a unit behind a bracket, a function that hides a
  shape of the language, loads left behind in an included file.

Open: **no check that a ratchet holds one way and runs free the other** (r7, r14, r17, r18); a lever held on a pin that lets it turn has its rod's force
worked out by hand (said in the guide); a lid that only rests on a box with ribs is too slow to solve (contact); a cord or spring between two moving
parts; no W for a part whose `print:` side has nothing on the bed; the skip message's "at most" can come from a sliver; the owl bookend of r14 (83,000 to 130,000
elements) gets its strength on some builds and not on others, old and new alike: it takes just about the 5 s it may have.

108 designs of r11 to r18 built before and after: no shape and no warning differs. Checks made of own functions are said as written. Strength answers
that differed under load were the same with each design built alone, but for the sheet riser of r12 (0.914 mm of sag for 0.896: a finer mesh, 1.6 to 3 s longer).

## Agent round r19 (agent-r19, Opus 5.6 medium, 2026-12-24): 14/14 pass, and two answers of the build that were wrong

14/14 passed and judged good by eye: mean 255 s, median 243 s, $16.46. Failed builds 22 of 83 (27%), four of 14 first builds clean.

Fixed, the wrong answers first:
- **A plate held hot could heat nothing.** `heat 110 degC on bed.plate.bottom` looks for cells of the solve that lie in that face; with cells of 2.8 mm,
  a bed at z 40 held none and one at z 39.5 held all. Everything then came out at exactly the room's 40 °C, and every limit passed. The faces of the
  cells nearest to it are held now, whatever way the grid falls. A held face that finds no cell is an error, and a solve whose heat in and out
  differ by more than 10% gives no temperature.
- **Plywood and wood drawn at a slant were weak.** The sheet's own direction was taken along x, y or z, so a board leaning 30 degrees was bent partly across its
  plies: 2.3 mm of sag for 1.26. It is the board's own thinnest way now, and a stick's own long way for its grain.
- `assembly_order()` took snap hooks as stiff, so a lid that snaps on "cannot be put together". It goes on past its hooks, and the step names them.
- W0762: a drilled gallery that other holes open into was out of every cutter's reach.
- Screws through a low ear floated level with the taller rail beside it. The head sits on what is round the hole.
- W0521 for a bolt that has its nut, given on another part's line; W0751 for the roof of a channel right across a disc; W0599 for "read as" in a
  comment; N0306 for bought (`reference`) wheels, which reached "the floor (z = 108)".
- A `load` or `fixed` line with a wrong name left "nothing loads `arm`: add what pushes on it". It says which line was not read.
- `makeable` of a fixed or `reference` part said it did not build. "10 °C below, 10 °C asked" shows a decimal.
- Rivets: the note says what one goes through, W0588 when its length does not hold that, and which does. They are drawn set, not with 25 mm of mandrel.
- Guides: `body.front` of a tray turned over is at +y (met twice); `inspire` needs a file to write to; `spin`; plywood is laser-cut too.

Open (the ratchet check that was missing in r7, r14, r17, r18 and r19 came right after this round: `one_way(pawl, wheel)`): Catalogue hinges
and latches as two parts that move; the grip of a gripper from its motor's torque; whether a part passes a hole of a given size; heat through screws (said in
the note, not solved); rivet heads that touch each other; W0522 for a screw turned by a knob; W0731 for the opening over a hinge's axis; bought and not in the
catalogue: servo horn, ball-lock pin, USB-C socket, nylon spacer. A digest cut at the length of a tool's answer makes agents build again to see the rest.

## Agent round r20 (agent-r20, Opus 5.6 medium, 2026-12-24): 14/14 pass; wood, loads without a direction and driven carriages were answered wrong

14/14 passed and judged good by eye: mean 311 s, median 244 s, $17.88. Failed builds 28 of 123 (23%) and 17 that ran out of time, four of 14 first builds clean.

Fixed, the wrong answers first:
- **Wood screws held nothing.** Only holes written `hole(M4 …)` counted as screw holes; `hole(d: 4.5, csk: 9)` with `hardware 4x30 wood screw` on it was a hole.
  So boards screwed together "come loose" (W0541, and a FAIL of `assembly_safety`). The hardware line says it is one now: the screw is as long as its line says, in the
  wood it reaches, and is judged by what its thread and head hold there (ETA-11/0190 annex 2, EN 1995-1-1), not by the stress at a point under its head. A
  frame of 15 boards and 46 screws, which was refused as too big, takes 6 s. W0730 for one too short, too long, or running into a hole that crosses its way.
- **`load 125 N on rail.pilots` pushed sideways.** Faces that look every way cancel, and what little was left over was taken as the direction (a safety of 0.36 for
  a rail that holds). Where less than half of the faces' area looks one way, E0642 asks for `toward` and lists the faces. The digest names the faces of a load that takes in several.
- **A carriage driven by the lever it carries** left the lever behind: W0570 for all of the lever's volume. The driver rides along.
- **A thread turning in its own tapped hole** was a collision (W0520, W0570), and then "locked together". Its head driven into the part still is one.
- The parts list left out catalogue parts drawn but on no `hardware` line, and gave a motor the wrong length.
- A flex estimate that ran out of time was a FAIL while a second way to read it on lay on the other side of the limit. `makeable(a, foo: 3)` passed as if `foo` were not there.
- `assembly_order` bent the bought board, not the case it snaps into; a set screw that stops short of its shaft held it, one that reaches it did not.
- A flat pattern joined the bend lines of two tabs across the sheet between them.
- `made: cut` in wood asked a saw or laser to make countersinks and holes drilled into an end. W0518 for a trimming `intersect` and for a hook set in its own root. W0599 for a `pawl` or a `lever`.
- A cut that leaves a part in two pieces is a warning (W0511); only its line said so.
- The strength fix names the hole at whose edge the stress peaks; "deeper" did not help there. W0740 stayed for a part that was solved together with the one asked about.
- Posed gap checks are answered before the heavy solves, and each is kept as it comes: a folding step was built again and again without getting further.
- Messages: two loops may each have a `let n`; "made again by each pass"; "a name takes one number"; how many lines a loop makes; E0581, W0530 at 0 mm, W0769 at a point, W0752 for a rod that
  only passes through a slot, E0520 of a chamfer that spoke of a revolve's axis, `steps` after a slide.
- Language: checks may add, subtract and compare measures (`check top(a) - top(b) <= 0.01` was skipped). Guides: boards screwed together, the flat pattern's picture, left and right parts in one loop, pockets are `machined`.

Open: a folding or locking sequence as steps checked one after the other (asked for in r15 and r20); a rigid part pushed past a springy one, with the force; the force on a clamp per newton at its
lever; a rack's teeth by name after `along`; `air_rise` puts all heat inside, also of a heatsink that reaches out (it says so now); strength checks on a variant; the density a bought
roll or bag is taken at; hinges and their screws in the joined solve.

## Agent round r21 (agent-r21, Opus 5.6 medium, 2026-12-24): 14/14 pass; still air, plywood on edge and folding in steps

14/14 passed and judged good by eye: mean 224 s, median 246 s, $13.20. Failed builds 21 of 83 (25%) and 3 that ran out of time, four of 14 first builds clean.

Fixed, the wrong answers first:
- **A box with one opening was as cool as the room.** A space with openings but no way through had no air temperature of its own, so its parts were cooled by room air:
  66 °C for a board that reaches 87. Beside a vented bay, a bay whose openings are all at one height made the flow solve stall or jump: a battery pack went 65, 54, 65 °C
  as its cells moved apart by 0.2 mm. The walls are part of the network now, and the solve cannot stall. It says "next to no air passes through it" and "taken as shut".
- **`grain: x` stood plywood on edge.** The word was read as the way through the plies, so a bracket cut from sheet held 0.58 for 2.06. An axis along the sheet is its face grain.
- **A board held by pilot holes in its underside** could not be solved ("names no faces"): one layer of plate elements has no blind holes. It is solved as a solid then.
- `print: auto` picked a side with nothing on the bed. Bridges whose ends a bore cuts off were "held at one end only".
- W0760 for the cone a drill leaves at the bottom of a hole. `made: cut` took a strip drilled down its edge as standing up.
- `drive_torque` was taken for the whole effort at a hand wheel: it says that nothing rubs, and that a plain screw thread takes 4 to 8 times as much.
- The steps `one_way` writes for a pawl ended before the last tooth did, and W0570 stayed at 360 degrees. W0570 of such a pair points at those steps.
- Messages: `torque (t) N*mm` works; `heat 0 W`; `ambient room` with a `param room`; a misspelt face lists the others; W0685 offers a loose nut for a bought part.
- Language: `check sequence(…)`, joints moved one after the other. Asked for in r15, r20 and r21. W0570 writes the line when what is in the way has a joint of its own.
- Guides: heat lines outside a loadcase count in all of them; a box with one opening.

Open: strength of a vented enclosure without simplifying it by hand; thin folded sheet (shell elements); strength in a chosen pose; a cut list; a part split in halves; a tapped hole with its
thread depth; the grip of a set screw; W0640 for a part that only `rests`; "falls over" said of a part screwed into another; a bolt that stands out of a face marked `rests`; `print: if …`;
end grain pulls a screw out sooner than side grain; on a busy computer a strength solve that runs short of time settles for a coarser mesh and gives another
figure (the scissor jack's lower arm: 7.4 for 6.16), where it should give none; and the open points of r20 but the first.

## Agent round r22 (agent-r22, Opus 5.6 medium, 2026-12-25): 14/14 pass; two strength checks that passed on half an answer

14/14 passed and judged good by eye: mean 292 s, median 322 s, $15.62. Failed builds 22 of 102 (22%) and 5 that ran out of time, seven of 14 first builds clean.

Fixed, the wrong answers first:
- **`safety_factor` passed at 7.8 where the solve said 1.69.** The check is answered by hand formulas when they are far from the limit; a deflection check on the same part had run FEA,
  which found the layers pulled apart at the foot. One part and case has one answer now: FEA's, once it ran, also for checks written before the one that ran it.
- **`assembly_safety` passed at 22.8 for bolts that gripped nothing.** Three faults: `tight:` with no screw to pull on was only remarked on; a load on a part that comes off counted as
  carried; and the contact solve stopped at the round in which a part came off, with the others still changing sides (joints "pressed with 8032 N" under 30 N, 980,847 N in another).
  A part that comes off is let go and the rest is solved to the end; what does not settle gives no figure. A loaded part that touches nothing held is loose however little it drifts.
- **A bolt through two parts with no nut** was a note among many (four of 14 designs). W0730 with the line that puts the nut there. Not where a nut line of its own names the same parts.
- **A pin in a chamfered bore pressed where it only comes near.** Gaps between round faces are measured on the true surfaces, not the facets; at a chamfer that went square to the cone,
  past its edge and 0.11 mm into the pin. A pipe clamp of r16 read 0.56 for 8 when its facets fell differently; the rods of a shelf (r15) "pressed with 589 N" in a loose bore, where it is 5.
- **`assembly_order` failed a design it had not finished searching**, with three quarters of its time left: each part had a fixed share. Parts cut short are looked at again for longer.
- **A joined solve with a bent rod in it** (a U-bolt) did not mesh when solved coarsely: its facets were taken too wide. When a part cannot be meshed the message names it, and says how to leave it out.
- `flap=max` in a `sequence` was refused for the sixth decimal of its range. It takes `leg[1]`, and tells what meets in each later step.
- `(h + 4) mm`, `fillet (leg) mm`, `(80 - drop) degC`: a unit after a bracket is taken everywhere; the fix that was offered for a temperature did not work.
- Messages: a bare `nut` offers `nut: hex` and `nut: lock`; W0685 said "1 mm past, and should stand 1 mm out" (rounded); W0740 offered `weld_safety`, which does not clear it; a blend that
  needs "too many cross-sections" said to make it smaller; the opening of a catalogue part with screw holes says they are not in it; the tab of a potentiometer.
- Catalogue: a butt hinge in two leaves. Hand-drawn in r21 and r22, asked for since r19.
- Guides: a bought hinge that turns; what turns and slides, as two joints; which way an outline lies on a level path.

Open: a peak at the edge of a `fixed` face on a bolt is not discounted; W0731 for a slot meant to break into a bolt's way; the angle at which a motion check says two parts meet is a step
of the check, up to 6 degrees late over a long range; a part that turns 45 degrees and is then pulled is not found by `assembles`; a ball joint with a range each way; a spring between two
parts; a check that a sequence is blocked; the play of a toleranced shaft at both ends; no picture when a build stops at an error; a weight worked out from params (`weighs (6 * m) kg`);
and the open points of r21.

## Agent rounds r23 and r24 (agent-r23, agent-r24, Opus 5.6 medium, 2026-12-25): 28/28 pass; heat through thin sheet, and joints with a part left out

Run at the same time on two computers. 28/28 passed and judged good by eye: mean 265 and 273 s, median 218 and 259 s, $15.69 and $15.03. Failed builds 23 and 25 of
94 (24% and 27%), 5 and 4 that ran out of time, five and seven of 14 first builds clean. The build still gave wrong answers in both, so neither counts as clean.

Fixed, the wrong answers first:
- **Heat did not go through sheet thinner than a cell of the grid.** A 3 mm cradle on a heating mat "did not touch" it, and the mat read 64 °C for 21. The grid has planes at the parts' flat
  faces now, and a slanting sheet stays joined from cell to cell. Over 13 past enclosures the error against a grid three times as fine went from 2.9–17.5 °C to 0.4–6.7.
- **`temperature(battery) >= 5 degC` passed on the hottest point** (18.5 °C, with a mean of 5.1). `>=` asks of the coldest point now.
- **`flex_force` of fingers that move on their own** was shared out as if they were one: 0.036 N for 1.17. Each goes all the way.
- **`safety_factor` of a part in plain compression** read 0.31 for 1.48: the quick bound took the middle of the held faces by their triangles, not their area, and a section inside the flat end.
  The advice for such a part was to add a rib; it is more material across.
- **`assembly_safety` did not see screws in a plain `hole(d: 9)`** that a `hardware` line puts there ("no screw to pull on"), nor said that a bearing without a material was not in the solve.
  A part that such a bearing holds "came off"; now there is no figure, and the bearing is named.
- **Large joined solves ran out of time** (five of 28 designs). While it settles which spots press, a tenth of the accuracy does: 28 s became 13 for a tilting table of six parts, with
  the same answer; 14 past designs give the same figures. Solves of many pieces have 20 s instead of 14.
- **A joint "runs on until `bracket` meets `arm`"** where a stud stops it 20 degrees sooner: the first part in the file was named, not the first met.
- **A lid swung through the table it stands on** and "moves freely, hits nothing". W0570 says from which angle, and how deep.
- **Stress at microscopic nicks and at holes in sheet**: a round in a hub read as a sharp edge, a spike in a lid. Small holes in one-layer sheet are meshed finer.
- `assembly_order` always kept the largest part till last to come off; a bracket that hooks over the rest is taken off first now, unless a part is named.
- `"arm={a}"` in a pose, negative loop values in `"{a}"`, and a function whose result is an `if` in a longer sum.
- Messages: W0755 of two parts that overlap on purpose; W0750 offered a post in the place of the other half of a hinge, "built and checked" and "not tried" at once; "see W0570" with none there;
  "inf mm"; E0103 names the part that a `}` too many ended; W0641 offers a square inside a round face, not round it; W0530 at a corner of two radii; W0522 says a short key will do;
  a figure is no hinge with a nose; E0641 "a later feature removed them"; "the machine was not busy".
- Guides: the smallest bend radius by metal; the ends of a round `stroke`; a load shared by faces of one part.

Checked against the old build over rounds 10 to 24: every figure that moved was looked at. Heat against a grid of 0.7 to 1.2 million cells: 51.7 °C for 51.5, 45.3 for 41.4 (it was 51.6),
79.8 for 79.9, 81 for 82.2 (it was 75.8). A hook and a hub keep their figure when a round changes a little (2.5 to 2.8, 1.0 to 1.3), where they went from 6.1 to 6.9 and from 1.3 to 3.4.

Open: a tube clamped over its outside reads 1.6 to 3.2 as its size changes by a tenth of a millimetre (the edge of a rigid clamp has no finite stress; 3.2 is plain bending);
welds onto round tube are not counted; a touching pair of metal parts with nothing holding them, when one is a `reference`; a joined solve with a freely turning lever jumps from round to
round; two forces for one push (the check's, and the loads block's upper estimate); W0544 for paper under corner marks; the strain peak of a `flex_strain` at a tiny edge is not called one;
W0751 of a loft's corners; the free length in front of a screw against common tools; a peak heat figure in a thin lid still up to 7 °C high; and the open points of r22.

Asked for in more than one round, and not there: a check of springy arms (force in and out, clicks, which way it locks); a belt round its pulleys; a joint for a print too large for the bed;
any check in a named pose; the pull on wood screws; loads carried through pins and bearings by statics; an outline offset for lofts.

## Agent rounds r25 and r26 (agent-r25, agent-r26, Opus 5.6 medium, 2026-12-25): 28/28 pass; a force in a bolt hole, and checks that one load case kept silent

Run at the same time on two computers. 28/28 passed and judged good by eye: mean 299 and 291 s, median 289 and 280 s, $14.62 and $16.70. Failed builds 20 of 92 and 31 of 95
(22% and 33%), 3 and 1 that ran out of time, six and five of 14 first builds clean. Wrong answers from the build in both, so neither counts as clean.

Fixed, the wrong answers first:
- **A force across a hole was spread all round it**, so it pulled on the far side as hard as it pushed on the near one: 25 MPa beside the hole of a lug, where a real pin in contact gives 49.5.
  It presses square to the half it is pushed against now: 48.9 MPa, and 41.3 for 45 on a wider lug. So also where only that half is named.
- **The quick strength solve threw away the peak at the rim of a loaded hole near a pocket's corner**, as if it were a spike of that corner's: 1.9 MPa for 8.4 in a small bracket, 10.6 for 5.4 on
  a leg's mount; a hoist's plate read 1.4 for 4.9, a latch's base 5.8 for 14.3. A peak is the corner's when it is within one element of it as the mesh has them, not as they were planned. And where the
  peak at a clamp's rim is set aside, the next one down may not be a corner's spike either: what the walls carry that meet there is taken, for what pulls the layers apart as well (an actuator's housing read 26 MPa for a few). (Found by comparing old and new, not by an agent.)
- **`safety_factor` said nothing when one of the load cases had no answer**, though another failed: a stool foot at 1.05 for 2 was "not proven". Every case that can be worked out is; one that
  fails fails the check, and else the case without an answer is named, with the worst of the others.
- **A drain cover on its rim passed at 24**: its middle was level with the rim and one face with it, so all of it was held. W0641 sees a ring's own stretch now, and a middle full of holes.
- **"Faces pass through each other", and a figure that tipped over standing on its foot**: mesh points of a curved face lay up to 0.05 mm beyond the edge of a level cut. They keep clear of
  the true edge, not of its chords.
- **A screw into a threaded insert held nothing** in `assembly_safety` ("comes loose", 0 for 13.5): the insert's hole was not known as a thread.
- **`makeable` passed sheet that laps over itself laid flat** (W0774 now, with the two faces that want the same place), and a piece put on across a bend was left out of the pattern without a word.
- **Drawings rounded a gauge's tolerance away** (`8 ±0`): as many decimals as the tolerance has.
- **Parts printed in place were exported apart**, each on a plate of its own. They stay together, in the 3MF and on the app's plates.
- **A pin with a hole across it was "locked"** in a bore 0.02 mm larger (W0577).
- **A `reference` fan inside a duct did not count as a fan**: 2.2 m³/h for 24.8.
- **A figure on small feet fell over**: a body that rocks up to 2 degrees onto its feet is judged standing on them.
- `gap(can, front.upper)` gave the distance to another feature on the same flat face; `edges(lug, hoop.outside)` took the hoop's own rims where the ends are level.
  So the brace that W0751 offers under an arm flush with its stem is one chamfer line now, where it said that none fits.
- A part on a wall "keeps 170 ml of water" that runs out through its drain. A stand on a modelled counter "stands on the table" by the hook over its edge.
- A clamp screw drawn from the far end of its hole went in by the slit between the halves, and its nut was "not on its axis". The hardware notes say which way each screw is driven.
- `assembly_order(budget: 48 s)` gave the parts no more time than 16 s does.
- `assembly_safety` says when the part's own `fixed` faces take nearly all of the load, so that it says little about what the part stands on.
- Messages: W0740 once for a part, naming the cases; print notes of identical parts in one; W0769 of the skin under a pilot hole; W0599 for a machine with cheeks; where a sliver is (W0598); a loose
  thing in a drawer that moves (`spoon with drawer`); `||`; `material PA-CF`; `repeat` on a line of its own; `(kg * 9.81) N`; posed pictures say that their warnings are of the design as modelled.
- A hardware search for `linear bearing 12` finds the LM12UU, and one that finds nothing names the nearest.
- `tolerance width(p) tol` and `"{d}"` of a `for` that goes through params.

Checked against the old build over rounds 10 to 26: every figure that moved was looked at. Loads in holes went down as they should (95.8 to 33.4 for a bearing block); a tie that passed at 2.14 fails at
1.08, and a beech cheek at 2.2 for 3. A strip pulled at its hole: 38.0 MPa as a plate, 37.8 as a solid, about 34 by the usual lug formula. Three faults of this round's own changes came out of it too:
screws "the wrong way" for a part that passes in front of one, an elephant foot against the slab the part stands on, and a list of features in `edges([a, b], [c, d])`.

Open: which fasteners `assembly_safety` counted is not listed, nor how many washers; rounding hole rims on an ellipsoid (E0520, E0904), and slivers of 1e-5 mm there; a bearing pocket on a curved face;
screws drawn proud of a counterbore that is a cylinder of its own; W0753 at a polygon's corner; W0755 for a ring that hangs loose; W0584, W0685 and W0581 that contradict each other;
no strength for plates with some 200 holes, and no advice; `water_held` 10.72 against 10.88 l by hand; `assembly_order` of 26 parts does not finish; a box joined to a slope of stairs reads as clamped material;
`side(8)` renumbered when a corner is added; a drawer with nothing that keeps it closed; W0760 for a broached hole; at most 32 parts in a joined solve; and the open points of r24.

Asked for again: **any check in a named pose** (r26, twice), whether something slips on a floor or in a clamp (r25, r26, twice), several of one part said once. New: a glued or taped support with its shear and
peel; a universal joint and a pin in a slot as joints; a lead screw; the pull on a wall anchor for each hole; a fan on in one case and off in another; `assembly_safety` of chosen parts; tooth strength.

## Agent rounds r27 and r28 (agent-r27, agent-r28, Opus 5.6 medium, 2026-12-25): 28/28 pass; a stress without bound, and a rib that rolled over on its helix

Run at the same time on two computers. 28/28 passed and judged good by eye: mean 315 and 264 s, median 175 and 251 s, $16.41 and $15.42. Failed builds 25 of 100 and 22 of 89
(25% each), 7 and 8 that ran out of time, six of 14 first builds clean in both. Wrong answers from the build in both, so neither counts as clean. The slowest, a marble lift (1523 s, 41 turns),
wrote a simulation of its own to find why the marbles jammed: nothing here follows a loose thing through a mechanism.

Fixed, the wrong answers first:
- **Stress "without bound" in a squid's arm.** A flat element curved onto the surface can have corners that alone turn it inside out; its weight in the mean at a node was negative, and where
  weights cancelled the mean was of nothing. It counts with the volume it has: 3.71. What still comes out without a number is no figure now, and says at which face the mesh is at fault.
- **An outline swept along a `helix` rolled over as it climbed**, without a word and against the guide: the frame was carried without twist, which on a helix turns against the axis. It stays
  pointing outward. The agent took it for its own mistake and built its auger from twisted blocks.
- **A twisted body refused most cuts** ("boolean produced an invalid body"), down to a small blind hole in the flat end of a plain bar twisted by 180 degrees or more. The seam of its side winds round
  with the twist, the side then reaches over more than a turn in its own angle, and only one turn of it was looked at to tell inside from outside. Ten of the marble lift's builds failed on it.
- **`keeps_shape` passed with heat in load cases**, of which it looked at none. The hottest answers.
- **`mirror x mirror y` made two of four**: the second took the first one's place.
- **The flat size of a turned leg** read 123 × 81 mm where the same leg unturned is 134 × 20.
- **An M12 nut on a 14 mm hole** was held against the wrong part, and warned of.
- **A drawn thread in its own tapped hole collided with it**, for threads of no table size and for a nut that slides on its turning screw.
- **A hole that runs on `through` into the next wall** and notches it said nothing (W0537).
- A row of holes that is off the holes in the next part (W0581) says how many of them, and where the first is.
- `for` with several joints on one line glued the copies together; a list named `joint` could not stand after `at`.
- `weighs` with a sum, `M20x1.5` as one word.
- Messages: `side(+x)` where two faces look that way names both; the "fine FEA" note says why the quick one had no answer; E0641 on a cut's open end names the closed one; `7 inch in 150..260`
  says that the range is in inches; a hardware size that is not there names those nearest to it; what is `fixed` and has no material is not a thing to make.
- Output cut off by `head` no longer ends in a panic.
- Guides: the faces of a `stroke` by number; which way an outline lies along a slanting direction, and `tilt` to keep its axes.

Open: a peak at the rounded edge of a held face is not set aside when another peak of the same size is elsewhere, though it is judged by the weaker way across the layers (0.65 for about 0.8 to 1.1 on a TPU foot);
pins drawn beside their holes are not remarked on; springs drawn short of their seat are a note only; `rests` on four slopes is skipped;
the brim of `fits_bed` for a turned part; W0594 knows only the inner wall of an O-ring's groove; and the open points of r26.

Asked for in more than one round, and not there: springs as parts between two faces, with their force; a check in a named pose, or over a joint's range (tipping most of all); "print this part six times"; a
latch that shuts by itself; a loose thing carried through a machine; a thread's engagement for two pitches at once; `made: turned`; names for the sides of a polygon; a whole part mirrored.

## Agent rounds r29 and r30 (agent-r29, agent-r30, Opus 5.6 medium, 2026-12-25): 28/28 pass; loads that pressed the wrong way, checks that passed on half a part, and builds that ran out of memory

Run at the same time on two computers. 28/28 passed and judged good by eye: mean 331 and 265 s, median 278 and 240 s, $17.24 and $15.06. Wrong answers from the build in both, so neither counts as
clean. The slowest were edits to a tool changer (902 s) and a six-servo platform (667 s).

Fixed, the wrong answers first:
- **A load on `bay.side(-z)` pressed upward**, out of the underside of the shelf it was meant to rest on. `side(-z)` of a cut is the wall on its -z side now, as its `side(-y)` always was.
- **Checks passed on half a part**: with a feature that failed, or a `load` or `heat` line that could not be read, what there was of the design was solved. They are skipped, and name the line.
- **`check makeable` passed a sheet part that has no flat pattern**, and gave the reason in a note.
- **Strength read from a mesh that had no elements left to be refined** passed designs that do not hold: a window crank at 10.5 that is 1.65, a winch crank at 3.2 that is 1.8. Such a mesh now passes a
  check only by 3.5 times, and otherwise the finer solve is run. Old against new over 290 designs of r10 to r30: 10 strength checks went from pass to fail, and with `fine: true` the old build
  fails all 10 too. The new skips were time limits with two builds at once.
- **A joined strength solve said nothing of the part beside the one asked about** when that one was past its limit (W0740 now does).
- **The variants' faults were not in the last line**, which is the one that is read.
- **Screws, washers, pins and nuts**: a washer lifts the head; a hole drawn from outside the part no longer puts its screw or pin in the air; a flat head sits in a countersink cut by hand; a second
  nut, a cross pin and a push-in fitting stand where they go. New: a head with a part where it goes (W0584), a screw that points away from what it holds (W0730), and less thread in metal than half
  the screw's diameter (W0582).
- **A rod on a ball at each end** stayed behind when its linkage was put in a pose, so gaps in poses were of nothing.
- **A screw at the bottom of a long bore for the screwdriver** was placed at the top of that bore.
- **Threads were missing from drawings** when another bore crossed theirs, or when they are pipe threads.

The kernel:
- **A cut through a cone's very point left the cone whole, without a word**, and a quarter of drafted boxes with rounded corners took no round or chamfer along the bottom: where a flat face touches a
  cone along a line, or passes its point, the curve was round-off over round-off. Exact lines now; 187 drafted boxes checked against the formula. (Found by the audit of the guides below.)
- **A box cut into a gentle slope failed** (a tray's floor that falls 3 degrees to the middle): a tolerance grew with the cone's radius at the level the part starts from, and that is less than nothing
  when the cone's point is above it. Checked against direct integration for 21 slopes and places.
- **A round wider than the round at the corner it runs over** left faces that narrow to a point, on which nothing more could be built.
- **Memory**: an edge fitted at thousands of points was solved with a full matrix (6.8 GB; 1.6 now), locked parts were cut from each other at every step of every way out (40 s and 3 GB; about 10 s
  and under 1 GB now), and two large strength solves at once were each told that there was room for both, which ended the build at the 4 GB an agent's shell has.

Messages: `if` before lines (its advice was always written over by another), a loop's name used for what is in it, `let` in `assembly`, `param … step`, a list where one part is measured, two spans on a
`fixed` line, `at (1, 2)`, the figures offered for an unknown material said to be aluminium's, a loft that swells past its outlines, W0762 of a scrap of a drilled bore, `spin` of rods on two balls said once.
Guides: the closed end of a cut, a cut's sides, a tube's faces, fine threads, countersinks by hand, a loft with two equal outlines in a row.

The guides were then checked against the build by an agent of its own (about 230 small designs, every example). About 20 claims were wrong, most in the lists of what is "not built yet", which named
things that have long been built; each was built again before it was changed, and the guides came out shorter. Not checked by it: heat strength, flexing, pull-out and strip torque, glued joints, half
the table of errors, and the catalogue's sizes.

Not a fault after all: "it closes on itself" of a folded hood. One of its mitres really was filled, by a skirt added after it.

Open: a hood's skirts tried on their own; the bend check of a loft along a path goes by the largest outline anywhere; a sliver where a cutter's top is level with a face; `assembly_safety` of 15 to 28
parts runs out of its 20 s; W0520 "may only come from … failing" where it does not; a bolt's tip or a pin's end that stands a little proud is not remarked on; balance leaves hardware out; a weld round a
tube near its corner (W0645); `--style studio` leaves out references without a word; "fine FEA: the quick one could not mesh it" for a plain plate; and the open points of r28.

Asked for: nested sheet layouts in one DXF, glued joints (three times by now), a collet or clamp check, electrical load on a conductor, a `flange` for sheet, an auger, a hinge with set positions, a solver
for welded frames (both rounds), `check sealed(…)`, a rolled tube with tabs, a hole with a teardrop by name, colour regions in one part, a param marked "measure this", the net volume of air in a box,
pumped water, the play in an assembly, a check that something is blocked, the forces in a linkage, a round belt with slack.

## Audit of the checks (2026-12-25): what `check …` answers, against figures worked out by hand

Two agents (Opus) took half of the checks each, with designs whose right answer comes from a formula, a standard or plain geometry. Every claim was built again before anything was changed; one was not
real (`flex` counts the whole way a point goes, not only down). The designs are now tests (`crates/ploceus-eval/tests/checked.rs`, `fixtures/checked`), each with its answers on its first lines.

Passed wrongly before, and answered now:
- **Thin walls were looked for from the middle of each facet only**, so two bores that nearly touch, a wedge's thin end and a strip that narrows were missed (up to 150 times too thick). Walls are now found
  from the geometry; W0530, `min_wall` and `makeable` read the same ones.
- **A load below zero, or a solve that did not settle, read as unbounded strength.**
- **A load case that cannot be read, or that nothing holds, was left out in silence** when no `case:` was named; heat written inside a case was not seen at all.
- **`fatigue` never left the quick formulas**, so a groove, a port or a side hole was not counted (2 to 7 times too good). The quick models also took a channel loaded beside its shear centre, a crank and a tube
  with a hole for clean beams, and a pressure vessel with a port for a whole one.
- **Screws**: `pullout`, `strip_torque`, `assembly_safety` and `joint_gap` never asked whether the screw itself (class 8.8), its thread or the post round it holds, or how deep the hole is. `bearing` judged only the
  first hole of a row, and wood along its grain as if across.
- **A part held by nothing but friction** counted as held, and a column past the load that buckles it passed `safety_factor` and `deflection` (W0643 now).
- **`survives_drop`** dropped a part flat on its face, without what is inside it. It lands on its weakest corner now.
- **`cycle`** did not look at what a slide slides through or at `fixed` parts, and its steps stepped over a thin pin. **`sequence`** likewise.
- **`assembly_order`** let any catch up to 1 mm snap past, in steel too, and took a thin plate out of a closed box. **`drain_time`** passed when the water never drains. **`gap`** gave a clearance for a part inside another.
- **`makeable`**: glass and other materials that do not bend, square holes beside a bend, pockets in sheet, parts in several pieces. **`one_way`**, **`installs_over`**, **`thermal_fit`**, **`wear`** (all cases), radiation in a sealed box.
- **Screws, nuts and bearings had no weight** in the checks of balance and torque.
- **A named argument a check does not have** was passed over; it is said now.
- **The peak beside a rigid clamp** grew as the mesh got finer: small elements stepped out of the two layers that were left out. What the clamp does reaches a quarter of the wall there, and that is left out now
  (a twisted rod: 2.97, by hand 3.0; it said 1.48).
- **Spikes at corners and clamps.** Three faults that the longer runs brought out, each growing with the mesh: a clamp's rim was counted when the highest spike was at a sharp corner elsewhere (four like arms gave
  1.3 and 3.1 to 3.5; now 3.2 to 3.6), a corner's spike was left out only two elements far (now a quarter of the wall, but for holes' walls and inside rounds, which have peaks of their own), and what wood and
  plywood carry each way counted both kinds of spike (a runner's plies 0.4, now 2.0).
- **No time budget on checks any more.** A build from the command line or the agent solves until every strength, heat and joint check has its answer (it had 2 s for quick solves and 8 s and 20 s for longer ones, and
  skipped what was left); the agent's shell, which ended a command after 90 s of processor time on all threads together, gives it an hour. How fine a mesh gets never hung on the clock, so answers do not change.
  Searches with no natural end (a way in for a part, the order things go together) keep theirs, and so does the app while a slider is dragged.
- **An answer from one unrefined mesh** near the limit is solved again in full, whichever side it fell on. Over 85 parts and cases of earlier rounds the quick mesh said 1.12 times too much safety in the
  middle and 2.96 at worst, the longer run 1.03 and 2.74, and 11 of the 85 passed wrongly on it; none of those passed by more than 1.71 times, so it is below 1.8 that the full run is asked. Refining the quick mesh once more instead helped little.

The new wall search and these solves were then run over the 290 designs of the earlier rounds, which found what the fixes had broken: lettering hid every wall of its part, slits cut in one laser pass counted as
slots too narrow, a face in two pieces was measured in the air between them, `flex_force` gave up when a solve it does not need had no time, and a root fillet counted as a hole, so that rounding a corner failed a check the sharp one passed. `min_wall` takes about 20 ms more.

Left as they are: no room for the press brake's tool in narrow channels and deep trays, tall thin milled ribs, hardware shut inside a part, gear teeth and gyroid cores as walls, two opposite load cases
as one that reverses (`reversed: true` is there for it).

**Speed after the audit** (`docs/kernel-speed.md`): builds take 0.84 times what they did with the fixes above, 1.21 times what they took before the audit; no answer changed. A part whose mesh is large but can be solved
(120,000 to 200,000 elements) and has no small detail to leave out is solved now, where it was refused; the first one it was tried on failed its check, 1.7 for 2. Messages about size no longer speak of a time budget.

## Easy rounds with Opus 5.6 at medium effort (December 2026)

Everyday prompts of one or two parts (`agent-eval/round/prompts/s1.json`, `e2.json`, `e3.json`), run until two rounds in a row bring up no fault of the language, docs or tools. The solver is left out: it is worked on elsewhere.

**Round s1** (hose clip, dice tray, bag clip, aluminium knob):

| area | finding | fix |
|---|---|---|
| harness | Every design with a simulated check was failed as "not run since the last change": the last look built with another HOME than the agent's shell, where the answers are kept. Each cost a turn more | the look uses the agent's HOME |
| language | `pocket(inset:)` on a hexagon with rounded corners cut the rectangle round it, and W0523 blamed sides that lean in | follows the outline; the warning tells the two apart |
| language | `cut text(…, h:) at {x, y, z}` with no face came out mirrored, while the digest said it read right | reads right, and starts at its point |
| language | no hole for a wood screw, though `hardware 4x20 wood screw` is known; E0327's fix did not help | `hole(4x20 wood screw [countersunk or pilot])` |
| messages | "may only come from `X` failing" under problems of features written before `X`, and under wrong face names (two agents) | said only of what stands after the failure, or of the whole part |
| messages | a sliver without its place (W0598); `reference "name"`; "image not found" after a command that stopped; "touches" for 0.05 mm of play | each says so |
| tools | build, test and render in one command told each problem two or three times | told once, then "(2 problems as above)" |
| prompt | "Python + PIL" (neither PIL nor numpy may be there), 4 GB where the tool said 8, `.bottom` of a cut, thin walls of milled parts, engraved text missing | corrected |
| prompt | agents searched for the force that bends a clip its known way, one long solve at a time (hose clip 17 minutes) | push by the distance; what to do with an answer that cannot be right |
| solver, left | `flex_strain` "gives way at 8% of its load" at 0.1% stretch, where small chamfers and joins are; `flex` and `flex_strain` differ four times over for one shape | for the solver |

**The same prompts again:** the tray passed in 93 s (143), the knob on its first build in 4 turns (7), and both clips asked for stretch and force with one push. New:

| area | finding | fix |
|---|---|---|
| messages | a nameless `cut text(…)` in a `for`: the fix gave a plain name, which the next build refused (E0201) | the fix gives `opening[i] = …`; the prompt shows a feature made in a loop |
| messages | E0520 said a chamfer "just under 0.25 mm" fits, and that 0.25 and 0.2 do not build | where no size builds: the two features touch, move them apart |
| messages | the grooves of a grip were hollows "with nothing modelled in them" (N0101); the heading of the loads said "solved on every build" beside "no fast answer" | grooves open along their side are left out; the heading says what holds |
| prompt | both bag clips made a V-shaped ridge as a bar with its edges chamfered away, which the kernel does not build where the ridge bends (E0904) | draw the ridge's section and run it along |

**Round e2** (cable comb, soap dish, spool adapter, SD card holder). Three passed in 34 to 58 s, in one or two builds; the comb lost three builds to one fault:

| area | finding | fix |
|---|---|---|
| language | `let xs = [for i in 1..5: …]` then `for i, x in xs { … }` put the inner `for` itself in place of `x`: "expected `)`, found `i`" and three more errors that were not there | such a list is worked out first (ranges, lists, several at once, `if`); where its numbers are not known, the message shows `xs[i]` |
| messages | `check gap(a, b) >= 0` passes whatever the design is, and the agent took it for a check of the fit | W0557, with `seated`, `clearance` or a gap above 0 in its place |
| prompt | a strength solve for a comb that holds cables: 13 GB and over 14 minutes, for an answer never in doubt | none where only a few grams are held |
| prompt | thin letters (W0600), and the edge a later cut makes left sharp | small printed letters are `bold`; `edges(base.top, [base, step])` |
| docs | `min_wall` went from 2.6 to 4.7 mm as a label grew. Not a fault: the letters faced the slot over 0.3 mm of height, and spots under 0.5 mm² are no wall | said where `min_wall` is explained |
| harness | three solves at once filled 16 GB and the swap | rounds with solves run one or two at a time |

The comb again (`e2-again`): built the first time, 2 turns, passed. The hose clip (`s1-again`) passed too. The bag clip's re-run was stopped after 20 minutes in one solve of a design whose answers "give way at 1% of its load" (for the solver).

| area | finding | fix |
|---|---|---|
| harness | a re-run was told "before that it passed: 2.19", found by the agent before it: all rounds kept their answers in one place | each round has its own (`XDG_CACHE_HOME`) |
| messages | "the stress peaks at the edge of `bore`: move it", with the peak in the sharp corner of the ring and its plate, 2 mm off | such a corner is named, with the `fillet edges(…)` that rounds it |
| messages | pictures wrote the colour `#D8D8D0` without its `#` | the letter is drawn |
| prompt | `within` shown for a load only | also for `fixed` |

**Round e3** (shelf pegs, plant markers, funnel, phone stand):

| area | finding | fix |
|---|---|---|
| messages | "safety factor at most 0.683" (N0600) for a peg that came to 5.53: the bound took the pin to carry all, though the peg's heel leans on the wall at the same plane | no such section where a face holds right at it |
| messages | W0754 "stands on 1.4 mm² of bed", for a stub of the pin left standing by mistake: both agents' fixes turned the print | says which face alone touches the bed |
| messages | "it nears 1 times these loads, where it buckles, the more they bend it: 12.7 times alone" (two agents) | "it buckles at 1 times these loads …; stress alone would allow 12.7 times" |
| messages | "case main has no answer: not proven … It is 2.02" | "case main is not proven: …" |
| kernel | `min_wall` of a cone round a bore: 1.592 mm at a point 0.4 mm past the end of the part | measured where both faces still are: 1.6 mm at the end |
| tools | "Shell exit 1" after a picture that was drawn | "(a check fails)" beside it |
| prompt | which way an outline's x and y go `along` a slanting way: a slot on the wrong side, one build | said, and checked by building |
| prompt | build, test and render in the first command: a solve of minutes for a shape nobody had looked at (a load held at the wrong face, 200 s) | build and render first, test once shape, supports and loads are right |
| messages | W0524 for corners a cut made: "leave them sharp, or a separate chamfer"; what worked was to round before the cut | said first, with both names |

**Round e4** (door wedge, battery tray, luggage tag, towel hook):

| area | finding | fix |
|---|---|---|
| messages | W0557 (new in this series) caught `gap(…) >= 0`, but said of each line it offers "tried: does not clear this": it had been added, not put in place of the old one | tried in its place; `seated`, `clearance` and `gap` each explained in the prompt |
| messages | what to do about buckling left out infill, for a print taken as 15 or 40% filled | said first where it is sparse |
| messages | `rests` on a miscounted side: nothing there, loads going away from it, a door drawn against another face; the solve went ahead with it | W0642 names the face the door is on (0 of 89 earlier designs with `rests` warn) |
| prompt | a hook drawn from the side came out half beside its screws | how to centre an outline drawn from the side |
| prompt | letters too wide for their plate, sized by guess (two agents) | `fit: 50` |
| solver, left | a TPU door wedge, 45 mm wide and 10 mm high where it is pressed, "buckles at 0.121 times these loads" on `rests` | for the solver |

**Round e5** (pencil cup, star cookie cutter, drill bit stand, bag hook on a table edge): 4 of 4 pass, 7 builds lost to what follows.

| area | finding | fix |
|---|---|---|
| docs | sides of a drawn outline counted wrong: four agents in three rounds (e3 stand, e4 hook, e5 bit stand, e5 bag hook) | `side(-z)`, the side that looks that way, already worked everywhere and was only not in the prompt: now said first, the count second |
| kernel, silent | a load or a `fixed` on `side(+z)` of an outline with two such sides took both: 6 of 103 earlier designs hold or load more than they mean | E0641 names each with its height; `within` settles it |
| language | `polygon(for k in 0..4: [tip, dip])`: "expected a length, got a list" | two points a pass are taken |
| language | `star(grow: 6.6)` refused where an inner round is used up | it ends as a sharp corner, as a true offset does |
| language | a `let` with an error, and one more error for each line that uses it | one problem |
| language | `twist(turn)` refused at 0, the low end of its param | nothing to do is no error |
| language | `edges(well.opening, well)` found nothing | the well's rim |
| messages | E0532 "matches no sharp edges" did not say which there are | lists them, ready to paste |
| messages | `twist(turn deg)`: a stock example | says to leave out `deg` |
| language | `with: bit` for `bit[1]` … `bit[10]`: "no part `bit`" | all of them |
| digest | a load line did not say which way its face looks, a held one did | both do |
| digest | how a dry tray or cup drains (three agents: noise) | said in one line, with when it matters |
| true | min_wall 0.474 mm on the bit stand: a horn left where one edge of a corner is rounded and the next is not | none |

**Round e6** (toothbrush holder, four numbered napkin rings, 96 mm drawer handle, coaster): 4 of 4 pass, three with no error at all; the handle lost 3 builds and a redraw to the first line.

| area | finding | fix |
|---|---|---|
| kernel, silent | a round or chamfer along a curved side that meets a flat face off square stopped in a flat end, and left a sliver standing against the face: refused from 2 mm on ("a wall 0 mm thick"), kept without a word below it | the curve is carried on along its two faces and the tool cut by the face, as for straight and round edges |
| tools | a design's own param ranges break it, and nothing says so: all four agents asked for this, and two had offered sizes they never built | `ploceus sweep design.weave`: each param at both ends of its range, what breaks there; of four finished designs three had such a range |
| digest | `tip_angle` did not say what the parts were taken to weigh (three agents could not tell printed from solid) | said, heaviest first |
| messages | two feet in one plane, `side(+y)`: "name the one you mean", where either does | said |
| docs | what a pinch does to a wall; that a `spline(…)` in an outline is one side and its points count; that `water_held` is of the part by itself | said |
| digest | "left out in the wet" for a dish checked to hold water | not said there |

**Between e6 and e7: the kernel tried directly** on small everyday shapes (12 outlines, each rounded and chamfered in several sizes, and 22 common features), as each round had been finding one kernel fault at a time.

| area | finding | fix |
|---|---|---|
| kernel | a twisted square or a twisted bar's rim refused at most angles | the rolling ball's section is allowed the error the twist itself is fitted to; at 88 to 92 degrees only 0.5 mm still builds, and the message offers it |
| kernel | a loft from a rounded rectangle or a slot to a circle: rim and foot refused, with advice to give the corners a radius they had. The sides met without a crease at the ends and with a slight one between | the circle is divided so that no crease arises (this moves the sides of such lofts a little) |
| kernel | top and bottom outline of a drop chamfered in one line: refused, one after the other fine | connected runs of edges are made one after the other where all in one go fails |
| messages | the tip of a wedge, sharp as drawn, called a fin left by the round | not said of a tip |
| messages | W0598 for an edge under 0.0001 mm between two faces of one line | not said |
| messages | W0510 "the cutter misses the body" for a cut in a hollow that is there already | says that it is empty there |
| kernel | a handle's foot refused at some sizes over "a wall 0.01 mm thick": one face measured against itself, across a sliver of its own mesh | a face that looks the same way at both spots is no wall |
| kernel | a vase with its rim rounded: the next round "would reach outside the part". The part's box fell 0.02 mm short where the widest place lies on the seam of the round side | the box is right there too |
| language | `shell(2, open: top)`, `shell 2 open: …`; `param`, `check`, `load` … inside a part; `side(+x)` of a cylinder; `side` of a hexagon; `star`, `hexagon`, `wedge`, `pipe`: errors that did not say what to write | each says it, with a line that builds |
| kernel, open | rim of a loft from a square with sharp corners to a circle, from a rounded rectangle to an ellipse, or through three outlines: a fillet is refused | a chamfer builds, and the message says so |

**Round e7** (key rack, egg cup, cable winder, shelf bracket). The key rack: pass, no build lost; 40 of its 49 minutes were four solves of a million elements each, two of them beside another solve and short of memory.

| area | finding | fix |
|---|---|---|
| kernel | a check's answer named `trim.bottom`, which is nothing in the design: the face of a shape the kernel cut a round's tool with | such a face takes the round's own name (6 of 100 probe shapes had one) |
| tools | `ploceus test` counted a check "without an answer" on its last line and named it only on a `skip` line, which the agent's filter for `pass` and `FAIL` hid: one more call | named on the last line |
| docs | which details may be left out of a strength check (`ignore:`) and which not | said |
| messages | corner radii that do not fit were told one pair at a time, and not what would fit | all at once, each with the radii that do |
| language | `let plate = polygon(…)`: "`plate` is a built-in name", though `plate` alone means nothing | a `param` or `let` may be named like a shape or helper that is only ever called |
| false | a winder with `eyes` and `mouths` (wire notches) called a figure, to be judged by its looks | `mouths` is no part of a face |
| false | the round core of a spool printed on its edge, 4.8 mm between its two plates: "needs support" | each line under it is followed to the walls at its ends: it bridges, as long as it is |
| false | "too short" for a screw into a wall that is not drawn, because a shelf was screwed to the same bracket | what is said to go into a wall is not measured against the shelf |
| digest | a side that needs no support was left out where the load would cross the layers there; the winder was redrawn for want of it | said, with what it costs |
| messages | `hole … on arm.side(-y) within z 0..50`: "did you mean `with`?" | says to name the side by its number |
| docs | how long a side two radii need; a rounded tip pulls the overall size in | said |
| messages | a round refused at one inside edge of several: only a smaller one was offered | the selection without that edge too, once tried |
| digest | a long check line lost its code where it was cut; `ploceus test` lines were not indented as `build`'s, so filters made for one missed the other (two agents) | both fixed |
| tools | `sweep` ended "all are as good as the design itself (nothing solved)" | says how many simulated checks are not known at those sizes |
| solver, left | a hook rack takes a million elements; nothing says beforehand how long a check will take; "may be off by 50%" at the rim of a held screw hole | for the solver |

**Round e8** (key tray, twisted bud vase, bookend, tealight holder): 4 of 4, one to three minutes each, one build lost.

| area | finding | fix |
|---|---|---|
| language | `twist(turn deg, …)` refused, though `turn` is a number (second time) | a name and `deg`, `mm` or `cm` is that value in it |
| digest | a rim rounded on a leaning wall took 0.94 mm off a tray's length, and nothing said so (egg cup too) | the round's line gives the overall size before and after |
| false | "keeps 21 ml of water" in a holder with a 28 mm hole in its floor: the table under it was taken for a plug | only `check water_held` counts it so |
| messages | "does not fit the bed Ploceus assumed" beside a check that names another bed | the check's bed is the bed |
| digest | a bound of 0.136 MPa where the solve gave 10.3 | such a bound is left out |
| docs | a hollow lobed vase that twists; `looks(…, seen:)` in the quick reference | written, and built |
| harness | `sed -i` as on Linux fails on a Mac (several agents) | the shell tool says so on a Mac |


**Round e9** (door sign, TPU feet, lid for a tin, headphone hanger): 4 of 4, half a minute to nine minutes each, one build lost. The kernel finds are from shapes tried beside the round.

| area | finding | fix |
|---|---|---|
| kernel | an oval or free outline hollowed by `shell`: no round of any size at its rim or floor. The inside wall is fitted in pieces that met with a kink of 0.0000002 | the pieces share one direction and speed where they meet, with finer nodes beside a join until they can |
| messages | `edges(lid.top)` inside `part lid`: "name one of its features, e.g. `body.top`", which the design does not have | names its own features, and the form for several that make one outline |
| digest | a bead of 0.6 mm round a rim "passes through 0.85 mm": measured along x and y, aslant half way round | measured straight across; the "too stiff to snap" warning goes by it too |
| false | each of four feet "falls over" with the whole stand on it | what stands beside it under the same thing carries it too |
| digest | one screw four times in the parts list, and each like foot by itself | one entry each |
| digest | "safety factor at most 2.89" for a part printed at 15% infill: the test gave 1.54 | says that the bound takes it as solid |
| messages | "`infill: 50` or `walls: 4`" for a part that has 4 walls | asks for more than there is |
| messages | "`0.65` (tried: it builds). Or: the largest that fits is just under 0.14" | only what was tried |
| docs | a bead all round has no arm to bend | how far the ring stretches, and what that suits |
| wishes | the force to push a ring over a rim; screws pulling out of wood; a rough safety factor of a bent hook before the solve | not made |
| kernel | a pot from a rounded square to a circle, or through three outlines, hollowed: no round at its rim (open since round e6) | the inside wall's slant is measured on both sides of each join, and refined until it is one |
| kernel | a hollowed leaf refused at 2.3 to 2.5 mm walls and not at 2 or 3: its box came out 0.01 mm too tall | a spot past the edges is asked of the outline's curves, not of the chords they are walked by |
| false | a funnel on the end of a tube, hollowed after: "joins only over a sliver, it snaps off" | what covers a whole end is as firm as what it stands on |
| language | `grid(4, 3, pitch: 16)`: "needs `px`" | the same step both ways |

**Round e9-again** (bit stand, drawer handle, tin lid once more): 3 of 3, one build lost.

| area | finding | fix |
|---|---|---|
| messages | "no face `side(4)`: did you mean `side(1)`", and lists of numbers with nothing to tell them apart (rounds e6, e9: points counted by hand, wrong side drilled) | each numbered side with the way it looks and where it is: `side(5) (faces +y, x 30..40, y 0)`, `side(7) (round, r 38.4, faces out, z 54..61)`; no other number is guessed |
| digest | sharp edges left were told by their coordinates alone | with the `edges(a, b)` that picks each |
| digest | "infill 40%, 4 walls" and "printed with 2 walls and 15% infill" in one note | the second only where a part goes by it |
| messages | "within 93.1% of the limit", "give it a little more room" where the mesh had not settled (off by 145%) | "keeps the limit by 93%", and what to do about the mesh |
| solver, left | the peak at a held insert's floor edge; a 3 mm fillet suggested in a 5.6 mm hole | for the solver |
| wishes | names for an outline's sides; an arc through a point; a spline that leaves a straight side smoothly; a ring snap's force | not made |

**Round e10** (planter with saucer, spoon rest, stove knob, card holder; my own shapes beside it):

| area | finding | fix |
|---|---|---|
| messages | `water_held(pot)` fails with "212 ml" on a pot with seven open holes: a call lost to probing whether the check was wrong | says the holes are shut by the counter it lies flat on, and what lets it run off; so does the first page |
| false | `min_wall` 1.4 mm in a solid rim: measured from a small inside crease out through the top at a slant | from an inside corner too, only to a face looked at squarely |
| messages | a D-hole's flat "on the face's +y side" is the part's -y seen from below: bored the wrong way round | the digest says which way it came out: `flat 1.7 from centre, toward -y` |
| messages | "already inside `rest`" for a dropped spoon, not how far to lift it | says both heights and the lift that clears |
| checks | `top(tray.pocket.floor)`: "give a part, or part.feature" | `top`, `bottom`, `width`, `depth`, `height` take a face |
| docs | names for an outline's sides, wished for in three rounds, were there (`toe: [40, 0]` makes `side(toe)`) and not found | on the first page, and in the message about a missing side |
| docs | a teardrop from a spline and straight sides: a crease of a degree stops every fillet | large corner radii for these, said in the freeform page |
| messages | "`c` is not placed" for a turned cut or a loft drawn where it stands (rounds e6, e7) | not said of these |
| kernel | the inside floor of a tapered square pot took no round of 2 mm or more | a fitted edge leaves its ends the way the true one does |
| messages | a round over a fluted, tapered knob's top refused, though a chamfer builds | the same line as a chamfer is tried, and offered where it builds |
| kernel, open | that round itself: sharp cusps between leaning walls, over about 0.5 to 1.2 mm | not built; said so |
| kernel | a round (or chamfer) at the top of leaning walls left a thin horn as tall as its size at every sharp corner, and where a groove runs out through the rim; in a leaning pocket or shell, a notch in every corner of the floor. Built with 0 errors: seen only in the picture of the stove knob | a corner point left standing is looked for, and the round then carried on past the corner till the walls end it; both kinds, every lean |
| kernel | `fillet b.edges` of a leaning box: "zero thickness", with advice about a thin wall that is not there | top and bottom outlines first, then the uprights up to them, as `outside` did |
| false | cards leaning in a slot drawn leaning: "locked in, straight ways out blocked" (W0577), "too stiff to snap" (W0585) | ways out along the parts' own slanted sides are tried too |
| messages | a round after the cut that took its room: offered smaller sizes only | says to write the round before the cut |
| tools | `sweep` told of a failure at every value that is there as written | listed once, first |
| tools | `--pose lean=8` where `lean` is a parameter: "no joint `lean`" | `--set lean=8` draws it |
| kernel, open | all edges of a cone cut by a flat, rounded: a tooth of 0.3 mm in the corner where the three rounds meet; a loft between two unlike triangles (its sides warp) takes no round | not built |
| solver, left | `heat_safety` 1.05 at 1.5 N m and 1.17 at 0.01 N m: the held face's own stress is most of it | for the solver |

**Round e11** (cable clip, funnel for a bird feeder, lens cap, glasses stand):

| area | finding | fix |
|---|---|---|
| language | a side with a name (`foot: [18, 5]`) lost it once its feature had `repeat`: "is one with a neighbour's now, name `side(4)`", the same side | a copy's faces are numbered under every name they have |
| messages | a foot fillet on `edges(base.top, [nose, taper])` left out the feet of the rounds between them: eight flat ends at the corners, built without a word | W0533 `stops and starts again at 4 places`, with the edges to add, tried first |
| false | a lens cap's snap finger, held by the floor it stands on: its load "runs along the layers (the strong way)" | taken from the root under it, not from the middle of the held face; another side to print on is offered only where it costs less than it saves |
| false | the same finger "strains about 2%" where the solve gives 0.99%: its bead was taken for its thickness | the arm's thickness along its run |
| messages | "`base` is not placed: may only come from `ridge` failing" | not said of W0513 |
| messages | a param whose range goes by another param falls out of it when that one moves | E0401 says to make the param the difference |
| tools | `sweep` said which end of a range fails, not how far it holds | says the last size that is right |
| tools | the meter's "last: 1 warn" after a clean `ploceus test` | "last build:" |
| solver, left | the funnel's strength solve: 14 minutes, once over 40 | copy kept for the solver |
| kernel | (re-run) `edges(plate, bow)` of a curved spring flush with its plate took the outside edges along the shared top too: notches, four redesigns and a 26 minute solve of the wrong shape. A box in its place took only the corners | an outside edge between two faces of one added thing is its own rim, not where the two meet |
| false | (re-run) a section through a part lying on another drew its cut face speckled or not at all | the cut face wins where it lies on another part's face |
| language | (re-run) `for i, s in [1, -1] { plate[i] = add … }` first in a part: E0203 | the first pass makes the body |
| messages | (re-run) `ignore:` naming the part's first feature, or none, was told only after the wait for `test` | told by `build` |
| messages | (re-run) a side gap of 0.04 mm inside a passing `seated` | says that it rubs or binds |

**Round e12** (soap dish, desk grommet, hexagonal dice tray, vacuum hose adapter; the adapter clean at the first build):

| area | finding | fix |
|---|---|---|
| kernel | a chamfer round a slanted top over rounded upright corners: "could not build the chamfer tool (kernel bug)", at every size; its advice did not help | a wedge of the tool beside the seam of the corner's cylinder had one side a turn off, and came out inside out |
| false | `min_wall` 2.32 mm on a 3 mm wall with its rim rounded 0.8; a param's range narrowed for it | the round of a rim is not the wall; refined only where the two sides still face each other |
| language | `load … on dish.rib[m]` with `m` worked out: "no feature `rib`" | the number is worked out there too |
| docs | the rim of a hexagon stopped at its rounded corners (W0533 told it, with the line that builds) | corners first, then `edges(base.top, [base, vert])`, on the first page |
| docs | a lead-in put on `sleeve.bottom`, the end that stands on the cap; `sleeve.side` of a tube | which end is `.top`, and a tube's faces, on the first page; the digest says that a chamfer adds material |
| messages | "`walls` is not placed" for an outline drawn round the part's origin | not said of an outline whose middle is elsewhere |
| messages | `fn f(y) = …`: "did you mean `fan`?" | says how a function is written |
| messages | a round wall "facing -y" in the loads | "going all round" |
| solver, left | buckling of a 3 mm wall at 1.51 with 2 walls and 15% infill, 32.3 with 4 walls; no place given; the first solve about 10 minutes (725,745 elements); 1,095,036 elements for a plain tube | for the solver |
| messages | W0598 on a chamfer's own strips, 1.5e-4 mm wide, at every size: "two faces nearly line up" | not said of a blend's own faces under a micron wide; the kernel still leaves them where a curved top crosses a rounded inside corner (open) |

**e12-again** (soap dish 1174 → 92 s, grommet 125 → 45 s, dice tray 30 → 18 s; no failed build):

| area | finding | fix |
|---|---|---|
| messages | `water_held` gave one box round two pools at the sides; the range was narrowed "without finding the cause" | each pool: how much, its deepest point, where it runs over |
| messages | "so tight that it rubs or binds there" of a bar that rests on rounded ribs, and of a cone in its seat (new in round 11) | only of a wall that stands across the seat |
| missing | a param nothing uses built with no word | W0559 |
| docs | `print: auto`, what `tilt` turns about, `grow:` below zero | on the first page |

**Round e13** (square tube cap, snowflake ornament, TV remote holder, coffee scoop):

| area | finding | fix |
|---|---|---|
| checks | `seated(leg, cap)` fails on a rubber cap whose ribs bite the tube, so the check was thrown out | a `soft` part may be pressed into; the refusal of a hard one names `soft` |
| kernel advice | the scoop: a fillet where the handle meets the bowl fails at 1.8 (E0904), with only smaller sizes offered; several tries | says to round the handle before the two join, and the largest size that builds |
| loads | `load … on scoop.handle.top`: not found once the label "10 ml" was cut in it, as the insides of its closed digits are pieces of their own | a face in several pieces is still that face |
| messages | W0600 asked for size 10 where 7 prints | the smallest half millimetre that is clear |
| messages | W0598 on a hairline edge beside a blend, at some sizes of the scoop only | edges under 0.0001 mm beside a blend are not reported |
| docs | `repeat 6 around y` works and was not written anywhere; two tries | on the first page: `around z (or x, y)` |
| solver, left | the cap and its tube solved together: about 15 minutes for two simple blocks; `assembly_safety` passes at 7.45 and says in the same line that `cap` is nearer its limit, at 1.83 | for the solver |

**Command line, between rounds 13 and 14** (from an audit of how 24 designs used it; ten changes, all approved):

| was | is |
|---|---|
| a solve of over half an hour was cut off by the client ("sent no response or progress for 1800s"), though the tool promises an hour | the server's own `timeout` is given with it (tried with a silent tool: cut off without it, answered with it); `ploceus test --time 10m`; a test stopped by either says which answers it has and what it was at |
| a FAIL line gave its fix after 300 characters of mesh and assumptions | the fix right after the value; `checks` heading; the last line names the check closest to its limit |
| `sweep --param` solved every simulated check at every size | solves nothing but what `--require` names, and says what every check measures at each size (five sizes of a scoop: 1.7 s) |
| `--set a=1,b=2` "expected finite number"; a wrong name: "no top-level param" | commas; the names there are |
| plain `sweep` built one end after another | three at once; all params at their smallest and largest at once, told apart as information; W0553 is no fault of a size |
| `--section`, `--at` drew four small views | one large one from the side the cut opens, unless `--view` says |
| N0112, N0702, N0602, N0600 in full in every build | N0112 on request; a dry thing's puddle and a shape with no quick estimate in one line; the bound before its reason |
| `docs materials tpu` printed 10,331 characters; `docs nonsense` the quick reference | the lines with those words, under their heading; an unknown topic is told, with where the word is found |
| `search` (never found anything), `inspect`, `verify`, `--studio`, `--top`, `--no-hardware` | gone (`inspire`, `build`, `build --strict`, `--style studio`, `--view top`) |
| a wrong command printed the usage of all of them, kept by hand in four places | one line with what is wrong, then that command's own usage, from the one list `--help` prints; developer commands under `help dev` |

**Round e13-again** (tube cap, remote holder, coffee scoop on the new command line): 3/3 passed, $1.26; not clean.

| design | what went wrong | what was done |
|---|---|---|
| scoop (220 s, was 492) | a cup with a round bottom: `[r, z, r: r]` turned about its own axis was "not a valid solid", or E0520 at the next cut | kernel: an arc centred on the axis that stops short of it is a band of a sphere standing on the axis, turned in one piece; volume right to 1e-4 at four sizes |
| scoop | no arc found in the docs (`docs syntax arc`, `docs shapes sphere` gave nothing) | an arc is a corner's `r:`, said on the first page and in `outlines` with a cup; `ploceus docs` looks in the full guides too, and by the start of a word |
| tube cap (2,974 s) | `--time 10m`, then `8m` twice: each threw away a solve that takes 17 minutes | the first page says what a cut-off solve costs, and to let it finish |
| tube cap | nothing before the solve said that a 1.5 mm steel edge presses on rubber at 3.3 MPa | the `loads` block says the pressure where it is over a quarter of what the material takes |
| tube cap | the first page let it wave away a true "gives way" of rubber | says that rubber and thin walls really do |
| tube cap | contact of PLA on TPU "did not settle: ask it in a load case of its own" with only one load | says to ask each part alone where a stiff one stands on a soft one |
| remote (424 s) | `sweep` hid that a check failing by 0.1 mm fell to 0.001 mm at one end | told again where it gets much worse |
| remote | a round on the edge that lies on the bed | first page: a chamfer there |

**Round e13-again2** (scoop, tube cap; real solves): 2/2 passed. Tube cap 207 s (was 2,974), scoop 660 s, most of it solves of its own changes.

| design | what went wrong | what was done |
|---|---|---|
| scoop | `volume(hollow) <= capacity * 1.01` meant 15.15 mm³, not ml; the `>=` line passed and meant nothing | a volume about a thousand times a bare number says so, passing or failing |
| tube cap | W0523 "where the sides lean in" of a pocket as deep as its body | says it comes out where the body is no deeper, and how to go through on purpose |
| battery tray (e14, before it was stopped) | how to stand a battery in each well; "12 SEPARATE SOLIDS" of a reference | first page: `on tray.wells.floor` puts one in each, `grid(…) + {z: 5}`; references say "12 solids" |
| open | a load on a whole face of which a tube's rim touches a quarter passed at 3.32 (1.06 on the rim) | not done: the `loads` block could say what touches there |

**Practice rounds without solves.** `PLOCEUS_SIMULATION=off`: `ploceus test`, `sweep --require` of a simulated check and `optimize` say at once that strength, heat and motion are not solved here and that asking again changes nothing. No answer is made up, and every check of the shape is still measured. Rounds from e14 on run so, four designs at a time; one round with real solves comes before the medium designs.

**Round e14** (AA battery tray, toothpaste squeezer, four Pi standoffs, house number 27): 3/4, not clean. It was meant to run without solves and did not: `run.py` gives Claude Code an environment of its own, and the switch was not in it. The squeezer took 916 s, and the house number was cut off at 2,400 s in its solve.

| design | what went wrong | what was done |
|---|---|---|
| all | the switch never reached the agent; the gate would then have failed every design for checks "not run" | passed on by `run.py` and by the tool server; the gate leaves them out; a test from `run.py` down to the agent's shell |
| battery tray | `part cell[cols*(r - 1) + c]` in a `for`: "is for a part made in a `for`" (twice), as only plain numbers were worked out there | language: params and `let`s count too; a number not known before the build is told as that, once |
| squeezer | W0753 on a hole cut with a cylinder said to turn the part or make it smaller; the agent worked out a 45 degree roof itself | names `hole(d: …, print: teardrop)` |
| squeezer | "I wanted a check that it clicks one way": `one_way(pawl, wheel)` exists | on the first page, with `infill: 100 walls: 4` of one part |
| standoffs | 16.9 mm² on the bed in one note, 18.6 mm² in the warning beside it | one number |
| standoffs | the Pi's hole pattern was written from memory | `ploceus hardware <board>` prints its holes: size, places, how to use them |
| house number | `docs outlines text` pointed to five topics, not to `shapes` | those with the most such lines first |

**Round e14-again** (the same four, solves really off): 4/4, no failed build; tray 19 s, standoffs 21 s, squeezer 75 s (was 916), house number 92 s (was cut off at 2,400).

| design | what went wrong | what was done |
|---|---|---|
| squeezer | a message named `key.end_trim`, which nobody wrote: a chamfer's cut-off tool left its name on a face | kernel: such a face has the name of the face it lies on |
| tray | the same gap was 0.38 mm in `seated` and 0.4 mm in `clearance`; the same puddle 54.6 and 54.85 ml | one measure for both; whole millilitres in the part's line |
| house number | `ploceus inspire "…"` without a picture printed its usage | prints the two examples' source |
| standoffs, open | the board drawn to try the fit stood 10 mm off, and "touches" read as a pass | not done: a fact on whether holes of touching parts are in line |
| tray, open | at `wall = 1.6` the chamfers of two wells meet in a ridge, and `sweep` says nothing | not done |

**Round e15** (sponge holder, watering spike for a bottle, leaf ring dish, paint stirrer handle; no solves): 4/4, $2.00, not clean.

| design | what went wrong | what was done |
|---|---|---|
| leaf dish | `for i, x in [...], j, s in [-1, 1]`: the second loop was not seen, and the error was about the name's `[` (10 errors) | language: loops over lists with their numbers can follow one another; `-1` in a list counts as a number in `if` |
| stirrer | `round(x)` did not exist, though the fix of another message used it | language: `round(x)`; on the first page with `floor` and `ceil` |
| watering spike | `side(lip)`, named in the outline, was "no such face" as that side was also `top`; the face offered instead was the wrong one | a flat end of a revolve keeps its number and name beside `top` |
| stirrer | `side(2)` and `side(5)` of a hexagon did not exist: they are `side(+y)` and `side(-y)` | both names work |
| watering spike | `seated` failed by 0.02 mm for a cone in its own cone: both are measured on facets | what is a hair further than touching is settled on the exact faces |
| stirrer | a sharp pocket corner in a rounded body failed `min_wall` with no way out given | the check says so and gives the radius |
| all | the build said "NOT RUN (`ploceus test` runs them)" with solves off | says they are switched off |
| all | `within` was described as of one face; it is of the whole line. `repeat` was put before `at` | said on the first page, with `torque … around` |
| leaf dish, open | rim fillet round a sharp leaf tip and a stem | known limits of the kernel |
| leaf dish, open | raised lines on a curved floor take four features | a wish: relief on curved faces |

**Round e15-again** (the same four): 4/4, $1.56; stirrer 69 s (was 230), spike 87 s (142), leaf dish 187 s (331), sponge holder 77 s (74). No kernel fault, and nothing of e15 came back. Two builds failed, both for one reason.

| design | what went wrong | what was done |
|---|---|---|
| spike, leaf dish | `print: -z` on a line of its own inside the part: "every feature line is `print = …`" | language: `print:`, `infill:`, `walls:`, `made:`, `grain:`, `color:` and `material:` may stand inside the braces; said twice is E0108 |
| sponge holder | the span a flat underside bridges is told only once it is too long | on the first page: 20 mm in PLA, 15 in PETG, 6 in TPU |
| sponge holder, stirrer | W0513 "is not placed" of what was meant to stand at the origin | the fix gives the line that says so |
| spike | W0754 suggests a brim, but not how to settle the warning with one | gives the `accept` line |
| spike, stirrer | `ploceus test` run though solves are off; "size by the quick figures", where the build has none | both say so |
| leaf dish | W0533 where a cut stopped short of the rim's end: told only to round the rest too | also says to let the cut reach |
| two | "observation recorded, visual match unverified": is it done? | says what was seen is written down, and that no program judges it |
| leaf dish (e15) | W0750 gives a post, ugly on a dish | also: start the feature lower or further in |

**Round e16** (paint brush rack, bird feeder, mountain bookends, broom clip): 4/4, $1.90, 75 to 135 s. No kernel fault; not counted as clean, as the command line itself said wrong things.

| design | what went wrong | what was done |
|---|---|---|
| three of four | `print: bottom` is "not a side"; the first page has `print: ramp.bottom` | language: `print: bottom` is -z, `print: top` is +z |
| broom clip | for `side(-x)` of a lip at a slant, its round end was offered ("tried: it builds") | a flat side at a slant comes first |
| broom clip | "all filled by `lip_l`" of an open mouth: the lip only grew from its wall | says so only where as much material went in |
| bird feeder | `tray.top` of a revolve: a list of numbered faces with no word where they are; `side(knot)` was the bore and not the cone, seen by nobody | faces are listed with where they are; held and loaded faces that look several ways say how far they reach |
| bookends | a range narrowed by hand three times | `sweep` ends with the ranges that hold, ready to copy |
| bookends | the lines on form printed anew for every picture of one command | once |
| all | solves being off was known only after the first build | the agent is told at the start of a practice round |
| broom clip, open | a stem that ends 0.5 mm short of a round ring at its corners: only a fillet that failed there showed it | not done |

**Round e16-again** (the same four): 4/4, $1.73; broom clip 58 s, bird feeder 91 s (no failed build), bookends 102 s, brush rack 121 s. No kernel fault. What was new:

| design | what went wrong | what was done |
|---|---|---|
| bookends | `for j, p in e[3] { … }` in a loop over `e`: read as a list of the wrong thing, "got a number" | language: a loop goes through a list that is an item of another one |
| bookends | "`part snowcap1 … print: +x {` (tried: as written it does not build here)": it does; the part is made by a loop, and the try made it twice | the try keeps the name written there |
| brush rack | W0584 "no room for the head": the hole was cut from the wrong end, said last | said first, with why (`at` alone goes up) and what turns it round |
| broom clip | W0511 on a cut that leaves a sliver loose: "make the cut shorter" | names the piece, its size and place; if it is waste, reach past it |
| bird feeder, bookends | a round on an outline's furthest corner makes the part smaller than its param (140 is 137) | the digest line says so: "rounded, it reaches y 55.23 and not 60" |
| broom clip | a load that pushes by a distance was printed as "force 1 N" and added up | says the force is not worked out, and adds nothing up |

**Round e17** (bag clip, garden hose hook, hexagonal planter, drawer dividers): 4/4, $1.47, 41 to 239 s. No kernel fault; not counted as clean.

| design | what went wrong | what was done |
|---|---|---|
| planter | the first page says a cut's closed end is `.floor`; a cut loft had only `bottom` | language: a cut loft or sweep has `.floor` and `.opening` too |
| dividers | `param columns = 3 in 2..5 step 1`: refused | language: steps are read; on the first page as the way to write a count |
| dividers | nothing on boards that cross in half-height slots | in the sheet guide |
| hose hook | a point `seat:` and a param `seat`: `side(seat)` became `side(92)` | the point is meant |
| bag clip, hose hook | "points 48 and 49 do not fit": nobody counts to 48 | says where they are |
| planter | `docs checks water`: "no line with it", though `water_held` is a check | it, `seated` and `clearance` are in that topic; where another topic has the words, its lines are printed at once |
| hose hook | "holds 21 MPa" in the note, 30 in the table (yield) | "breaks at" |
| hose hook, open | a foot fillet that runs into a screw's countersink is "not built yet", without saying it is the screw | not done |

**Round e17-again** (the same four): 4/4, $1.77, and **e18** (coasters in a holder, lampshade with holes, cable clip, watch stand): 4/4, $0.91, 60 to 158 s. No kernel fault in either; neither counts as clean.

| design | what went wrong | what was done |
|---|---|---|
| planter (twice), coasters | `clearance` FAILED at 0.02 to 0.19 mm: the wedge a chamfered or rounded foot opens beside where it stands. Agents took the check out, or would have narrowed good ranges | that wedge is left out, as the touching is; a flat step beside the seat still counts |
| bag clip (twice), lampshade | no arc by its centre in an outline: corners and sines worked out by hand | language: `arc([20, 0], r: 5, from: -90, to: 90)` among the points of a `polygon`, one exact round face |
| watch stand, bookends | "may only come from `stand.neck` failing" of two parts that overlap; `neck` was a fillet | a missing round or chamfer is not blamed for that |
| dividers | "this feature has no placement" where a list came out empty at one size | says so, with the loop of lines that may go round no times |
| coasters | a stack: the order offered was that of two of the four, and "does not clear this" | the whole stack, outermost first; an order of moves is not tried, as only `test` runs it |
| lampshade | slanting round holes: "chamfer the edge under it" | bore them level, or teardrops |
| lampshade | holder and shade "locked together": the ring that screws on was drawn in one piece with the holder | the fix says such a ring is a part of its own |
| cable clip | tape "falls clear of everything: say what holds it" | glue or tape needs no more than a word in the reply |
| dividers | digest summarised for 123 characters over 8000 | a tenth over is let through |
| three | `docs outlines hex` printed a planetary gear (what I had added after e17) | prints another topic's lines only where they are few, and never the list of codes |
| watch stand | "rounded, it reaches x 20.31" is the outline's own x | says so |
| open | `inspire` shows a phone stand for a bag clip, with no word that nothing close was found; a rough strength where solves are off and a part is held by `rests`; a fillet size that builds as written and not at the ends of the ranges | not done |

**Round e19** (fish bottle opener, thread spool rack, chess pawn and rook, couch risers): 4/4, $1.40, 30 to 148 s, and **e20** (measuring cup, over-the-door wreath hook, pipe bracket, card holder): 4/4, $1.39, 52 to 114 s. No kernel fault in either; neither counts as clean, for what the tool itself said wrongly.

| design | what went wrong | what was done |
|---|---|---|
| couch risers | `sweep`: "4 go wrong: narrow those ranges" counted a heavy part with a failed fit; good ranges were cut down | weight is advice, on a line of its own that says the range can stay; a part with its own `infill:` is judged by what it weighs printed |
| opener | `gap(fish, cap) >= 0` read `pass` where the two overlap | it fails there. Found on the way: two boxes as high and wide as each other, 5 mm into one another, "touch" (only corners were tried) |
| opener | a line engraved 0.3 mm deep was "a slot too narrow to be cut" | a slot goes through |
| opener | no flat pattern: "keep what is added clear of its bends", of a part with none | names rounds, engraving and recesses. Found on the way: 3 mm plate with a rounded edge was taken for 80 mm sheet |
| opener | a corner beside a `spline` refused, one point at a time | all of them at once |
| opener | a param of an included file: "define it first" | says which `use` brings it |
| chess | `repeat 6 around body.side` of a turned body: no such face | language: `around body`, its axis |
| measuring cup | `.bore` of a cylinder cut out: no such face | language: either name |
| measuring cup | a loose scrap above the rim: first problem was W0750, with a post 63 mm high to hold it up | a scrap is told of once, as that |
| measuring cup | "chamfer the edge under it" of a rounded bend | two sharp corners in its place |
| card holder, spool rack (and earlier ones) | `.bottom` of an outline that lies on its side is an end of it: held or chamfered the wrong face | a line of its own on the first page; the loads list says "a flat end of the outline, not the underside" |
| card holder | a scoop through the front wall went on into the back one, with 0 warnings | the cut's line says "in 2 separate places: y … and …" |
| pipe bracket | "thicker wood there" of a wall drawn too thin | draw the wall as thick as it is |
| spool rack | `color` from a list, 12 errors; `if` round a feature | both on the first page |
| cup, card holder | "left out in the wet" | only where the design asks about water |
| open | a rough strength for what rests on something while solves are off; the volume up to a height; `seen:` needs a second build; engraving as a step after cutting, off the flat pattern | not done |

**Round e20-again** (opener, risers, measuring cup, card holder): 4/4, $1.67, **e21** (taper candle holder, shelf pegs, toy car, napkin holder): 4/4, $1.27, and **e22** (paper clip tray, plant labels, lens cap, step stool): 4/4, $1.04. Kernel faults in three designs, so none counts as clean.

| design | what went wrong | what was done |
|---|---|---|
| measuring cup | kernel: a swept handle whose end lies flush with the body did not join | a sweep of straight runs and bends is built of planes, cylinders and tori where the fitted one does not join |
| paper clip tray | kernel: the fillet in a bay was refused beside a bay that had one | a face behind the end of the round is not taken for the next wall |
| toy car | kernel: the round of an upright edge that stands in another round | the wall's end is cut away behind it too; straight stretches of a round stay exact beside fitted ones |
| toy car, open | the same at 6 mm, where the foot straddles the ridge between two rounded slopes | not done; the error says 3 builds |
| napkin holder | `edges(base.top, [front, back])` took a few edges and left the rest: an earlier round had those | W0533 names the round that took them, and how long |
| opener | "does not fit" of a joint where the edge is hardly there | says how wide the wall is there, and to move that corner inside |
| opener | faces an `intersect` leaves: `floor`, `opening`, facing in | language: `top`, `bottom`, facing out |
| opener, stool | W0768 on the curved side of a sheet: a facet leaned, the side did not | asks the side. For a routed edge the fix says it may stay, as a second step |
| candle holder | "in 2 separate places" of an added body | for cuts only |
| candle holder | `tip_angle` FAILED on a part whose foot did not build | no answer, as for a pass |
| candle holder, napkin holder | "chamfer the edge under it" of the upper side of a cutout, and of a chamfer | the side climbs steeper; that edge out of the chamfer |
| tray, labels | "keeps N ml of water standing after a rinse" of a dry thing | only where the design has to do with water |
| lens cap | `revolve(circle(d: 1.9) at [11.5, 0])` for a ring: "`revolve` takes angle, start" | shows how a ring is drawn |
| pegs, stool | "the loads add up to" of loads on parts that have nothing to do with each other | not said there |
| open | a rough strength while solves are off; the volume up to a height; text margin to the edge; ribs that come out of the far side of a wall | not done |

**Round e22-again** (opener, measuring cup, napkin holder, paper clip tray): 4/4, $1.34; nothing of what was fixed came back. **e23** (guitar hanger, ice cube tray, holder for AA cells, hinge with a steel pin): 4/4, $1.26, 17 to 132 s, no kernel fault. Not counted as clean, for `.floor` below.

| design | what went wrong | what was done |
|---|---|---|
| ice tray | a cut loft had no `.floor` while both its ends were shut in (a later cut opens it) | language: always, by the way it is drawn |
| ice tray | "bridging 10.8 mm": where? "bridging 6 mm, more than the 6 mm": | where it is widest; the decimal that matters |
| napkin holder | `for …, k in 1..3 if k <= g[2]`: refused | language: a number out of a list item, in `if` and in ranges |
| opener | `tail: spline(…)`: "`polygon` takes h, depth, r" | language: a run is named like a point |
| opener | a round on an outline with splines: advice about lofts | what to change at the corner, or to say that the edges are broken by hand |
| hinge | "points 28 and 29 are the same" of an arc's end written twice | taken as one |
| measuring cup | a path that turned back: "the radii need 42 mm, the line is 7" | says that it turns back, where and by how much |
| measuring cup | a handle's corner in the air: a post came first | start further in, first |
| hinge, hanger | screw holes "flat against the wall: no water gets through" | not said of a screw's hole |
| paper clip tray | "`soft2` already cut into it": another compartment's | looks only beside the edge that failed |
| paper clip tray | `docs codes E0904`: a row of dots | words |
| guitar hanger | `inspire`: a phone stand and a ribbon for a wall hook | where nothing is alike, the list of what there is |
| ice tray, cup, hanger | nothing on food, or on a felt lining | in `docs materials` |
| opener | `--set` of a param the scratch file includes: "the design has none" | says whose it is |
| open | what swings past the face a part is screwed to; the flat left between two chamfers; the volume up to a height | not done |

**Rounds e24** (paper roll holder, dog bowl stand, photo frame, honeycomb pencil cup) and **e25** (tablet stand, sand shovel, seed tray, tic tac toe): 8/8, $2.96, 26 to 309 s. Three kernel faults, so neither is clean.

| design | what went wrong | what was done |
|---|---|---|
| photo frame | kernel: a round on a rib that meets a wall at 11 degrees or less left a step; how far the tool is cut behind the wall did not follow the slope | it does |
| dog bowl | kernel: a bevel over a joint of two faces 0.04 degrees from square to its edge has a stretch 0.0007 mm long, taken for a sliver; the refusal then named another corner | such a stretch is right; the same bevel builds, eight times as fast |
| sand shovel | kernel: two cuts level with each other, one drawn along y and one along z, through one free-form side: its curve twice, a millionth apart, in 14 crumbs; a round along it was refused, after 87 s | the second takes the first one's curve; 10 s, and the round builds |
| honeycomb cup | `for i in 1..rows`, `rows` worked out with `PI` and `cos(30)`: refused without saying why | language: worked out |
| photo frame | `fin` of `fin[i]`: "did you mean `fin1`?" | says that it was made in a loop, and `fin[1]` |
| paper roll | a printed thread's flank warned of on one part and not on the other alike | a thread of 4 mm pitch or less prints as it is |
| paper roll | printed threads found only after a search | on the first page |
| dog bowl, paper roll, tablet stand | `tip_angle` left out the bought feet, said at the end of a long line | counted in, and said; and what push at the top tips it |
| dog bowl, tablet stand | glued feet "fall clear of everything" | not said of a bought foot under it all |
| dog bowl | a gable's rounded peak warned of again; `--section y=x` | how far a peak may be rounded; what a section can be |
| tablet stand | a stroke closed on itself: "move the points apart" | how to close a loop |
| tablet stand | `cut fit(tablet.usb)` "does not build here" | says that the tablet must stand above in the file, or what to cut |
| tablet stand, paper roll | the sizes of the feet only one by one; `SJ` finds nothing | each number with what it measures; found |
| sand shovel | a round bar on the bed: "chamfer the edge under it" | how far to sink it |
| tic tac toe | every param at its smallest: a failed check under "for your information", cut short | said as wrong, in full |
| seed tray, cup | "1 look to judge" after it was judged | only while it is not |
| open | a tilted frame to work in; patterns wrapped round a wall; `within` that catches little of what was named; a round on an edge a later line cuts away | not done |

**Rounds e24-again and e25-again:** 8/8, $3.01; what was fixed did not come back, and one more kernel fault (the shovel). **e26** (tape dispenser, dice tower, spice rack, fan spacer): 4/4, $0.92, no kernel fault. **e27** (deck box, ruler, ribbon spool, bird house): 4/4, $0.87, a gap measured wrong. Not counted as clean: each had a message that was wrong.

| design | what went wrong | what was done |
|---|---|---|
| sand shovel | kernel: the round on a lofted grip's end, lying on a flat, left two square horns from 5 mm up; nothing was said | rolled once round, as on a cylinder |
| sand shovel | a round on a rim left out the edges where a scoop crosses it | said, with the line that takes them too |
| ribbon spool | `clearance(knob, plate)` 0.28 for 0.30: measured to a flat past its own edge | to the face itself |
| ribbon spool, photo frame | a spline that repeats the point it starts from: "the same point twice" | language: taken as one |
| tic tac toe | `[a.top, b.top].edges` | language: the edges of each |
| ruler | `for` with 5 short lines, 151 times: "755 lines", counted with empty lines and comments | lines that say something |
| ruler | sweep: "fix syntax before varying parameters" of a file that built | what it says at that size |
| ruler | words on a face of 30 x 0.3 mm: "make it size 0.4" | is it the face you mean, and which way it faces |
| ruler | a size for "3" and another for "5" | one for all digits |
| ruler | a wall between two marks: "make it 1.2 mm" | the two features further apart |
| dice tower, others | `tip_angle`: a push, but which way? | said |
| dice tower | `print: panel.side(-y)` of a leaning panel | its real name |
| dice tower | the way out of W0755 "does not build here": its `foot` was a param | another name |
| tape dispenser | "stale: piped build hid summary" after a syntax error | "of an earlier build" |
| tape dispenser, cup | fifteen lines for `tooth[1..15]` | one, where they differ in place only |
| fan spacer | N0200 "drive them before it goes on" of a part on a hinge | "or with it moved clear" |
| spool | "stick-on foot SJ5312" drawn 3.57 for 3.5 | 3.5 |
| open | a tilted frame to work in; the push that tips a thing, as a check; patterns wrapped round a wall | not done |

**Rounds e26-again and e27-again:** 8/8, $2.85; what was fixed did not come back. **e28** (slide box, laptop feet, trellis, door hook): 4/4, $0.77. **e29** (butter dish, pen tray, switch cover, hose guide): 4/4, $0.92. No broken shape in any of the sixteen, but wrong numbers and one wrong warning, so not counted as clean.

| design | what went wrong | what was done |
|---|---|---|
| bird house | `visible(front.board.side(face))`: "no faces left to see", for any side named by its corner or by the way it looks | the same faces as a load takes |
| trellis | `fixed trellis.stakes.top`, three stakes level with the frame: held one of the three, and said nothing | all of them, each as far as it goes |
| trellis | stakes 55 mm long listed as z 0..25: a face that became one with a neighbour's did not count | counts |
| butter dish | a corner in a rounded corner: gap 5.568 for 5.586 | measured to edges and corners too, and in N0110 |
| butter dish | "61% filled by `plinth`" of 69% | by what was taken out and put in |
| laptop feet | two pads drawn in one bought part: "buy 4x" for 6 | equal separate pieces are counted, unless the words say pack, set or pair |
| tape dispenser | "locked together" of a hub that slides out at a slant, as its joint says | the joint's way is tried |
| ruler | a hole 0.5 mm from the edge at one end of a range, hidden by an `accept` for the marks | the sweep says that it is another place |
| dice tower | a doorway cut half of the ramp away, and every check passed | the ramp's line says how much of it was cut away, and by what |
| bird house | `makeable` failed on what `accept W0768` had weighed; a hinge's screw "crosses a 2 mm gap" | passes, and says so; not said of a hinge |
| spool | four warnings about a nut trap's own side slot | not said of it |
| spool | an edge that an earlier chamfer took: "those faces do not meet" | which line took it |
| fan spacer | `nut: M3`: two errors, and a fix that kept it | one, and a fix without it |
| ruler | `accept W0600 ruler.num` of `num[i]` | covers the loop |
| hose guide | `side(crown)` that runs along the axis of a revolve | says that it is no face |
| door hook | a chamfer on a corner of 0.5 mm: only "0.2" | also how much to round that corner |
| trellis | "it fits on its -z side" of a flat print | not stood on edge |
| butter dish, deck box | "nothing stops it at 80 mm" of a lid | right for a lid |
| switch cover, others | where a box is centred with `along`; `within` in two directions; `nut:` kinds; sizes in figures | on the first page |
| `rubber feet` | "the catalogue has nothing" | found |
| open | a quick strength figure at the weakest section; a tilted frame; a groove for a ball cutter; low ridges on a solid base told as walls | not done |

**Rounds e28-again and e29-again:** 8/8, $2.08. **e30** (jewellery tree, tea box, torch bracket, glasses stand): 4/4, $2.00. **e31** (yo-yo, utensil rail, shape puzzle, tripod cap): 4/4, $1.11. No broken shape in the sixteen; some false or misleading messages, so not counted as clean.

| design | what went wrong | what was done |
|---|---|---|
| yo-yo, torch bracket | "no room for the lock nut" in the hexagon cut for it: the nut was tried as a circle round its corners | tried as a hexagon, turned the way that fits, and drawn that way |
| torch bracket | "only 0.75 mm is left around the hole" where the wall is 3.75 mm off: measured to where the flange's rounded edge starts | measured to the wall |
| torch bracket | the chamfer that opens a tight fit failed, and the next warning said that no chamfer would do | not said until the chamfer is right |
| shape puzzle | `chamfer handle.bottom.edges` took the tray's edges as well, the two bottoms being one face | the chamfer's line says so |
| slide box | `row(10, 5)` along x where y was meant: "put them further apart" | says which way they stand, and how to set them out along y; on the first page too |
| slide box | picture refused, then "nothing new to show" | says that it is an earlier picture |
| trellis | `== 200 +- 0.1` read as 199.9 | an error that names the range |
| laptop feet | "stands on `laptop`" | only on what is under it there |
| tripod cap | ribs 0.1 mm into a tube: no word of a press fit | the fix offers it |
| hose guide | "length not checked" beside the line that checked it | one says what the other did not |
| utensil rail | a stronger way up named without its support; 300 mm on a 256 mm bed only "pass" | the support is given; "only corner to corner" |
| jewellery tree | a chamfer refused by a narrow face of the branch: only a smaller size offered | also to chamfer the leaf before it joins |
| glasses stand | a rounded edge on the bed: "sink it" | leave that edge out |
| switch cover, glasses stand | `sign(x)`: "did you mean `sin`"; `polygon(grow:)` | how each is written |
| open | a cut that lies half outside the part; a line that takes a nut's type and its pocket; `looks` warns before anyone could look; a check that a piece does not go through a hole | not done |

**Rounds e30-again and e31-again:** 8/8, $3.25. **e32** (soap box, cable comb, plant pot, shelf bracket): 4/4, $0.96, no broken shape. **e33** (napkin ring, remote tray, sink strainer, electronics box): 4/4, $1.17; the napkin ring took 8 builds, for a fault of the kernel, so the count starts again.

| design | what went wrong | what was done |
|---|---|---|
| napkin ring | a rounding over a wavy rim, one wave cut six times: "could not decide whether a face is inside the other body". The rounding's tool ran on past the joint over the next wave's face, which is the same surface fitted again, 2e-8 mm off, and the two were taken to touch only | faces that lie on each other within the resolution are one surface, also where a joint is smooth |
| napkin ring | two copies whose end walls meet: "inside out, swap `add` and `cut`". The walls were 1e-9 of a turn apart, pi having been written to eight places | flat faces within the resolution of each other's plane are one plane; `pi` is on the first page |
| napkin ring | copies that overlap on one slope: "cannot intersect" | builds |
| electronics box | `usb_y = 0 in -8..8`: the sweep found "no range to try" | a range that starts below nought is one |
| shelf bracket | `channel.side(+y)` "no longer exists; write `body.side(5)`" | names the wall the cut still has, opposite |
| jewellery tree, utensil rail | "no smaller size builds: move them apart" | or round the shape before it joins |
| utensil rail, bracket | a corner's `r:` level on the bed: "sink it, or cut a flat" | a 45 degree slope in its place |
| torch bracket | `trap.side` of a hexagon | all its walls, ready to copy |
| torch bracket, puzzle | `bed: 256, 256, 256`; `edges(along: y) and top` | how each is written |
| open | which features overlap is not named by W0520; a rib under a groove; one contact told once per cable | not done |

**Rounds e32-again and e33-again:** 8/8, $1.97; the napkin ring took 2 builds for 8. **e34** (toothpick cup, corner cap for glass, ring dish, earphone winder): 4/4, $0.89. **e35** (paint pyramids, straw holder, pill box, spinning top): 4/4, $0.81. No fault of the kernel in the sixteen; some misleading messages.

| design | what went wrong | what was done |
|---|---|---|
| four earlier designs | `20 + far(-2)` of one's own `let` read as `+-` and refused: a check made for round e30 | only where the two signs stand side by side in the text |
| toothpick cup | a lid on its thread, written as `slide`: "snaps past `cup`, something must bend" four times | says that it is screwed on, and writes the `screw` line; on the first page too |
| nearly all | "this look has not been judged" on the first build, before there is a picture | no warning; counted as left to judge |
| earphone winder, shelf bracket | "comes loose" only because a `fixed` line or a hole had failed | not said until that is right |
| remote tray | two parts overlap: not which features | named |
| ring dish | a rounded rim draws the outline in from 55 to 53.53 | where to draw the corner |
| straw holder | "nothing lies within that stretch" of a side named by its wrong end | the sides that do lie there |
| napkin ring | waves cut from crest to crest meet at an angle: "give the corner a radius" | says so, and how to cut them |
| pill box | a larger size for one word, which runs it into the next | how much wider it gets |
| open | two labels a millimetre apart; a load on two mirrored arms pushes one in and one out; which arm of a snap bends (N0301); parts in a second place (stacked) | not done |

**Rounds e36** (toilet roll holder, salt pig, hinge pin stop, CD hook) and **e37** (bath duck, key rack, lens case, table number), both run twice: 16/16. **e38** (comb, jar opener, cress tray, luggage tag): 4/4, $1.01, no fault of the kernel. **e39** (light pull, knife block, cookie stamp, hose hook) and **e40** (egg timer stand, crayon box, bottle pourer, window wedge): 4/4 each, each with one fault of the kernel.

| design | what went wrong | what was done |
|---|---|---|
| bath duck, others | a straight loft between two smooth outlines had a crease between its sides, so its rim took no round; `shell` failed where an arc is smaller than the wall | the loft's lines are laid evenly; an inset past an arc's middle is built |
| toilet roll post | a side that bows less than a circle about the axis would (a barrel, a gentle taper): "an edge does not lie on its torus", whatever came after | it revolves, and is hollowed and rounded like any other |
| toilet roll, light pull | `revolve(circle(d: 10) at [30, 0])` refused | a ring |
| hose hook | a round at a hook's end, where its flange stands on the plate by a 1 mm edge: "zero thickness", far from the cause | the round stops at the plate |
| light pull, timer stand | a bent bar that goes on from a post of its own width: "no intersection curve found". The pieces were made, but not joined: a whole circle starts where it ends, so which way it ran was guessed | builds |
| bottle pourer | a loft that starts with the circle of the cylinder under it, sunk 0.02 mm: "too close to an edge" | says to start it flush, or 1 mm down |
| timer stand | a hole to push the timer out by: "a cable through it is crushed" | only where the design has something to bring out there |
| hose hook | screws "go into nothing in the design" though it is `mounted on wall` | into what it is mounted on |
| hose hook, pourer | thin skins and overlaps "may only come from" a round that failed | not said of a round, which makes neither |
| hose hook | 19 features after one failure, a line each | one line |
| crayon box | `sweep`: "the nearest tried, 1.95, is not", of a count | tries only the values the param may have |
| knife block | weighed knives of no material without a word | says what they are taken as |
| cookie stamp, comb | two-colour text: how the inlay fits | in `ploceus-shapes` |
| open | a bent loft hollowed has a crease at its chin (salt pig); pairs of params in `sweep`; W0544 does not see an open end; a chamfer round `body.bottom.edges` takes the feet of what stands on it | not done |

**Rounds e36, e39, e40 run again** (12/12) and **e41** (squeegee hook, toast rack, knife block, timer stand), **e42**, **e43** (12/12). Every design looks right. e42 had no kernel fault; e41 and e43 had one each.

| where | what went wrong | now |
|---|---|---|
| salt pig | hollowed at 97 or 115 mm, not at 108: where the pot, its hood and their blend lie flat to each other, the corner inside had no one place | such a corner stops where all agree: it builds from 97 to 129 mm |
| CD hook | `check clearance(hook, door) >= 0` passed while the two overlapped | fails, with how deep |
| CD hook, squeegee hook | an arm that starts in a plate could only be rounded at both ends | `stroke(…, round: end)` |
| toast rack, others | what tips rested on the weight of toast taken as solid PLA, said in brackets | a warning of its own (W0732) |
| toast rack | a rounded peak of 3 mm "needs support" by one rule and not by the other | one rule: up to 7 mm prints |
| toast rack, card stand | a fillet of `.edges` that leaves notches: only told to leave edges out | first the outline alone, written out: `edges(hoop1.top, hoop1)` |
| squeegee hook | "use a smaller chamfer" where no size fits | says the edge runs into the next, and to move one |
| foot | a screw's head at the wrong end; a second groove across the first | on the first page; the place to write is given |
| timer stand | "it is turned from a profile" of an outline pushed up | says what it is, and `arch.top.edges` |
| knife block | told to `shell` what does not build hollowed | says so, and what to do in its place |
| candle designs | heat told in degrees only | a flame, an ember: a liner of metal, glass or ceramic |
| broom clip | arcs that touch each other in a `polygon` gave their names to the wrong faces, so a load stood on the wrong face | each arc keeps its own name, in any order |
| broom clip | a lip whose round end just touches both walls built on the left and not on the right | touching, to the last digit either way, is one line |
| tea bag dish | `grow: -wall` refused for an outline with a `spline` | works, and says which side is in the way where it cannot |
| nail holder | the fix offered for a round that stops short stopped short too | tried first: the two features' edges together; the line is written out |
| labels | "make it size: 16" for letters that only stood too near each other | the smallest that clears, with `bold:` and `spacing:` tried: size 8 |
| card stand | no way to name all the cards of a loop in one check | `[for i in 1..n: card[i]]`, and the message says so |
| several | `sweep` hid a warning on a new face when the same kind was there as written | told by the face too |
| broom clip, scoop (rounds 44 to 46) | a sliver of 0.00002 mm where a round end is exactly as wide as what it meets | two circles in a plane that touch meet in one point |
| tea bag dish | the inside of a lopsided outline, cut on its top, stood to one side of it; the outline was redrawn to get round it | it lines up by itself |
| broom clip, pegboard clip, cable clip | a clip took two arcs and two legs joined by angles worked out by hand | an `arc(…)` among a `stroke`'s points |
| nail holder | "has no face `side(+z)`" while a face listed there faces that way | says the other faces that look that way, and how to take the whole outline |
| wrong advice | "cut a flat" for a part that stands flat, its slopes high up; a post offered with no word that it stays; an island that was left by letters running off | each said only where it is so |
| `sweep` | a guessed weight counted as a wrong; "all at their largest" that never could go together | not counted; says so |
| leaf (47) | a round along an outline refused at 1.2 mm (0.9 built) because the face has a hole that was not picked | the hole is left as it is |
| leaf (47) | once its outline is rounded, a face forgot the names of the faces that had become one with it: `edges(eye.top, hole)` found nothing | every name it had stays |
| cup sleeve (46) | `clearance(sleeve.body, cup)` said "overlap 3.29 mm" where the gap was 1.99 (a feature's faces alone close nothing in) | what is inside is asked of the whole part; how deep only of the feature named |
| cup sleeve (46) | the rims of 720 hexagons took 84 s: each tool cut from the whole part by itself, and every edge measured against every other | tools that stand clear go in one cut; 19 s for the whole design |
| snowman (48) | `min_wall` at a sharp wedge slid to its tip, and nothing said that no size mends it | not closed in on; says how sharp the edge is and what to do |
| `sweep` | an `accept` counted as "for another place" when another size named another face of the same feature; one no longer needed counted as a wrong; "all build" after none was tried | by the features it is about; not counted; says that nothing was tried |
| words | `docs a b c` with no entry that has all; `rotate_z`; `heat 80 degC on a, b`; `accept W0754 pin2` for parts that are alike | each word by itself; `spin`; one line for each; fine |
| bag carrier (50) | a flat oval bar refused round a bend its narrow side takes easily: the bend was held against how far the outline reaches any way at all | against how far it reaches towards the inside of the bend |
| bag carrier (50) | a round end as wide as an oval bar left slivers or was refused: the oval was drawn to 0.003 mm, and the two surfaces touch all along the rim, where a march finds only noise | an oval is drawn exactly; faces known to touch along a rim are not marched, and the flat end is cut along its own edge |
| snowman (48) | two arcs about one centre, "zero length", at some heights and not at others | the points of an `arc(…)` are no longer rounded to 1e-10 mm |
| pizza cutter (47) | a bevel or round along an outline that goes on into an arc all but smoothly: 53 of 128 such corners refused | such an outline is offset as a whole; none refused |
| umbrella stand (47) | a bent hook starting inside a round handle of its own size, refused on a `reference` part only | tried in straight and bent pieces there too |
| hollow oval | walls refused as thicker than a bend that was drawn tighter than it is | the bend is the oval's own |
| wrong advice | a round of 0.45 mm offered for both edges of a 0.6 mm wall; `edges(a.top, b.top)` of two level faces "do not meet"; `looks(…)` "does not start an item"; a nut's own pocket "breaks into" its screw's hole | only sizes there is room for; says that they are one face, and how to take its outline; `check looks(…)`; not said of a pocket that `nut:` names |
| whale tray (53) | the round at a floor's edge refused at 3 mm (2.25 built): the outline turns a sharp corner between curved sides, and one side is all but used up | the hollow is filled by the size and its rounded bottom taken out again; bevels too, and with something standing on the floor |
| whale tray (53) | the inside of a curved outline stood 13 mm to one side again: it was known by growing it back, which a curve does not do exactly | the outline it came from is kept with it |
| bag carrier (50) | a grip exactly as wide as its bar, ending just inside a bend: "edge 0 is used by 1 coedges", at the far end of the part | says that the two run along each other, with a move that was tried |
| `sweep` | an overlap told of as written hid another pair's: a long message was compared cut short | compared whole, and by the two parts |
| ladle clip (53) | "cannot use + on a length and a plain number"; "comes loose" of a clip whose legs had failed | names the side and the name without its unit; not said of a part with pieces missing |
| shelf label (53) | a clip of two jaws: which to hold and how far to push was guessed, three times too stiff | an example of it; the overlap's fix says how a clip is drawn |
| `docs` | `assembly soft` answered with a vase | `reference soft`, `reference fixed` described; a whole word counts before part of one |
| whale tray (53, again) | a rim round refused where the opening is one closed curve with a sharp corner in it: its two halves were taken to meet in a second corner, and a rim was only rounded with the face's outer edge | smooth joints told by one measure; the opening's rounded mouth is made as a solid of its own, taken away at a rim and added at a foot |
| plant saucer (53, again) | `water_held` 62 ml for a dish of 712: its map was coarser than the 1 mm wall | no coarser than two printed lines |
| faucet extender (56) | "smaller sizes do not build either" of three that did: a check failed at them | says that it builds, and what then goes wrong |
| tent peg (56) | a strength check no solve could pass stood as "not run"; the bound was a note | fails at once in the build, with the section that decides it |
| ladle clip (53, again) | `atan(a / b)` "takes a plain number": "divide two lengths", which it did; then `sin` got "the words `b`" | names what has no unit; what waits on a failed line says nothing |
| eraser shield (55) | a flat card 0.6 mm thick told of as a wall two lines wide | layers, not lines, where it lies flat |
| mouse ears (55) | `accept W0533 part.feature` matched nothing where the feature alone did | matches |
| watering spout (55) | a spout that screws on "comes off past a catch: something must bend" | not said of what a `screw` line turns |
| mouse ears (55), faucet extender, bottle opener (56) | not built: a rim round into a cusp beside an earlier round; rounds on leaning walls where the face between narrows to a point | open |
| whale tray (53, a third time) | the hollow made by `hull(grow: …)` stood 6 mm to one side once the tail had joined the body's top, without a word | goes by the outline each feature was drawn with, not by the size of the face |
| whale tray (53, a third time) | rim and foot refused where two curved outlines join, as soon as the part had a hollow: the point where a closed curve starts was taken for a corner without a wall | straight over it; 90 of 90 such joins build |
| lemon juicer (57) | `seated`: "0.41 mm above it, move it down" of a cone resting in the mouth of a glass | an edge that touches all round is a seat; a line that does not is said to rock |
| lemon juicer, seahorse, chalk holder (57, 59) | loads on `x.side` of a many-sided outline, on `side(+z)` of a closed curve, on a side named by the point where it ends | the quick reference and the fixes say what to write |
| skateboard hook, rocket (57) | told to print on a side that needs 122 mm² of support, not that the one opposite needs none; two warnings of one part gave two sides | both told, with what the other costs; one side for both |
| skateboard hook (57) | "`fixed` is not a clause" with 25 clauses listed | says that a still part needs no line |
| seahorse, chalk holder (59) | "partial" and "PARTIAL MODEL" where only a load line was wrong | "every part is built whole" |
| `docs` | `checks flex`: "found in `sims`", and no more | answers with the start of it |
| leaf dish (60) | a leaning pocket by a curved outline made smaller refused: the wall that a curve grows past its end ran on straight, not along the bend | it runs on round the circle it ends on; 160 outlines, 47 refused before and 10 now, of which 6 leave nothing |
| leaf dish (60) | "the draft is too steep" and no more; a cavity that widens upward drawn from below | says which draft fits here (tried), and to draw it at its top and lean it inward |
| whale tray (53, once more) | a rim that crosses a crease of a degree or two refused: 32 of 72 | built past it, or without that crease, which the line then says; 4 of 72 left |
| screen door handle, pet bowl riser (62) | the load on a face it only slides along, "0 warnings": a name in an outline is of the side that starts there | W0654 names the side beside it that takes the push; two of the past designs had it too |
| mushroom box (62) | a spot added to a lid hollowed before: "hold it up with a post" | says to write it above the cut |
| plant saucer (53, a third time) | ribs `on dish.top`, the rim, 24 mm over the floor: "not connected" | names the face that lies under it, how far down and where |
| fixes | "as written it does not build here", and not why | says what refuses it |
| pet bowl riser, ice cream rest (60, 62) | "write `weighs 120 g` on it", which was then written | says to weigh it or look it up |
| all advice | of 91 fixes agents were shown in rounds 53 to 62, 20 had been tried and worked, 9 had been tried and failed, 62 had not been tried, and all read alike | one rule in `fixes::settled`: `= fix:` was tried here and clears it, `= idea:` was not tried, `= tried:` nothing works; what failed is dropped. Checked over 280 drafts of rounds 40 to 62 |
| bevel on a leaning curved wall | took 45 degrees from the line the size in, which ends short of the size on the face; right before only because the fit gave up | goes by the outline set back by the size there |
| open | a loft that ends exactly on the curve of a turned end keeps a hair of an edge (moving one by 0.05 mm clears it); `min_wall` skips a rim beside a slope of more than 26 degrees; a round along a curve that ends where two rounded edges meet (what to do instead is said, and builds); the salt pig takes 17 s | not done |
| old and new advice side by side (28 designs, both ways) | the rule above against the text before it: all 56 finished with nothing wrong; builds 105 to 101, cost $9.13 to $8.31, cost lower in 17 pairs and higher in 11, which chance alone can give | kept. The transcripts showed two faults of the rule, below |
| overlap W0520 (16 of 280 drafts) | `check flex_strain`, a check only named, was tried as code, failed, and took "make room", `soft` and `accept … "press fit"` with it: "move one" was all that was left | a check with nothing it is held to is not tried; only the clause that fails is dropped |
| chair glide, paint roller hook (63) | `= fix:` on what clears the warning and fails a check | `= fix:` only where nothing else is spoiled; else `= idea:`, with what it costs |
| duck planter (64) | a fillet stopped by the neck's flat lower end, which poked out: "give the outline's corners a radius", of an ellipse | says that end stands out, and to start it further inside |
| duck planter (64) | "the blend surface did not converge" at 2.5 mm, where 2.45 builds and 2.6 has no room | says the size is at the limit |
| mushroom box (62) | a turned dome (an arc to the axis) had no `.bottom`, though the docs say every `revolve` has | it has, as a second name |
| pet bowl riser (62) | `mounted on floor` was taken, and switched off what is asked of things that stand | W0655: the line is not used, and what to write |
| paint roller hook (63) | a hook with an `eye` and a `mouth` was asked how it should look, as a figure | hooks, hangers, clips are not |
| fridge shelf clip (64) | `--set word=EGGS`: "expected finite number"; `fit:` ran off the face | `--set` takes text; the docs say that `fit:` goes by width only |

**Round e65** (ski wall peg, honey dipper, corner guard, ribbon stand): 4/4, $1.48. No kernel fault. **Round e66** (tea light house, shoe horn, hose splitter key, book page holder): 4/4, $1.19. One kernel fault, so the count of clean rounds starts again.

| where | what happened | what was done |
|---|---|---|
| hose key (66) | the bevel over the handle was built at 150 mm and refused at 149, 148, 150.1 ...: "the crease turns back on itself" | kernel: where a round ends tangent to a curved side the two keep within the tolerance for some um, and the outline got a stray point there; they now part at their common end. 37 lengths, 20 refused before and none now; also cures a round at the foot of a neck on a round body (sizes 5.5 and 6) |
| corner guard (65) | told to take `edges(base, base)` | two faces of one feature go by their own names |
| all | advice of eight kinds read over 280 drafts: general lists said on every one | overlaps, overhangs, corner radii and notches: only what is so of this design, else nothing; what to pick in place of a notch is a whole line, tried first. 18 % shorter; no message lost what is wrong |
| shoe horn (66), open | `fillet outside` leaves edges where a slanting cut meets a curved side; `soft` above the cut works | a known limit |
| ski peg (65), open | both loads written toward -x, with nothing downward | a wish: a word where nothing in a case acts down |
| thimble (68) | dimples refused at some finger widths (13, 14): "zero thickness", "edges cross without a shared vertex" | kernel: the dimple's rim crosses the sphere's own edge twice within one search step and only one crossing was found; the sides the curve is on at the step's ends now tell of the other. 670 dimples, 92 refused before and none now |
| shoe stand (67) | `= fix:` of a notch applied, and then `min_wall` failed | that line went out marked as tried without the whole design being built with it; it is now tried like all others, and says which check it fails |
| hose key again (66) | told to let a cut reach further where no cut is | said only where a cut made that face; the earlier round that is in the way is named |
| cupboard latch (68) | "the screws cross a 9.3 mm gap" inside the part's own stem | the part's material is measured close round the hole too |
| seed dibber (67) | `side(if ... then cone else shaft)`: unknown name | a side's name may be chosen by `if` |
| sand stand (68) | `side(seat)` named by the point it ends at | the message names the side that ends there; docs say so with the example |
| grip (67), owl (67) | "comes loose" advice about pegs for a stretched sleeve; "none of its faces left" of a bridge that is there | said as it is |
| 16 drafts, before and after the trim of the advice | all pass both ways; builds 64 and 64, cost -3 %, output +8 % | no harm, no saving to speak of |
| frog doorstop (69), open | the brow's round refused: it would roll from the head over the neck's round, which is in two patches there | a known limit: a round crosses one smooth seam, not two one after the other. Looser recognition of the next face was tried: it helped nothing and broke one case, so it is out |
| frog doorstop (69) | an empty `= idea:`; "narrow the opening to 6 mm" and the agent made it lower | no line where there is nothing to say; the way it is too wide is named |
| rosette (70) | the chamfer for the first layer "does not build": put into the `for` the part ends with | lines to add go after the loop |
| rosette (70) | `tongue.top.edges` also took the corner at the wall and filled it | the feature's line says how many edges are inside corners and get material |
| shoe stand (68 again) | "no nut trap on their axis" though a box is cut there | says how far the trap's middle is to the side, and names `nut_trap(..., side_load:)` |
| napkin weight (70) | `mates:` a part written further down | the thread example says the order in the file |
| curtain rod end (71) | the twist refused the bolt hole's cone tip: "does not stay on its surface" | a tip has no direction round it: it is taken from beside it |
| curtain rod end (71) | a twisted part with a cone tip weighed 0.2 to 0.5 % too little (found by the test for the fix above) | the whole turn at a tip is a gap in the face's outline, not the same place one turn on |
| frog doorstop (69 again) | the groove along the tongue refused at some slopes; the brow's round refused at some tongue lengths | two edges a hair from each other are told apart halfway along, or are one where both lie on all their faces; strips of overlap under 0.01 mm count as overlap; the fit allows for the joint it shares |
| frog doorstop (69 again) | `path(spline([...]))`: "expected a point" | the message shows `smooth: true` |
| frog doorstop (69 again), rosette (70 again) | "with 15% infill" though the design says 20; the wall the part is `mounted on` "does not stay" | what the design says counts |
| chair raisers (72) | "draft is too steep: a round shrinks away" and only a smaller draft offered | says how much the round loses, so a larger one can be chosen |
| clothes rail dividers (74) | six clips overlap the rail, one was told; an `accept` for each gave five W0591 | the one told says how many more; any of them may be accepted |
| garden spike (74) | `load … on socket.bore height 250 mm`: a teardrop bore "faces" its point a little, so the push went 250 mm off that way | refused as over a round hole |
| garden spike (74) | "cut away" of a top a cone had grown over; the point of a teardrop hole cut its sleeve open | says what covers it; the docs say how far the point reaches |
| washing machine cups (73) | the idea for a push on a round pocket turned it round (`toward -x`) | a cut's wall is pushed the way it faces from |
| frog doorstop (71 again) | `for t in -66..66 step 6` | says a `for` counts by ones, and what to write |
| nutcracker (75) | `E0520 could not rebuild face stem.flank(-)`: a thread whose ridge winds 24, 48, 72… whole turns. The test for a straight curve looked at 24 evenly spaced points, all on one side of the screw | the points are unevenly spaced; 324 threads of 3 to 100 turns build, bolts and nuts |
| nutcracker (75) | a `fix:` of a smaller fillet that is then refused as E0904 | a rounding still refused is no fix; "use a smaller fillet" goes where no smaller one builds |
| nutcracker (75) | a thread cut as deep as its bush left its last turn in the way of the screw | the docs: at least a pitch deeper than the part is thick |
| glass charms (77) | `grow: -1.6` refused for a heart (its notch comes apart) and a moon (a 0.2 mm side at its tip) | the notch is joined by a round, the short side dropped, and the result checked to keep its distance; other refusals say where, and how far it goes |
| shelf fence (77) | `sweep`: "no part changes with `play`", which moves a slot inside the part's box | corners are compared too |
| shelf fence (77) | `printer { bed: … infill: 25 }` without commas; a label after a `check` | a whole `printer` line in the quick reference; "put the reason in a comment" |
| string reel (76) | "use M6x71 (tried: it builds)", which nobody sells; a screw into a captive nut "goes into nothing" | the next length sold; names the nut |
| elephant (76) | `let ear(h) = spline(…)` "has no `grow`", idea: "it takes: h"; W0541 on a glued joint | says which form takes `grow:`; says to write `fixed` on the glued face |
| elephant, tap key, wall plate (75 to 77) | "a flat end of the outline, not the underside of the part, which is a `side(…)` of it" read as a warning | "the flat end facing -y, not the underside of the part" |
