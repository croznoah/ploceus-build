# Failure families (triage of todo-complete, December 2026)

**Update, 21 December 2026.** Families 1 (MESH-CROSS) and 7 (MESH-OPEN) are fixed: every
reproducer builds and exports, and none of the 9,485 recorded kernel cases in the lab gives a
broken mesh. Meshes for export are made finer only where triangles pass through each other
(`tessellate_clean`) and where a face's boundary chords cross; the flat spline revolve was not a
meshing fault but the nearest-point search on splines, which could settle on another part of the
surface and lose a face. Checks added so a wrong result cannot pass for a valid one: a feature's
boolean whose volume the operands cannot give is refused, a flat face with holes larger than its
outline is invalid, and `scripts/lab --laws` checks every recorded boolean's volumes against its
other two operations' (5,982 of 5,983 checked, none wrong).

Every distinct way the kernel and evaluator refuse or fail today, found by running the discovery
tools on a release build of `todo-complete` (21acb8d, all five foundation branches merged),
reduced to minimal reproducers, grouped by failure signature and ranked by real-world impact.
Each family says what it would take to call it fixed (acceptance criteria): the case set and
the outcome each case must come to.

Minimal reproducers are in `docs/failure-families/*.weave` (each a few lines; `ploceus explain
<file>` shows the kernel call, `ploceus classify <file>` the outcome). The agent attempts the
agent families were counted from are in `corpus/attempts/` (`ploceus cluster corpus/attempts`).

## Sources and what they came to

| source | size | valid | refused | failed | timeout |
|---|---|---|---|---|---|
| corpus (`ploceus corpus`, remote) | 1028 designs | 1021 (99.32%) | 3 (0.29%), all must-refuse | 4 (0.39%), all known-defect invalid meshes | 0 |
| agent attempts (every design built in the 1054 eval traces under `agent-eval/runs/`, rebuilt now) | 1521 builds, 1050 distinct designs | 922 | 122 (50 kernel, 72 language) | 6 (E0101 with no fix line) | 0 |
| parameter sweep (`ploceus sweep-all`, remote) | 770 designs, 15921 points | 15314 (96.19%) | 582 (3.66%) | 25 (0.16%) | 0 |
| sequence fuzz (`ploceus seqfuzz --seed 0x7a1a6e04 --n 300`, remote) | 300 programs, 1200 builds | 551 (45.9%) | 648 (54.0%) | 1 (0.08%) | 0 |
| sequence fuzz edit builds, rebuilt here for kernel signatures | 900 builds (transition and 0.01 mm either side) | 399 | 500 | 1 | 0 |
| kernel fuzz (`fuzz_nightly --ops 100000`, unseen seeds 0x7a1a6e01-03, all 11 families; relations on the first) | 208797 operations | 197869 | 10770 (5.16%) | 158 (0.076%), 0 crashes | 1 hang (10 s alone) |

History for comparison (corpus/history.tsv, 2026-12-20, before the merges): corpus full 1021
designs, refused 1.57%, failed 0.49%; sweep full 15556 points, refused 3.63%, failed 0.76%.
The corpus now refuses less (0.29%) and fails less (0.39%); the sweep refuses at the same rate
(3.66%) and fails less (0.16%).

How each source was read:

- **Corpus and sweep:** `target/validation/corpus-full.tsv`, `sweep-full.tsv`, then `ploceus
  cluster`. The sweep's 321 kernel-coded or failed points were rebuilt with `ploceus classify
  <file> --set k=v --digest --verify-fixes` to get each point's kernel signature (the
  `= kernel:` line) and whether its first fix line builds.
- **Agent attempts:** `corpus/attempts/` did not exist, so the attempts were rebuilt from the
  eval traces: following each trace's whole-file reads, `Write` and `Edit` calls, every
  `ploceus build|render|probe <file>` was snapshotted (1521 builds, 1050 distinct designs by
  content hash). The 128 that do not build valid today are kept in `corpus/attempts/` (design,
  `digest.txt`, `meta.tsv` naming the trace, `record.tsv`). Sessions below count distinct
  traces, so an agent retrying one refusal five times counts once.
- **Sequence fuzz:** its 300 programs were rebuilt at each program's transition and 0.01 mm
  either side (900 builds) with `--digest`, so every refusal has its kernel signature.
- **Reduction:** `ploceus reduce --keep <code>` (same failure signature) for refusals;
  `--keep invalid` for broken meshes, checked afterwards that it kept the same kind of break.

## Where the examples stand (2026-12-29, branch `kernel-refusals`)

20 of the 31 files in `docs/failure-families/` build. What the other eleven still say, and whether
that is right:

| Example | Today | |
|---|---|---|
| `blend-terminate-organizer-cup` | sharp corner | fair as reduced: the cut-out's round eats the corner's wall; builds at sensible sizes |
| `blends-meet-organizer-cells` | zero thickness | fair: rounds of 1.5 on a 2 mm wall |
| `cusp-organizer` | cusp | fair: two faces tangent with a gap closing to nothing |
| `junction-reaches-outside-organizer` | reaches outside | open: two rounded corners face each other across a 1 mm notch, and the fill between has nothing to end on (0.5 and 1.5 mm build) |
| `narrow-seqfuzz-102`, `-127` | too narrow | fair: a face 0.01 mm wide |
| `overflow-earlier-round-deck`, `-ledge` | too narrow | fair: strips of 0.01-0.02 mm |
| `overflow-earlier-round-organizer`, `-mug-arm` | too narrow | reduced too far: a 1 mm round on a 2 mm box, a 3 mm round on a 1 mm arm |
| `rebuild-face-lamp` | walls too thick | fair: 4 mm walls hollow out of a 1 mm disc. (The hollow used to be built 3 mm outside the part, and the hole after it failed.) 3 mm is offered and builds |

`blend-terminate-knob-chamfer` and `-mug-handle` were reduced too far as well (nothing was left
of the face the blend ended on): both are replaced by the smallest versions that failed for the
reason given and build now.

## Ranking

Real-world sources first: a family is ranked by the agent sessions and corpus designs it
hits (the sweep counts as corpus: it is the corpus's own designs at other parameter values),
with failures (an invalid result) ahead of refusals of the same reach and refusals with no
working fix ahead of those whose fix line builds. Fuzz-only families come after.

| # | family | class | corpus | agent sessions | sweep points (designs) | seqfuzz builds (programs) | fuzz |
|---|---|---|---|---|---|---|---|
| 1 | [MESH-CROSS](#1-mesh-cross-tessellations-of-two-curved-faces-cross-at-their-section) tessellations of two curved faces cross at their section | failure | 4 known-defect | 0 | 20 (13) | 0 | |
| 2 | [TERMINATE](#2-terminate-a-blend-through-a-sharp-corner-between-curved-faces) a blend through a sharp corner between curved faces | known-unsupported, no fix | 0 | 8 (10 attempts) | 37 (19) | 84 (31) | |
| 3 | [NARROW](#3-narrow-a-blend-wider-than-the-face-beside-it-no-overflow) a blend wider than the face beside it: no overflow | refusal (2 fixes that do not build) | 0 | 22 (24 attempts) | 122 (51) | 241 (106) | |
| 4 | [TOUCH-BLEND](#4-touch-blend-blend-tools-that-only-touch-the-body-or-each-other) blend tools that only touch the body or each other | refusal, part must-refuse | 0 | 6 (7 attempts) | 15 (10) | 35 (25) | |
| 5 | [JUNCTION](#5-junction-blends-meeting-at-a-vertex-post-hoc-junction-check) blends meeting at a vertex: post-hoc junction check | refusal, part must-refuse | 1 must-refuse | 5 (6 attempts) | 19 (12) | 57 (21) | |
| 6 | [NEAR-TANGENT](#6-near-tangent-booleans-near-tangent-curved-faces-make-an-invalid-body) near-tangent curved faces make an invalid body | failure | 0 | 0 | 1 (1) | 1 (1) | F2 near, F5 invalid bodies |
| 7 | [MESH-OPEN](#7-mesh-open-holes-in-the-tessellation-of-trimmed-blend-and-spline-faces) holes in the tessellation of trimmed blend and spline faces | failure | 0 | 0 | 4 (3) | 0 | F5 meshes not watertight |
| 8 | [HANDLE-TOUCH](#8-handle-touch-zero-thickness-where-a-revolved-handle-meets-a-cylinder) zero thickness where a revolved handle meets a cylinder | refusal, likely false | 0 | 1 | 11 (7) | 0 | |
| 9 | [SHELL-ROUND](#9-shell-round-shell-walls-as-thick-as-a-rounded-edge) shell walls as thick as a rounded edge | known-unsupported | 0 | 0 | 18 (9) | 0 | |
| 10 | [REBUILD-FACE](#10-rebuild-face-a-hole-lies-outside-every-boundary) a hole lies outside every boundary | refusal (kernel lost a curve) | 0 | 0 | 2 (1) | 3 (1) | round 222 |
| 11 | [CUSP](#11-cusp-fillet-across-a-tangent-closing-gap-no-fix) fillet across a tangent closing gap: no fix | refusal, no fix | 0 | 2 | 1 (1) | 0 | |
| 12 | [SLOW](#12-slow-designs-over-the-heavy-limit) designs over the heavy limit | speed | 25 over 3 s | | | | |
| 13 | [PARSE-NOFIX](#13-parse-nofix-parse-errors-with-no-fix-line) parse errors with no fix line | failure (unexplained) | 0 | 3 (6 attempts) | 0 | 0 | |
| F1-F7 | [kernel fuzz families](#kernel-fuzz): NURBS-BLEND, NURBS-COINCIDENT, SEQBLEND-NEAR-EQUAL, JUNCTION-RIGID, SPLINE-BOOLEAN, CLASSIFY-DISAGREE, workload refusals | fuzz only | | | | | 3 seeds |

---

## 1. MESH-CROSS: tessellations of two curved faces cross at their section

**Counts.** Corpus: 4 of the 7 designs that do not build valid (`new/cross_hole_pin`,
`runs/bench1-F/kettle`, `runs/nb24/n-vibe-succulent`, `runs/opus1-F/ray`, all recorded
known-defect). Sweep: 20 failed points in 13 designs (`pinshaft` 11 points in 5 runs,
`penholder` 2 runs, `h-cableclip.2`, `n-fan-duct`, `kettle` 2 runs, `opus2-G/ray` 2 points,
`x-handle`). The B-rep is valid in every case (`check` passes); the mesh validation of the
export finds triangles of two faces passing through each other, almost always "by 0 mm".

**Failing stage.** Not a kernel operation: `tessellate` then `validate_mesh` at export
(`not exported: ... faces pass through each other`). `ploceus explain` says "no kernel
operation failed".

**Reproducers.**
- `docs/failure-families/mesh-crossing-cross-hole-pin.weave`: a d3 hole across a d8 cylinder
  (4 lines). The crossing is at the top of the hole where it leaves the outer cylinder, along
  their section `e7` (cylinder-cylinder, closed, tolerance 1e-5).
- `docs/failure-families/mesh-crossing-penholder.weave`: two tilted holes in a box meeting
  each other (5 lines).
- `docs/failure-families/mesh-crossing-succulent.weave`: a d3 sphere on the side of a d80
  cylinder (3 lines).
- Unreduced (reduction wandered off to other breaks): `corpus/runs/bench1-F/kettle.weave`
  (spline revolve against a swept arch, crossing by 0.02 mm at their section `e11`),
  `corpus/runs/opus1-F/ray.weave` (two extruded splines, section with 3140 control points).
- `docs/failure-families/mesh-fold-flat-spline-revolve.weave` (what the kettle reduced to): a
  revolve whose profile has a flat spline span; the planar annulus it makes is a rational
  spline face whose own triangles cross. One face only, so a separate cause, same symptom.

**Hypothesis.** Both faces are triangulated to the same polyline along their shared section
edge, but each face's interior triangles near the edge are placed independently within the
chord tolerance. Where the two faces meet at a steep dihedral and one of them is concave
along the edge (a bore against a cylinder, a sphere into a cylinder), a triangle of one face
sags across the other face's triangle by up to the chord deviation. The crossings are
reported "by 0 mm": deeper than the self-intersection test's zero, shallower than any
modelling tolerance. Two parts to the fix: refine the triangles that border a section edge
where the faces' dihedral is under 90 degrees (or offset their interior vertices to the
correct side of the other face), and have `validate_mesh` measure crossing depth against the
mesh's chord tolerance at a shared edge, so a crossing of 1e-6 mm at a shared edge is not a
broken mesh while one of 0.02 mm (kettle) still is. The flat spline revolve is a degenerate
surface the mesher folds: recognise it as a plane (or sample it by arc length).

**Acceptance.** The 3 reproducers and the 4 corpus designs build valid and export (their
manifest lines go from known-defect to valid); the 20 sweep points build valid; a mesh check
test that a real crossing of 0.02 mm (kettle before the fix, from its `.brep`) is still
reported. No change to corpus valid count elsewhere; `ploceus bench` 0 regressed (refining
triangles near sections costs meshing time).

## 2. TERMINATE: a blend through a sharp corner between curved faces

**Status (todo/fnd-blends): partly fixed.** (1) Outline rounds refused "a corner of it has
no wall edge" where a boolean split a side at a curved wall's seam: `outline_bevel` joins such
sides back (knob grooves). (2) A curved edge running into a crease between two curved faces is
no longer refused up front when ending on faces: its tool is cut by the crease's far face
(knob chamfer 0728b0b7, organizer ledge 45f321b1, mugs 1c633a16/a2427edc, knob 95dba29b, gear
tips alone). Closed-form volume bounds in `ploceus-eval` `blend_families::knob_*`, `ledge_*`.
Still refused: crease of two earlier rounds (8aee535d). New: two
seqfuzz `fillet outside` meshes cross at such ends (MESH-CROSS, `seqfuzz_known`).
Verified: a third such end (a small boss's top round ending on an overlapping larger boss,
seed 0x9c4d0e16 program 54, refused E0904 before) made a mesh crossing by 5e-4 mm: mesh grid
points within 1e-3 mm of a boundary lay past the end face's cusp slivers. Grid points now stay
a chord tolerance clear of face boundaries (`mesh.rs`): that case and five earlier seqfuzz
known failures pass (`seqfuzz_known`); seqfuzz failed is back to the base counts on two unseen
seeds. The two cases above still cross.

**Counts.** Agent attempts: 10 in 8 sessions (`h-knob`, `h-mug`, `h-edit-organizer`). Sweep:
37 points in 19 designs (`flange` in 5 runs, `x-flange`, `h-edit-enclosure` in 5 runs,
`h-edit-organizer` in 4, `battery_holder`, `h-hook`, `h-mug.1`, `opus1-F/kettle`). Seqfuzz: 84
of the 900 edit builds, in 31 programs. No case offers a fix line that builds (`--verify-fixes`: `-`): the
agent can only drop edges. All E0904.

**Failing stage.** `fillet|chamfer/blend-terminate/sharp-curved-corner` (blend.rs:232, :576),
`blend-terminate/not-built` (blend.rs:1029, "a curved edge that ends where two rounded edges
meet at a sharp corner"), `blend-trace/not-built` (blend.rs:904, "the crease turns back on
itself").

**Reproducers** (all 4-7 lines, reduced from agent attempts):
- `blend-terminate-knob-grooves.weave`: a d35 disc with two d2 grooves cut through its rim,
  `fillet body.top.edges 1`. The top outline turns sharp corners where the disc's cylinder
  meets each groove's cylinder.
- `blend-terminate-knob-chamfer.weave`: grooves right through a disc's rim, a chamfer on the
  bottom edges.
- `blend-terminate-mug-handle.weave`: a rounded-box handle added to a cylinder, fillet on the
  handle's top edges, which meet the cylinder at a sharp corner.
- `blend-trace-mug-handle-crease.weave`: fillet all the handle's edges; the crease between the
  cylinder and the handle's rounded corner turns back on itself.
- `blend-terminate-organizer-ledge.weave`: a rounded-box ledge against a rounded-box body,
  fillet the ledge's top outline (cylinder corner meets the body's plane at a sharp corner).
- `blend-terminate-organizer-cup.weave`: vertical rounds, a rounded cut-out, then the top rim:
  a curved edge ending where two rounded edges meet.

**Hypothesis.** Blends are built as a swept solid tool along an edge chain and combined with
the body. Where the chain turns a sharp corner between two curved side faces there is no
corner piece: the two adjacent rolling-ball surfaces are not intersected with each other and
trimmed (a mitre), and no vertex blend fills the gap, so the operation stops. Production
kernels end each rolling-ball surface explicitly at the corner: intersect the two blends'
surfaces with each other (both convex or both concave), or close the corner with a vertex
blend (setback patch, n-sided fill) when they disagree.

**Acceptance.** Every reproducer above builds valid; the knob grooves fillet's volume lies
between the unfilleted volume and that minus the closed-form round (`(1 - pi/4) r^2` times
the outline length); the 10 agent attempts and 37 sweep points build valid or refuse with a
fix line that builds; seqfuzz on seed 0x7a1a6e04 has no `blend-terminate` or `blend-trace
not-built` refusal left; no rise in fuzz failed%.

## 3. NARROW: a blend wider than the face beside it: no overflow

**Counts.** Agent attempts: 24 in 22 sessions (`h-edit-organizer` in 9 traces,
`h-edit-enclosure`, `h-knob`, `h-hook`, `h-phonestand`, `h-soapdish`, `h-hexkeys`,
`h-edit-bracket`, `o-edit-mug`); fix line builds in 14, no fix in 8, **a fix line that does
not build in 2** (`1d5483f9e5106796` mug arm, `5c19e09cd336a01b` organizer ledge). Sweep: 122
points in 51 designs (fix builds 90, none 31, broken 1: `hb3-opus/h-edit-enclosure
[board_w=20]`). Seqfuzz: 241 of the 900 edit builds, in 106 of 300 programs; in 29 programs a
build 0.01 mm before a flush or meeting transition refuses this way while the transition and
0.01 mm past it build. Beside it, `too-tight` (a round along an edge that turns a corner
tighter than the round: 49 sweep points in 21 designs, fix builds in 44) is a true limit of a
constant-radius round and is not counted here.

**Failing stage.** `fillet|chamfer/blend-size/face-too-narrow` (blend.rs:1568), E0520. Two
messages: "X is only W mm wide there" (the face beside the edge is narrower than the blend)
and "`F` already cut into X at this corner, leaving it only W mm wide" (an earlier round left
a strip: 0.02-0.54 mm in the attempts).

**Reproducers.**
- `overflow-earlier-round-organizer.weave`: vertical rounds of 1, then the ledge top at 1.2:
  the earlier round left the top 0.06 mm wide at the corner.
- `overflow-earlier-round-deck.weave`, `overflow-earlier-round-ledge.weave`: the same with a
  0.04 mm strip and a 0.54 mm strip.
- `overflow-earlier-round-mug-arm.weave`: a 3 mm round on a box arm after a 3 mm round on the
  grip box beside it (0.48 mm left); its fix line ("fillet both sets in one line") does not
  build in the original.
- `narrow-seqfuzz-102.weave` (seqfuzz program 102 at e = 25.49, a block 0.01 mm short of
  flush with the side: "base.top is only 0 mm wide"; valid at e = 25.5) and
  `narrow-seqfuzz-127.weave` (program 127 at e = 4.99, two block tops 0.01 mm apart: valid at
  e = 5). Others: `ploceus seqfuzz --seed 0x7a1a6e04 --n 300`, programs 105, 106, 117.

**Hypothesis.** A constant-radius blend is sized against the face beside the edge and refused
when the ball would roll off that face. Production kernels let the blend overflow: the
rolling ball continues onto the next face (smooth overflow onto an earlier blend's face,
cliff-edge overflow over a sharp edge), and the blend surface is trimmed against what it
rolled onto. Many of these are honest geometric limits for a refusal model without overflow
(the fix line names the largest size that fits, and it builds), but three classes are not:
strips under 0.1 mm left by an earlier round (the user meant the rounds to merge), steps of
0.01 mm next to a flush feature, and fix lines that do not build.

**Acceptance.** First cut, without overflow: every refusal in this family carries a fix line
that builds (`--verify-fixes` gives `builds` for the 2 attempts and 1 sweep point above, so 0
`no`). Then with overflow onto an adjacent blend face: the four `overflow-earlier-round-*`
reproducers build valid, the 29 seqfuzz programs build valid at e = transition - 0.01, and the
attempts with "already cut into" (10) build valid; refusals with "X is only W mm wide" may
stay where the next face also cannot carry the ball, each with a fix that builds.

## 4. TOUCH-BLEND: blend tools that only touch the body or each other

**Status (todo/fnd-blends): rim case fixed.** Cause: the two per-loop tools touch along the
rim's mid-line, so their union is non-manifold. `fullband::band_whole` builds one tool for a
flat face whose two loops are exactly 2s apart with square walls (lines and coaxial arcs):
full round or ridge chamfer, the face eaten. Tests: `ploceus-eval` `blend_families::tray_rim_*`,
`cup_rim_*`. Still refused: dividers flush with the rim (dc1616f5), r = wall boxes (sharp
inner corners, correctly not a band).
Verified: both end faces of one wall rounded in one fillet (a ring's top and bottom) were
each checked alone, so a 1.8 mm ring with r 1 built a lens-shaped ring whose rounds cross
in a crease (valid, but no fillet). Two bands sharing a wall now need parallel faces at
least 2 s apart (`blend_families::ring_rounded_top_and_bottom_*`; at exactly 2 s a torus).

**Counts.** Agent attempts: 7 in 6 sessions (`x-tray`, `h-soapdish`, `h-edit-organizer` x3).
Sweep: 15 points in 10 designs (among them `h-mug`, `h-edit-organizer` x3, `h-soapdish`,
`h-edit-enclosure`). Seqfuzz: 35 of the 900 edit builds
in 25 programs, mostly a hole exactly tangent to a side (`subtract in fillet|chamfer`,
correctly refused: the wall there has zero thickness), and 2 at a block exactly flush with a
side (`union in chamfer`), which should build. Fix builds in 6 of 7 attempts.

**Failing stage.** `union in fillet/zero-thickness/zero-thickness` and `subtract in
fillet|chamfer/...`: the blend's tool solid, combined with the body by `boolean_touching`, only
touches it (or another blend's tool) along an edge or at a point (E0520 "the result would
have zero thickness").

**Reproducers.**
- `blends-meet-tray-rim.weave` (5 lines): a shelled rounded box with 2 mm walls, `fillet
  body.top.edges 1`: the inside and outside rounds on the 2 mm rim meet exactly at its middle.
  The true result is a valid full-round rim (the two quarter rounds share their centre), not
  zero thickness.
- `blends-meet-organizer-cells.weave`, `blends-meet-organizer-point.weave`: rounds whose
  tools touch a cut cell's wall along an edge, and at a point.
- `blends-meet-soapdish.weave`: a 1 mm bottom round on a 1 mm wall: the round really reaches
  the inside face (must-refuse).

**Hypothesis.** Blends are solid tools added to or cut from the body, so two blends that meet
tangentially, or a blend whose surface ends exactly on another face, leave the boolean a
touching contact it rightly refuses as zero thickness. With blends built as surfaces trimmed
into their neighbours, two blends that consume a face meet G1 along a line and the face is
removed (a full round); only a blend that really runs into an opposite face is zero
thickness.

**Acceptance.** `blends-meet-tray-rim.weave` builds valid with the rim's top face gone and the
volume of the shelled box minus `(1 - pi/4) r^2` (r = 1) times the length of each rim edge,
inside and outside, with Pappus' correction for the corner arcs (within 1e-4 relative); `x-tray` attempts build; the two seqfuzz
flush-with-a-side cases build; `blends-meet-soapdish.weave` and the 21 tangent-hole seqfuzz
cases still refuse as zero thickness, each with a fix that builds.

## 5. JUNCTION: blends meeting at a vertex: post-hoc junction check

**Counts.** Corpus: `runs/b6/h-edit-organizer` (must-refuse E0520). Agent attempts: 6 in 5
sessions (`h-edit-organizer` x5, `h-hook`). Sweep: 19 points in 12 designs: tool-step 5
(`o-headphones` x2, `o-edit-mug`, `h-drawerpull`, `sail`), fillets eat a face 14 (`h-mug` x4,
`h-soapdish` x2, `o-edit-mug`, `reader`, `puck`; fix builds in all 14). Seqfuzz: 57 of the 900 edit
builds in 21 programs (tool-step for fillets and chamfers, zero-thickness 3).

**Failing stage.** `fillet|chamfer/junction-check/{tool-step, reaches-outside,
zero-thickness}` (junction.rs:120, :128, :157): after the blend is built, a surviving tool
face (`tool*`), a result reaching outside the part, or a face eaten whole is found and the
blend refused (E0904 or E0520).

**Reproducers.**
- `junction-reaches-outside-organizer.weave`: a rounded-box ledge on a rounded-box body,
  `fillet ledge.top.edges 1`: two edges meet where an outside and an inside round meet.
- `junction-tool-step-hook.weave`: a root fillet, then the saddle fillet where the arm meets
  the lip: a round's edge stops short and leaves a step.
- The corpus `h-edit-organizer` (fillets of 1.5 on edges 2 mm apart: zero thickness, correct).

**Hypothesis.** Blends are made one solid tool per edge and joined; at a vertex where a convex
and a concave edge meet, or where an earlier round ends, the tools overlap or leave a step,
and the junction check finds it after the fact. The production answer is the same corner
treatment as TERMINATE: setback vertex blends at mixed vertices and explicit termination of
a blend against an earlier one, so there is nothing to check after.

**Acceptance.** The two reproducers build valid; the 6 attempts and 5 tool-step sweep points
build valid; the 14 eat-a-face sweep points and the corpus organizer keep refusing with a fix
that builds (true zero thickness); seqfuzz on seed 0x7a1a6e04 has no `tool-step` refusal.

## 6. NEAR-TANGENT booleans: near-tangent curved faces make an invalid body

**Counts.** Sweep: `nb12/n-vibe-feeder [tray_d=96 post_h=43]` (E0598, invalid). Seqfuzz: the
only seqfuzz failure, seq 11 at e = 20.99 (unexplained E0520 "boolean produced an invalid
body"). Fuzz: the `near` family's NURBS-form failures (F2) and splines 205 (F5) are the same
kind.

**Failing stage.** Feeder: `union`, then the evaluator's validity check after `posts`: faces
`tray.top` and `posts.side` pass through each other by 0.1 mm. Seq 11: `subtract/validate/
invalid-body`, 6 edges with one coedge.

**Reproducers.**
- `near-tangent-feeder-posts.weave`: d8 posts on the floor of a pocket of radius 42, centred
  at radius 37.99: each post is 0.01 mm inside the pocket's wall.
- `near-tangent-seq11-hole.weave`: a d3 hole through a rounded box (r4 corners, top fillet
  0.8) whose side is 0.01 mm from the box's side and which crosses the corner cylinder.

**Hypothesis.** Two cylinders nearly internally tangent (gap 0.01 mm, a thousand times the
tolerance) intersect in two long, nearly coincident section curves. The marcher and the
sub-face split treat them with the global `TOL`, and the thin strip between them is either
merged wrongly (feeder: a face left crossing another) or lost (seq 11: open edges). This is
the tolerant-modelling direction: the edge tolerances the sections carry, and a split that
keeps a strip as long as it is wider than both edges' tolerances.

**Acceptance.** Both reproducers build valid (or refuse precisely as a sliver under the
tolerance with a fix, never invalid or unexplained); feeder at every sweep point valid;
seqfuzz seed 0x7a1a6e04 has 0 failures; closed-form volume for the feeder reproducer
(tray minus pocket plus two posts that stand clear of the pocket wall: `pi (48^2 x 2 - 42^2 x 1
+ 2 x 4^2 x 2) = 2908 pi = 9135.75 mm^3`, to 1e-6 relative).

## 7. MESH-OPEN: holes in the tessellation of trimmed blend and spline faces

**Counts.** Sweep: 4 failed points in 3 designs (`hb2-opus/h-knob` 1, `opus2-F/napkin`,
`opus2-G/napkin` 2). B-rep valid; the mesh has edges with a triangle on one side only, and
for the knob also triangles facing the wrong way.

**Reproducers.**
- `mesh-open-knob-pointer.weave`: a cylinder, top round 2, a slot cut through the round.
- `mesh-open-napkin.weave`: a short cylinder lying on its side, a box cut off its bottom,
  `fillet outside 1`.
- `mesh-open-spline-fairing.weave`: an extruded spline outline intersected with a slanted
  polygon (what the ray reduced to).

**Hypothesis.** The torus (or spline) face is trimmed by a plane through it; the trimmed
face's boundary in UV is sampled with a different number of points than the neighbouring
face's copy of the same edge, so their triangles do not share vertices along it. A shared,
once-per-edge discretisation used by both faces closes it.

**Acceptance.** The three reproducers and the 4 sweep points build valid and export; mesh
tests on the reproducers' `.brep` dumps (`ploceus explain` writes them) assert
`validate_mesh` is clean.

## 8. HANDLE-TOUCH: zero thickness where a revolved handle meets a cylinder

**Counts.** Sweep: 11 points in 7 designs (`v16-mug`, `v17-full/mug`, `v18-reg/mug`,
`x7/x-mug`, `hb1-opus/h-mug`, `hb1-opus/h-funnel`, `n-bike-box`); attempts: 1
(`o-edit-mug`). No fix line to verify ("move one so they overlap").

**Failing stage.** `union/zero-thickness/zero-thickness` on a torus face (E0520).

**Reproducers.** `touch-mug-handle-sweep.weave` (`v16-mug` at bar_d=14 reduced: a revolved
rounded-rectangle handle whose corner radius is nearly half its height, at the cup's
radius), `touch-mug-handle-attempt.weave`.

**What is known.** The reduced handle's section is a D: its two top corners have radius 7 on
a 14 mm wide section, so both arcs share one centre and the handle's top is two torus faces
meeting G1 along a circle. The reported point (39.845, -3.514, 62.876) lies on both the cup's
cylinder (radius 40.000) and the handle's torus face `round(4)` (R 19, r 7), and the two
surfaces' normals there are 92.6 degrees apart (cylinder (0.996, -0.088, 0), torus (-0.090,
-0.502, -0.860)): they cross, they do not touch. So the refusal is most likely false.

**Hypothesis.** A false touch: the revolved section has corner
arcs meeting with a zero-length straight between them, so the handle is made of torus faces
meeting G1 along circles, and the zero-thickness test reads a section that passes near the
smooth seam (or the section's own closest approach of two branches) as two solids touching
along an edge. First step: replay the fixture `ploceus explain` writes and print the section
branches near the point.

**Acceptance.** For each of the 11 points: valid, or a refusal whose reported gap is a true
touch (distance under the tolerance, checked by the measurement above) with a fix that names
the overlap to add.

## 9. SHELL-ROUND: shell walls as thick as a rounded edge

**Counts.** Sweep: 18 points in 9 designs (`h-mug` in 3 runs, `h-planter`, `h-funnel`,
`h-pencilcup`, `cup` x2, `shelllid`). No kernel record (the evaluator refuses before the
offset: "the inside would need a sharp corner there, which shell does not make yet").

**Hypothesis.** An inward offset of a round of radius r by t >= r degenerates (the offset
surface collapses to its axis or turns inside out); the shell needs to replace it by the sharp
intersection of the neighbouring offsets. Known-unsupported, honest.

**Acceptance.** The 18 sweep points build valid shells whose inner corner is sharp where
t >= r, with volume = outer - inner by closed form for the cylinder cases (`cup`).

## 10. REBUILD-FACE: a hole lies outside every boundary

**Counts.** Sweep: `nb23/n-vibe-lamp` 2 points. Seqfuzz: 1 program (3 builds). Fuzz: `round`
case 222 of seed 0x7a1a6e01 (torus against torus) under `swap` and `scale` (5 failures; the
base form builds).

**Failing stage.** `subtract/build-subfaces/rebuild-face` (boolean.rs): a section loop that
should split the face is placed outside every boundary of it.

**Reproducer.** `rebuild-face-lamp.weave` (6 lines): a disc, a tube collar on it, `shell
body.bottom 4`, a d1 hole through the side at one place. The hole meets the shelled ceiling
where it meets the collar's inner wall: two section curves almost tangent.

**Found (2026-12-29).** The hole was never at fault: `shell 4` on a 1 mm disc came out 3 mm outside
the part. It is refused now (`offset.rs`, `sticks_out`), with a size that builds. What follows was
written before that.

**Hypothesis.** Two section curves that touch tangentially (the hole's cylinder against both
the ceiling plane and the collar's cylinder at nearly the same point) are classified
inside/outside the face by a point test at the global tolerance; the loop that sits within
1e-5 of the boundary lands on the wrong side. Classification by the loop's topology (which
boundary edges it was split from), not a sampled point, fixes it.

**Acceptance.** The reproducer and the two lamp sweep points build valid with volume equal to
the unholed part minus the hole's closed-form volume (to 1e-6 relative); `fuzz_nightly --seed
0x7a1a6e01 --case round:222` builds in every relation.

## 11. CUSP: fillet across a tangent closing gap: no fix

**Counts.** Attempts: 2 sessions (`h-edit-organizer`). Sweep: `o-doorstop` 1 point.

**Stage.** `fillet/blend-size/cusp` (junction.rs:157). Reproducer:
`cusp-organizer.weave`: a box added beside a rounded box's corner, fillet every edge: two
edges where the faces meet tangent with a gap that closes to nothing.

**Assessment.** Correct refusal (no ball fits into a cusp), but the agent gets no fix line.
**Acceptance:** each case's digest has a fix line that builds (leave the cusp edges out:
`edges(...)` without them), verified by `--verify-fixes`.

## 12. SLOW: designs over the heavy limit

25 corpus designs build in more than 3 s (remote machine, about 2x this laptop):
`or-mistral-5-flash/n-bike-box` 70 s, `nb5/n-vent-mount` 39 s, `nb4/n-vibe-lamp` 38 s,
`nb23/n-vibe-lamp` 32 s, `mf-desk.1` 9.6 s, `nb3/n-vibe-lamp` 9.5 s, `n-fan-duct` 6-7 s,
`n-vibe-headphone`, `kettle`, `diamond_knurl_knob` (6-13.5 s in the sweep), ... (full list in
the corpus run). `fillet outside` also changes result with machine load (sweep point
`nb21/n-junk-phone-edit [h=90]` refused "no outside edge could be rounded" on the remote and
built valid here). **Acceptance:** each under 3 s on this laptop, `ploceus bench` 0 regressed,
and `fillet outside` gives the same result whatever the load (budget by work done, not by
the clock).

## 13. PARSE-NOFIX: parse errors with no fix line

6 attempts in 3 sessions (`h-mug`, `e-bracket-slot`, `h-edit-bracket.2`) are "unexplained":
E0101 "expected `}` to close the coordinates, found `rib`" and "expected a value, found `,`"
come with no fix line. **Acceptance:** each E0101 message has a fix line (what to write
there), and `ploceus cluster corpus/attempts` lists no failed attempt.

---

## Kernel fuzz

Three unseen seeds, 100000 operations each (`--ops 100000`, 3030 cases per family over all 11
families: pairs, round, loft, near, splines, loftloft and the workload families fillet,
junction, seqblend, interrupted, shell), on the second machine:

- **0x7a1a6e01 with every metamorphic relation** (swap, rigid, scale, self, nurbs, threads,
  cache, order; 60 min). Records: `target/tri/f1/records.tsv` (4366 records, 818 signatures),
  findings `inv.tsv` (24176 findings, 1377 signatures). Not committed (13 MB); rerun with the
  command below.
- **0x7a1a6e02 and 0x7a1a6e03 plain** (`--relations none`): the relations make a run about six
  times as long (60 min against 9.3), so two seeds give the base-case rates and one gives the relations.

    cargo build --release -p ploceus-kernel --example fuzz_nightly
    target/release/examples/fuzz_nightly --ops 100000 --seed 0x7a1a6e01 --investigate inv.tsv --out records.tsv
    target/release/examples/fuzz_nightly --seed 0x7a1a6e01 --case seqblend:61 [--relations nurbs]   # one case

Base-case rates, per family (each operation counted on its own: a boolean case is 3):

| family | refused% 0x..01 / 02 / 03 | failed% 0x..01 / 02 / 03 | failed cases (3 seeds) | hung |
|---|---|---|---|---|
| fillet | 37.36 / 39.41 / 38.32 | 0.000 / 0.000 / 0.000 | 0 | 0 |
| interrupted | 10.23 / 10.33 / 10.23 | 0.033 / 0.000 / 0.000 | 1 | 0 |
| junction | 25.17 / 24.96 / 25.76 | 0.000 / 0.000 / 0.033 | 1 | 0 |
| loft | 0.00 / 0.10 / 0.03 | 0.165 / 0.099 / 0.066 | 10 | 0 |
| loftloft | 0.50 / 0.17 / 0.53 | 0.165 / 0.330 / 0.396 | 27 | 0 |
| near | 0.03 / 0.00 / 0.00 | 0.000 / 0.000 / 0.000 | 0 | 0 |
| pairs | 0.00 / 0.00 / 0.00 | 0.000 / 0.000 / 0.000 | 0 | 0 |
| round | 0.10 / 0.03 / 0.17 | 0.033 / 0.165 / 0.099 | 9 | 0 |
| seqblend | 19.88 / 18.46 / 19.01 | 0.442 / 0.512 / 0.710 | 49 | 0 |
| shell | 24.32 / 22.01 / 24.85 | 0.000 / 0.000 / 0.000 | 0 | 0 |
| splines | 0.10 / 0.13 / 0.07 | 0.264 / 0.165 / 0.099 | 15 | 1 |
| **all operations** | 5.18 / 5.05 / 5.25 | 0.059 / 0.086 / 0.082 | 112 cases (158 of 208797 operations) | 1 |

No crash in any seed. One hang: `splines` case 1469 of seed 0x7a1a6e02 ran past the 30 s cap
with 8 cases at once on the second machine; alone on this laptop it takes 10.3 s (a ball
against a torus, both as splines) and builds: a speed defect, not a loop.

The blend and shell families size each case at 0.3-2 times the material it has, so most of
their refusals are expected; what matters there is the refusals below 1 (by case class, seed
0x7a1a6e01): `junction degree 4` and `4 mixed` 577 of 582 refused, degree 5-7 all 99 refused,
`degree 3 mixed` 7.7%; `seqblend verticals then top` 28.7% (and all 13 seqblend failures);
`shell loft` 40% refused below 0.85 of its limit and 93.5% at 0.85-0.99; `interrupted boss`
26.3%; `fillet =1` (exactly at the limit) 11.7%.

### F1. NURBS-BLEND: blends on exact-NURBS bodies fail where the analytic body refuses

**Counts (seed 0x7a1a6e01, relation `nurbs`).** 252 failed blends "could not rebuild face
r.tool1: edges cross without a shared vertex" (seqblend 164, fillet 88), 25 "a blend's tool edge
does not lie on its spline surface (kernel bug)", 18 "could not build the chamfer tool: edge
strays", 8 "mesh volume far from exact". In each, the analytic form refuses precisely ("the
edge turns round a corner of radius 2.5 mm, tighter than the fillet"). Known
(`metamorphic_known::known_spline_form_blends`).

**Reproducer.** `fuzz_nightly --seed 0x7a1a6e01 --case seqblend:11 --relations nurbs` (block,
fillet 3 on the verticals then 3 on the top: the analytic form refuses, the NURBS form fails);
`--case fillet:339` (tool edge off its spline surface).

**Hypothesis.** The size checks (`blend-size`: too tight, face too narrow) read the radius of
analytic faces; on a spline face they see no radius, let an oversized round through, and the
tool self-intersects. Checks from the spline's own curvature (principal curvatures sampled
along the edge, as for the shell's "it bends at radius r") give the same refusal.
**Acceptance:** 0 `nurbs` failures in these four signatures on seed 0x7a1a6e01; each case
refuses with the analytic form's kind and a fix.

### F2. NURBS-COINCIDENT: coincident spline faces are not recognised

**Counts.** 5648 `nurbs asymmetric` findings, mostly "cannot intersect a.bottom with b.bottom:
a spline surface meets a spline surface off their common axis" in pairs, loft and near (the
analytic form builds). Plus the near family's NURBS failures: 137 "boolean produced an invalid
body", 102 "could not decide whether a face is inside the other body", 22 "solid against
empty" (`differs`: a wrong result), 17 meshes not watertight. Known in part
(`known_spline_form_near`).

**Reproducer.** `--case pairs:8 --relations nurbs` (two boxes sharing their bottom plane, as
NURBS); `--case near:23`, `near:3`, `near:279` (invalid body, undecided face, solid against
empty).

**Hypothesis.** Coplanar and coincident analytic faces are found by comparing plane equations;
the same faces as splines go to the spline-spline marcher, which finds no transversal
crossing. A spline surface that is exactly a plane (or cylinder, cone) should be recognised
as one on import and when made (canonical form: control points coplanar within the
tolerance), and coincidence of two general spline patches tested by sampling one against the
other within both faces' tolerances. Real-world reach: STEP imports carry planes and
cylinders as B-splines. **Acceptance:** `nurbs` relation on seed 0x7a1a6e01: 0 asymmetric of
the "off their common axis" kind for pairs and loft, 0 failed and 0 differs in near.

### F3. SEQBLEND-NEAR-EQUAL: a second round just under the first makes an invalid body

**Counts.** All 49 seqblend base failures over the three seeds (13, 15, 21; failed, not
refused): a block,
round r on the verticals, then on the top at 0.99 r, shrunk to a subset of the top edges:
"boolean produced an invalid body: edge ... used by 1 coedges". Also 7 `rigid` and 5 `rigid`
face-rebuild failures in the same family. Known
(`metamorphic_known::known_sequential_fillet_just_under_the_first`). The real-world relative of
NARROW (an earlier round leaving a strip).

**Reproducer.** `fuzz_nightly --seed 0x7a1a6e01 --case seqblend:61` (block 10 x 12.5 x 15,
fillet 3 on verticals then 2.97 on 2 of the top edges), `seqblend:544`.

**Hypothesis.** The second round's tool meets the first round's torus-ended corners within a
0.03 mm strip; the boolean splits that strip at the global tolerance and drops an edge.
**Acceptance:** the 49 cases build valid or refuse with a fix (0 failed in seqblend on all
three seeds).

**Status (todo/fnd-blends): fixed.** Cause found at body - tool: point_inside classified
base.bottom inside the tool. The corner's round is a spindle torus (major radius r1 - r2 =
0.01-0.03 mm, minor ~3): a ray crosses the torus and its inner lemon about 2R apart, under the
ray-torus root grid's step (0.05 minor), so the two sign changes of the quartic cancelled in one
step and both roots were lost, flipping the parity. `intersect::torus_ray` now solves the two
factors (w - 2R rho)(w + 2R rho) separately (the lemon only when R < r). Seqblend failed: 7 -> 0
(seed 0x7b1e0d01), 13 -> 0 (0x7b1e0d02); the known test is now a regression test
(`metamorphic_known::sequential_fillet_just_under_the_first`), with
`ploceus-kernel` `blend_families::` (closed-form ray roots, volumes monotone to the ball corner).

### F4. JUNCTION-RIGID: corner results that depend on placement

**Counts.** 43 `rigid differs` (both forms valid, volumes apart) and 39 + 4 `rigid failed` in
the junction family. Known (`known_rigid_move_failures`).

**Reproducer.** `--case junction:136 --relations rigid`.

**Hypothesis.** Which corner treatment a junction gets (and the order edges are blended in)
is decided by comparisons of world coordinates or by edge order, not by invariant geometry, so
a rotated part takes another path. **Acceptance:** 0 rigid differs and failed in junction.

**Status (branch `kernel-refusals`): fixed.** `blend::corner_split` rounded the upright edge of a
corner of three first, so a part that leans rounded another one: a step, and a second way of
making the corner 0.327 r^3 apart. It takes the odd one out now (the one inside edge between two
outside ones, or the other way round), which does not turn with the part. 1500 junction cases of
seed 0x7a1a6e01 under `rigid`: 0 differ, 0 failed. Tested by
`metamorphic_known::placement_scale_order_and_form_do_not_matter`.

### F5. SPLINE-BOOLEAN base failures

**Counts (base cases, three seeds).** 63 failed cases outside seqblend: loftloft 27 (meshes
not watertight 15, invalid bodies 7, "edge does not lie on its surface" 3, "edge strays from
face" 2), splines 15 (invalid bodies from intersections 9, meshes not watertight 3, a loop
winding the wrong way 1, **spline form against analytic twin: volumes 0.3% apart** 2), loft 10,
round 9 (invalid bodies 4, meshes 2, face rebuild, undecided face, mesh volume), interrupted 1,
junction 1.

**Reproducers.** Seed 0x7a1a6e01: `--case splines:205` (union and subtract refuse zero
thickness, intersect makes an invalid body), `loft:485`, `loftloft:283`, `round:647`,
`interrupted:1376`. Seed 0x7a1a6e03: `--case splines:608` (two tori: the spline form's
intersection is 26.695 mm^3, the analytic twin's 26.615: one is wrong), `loftloft:637`,
`round:374`. Seed 0x7a1a6e02: `--case splines:1469` (a ball against a torus as splines, 10 s).

**Hypothesis.** Mostly MESH-OPEN and NEAR-TANGENT at fuzz scale: two blobs grazing (splines
205 refuses zero thickness in two operations and makes an invalid body in the third: the
contact decision is not shared between the three operations), mesh holes on trimmed spline
faces. **Acceptance:** these cases come to valid or a refusal in all three operations;
failed% 0 on loft, loftloft, splines, round, interrupted on the three seeds; splines 608's two
forms agree to 1e-6 relative; no case over 2 s alone.

**Status (branch `kernel-refusals`).** `--ops 23000 --relations none` on the three seeds and two
never used before (0x29dec001, 0x29dec0f7): 7 failed operations of 79924 (0.009%, was 0.076%), in 3
cases, no crash, no hang, none wrong with nothing said. Two that were are fixed:

- `round:647` was measured wrong, not built wrong: a crossing that runs nearly straight up for a
  hundredth of its length was stepped over (`mass::integrate_spectral` halves a part now where it
  misses the edge's own ends and halving makes that fall sharply).
- `splines:608` missed a second overlap of the two rings, smaller than a cell of the grid
  crossings are looked for on (`march::intersect_faces` follows the way down from the grid's
  nearest points now, to overlaps a micron deep). Four defects kept in `nightly_regressions` were
  the same.

What is left ends in an error: `round:497` of 0x7a1a6e02 and `round:11` of 0x29dec0f7 (two rings
whose crossing touches a seam at its corner; `splines:335` of 0x3e7a1001 is the same), and
`loftloft:669` of 0x29dec001 (two lofts that nearly graze). Under every relation (seed 0x29dec0f8,
6246 operations) sizes differ by 0.001 mm^3 at most; as free-form faces, near-coincident pairs are
refused or fail with an error where the plain ones build.

### F6. CLASSIFY-DISAGREE: sub-faces of one patch classified differently

**Counts.** 540 classification disagreements on seed 0x7a1a6e01 with the relations on, 0 on
the plain seeds 0x7a1a6e02 and 0x7a1a6e03, so they come from the variants (mostly the NURBS
form) (`PLOCEUS_CLASSIFY_CHECK`: two
clearly decided members of one patch of sub-faces, joined across edges that do not touch the
other body, disagree: a face split lost a section upstream). Not a failure by itself (the
flood fill settles the patch), but each is a section the split missed.

**Acceptance.** Count printed by `fuzz_nightly` falls to 0 on this seed; the cases go into a
regression list.

### F7. Workload refusals below the limit (unsupported geometry)

Junction degree 4 and above (and mixed degree 3): JUNCTION and TERMINATE at fuzz scale. Shell
of a loft: 40% refused below 0.85 of the thickness the loft allows, "the walls are thicker
than body.side curves ... the inside would fold over itself" (the shell reads a curvature
bound for the whole face where only part of it bends that tight). Interrupted boss: zero
thickness at a single point where the boss's side is 0.3 mm in from the tab's side (TOUCH-BLEND
at fuzz scale). **Acceptance:** per class, refused% below 1 x the limit under 5%.

---

## Language refusals agents meet (not kernel)

From the 72 language refusals in the attempts (each has a fix line; listed for the language's
"rarely refused" goal): E0514 face name that does not exist (16 sessions); E0519 a cut placed
on the rim edge of a shelled box, "no wall behind this point" (8 sessions, 13 attempts:
`h-rpi`, `h-sdbox`; the agent wants a notch at the rim, the digest says how); E0538 `toward`
straight out of the face (8 sessions, all `h-edit-organizer`); E0515 the face a feature stands
on (7); E0106, E0108, E0325, E0202, E0205, E0206, E0201 (1-3 each). The seqfuzz generator's
own E0532 (183 builds: a selection that a later feature removed) and E0519 (65) are generator
noise, not families.

## Tool gaps found while triaging

- `ploceus seqfuzz` reduces a failing program with the first code of its build, not the
  failure's: seq 11's failure (an invalid body) was reduced to an unrelated E0519.
- `ploceus reduce --keep invalid` keeps any broken mesh, so it wanders from "faces pass through
  each other" to "not closed" (ray) or to another face's fold (kettle); a `--keep` regular
  expression cannot see the mesh message (the reduce reads the digest and first refusal), so
  `--keep 'pass through each other'` reports "came to valid".
- `ploceus corpus --discover` walks all of `corpus/`, so it would add `corpus/attempts/` (the
  README's place for captured attempts) as corpus designs.
- No captured attempts existed (`corpus/attempts/` was empty in every eval run kept); the
  reconstruction from traces is described above (script kept with this report as
  `docs/failure-families/attempts_from_traces.py`).
- Sweep points that refuse because `fillet outside` ran out of its clock budget make the
  sweep's results depend on machine load (SLOW above).
- `scripts/check full` on the second machine fails 6 tests that pass on this laptop (run
  alone here, release): `bench_budget` (timing, documented), `debug_tools::bisect_script_...`
  (a missing file), `dev_tools` and `dev_tool` (the Python script tests), `tetmesh::...
  thin_walled_hollow_box...` (a dihedral bound) and `drawing::...a_cylinder_seen_from_the_side`
  (an outline point 4.9966 for 5): platform-dependent results or tests, not this branch.

## Reproducing this triage

```sh
cargo build --release -p ploceus-cli -p ploceus-kernel --example fuzz_nightly
scripts/remote start --fetch target/tri/a -- sh -c 'cargo build --release -p ploceus-cli && target/release/ploceus corpus; target/release/ploceus sweep-all; target/release/ploceus seqfuzz --seed 0x7a1a6e04 --n 300 --reduce 30 --out target/tri/a/seq'
python3 -I docs/failure-families/attempts_from_traces.py agent-eval/runs target/tri/attempts   # then ploceus cluster on it
target/release/ploceus cluster corpus/attempts
for f in docs/failure-families/*.weave; do target/release/ploceus classify $f; done
```
