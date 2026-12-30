# Ploceus: the original design

> Written before the code, on 18 December 2026, and kept for the reasoning behind the language and
> the kernel. Some of it has changed since. "The old app" is the Python version Ploceus replaced;
> its data and benchmark notes (BENCHMARKS.md) are not in this repository.

Status: draft v0.2 (real B-rep kernel), first vertical slice built · 2026-12-18 · Scope: the CAD language, its engine, and the renderer. Simulation and research tools come later.

## TL;DR

The old app is slow for three reasons, in this order:

1. **The LLM writes too much code, and writes it more than once.** On new designs about 85% of turn time is the model generating output, and 40–50% of cost is output tokens (BENCHMARKS.md, round 7). The PCB enclosure takes 4,327 tokens of build123d Python. In the same 22 designs the agent wrote 2.7× more code than it kept, and 9.4× on the horn trigger.
2. **The LLM models blind, so it probes.** Of 340 shell commands, 163 (48%) were throwaway Python scripts: measuring photos, checking bounding boxes and distances, doing trig by hand, and testing build123d's conventions. Only 99 (29%) were real builds. It also took 159 rendered screenshots.
3. **The kernel is slow and fragile on exactly the operations LLMs reach for.** 48 commands ended in a Python traceback, and the most common cause was a failed fillet. Heavy parts take 40–86 s to rebuild, and the "round all edges" edit spent ~300 s of 362 s in Python.

The plan is a small, declarative, feature-based language (working name **Ploceus language**, `.weave` files) built around five ideas:

- Every line is one **named feature**.
- Placement is **relational**: "on this face, at these named coordinates". You never write a rotation matrix.
- Faces and edges get **stable semantic names** that come from the feature that made them.
- The engine **answers questions** (measure, distance, section), so the agent doesn't write scripts.
- Every edit returns a **compact text digest** of the geometry and checks, not just "ok".

It runs on an incremental Rust engine with **a real B-rep geometry kernel written from scratch**: exact planes, cylinders, cones, spheres, tori and NURBS, true fillets and STEP export, with meshes only for display. A wgpu renderer runs in the same process, so there are no files, STL parsing or Python startup between an edit and the pixels. The kernel is the biggest risk. The plan narrows it to analytic surfaces first, which covers 13 of the 20 old designs with fillets, and uses the language's placement intent to avoid the coincident-face cases that break booleans in every kernel (§5.2).

First measured result: the PCB enclosure, rewritten in the draft syntax ([examples/pcb_enclosure.weave](../examples/pcb_enclosure.weave)), is **961 tokens vs 4,327** (4.5× smaller) and **60 lines vs 383**.

There are two big bets, and the plan tests both early. The language bet: can today's models write this language correctly from a ~4k-token reference? That is checked in M0 without any engine. The kernel bet: can a from-scratch B-rep kernel be robust? That is built in stages and checked against OpenCascade as an oracle from the first primitive.

---

## 1. What's going wrong: the data

Sources: every saved chat of the old app (22 designs, 37 agent turns, 1,054 tool calls) and its benchmark notes.

### 1.1 Turn-level numbers

| Measure | Value |
|---|---|
| Agent turns analysed | 37 |
| Turn time | median **319 s**, mean 323 s, max 1,227 s |
| Steps (model calls) per turn | median 15.5 |
| Prompt tokens per turn | median ~800k (mostly cached) |
| Small edits on Sol after all optimisations (BENCHMARKS round 6) | 15–61 s, typically 3–9 steps |
| New designs on Sol (round 7) | 84–335 s; **~85% of time is the model**, 40–50% of cost is output tokens |
| Gains from round 7 optimisations | "no measurable difference to cost or time" |

The last row matters. Seven rounds of work made the runtime 2–600× faster in places, but turns stayed slow. The remaining cost is the model writing and re-writing Python, which is a property of the representation.

### 1.2 What the agent spends its tool calls on

| Tool / activity | Count | What it tells us |
|---|---:|---|
| `bash`, total | 340 | |
| · real builds (`python model.py`) | 99 | Only 29% of commands build the model |
| · ad-hoc Python: measure reference photos | 41 | Image measuring has no first-class tool |
| · ad-hoc Python: query built geometry (bbox, faces, distance, volume) | 30 | The model can't ask the geometry questions |
| · ad-hoc Python: hand arithmetic and trig | 16 | Placement math is pushed onto the LLM |
| · ad-hoc Python: probing build123d semantics (`Plane.YZ.x_dir`?) | 9 | API conventions are not obvious |
| · ad-hoc Python: other | 67 | Mostly mixtures of the above |
| `render` + `view_image` + `compare` | 231 | Image round-trips are the main way to check |
| `edit_file` + `write_file` | 288 | 788k characters written for 292k kept (**2.7× churn**; horn trigger 9.4×) |

### 1.3 Why builds fail

48 shell commands ended in a traceback (14% of all commands). By cause:

| Cause | Examples | Share |
|---|---|---|
| Kernel op failed (mostly fillets/chamfers) | "Failed creating a fillet with radius of N", "Fillet algorithm failed for Vertex…", `StdFail_NotDone`, "ND offset failed" | ~1/4 |
| API misuse (wrong kwarg, wrong arity, missing attribute) | `requirement() got an unexpected keyword argument 'tol'`, `fillet() takes N positional arguments`, `'Thread' object has no attribute 'countersunk'` | ~1/5 |
| Topology selection | "Nothing to fillet", "Expected exactly one face, found N", "no feature named 'pinch_bolt_hole' made a face" | ~1/7 |
| Other (paths, empty shapes, closed wires) | | rest |

### 1.4 What the code looks like

- **592 explicit placement calls** (`Pos(...)`, `Rot(...)`, `Plane.*`, `align=`) in ~7,000 lines of design code. The LLM handles every coordinate frame itself.
- In the PCB enclosure the USB-C cutout is written **twice**. The first version is dead code, and a comment explains the fix: *"SlotCenterToCenter lies along X in Plane.XY; Rot(0, 90, 0) maps X->-Z…"*. A one-line intent, "a slot in the −X wall", cost two attempts at frame algebra.
- `parts/horn_trigger.py` starts with a 44-name `from params import (...)` block. It's pure boilerplate, and the model pays output tokens for it on every rewrite.
- The "round all sharp edges" check is an O(edges × faces) Python loop over OpenCascade topology. It took 7–12 s per pass, and the agent ran it repeatedly.

### 1.5 Renderer and pipeline

- The pipeline is: build123d → tessellate → write STL (twice: assembled and print pose) and STEP → file watcher → Electron reads the file → a worker parses the STL → Three.js.
- The agent's own `render` captures the Three.js canvas. One check means one model round-trip with an image (159 renders).
- Every Python command started a new interpreter, and `import build123d` took ~1 s until a forked "warm Python" was added. That fix is Linux-only.
- Most of these costs were already shaved (Rust WASM mesh parser, BVH picking). What's left is structural: geometry crosses a process boundary and a file format before anyone sees it.

### 1.6 Diagnosis

| Root cause | Evidence | Fix lives in |
|---|---|---|
| Verbose, general-purpose code: many output tokens, rewritten often | 85% of time in model; 2.7× churn; 4,327 tokens for an enclosure | **Language** |
| Coordinates and frames left to the LLM | 592 placement calls; duplicate USB cut; 16 trig scripts | **Language** (relational placement) |
| No way to ask the geometry questions | 71+ probe scripts; 159 renders | **Engine** query tool + build digest |
| Large, irregular API surface | API-misuse tracebacks; 88 KB of skills + 20 KB prompt | **Language** (small closed vocabulary) |
| Fragile topology references | "Nothing to fillet", "Expected exactly one face" | **Language** (semantic names) + **kernel** (provenance) |
| Kernel failures abort the whole build | fillet tracebacks → retry loop | **Engine** (partial evaluation, diagnostics) |
| Slow heavy ops, Python overhead, file-based pipeline | 40–86 s rebuilds; 300 s of Python in one edit | **Kernel** + in-process **renderer** |

---

## 2. Outside evidence

| Finding | Source | Implication |
|---|---|---|
| A solver-aided, hierarchical DSL (AIDL) gave LLM designs that were visually competitive with OpenSCAD and *much easier to edit*. Ablations removing constraints or hierarchy hurt. In OpenSCAD the LLM falls back to writing raw vertex coordinates. | Jones et al. 2025, *A Solver-Aided Hierarchical Language for LLM-Driven CAD Design* (CGF) | Relationships plus a solver beat coordinates. Note: AIDL's study is 2D and small (36 prompts). |
| LLM errors in geometric programs are dominated by coordinate-frame and orientation bookkeeping. One agent study attributes ~70% of errors to the compute stage, often from forgotten transforms. Models do poorly on clockwise/counter-clockwise and vertical/horizontal instructions. | CAD-GPT; GeoGramBench (ICLR 2026); spatial-reasoning agent studies | Don't make the model compose rotations. Let it name faces and directions. |
| Frontier models score < 50% on the hardest level of geometric program reasoning, and accuracy falls as procedural code gets more complex. | GeoGramBench | Keep programs short and flat, not deeply procedural. |
| **Building is not succeeding.** Agents built a right-angle gearbox in 96.9% of attempts, but averaged 4.0% on functional checks. | CAD-bench (ICML 2026) | Checks must be part of the language and run on every build, and the agent must see the results. |
| Visual self-critique helps, but modestly: about 7% better point-cloud distance and ~5% higher success. | CADCodeVerify (ICLR 2025) | Images are worth having, but a cheap text digest should come first and images only when needed. |
| A 1.5B model fine-tuned on 1M procedurally generated CadQuery programs beat prior reverse-engineering methods. | CAD-Recode (ICCV 2025) | A small, regular language is easy to generate synthetic training data for. That opens a fine-tuning path later. |
| Edit format changes edit success a lot: 20% → 61% on a laziness benchmark from switching to unified diffs. Search/replace is best for large models in another study. | Aider benchmarks; JetBrains Diff-XYZ | Give the agent an edit protocol that fits the language: address features by name. |
| Zoo built its own language (KCL), geometry engine and Rust/WASM stack for text-to-CAD, with all artifacts as readable code. | Zoo Design Studio | Precedent that a purpose-built language and engine is viable. Study KCL's choices before freezing syntax. |

---

## 3. Design principles

Each principle is tied to the data that motivates it and to how we'll measure it.

| # | Principle | Motivated by | Measured by |
|---|---|---|---|
| P1 | **One named feature per line.** A part is an ordered list of `name = op(...)`. Names are the unit of editing, caching, error reporting, picking and conversation. | 2.7× churn; splitting the lid into named features halved the fillet-edit cost ($0.53 → $0.27) | Edit size in tokens; churn ratio |
| P2 | **Relational placement, never rotation matrices.** `on <face> at {y: 0, z: 12}`, `up_to <face>`, `between(...)`, `align a to b`. Coordinates, when needed, are *named* axes (`{z: …}`), not positional tuples. | 592 `Pos/Rot/Plane` calls; duplicate USB cut; AIDL; spatial-reasoning studies | Zero rotations in example corpus; placement-error rate in evals |
| P3 | **Stable semantic topology names.** Each operation names what it creates (`hole.wall`, `pocket.floor`, `box.side(-x)`, `pattern[3]`). Selectors use names and intent (`body.bottom.edges`, `edges(between: a, b)`), never indices. | "Nothing to fillet", "Expected exactly one face"; `edges_of` errors | Selector-failure rate; selectors survive parameter sweeps |
| P4 | **Small, closed, regular vocabulary.** Every op takes keyword arguments with the same names for the same ideas (`d:`, `h:`, `t:`, `r:`, `depth:`). There is one way to do each thing. The whole reference fits in **≤ 4k tokens** in the system prompt, so no skills are loaded at run time. | API-misuse tracebacks; 9 API probe scripts; 88 KB of skills | Reference size; "unknown argument" error rate |
| P5 | **Intent-level built-ins for common mechanical features:** holes by standard (`hole(M3 countersunk clearance)`), nut traps, bosses, ribs, rims/lips, slots, vents, snap fits, threads. They are derived from the old `features.py`/`standards.py`, which held tested versions. | The old code already needed these, but the LLM rebuilt them by hand (enclosure nut trap: 20 lines of pentagon math) | Lines per design; reuse rate of built-ins |
| P6 | **Checks are language statements** (`check`, `require`, `hardware`). They run on every build and their results are in every reply. | CAD-bench 96.9% built vs 4.0% correct; old `requirement` worked well | Check pass rate on benchmark tasks |
| P7 | **The engine answers questions.** A `query` tool evaluates language expressions against the built model, including `distance(lid.lip, box.cavity)`, `box.posts.top.z`, `mass(box)` and `section(box, x: 0)` (returned as polyline text). | 71+ probe scripts; volume measured a dozen times at 1–3 s each | Probe scripts per design → 0 |
| P8 | **Every edit returns a text digest:** what rebuilt, bounding boxes, key dimensions per feature, changed faces, checks, warnings. Images are opt-in. | 159 renders; CADCodeVerify's modest gains from images | Renders per turn; steps per turn |
| P9 | **Never crash the whole build.** A failing feature reports a located diagnostic with a concrete fix (`max feasible fillet here is 1.7 mm`), the rest of the model still builds and renders, and the failing feature is shown highlighted. | 48 tracebacks; fillet failures as top cause; `error_hints.py` helped | Turns that need more than one fix-up build |
| P10 | **Static, analysable programs.** No imports, no arbitrary loops or I/O. `repeat`/patterns and `for` over finite lists only, plus user-defined `component`s. The dependency graph is known before evaluation, so incremental rebuilds are exact. | The old hasher tracked source, imports, data files and parameter reads, and still had a stale-part bug | Rebuild time after edits; zero stale-cache bugs |
| P11 | **Familiar surface syntax.** `name = call(args, key: value)`, `{}` blocks, `//` comments, `a..b` ranges. These are shapes models know from Python, Rust, Swift and KCL. New ideas go in *semantics*, not sigils. A canonical formatter normalises whatever the model writes. | Models do best in-distribution; DSL reference must be learned in-context | Parse-error rate on first attempt |
| P12 | **Units are types.** Lengths, angles, counts and areas are checked at compile time. Default unit is mm, and other units are written literally (`1/4 in`, `30 deg`). | `requirement` argument mistakes crashed 2 of 4 new designs (BENCHMARKS round 7) | Unit errors caught before evaluation |

---

## 4. The language (draft v0.1)

### 4.1 Shape of a file

```text
design <name> "<title>"

param <name> = <value> [in <lo>..<hi>] [@<source>] ["doc"]   // tunable, shown in Parameters panel
let   <name> = <expr>                                        // derived value

part <name> [bought | reference] [material X] [made: machined] [print: …] {
  <feature> = <op>(…) [placement] [modifiers]                // one feature per line
}

component <name>(<params>) { … }                             // user-defined feature, reusable
catalog <name> "Title" @"source" { fields, sizes, features } // a component bought in sizes

assembly { <part> [on <face>] [align <a> to <b>] [joint <kind>(…)] }

hardware <spec> x<n> at <ref> [nut: <ref>] ["note"]
check    <predicate>                                         // geometry checks
require  <expr> <op> <value> [@source]                       // design-intent checks
```

### 4.2 Features: one grammar for everything

```text
name = [add | cut | intersect] <shape>  [on <face> | in <feature>]  [at <where>]  [extent]  [repeat …]
name = fillet | chamfer <edges> <size>
name = shell <body> t: <t> [open: <faces>]
```

- The first feature of a part creates its body. Later `add`/`cut`/`intersect` features change it in order.
- **`on <face>`** sets the local frame: origin on the face, +normal points out of the material, and the shape is built "up" from the face. This replaces `Pos(...) * Rot(...) * Plane.XZ * …`.
- **`at`** accepts a named point (`pcb.mount`), a pattern (`corners(w, h)`, `grid(…)`, `circle(n, r)`), or named coordinates (`{x: 3, z: 12}` in part space, projected onto the face).
- **Extent** keywords say how deep or tall: `depth: 5`, `through`, `through wall`, `up_to <face>`, `h: 10`.
- **`repeat`** patterns a feature: `repeat x(7, pitch: 6)`, `repeat circle(6)`, `mirror yz`.

### 4.3 Topology names (P3)

Every face and edge carries a **provenance tag**: *(part, feature, role, index)*. Roles come from the operation:

| Op | Faces it names |
|---|---|
| `box`, `block`, `plate` | `top`, `bottom`, `side(±x/±y)` |
| `cylinder`, `tube` | `top`, `bottom`, `side`; `tube.bore` |
| `pocket` | `floor`, `walls`, `rim` (edge loop) |
| `hole` | `wall`, `floor`, `entry` (edge), `cbore`, `csink` |
| `slot` | `walls`, `ends`, `floor` |
| `pattern` / `repeat` | adds `[i]` to whatever the feature names |

Booleans keep tags (§5.2.5). A face split in two keeps one tag with two fragments. Selectors read like intent: `body.bottom.edges`, `edges(between: bosses, cavity.walls)`, `edges(of: vents, convex)`, `faces(created_by: usb)`, with filters like `.where(length > 5)`. A parameter change that alters topology leaves names unchanged. If a name no longer resolves, the diagnostic says which feature stopped producing it.

The same tags drive **picking in the viewer**. When the user clicks a face, the agent receives `box.posts[2].top`: a name it can paste straight into code.

### 4.4 Example and measured size

[examples/pcb_enclosure.weave](../examples/pcb_enclosure.weave) is the benchmarked PCB enclosure (box, lid, bought PCB, assembly, hardware, checks). Comments are stripped from both before counting.

| | build123d Python (old) | Ploceus language (draft) | Ratio |
|---|---:|---:|---:|
| Files | 5 | 1 | |
| Non-blank code lines | 383 | 60 | 6.4× |
| Characters | 13,380 | 3,041 | 4.4× |
| Lexical tokens (approx. LLM tokens) | 4,327 | 961 | **4.5×** |
| Placement / frame calls (`Pos`, `Rot`, `Plane.*`, `align=`) | 45 | 0 | |

**Caveats.** Part of the gain comes from richer built-ins (`nut_trap`, `rim`, pointed `slot` ends) that a Python library could also offer. The draft has not been executed yet. The token count is a regex approximation, not a BPE tokenizer. Milestone M0 replaces this estimate with real numbers across the 8 benchmark prompts.

### 4.5 Errors (P9)

```text
error[E0207] box.nuts: nut_trap(M3) does not fit inside bosses
  --> pcb_enclosure.weave:44:19
   |  nuts = cut nut_trap(M3, side_load: inward, roof: printable) in bosses at {depth: 8 from bosses.top}
   |            ^^^^^^^^^^^ M3 trap needs 9.6 mm with 1.2 mm walls; boss is 9.2 mm
   = fix: set boss >= 9.6, or nut_trap(M3, …, wall: 0.9)
   = built 11/12 features; box.nuts skipped and shown in red
```

```text
warning[W0310] box.foot: chamfer 0.6 too large on 2 of 8 edges (max 0.45 near box.usb)
   = applied 0.45 on those 2 edges; write `chamfer … 0.6 exact` to make this an error
```

### 4.6 What the agent sees after every edit (P8)

```text
built pcb_enclosure in 38 ms · rebuilt: box.vents, lid (2 of 19 features)
box  80.0 × 79.2 × 32.4 mm · 41.7 cm³ · 1 solid · valid
  vents   7 slots × 2 walls · pitch 6.0 · z 10.9..27.9
lid  80.0 × 79.2 × 5.6 mm · 18.9 cm³ · 1 solid · valid
changed faces: box.vents.walls (+28 −28)
checks 9/9 ✓   requires 2/2 ✓   warnings 0
```

This replaces most of the old "build → render → look → write probe script" loops with one line of text, about 120 tokens.

### 4.7 Agent tools

| Tool | What it does | Replaces |
|---|---|---|
| `edit(patches)` | Patches addressed by feature: `set lid.lip.h = 3`, `replace box.usb = …`, `insert after box.posts: ribs = …`, `delete box.foot`, `set param boss = 9.6`. Whole-file write for new designs. Auto-evaluates, formats and returns the digest. | edit_file + bash build + (often) render: 3 round-trips → 1 |
| `query(exprs)` | Evaluates expressions on the built model: distances, positions, mass, wall thickness, sections as polyline text, "which features touch this face". | 71+ ad-hoc probe scripts |
| `view(…)` | Renders labelled views (feature names drawn on the image), sections, a focus region, or a comparison with a reference photo. Uses the same renderer, headless, in milliseconds. | render, compare |
| `measure_image(…)` | First-class tool for scale and dimension extraction from reference photos and drawings. | 41 OpenCV probe scripts |

The system prompt carries the whole language reference (≤ 4k tokens) plus 3–5 short example designs. No skill loading.

## Progress (2026-12-18)

The vertical slice runs end to end: `.weave` source → parser and checker → evaluator → exact B-rep kernel → digest, STL and a preview PNG. A second round of work, guided by agent tests (agent-eval/FINDINGS.md), grew the kernel and language as below.

| Piece | State |
|---|---|
| Language | Lexer, parser with error recovery (one build reports every syntax error), name resolution with "did you mean" (also by role: `body.side` on a tube → `body.outside`), units as types (`mm cm m inch deg rad mm2 mm3`; bare numbers take the unit their use expects; `d * tan(a)` stays a length). |
| Kernel: surfaces | Exact B-rep on plane, cylinder, cone, sphere and torus faces. Extrusions and revolves of line/arc profiles (arcs reaching the axis make sphere faces; full-turn domes are built as 120° sectors). |
| Kernel: booleans | Union, subtract, intersect, General-Fuse style: closed-form intersections where they exist, exact **section curves** (a quadric or torus against a cylinder or cone, and a plane against a torus, parameterised by angle: cross-drilled holes, slanted cuts, Steinmetz solids, flats across cones, mug handles, flat faces across fillet corners), shared vertices and edges, faces rebuilt in (u, v) with tangent-aware tracing (curvature, and short chords where a curve's parameter is singular), coplanar faces merged. Fuzzed: 1000 random pairs and 1000 chain steps, 1 known failure each (tangent stacks). |
| Kernel: blends | Fillets and chamfers on straight edges between planes and on round edges where a plane meets a round face square-on. Chains, mitred corners in all four combinations (outline of a box; rim of a rectangular hole; foot of a rectangular boss; floor of a sharp pocket), rolling-ball corners where three filleted edges meet (a soap bar), staged blends through earlier round corners. |
| Kernel: offsets | Exact face offsets keeping topology (planes move, round faces change radius) and **shell**: open faces, closed hollows, inside faces named after the outside ones plus `floor`/`ceiling` by look, sharp inside corners where the walls are thicker than an upright rounding. Refused with a reason when the topology would change otherwise (details thinner than the walls). |
| Evaluator | Shapes `box block plate rounded_box rounded_plate cylinder tube slot hole pocket cone polygon revolve sphere dome gear hex` (involute spur gears; `hex(M3 nut)` traps; D-flat bores `hole(d: 6, flat: 4.5)`; pockets follow any straight-sided outline); clauses `on` `at` `up_to` `through` `through wall` `spin` `tilt … toward` `along`; features on round faces (`on shaft.side at {angle: 90, z: 10}`, `around(n)`); point sets `corners row grid circle around`; `fillet`, `chamfer`, `shell`. Partial evaluation: a failing feature is reported where it is written and skipped, and everything else still builds. Checks: `single_solid`, `fits_bed` and comparisons. Parts are placed where they are assembled, and a part's first feature can stand on another part's face (`ph = box(…) on stand.slot.floor`); `reference` parts stand in for bought objects, with named connectors to place openings from (`at board.usb`). Faces can be named by the way they face (`ledge.facing(+z)`). Warnings for parts that overlap (with where and how much), features with no placement, `at` points off their face; the digest notes blind cuts that break out through another face, and gives each part's separate solids, sealed hollows and holes through; each feature's volume change and where it landed; where each screw first bites and whether a driver reaches it; which parts touch, where and how often, and the gap between near ones; outside edges left sharp next to rounds; and what the build did not check. |
| CLI | `ploceus check`, `ploceus build [--stl dir] [--step file] [--3mf file] [--dxf dir] [--json]`, `ploceus drawing out.svg [--png]`, `ploceus render out.png` (a labelled 2x2 sheet: iso, front, right, top with mm grids; `--view`, `--section x=…`, `--highlight feature`, `--part`, `--apart`; parts drawn assembled in their own colours), `ploceus probe x,y,z …` (inside, outside or on the surface). CPU preview; the wgpu renderer is still to come. |
| Agent results | 34 graded tasks (tiers 1–3: plates to shells, cross holes, tilted features, ball corners, domes, gears, funnels, a mug with a handle): **34/34 pass, every one on the first build**, about $0.04 a task on Sonnet at medium effort. A harder set of 18 (15 loose one-liners such as "a soap dish" or "a knob for a 6 mm D-shaft", 3 multi-step edit sessions), graded by generic checks plus an Opus judge that renders, cuts open and probes: from 12/18 (Sonnet) and 17/18 (Opus) to 32/36 and 18/18, by having the agent list requirements, render, look and check, and by fixing the tool causes the transcripts showed. Then a round of small batches with interviews of every agent (findings 48–85): **18/18 on both Sonnet and Opus without a review step**, the never-tuned held-out set 5/8 → 6/8 on Sonnet. |
| Architecture round | Intent-level operations where the agent used to do the kernel's work: `fillet outside 2` rounds every sharp outside edge it has room for (order found by the kernel, smaller where walls are thin, the rest listed with why). **Components** (`component standoff(h, d: 7) { … }`, used as a shape, as a cut, or as a part's first line; faces reached through them, `posts.bore.floor`) and **multi-file designs** (`use "lib/common.weave"`). The agent's `build` tool returns the digest **and the picture** in one result, as the app's own agent loop will: agents looked at almost no images when looking was a separate decision. New checks from failures, phrased as contradictions rather than information: screw heads on the side that faces the wall (W0525), a coordinate-placed feature stopping just short of another (W0526), too thin a web around a screw hole (W0527), what stands behind an opening in a wall. Varied edit set 8/8 (twice); big multi-part set 3/5 → 5/5; held-out set 6/8 (unchanged: both misses are load and flow reasoning). Measure: right and straightforward (no failed builds, no rework), not turn count. |
| Real-CAD round | **Freeform:** a general surface/surface intersection (marching, Newton-corrected, fitted to 2e-8 mm) so any two surfaces can be cut and joined (tilted tori, tori against balls and cones); rational B-spline (NURBS) curves and faces through booleans, meshing and mass (every analytic body has an exact NURBS form, and booleans on those match the analytic ones to 5e-9); `sweep` along polylines with rounded corners, arcs, helices and splines through points; `loft` ruled or smooth; smooth closed `spline` outlines; `draft` on added and cut shapes (planes stay planes, round sides become cones); ISO `thread`s, cosmetic by default, modelled with `real: true`. **Everyday features:** `mirror`, constrained `sketch`es (solver reports leftover freedom and the constraints that clash). **Assemblies:** `hinge`/`slide` joints with a range, swept through their whole motion for collisions (`--pose`), parts locked together that could not be assembled (W0577), `fit(part, clearance)` cavities, `hardware` lines checked against the holes they go in (count, screw too long, too little bite), and a bill of materials. **Output:** STEP AP214 (exact surfaces and NURBS, checked in OpenCascade: every example and agent design is a valid solid, volumes to 1e-6) and 3MF; `ploceus drawing` (projected views with hidden lines, sections, dimensions, hole callouts, title block; SVG, and PNG through a from-scratch TrueType rasteriser using Figtree); mass from material densities. |
| Not yet | Fillets and offsets on sweep, loft or spline faces; fillets of any edge with variable or mixed sizes at a corner; revolving a spline outline; lofts between outlines that do not match side for side; draft on sharp straight-to-curved corners; placing on spheres or tori; shells that change topology beyond sharp upright corners; full rounds; the kernel inside the native app (works on a branch, waiting to merge with the app work in progress); incremental caching. A modelled thread is slow (about 5 s). |

Every new kernel feature is checked against closed-form volumes (Pappus, Steinmetz, napkin rings, mitre integrals) to 1e-7 relative. Builds stay fast: most designs in 10–250 ms; 24 holes through a filleted knob top went from 14.8 s to 2.3 s by caching sampled section curves and face boundaries.

Actual crates (merged from the list below while the code is small):

```text
crates/
  ploceus-geom     vectors, frames, curves, surfaces, pcurves, Gauss–Legendre, tolerances
  ploceus-kernel   topology + naming tags, profiles, extrude, intersections, booleans, checker,
                 mass properties, placement queries, tessellation, STL
                 (on ploceus-solids and ploceus-blends)
  ploceus-lang     lexer, parser, AST, units, name resolution, diagnostics
  ploceus-eval     evaluator, values, features → kernel ops, digest
                 (on ploceus-parts, ploceus-checks and ploceus-studies)
  ploceus-cli      ploceus check | build | render
```

---

## 5. Engine and renderer (Rust)

```text
crates/
  ploceus-syntax   lexer + parser → lossless CST (exact edits, formatter) → AST
  ploceus-check    names, types and units, dependency graph, diagnostics
  ploceus-eval     incremental evaluator: feature graph → kernel ops, memoised by content hash
  ploceus-geom     curves and surfaces (analytic + NURBS), two-tier intersector, robust predicates
  ploceus-topo     B-rep topology (arena, half-edges), history/naming records, validity checker
  ploceus-ops      primitives, extrude/revolve/sweep/loft, booleans, fillets/chamfers, shell, patterns
  ploceus-mass     exact mass properties, distance and thickness queries
  ploceus-mesh     watertight tessellation (shared edge polylines, per-face cache)
  ploceus-step     STEP AP242 export (K1), import and healing (K3)
  ploceus-sketch   2D constraint solver (sketch profiles, later assembly mates)
  ploceus-render   wgpu viewer, headless renderer, picking
  ploceus-agent    edit / query / view tools, digest formatter
  ploceus-cli      ploceus build | fmt | query | render | bench
  ploceus-app      desktop shell (decision D2)
```

Plumbing crates (wgpu, winit, glam, rayon, slotmap, a constrained-Delaunay triangulator) are fine to use. The language, evaluator, geometry kernel and renderer are ours. Open Rust kernels (truck, brepkit) are worth reading for design ideas; check their licences before borrowing code.

### 5.1 Incremental evaluation

- **Dependency graph from source.** Each feature's inputs are known statically (P10), so the graph can be built before evaluating anything.
- **Content-hash caching.** A feature's result is cached under hash(op, args, input hashes). An edit re-evaluates only the dirty downstream cone. This is the same idea as the old `parts` cache, but at feature granularity and with no source or import guessing.
- **Parallel evaluation.** Independent parts and branches evaluate in parallel on a thread pool. There is no fork-safety problem like OpenCascade's.
- **Speed targets.** A parameter edit on the enclosure should go from keystroke to pixels in < 50 ms. The old app took 0.23 s on a warm Python and 2–86 s cold.

### 5.2 The kernel: real B-rep, written from scratch

**Decision: Ploceus is exact boundary-representation (B-rep) CAD, like SolidWorks, Onshape and Fusion.** A part is a solid bounded by exact surfaces: planes, cylinders, cones, spheres, tori and NURBS, trimmed by exact edge curves. Meshes exist only as a display and export product. Every measurement, query, check, boolean and fillet runs on the exact geometry, and STEP export carries true cylinders, not triangles.

This is the largest and riskiest piece of the project. Commercial kernels (Parasolid, ACIS, OpenCascade) took decades. Two Rust attempts show the risk: Fornjot was archived in 2026 without reaching real-world use, and brepkit falls back to *mesh* booleans for coincident faces, coaxial surfaces and razor-thin geometry. Zoo says it is still improving tangential and coincident intersections in its own from-scratch engine. The plan below is built to survive that by doing four things:

- **Narrow the domain first.** Start with analytic surfaces, add NURBS second.
- **Let the language remove most degenerate cases before they reach the kernel** (§5.2.3).
- **Make every failure a located diagnostic,** never a silent mesh fallback.
- **Test against OpenCascade as an oracle,** using the old Python runtime we already have.

#### 5.2.1 Data model

- **Topology**, arena-allocated with generational IDs:
  - Body → Solid → Shell → Face → Loop → Coedge (half-edge) → Edge → Vertex.
  - Coedges carry a parameter-space curve (pcurve) on their face, so trimming is exact in each surface's own (u, v) space.
  - Iteration order is deterministic, so the same input always gives the same topology. Caching and naming both depend on this.
- **Surfaces.** Native analytic types:
  - Plane, Cylinder, Cone, Sphere, Torus.
  - Procedural types: linear extrusion of a curve, revolution of a curve, offset, rolling-ball blend.
  - General NURBS (rational B-spline).

  Analytic types stay analytic rather than becoming NURBS (Zoo's choice), for four reasons:
  - Hole diameters, axes and distances are exact closed-form values. The digest and `query` read them directly.
  - Most intersections between them have closed forms (plane × anything, coaxial pairs, sphere × plane), which are faster and more accurate than marching.
  - Offsets stay analytic (a cylinder offset by t is a cylinder), which shells and fillets rely on.
  - STEP gets `cylindrical_surface`, which downstream CAD recognises as a hole.

  Zoo's worry, combinatorial explosion across surface-type pairs, is handled by a **two-tier intersector**. Closed-form special cases cover the common pairs, and one general algorithm works on any pair through a surface-evaluation trait. Special cases are only an accuracy and speed optimisation. Nothing *requires* them.
- **Curves:** Line, Circle, Ellipse, NURBS. Surface–surface intersection curves are stored as a fitted 3D NURBS within tolerance plus a pcurve on each surface, which is the OpenCascade and Parasolid approach.
- **Tolerances**, in the style of Parasolid's tolerant modelling:
  - Global linear resolution 1e-5 mm, angular resolution 1e-11 rad, and a model size box of ±10 m.
  - Vertices and edges carry their own tolerance, which may grow when an intersection is only approximate (a "tolerant edge").
  - The boolean reads them (December 2026): its shared vertices are balls of the operand vertex's tolerance (capped at a quarter of its shortest edge), its edge pieces carry the widest tolerance of the edges they stand for (grown to the gap measured between two curves merged as one edge, at most twice that), and every coincidence test of a vertex on an edge, two pieces as one edge or a piece on a surface uses them, decided once and reused by the later stages. Faces are not yet tolerant: whether a point lies inside a face, and where a section is trimmed to it, is decided at the resolution, and near-coincident faces within a tolerance are not merged (so `snap.rs` and `near_snap.rs` stay). The result's vertices and edges keep them, and an edge whose projected pcurve lies further off than its tolerance (within the accuracy of the fitted curve and surface it projects between) records the gap measured.
  - Each operation records how much tolerance grew, and growth beyond a bound is a warning in the digest, not a silent defect.
  - f64 throughout, with robust adaptive predicates (Shewchuk-style) for orientation tests and interval arithmetic for root isolation. Exact rational arithmetic is not used: curved surfaces defeat it and it is slow.

#### 5.2.2 Booleans

The pipeline follows OpenCascade's General Fuse design, which its documentation describes as the base for all its boolean, section and split operations:

1. **Broad phase.** A BVH of face and edge bounding boxes finds candidate pairs.
2. **Intersect.** Compute vertex/vertex, vertex/edge, edge/edge, edge/face and face/face intersections, all within tolerance. Split points on edges are recorded as "paves". Face/face goes through the two-tier intersector: closed form if available, otherwise subdivision plus marching with tangent-case handling.
3. **Split faces** by imprinting intersection curves as a 2D arrangement in each face's (u, v) space.
4. **Classify** every split face as in, out or on the other solid. *On* faces (coincident, same or opposite orientation) are their own case, not a ray-cast accident.
5. **Assemble** the result shells, then **merge same-domain faces**: two coplanar pieces of one plane become one face. This keeps face counts low and names stable.
6. **Validate** with a full checker after every op in debug builds and a cheap checker in release builds:
   - Euler–Poincaré.
   - Closed, oriented shells.
   - 3D curve and pcurve agreement within tolerance.
   - Loop orientation.
   - Sampled self-intersection.

   A failed check is a located error on the feature that caused it.

Special cases with exact answers, so the marcher is not asked to trace a degenerate curve:
- A plane or round face tangent to a ruled loft along a whole ruling: the ruling, found in closed form (`ruling.rs`).
- Two cylinders of one radius with crossing axes (cross-drilled holes of one size, radial holes through a tube): two plane sections, split where the cylinders touch (`intersect.rs`).
- Shapes a hair from coincidence or contact (1e-8 to 1e-4 mm): when the plain boolean fails, the second shape is snapped onto exact coincidence, tangency, or a clear 1e-4 mm gap, and the first of those that builds answers (`near_snap.rs`). Otherwise the refusal says the shapes nearly touch.
- Marched curves ending at a face boundary are snapped onto exact boundary points close by, and a grazing break next to a square one gives way to it (`march.rs`, `boolean.rs`).

#### 5.2.3 Intent-carrying geometry: where the language makes the kernel's job easier

Coincident and tangent geometry is a leading cause of boolean failures in every kernel. SolveSpace documents failures with tangent surfaces, ANSYS tells users to avoid coincident boundaries, and brepkit falls back to meshes. LLM-written models create these configurations *constantly*:

- A boss placed on a floor is coplanar with the floor.
- A pilot hole on a post is coaxial with the post.
- The old Python dodged coincident faces by overshooting cuts, as in `boss_bore_depth + 1.0` and `amount=WALL + 3.0` in the enclosure.

The language carries the intent, so the kernel never has to *discover* coincidence with floating-point tests:

- **`on <face>` shares the surface object.** The boss's bottom face references the *same* plane as `cavity.floor`, so the boolean knows the two are same-domain by identity. No epsilon comparison is needed.
- **`at <named point>` and concentric placements share axes.** A hole on `posts.top` at the post's centre is coaxial by construction.
- **`through`, `through wall` and `up_to <face>` are semantic extents.** The kernel trims to the named face exactly, so cuts never stop a hair short or overshoot.
- **Patterns are instanced.** The kernel intersects one copy and transforms the result where the pattern allows, instead of running N booleans.

Faces whose surface is truly shared skip intersection and go straight to same-domain merging. Coincidence that the language could not foresee still goes through the tolerant intersector.

#### 5.2.4 Fillets and chamfers

Fillets were the #1 kernel failure in the old app, so they get their own design:

- **Constant-radius rolling ball.** The spine is the intersection of the two faces offset by r. The blend surface is the sweep of the ball along the spine, and the spring curves are where it touches the faces.
  - **Closed-form cases**, exact analytic blend surfaces: plane/plane gives a cylinder; plane/cylinder (perpendicular) gives a torus; coaxial cylinder/plane and cylinder/cylinder give a torus or cylinder.
  - **General case:** a NURBS approximation of the rolling-ball surface within tolerance (K3).
- **Edge chains.** Tangent-continuous edges are filleted as one chain.
- **Corners.** Where three edges with equal radius meet at a corner, the corner is a sphere patch, which is exact. General n-sided vertex blends and setbacks come later; Rhino's setback blends are a known source of failures.
- **Feasibility before construction.** For every edge, compute the largest radius whose spring curves stay inside the adjacent faces, and the radius that would consume a neighbouring feature. Too-large requests produce P9's `max feasible fillet here is 1.7 mm`, or a clamped radius when the source says `or_max`. The old app found these limits by trial: it retried at smaller sizes and re-measured volumes.
- **Chamfers.** Same machinery with ruled (planar or conical) blend faces.

#### 5.2.5 Topological naming

- **History records.** Every face, edge and vertex records *(feature, role, ordinal)*, plus "derived from" links when a boolean splits or merges it. This is Onshape's model: per-entity dependency records with queries evaluated against history. Its `qCreatedBy` query is the reference design.
- **Booleans must keep tags.** Onshape users report `qCreatedBy` returning nothing after a boolean union. In Ploceus booleans always carry tags through. Split faces get fragment indices ordered deterministically along an axis the operation defines, and merged faces keep both tags.
- **Selectors** (`body.bottom.edges`, `edges(between: a, b)`) compile to queries over these records, with geometric filters (`convex`, `.where(length > 5)`) as a second stage.
- **Ambiguity is a diagnostic.** When a query matches nothing or more than expected, the error says which feature stopped producing the entity. A wrong edge is never picked silently.

#### 5.2.6 Mass properties, queries and tessellation

- **Exact mass properties.** Volume, centre of mass and inertia by the divergence theorem: closed-form face integrals on analytic faces, adaptive Gauss quadrature on NURBS. The old app needed a dedicated module (`exact_volume.py`) because build123d's volume was off by up to 4% on splines.
- **Exact queries.** Distance and closest point are closed-form on analytic pairs, with a BVH plus Newton refinement otherwise. Wall thickness uses ray–surface intersections against exact surfaces.
- **Watertight tessellation.** Edges are discretised first (one polyline per edge, shared by both faces), then each face is triangulated in (u, v) by constrained Delaunay against those boundary points. The mesh is watertight by construction.
  - Chord and angle tolerances are view-dependent: coarse first for interactivity, refined in the background.
  - Results are cached per face hash, so a local edit re-tessellates only changed faces.
- **Exports.** STEP AP242 (`manifold_solid_brep` with `advanced_face`, native analytic surfaces) from K1. STL and 3MF from the tessellator. STEP *import* (vendor motors, boards) needs healing of other kernels' tolerant data, and comes in K3.

#### 5.2.7 Kernel stages

Coverage is measured on the 20 old designs that built. **13 need only analytic surfaces plus fillets**, counting sweeps along line-and-arc paths (the hook, the slide bolt) and a tapered loft (the broom holder's countersink), which all produce cylinders, tori and cones. 7 need NURBS:

- the horn trigger's spline arm;
- the horn button's sweep;
- the gate latch's `sweep_morph`;
- two lofts;
- helical bottle threads;
- involute gear teeth.

| Stage | Contents | Old designs it builds |
|---|---|---|
| **K1** | Topology, checker, analytic surfaces and curves, primitives, extrude and revolve of line/arc profiles, booleans with same-domain merging, patterns, exact mass properties, tessellation, STEP export | Prismatic parts without fillets; the language and agent loop can run end to end |
| **K2** | Constant-radius fillets and chamfers on analytic edges with feasibility limits, equal-radius corner spheres, shell and offset (analytic offsets), draft and tapered extrude, sweeps of a profile along planar line/arc paths, standard holes (counterbore, countersink; threads cosmetic until K3 helices) | **13 of 20** (enclosures, brackets, gearbox housing, broom holders, hinges, sensor boxes, tray) |
| **K3** | NURBS curves and surfaces (The NURBS Book algorithms); spline sketches; general surface intersection (subdivision plus marching, tangent cases); sweeps, lofts, helices; NURBS fillets; STEP import and healing | **20 of 20** (horn trigger, latch, threads, gears, lofts) |
| **K4** | Variable-radius and setback vertex blends, sheet metal, surfacing, hidden-line removal for drawings | SolidWorks-class features |

#### 5.2.8 How the kernel is tested

- **Oracle.** The old Python runtime (build123d on OpenCascade) runs the same operations. We compare volume, area, bounding box, face/edge counts and Hausdorff distance on the 22-design corpus and on randomly generated feature programs.
- **Property tests:**
  - vol(A∪B) + vol(A∩B) = vol(A) + vol(B);
  - A∪A = A;
  - commutativity;
  - invariance under rigid transforms;
  - Euler–Poincaré and the checker on every result.
- **Degenerate fuzzing.** Random programs biased toward exactly what breaks kernels: coplanar and coaxial faces, tangent cylinders, touching vertices, 1e-4 mm slivers, fillets at their feasibility limit.
- **Targets:**
  - 0 invalid solids in the fuzz corpus (an operation may fail with a diagnostic, but never return a broken solid);
  - fewer than 1 in 10,000 fuzz booleans failing;
  - every old-design result within 1e-4 relative volume of the OpenCascade result, or explained.

### 5.3 Renderer

- **One process.** wgpu (Vulkan/Metal/DX12) renders straight from the kernel's tessellation buffers. There are no STL files, parsing, IPC or file watcher. Only faces whose hashes changed are re-tessellated and re-uploaded.
- **Picking buffer.** An `R32Uint` face-ID target maps each pixel to a B-rep face, and from there to its history name. Clicks and hovers resolve to `part.feature.role[i]`. This drives measuring, push/pull and "tell the agent what I clicked". Measurements on click come from the exact geometry, not the triangles.
- **Exact edges.** Edges are drawn from the B-rep edge polylines (the same ones the tessellator shares between faces), plus screen-space silhouettes. Section views use clip planes with stencil capping. Exact planar sections from the kernel are available for drawings and `query`.
- **Headless mode.** The same pipeline renders offscreen for `view`: four labelled views in one image in tens of ms, with feature names drawn where they are, so the image and the code share a vocabulary.
- **Speed targets.** 60 fps orbiting 2M triangles on an integrated GPU; < 16 ms re-upload after a parameter edit on typical parts.

---

## 6. Milestones

Two tracks run in parallel from day one: the **language and agent track (L)** and the **kernel track (K)**. They meet at M1. Each milestone has an exit criterion measured against the old app, not a date.

| | Milestone | Language and agent track | Kernel and renderer track | Exit criterion |
|---|---|---|---|---|
| **M0** | **Foundations** | Spec v0.1 (≤ 4k-token reference); parser, formatter and checker (names, types, units). Hand-port 5 old designs. Have Sol and Mistral write the 8 `bench-new` prompts and the 12 `bench-edits` cases in the language, without an engine: parse, check, and review the intent by hand. | `ploceus-geom` analytic surfaces and curves; `ploceus-topo` arena, half-edges and checker; box, cylinder, cone, sphere and torus as valid B-rep solids; watertight tessellator; wgpu viewer with picking; STEP export of primitives that opens cleanly in FreeCAD; OpenCascade oracle harness. | **L:** ≥ 90% of outputs parse and check first try; output tokens ≤ 40% of the Python runs; intent correct in ≥ 80% (otherwise revise the syntax). **K:** primitives pass the checker and match OpenCascade's volume and area to 1e-9 relative. |
| **M1** | **It builds and you can see it** | Incremental evaluator; `on`/`at`/`through`/`up_to` placement feeding shared surfaces to the kernel; digest; `ploceus build`/`query` CLI. | **K1:** extrude and revolve of line/arc profiles, booleans with same-domain merging, patterns, exact mass properties; degenerate fuzzer running. | The enclosure *without* its two chamfers builds as one valid solid; parameter edit → pixels < 50 ms; every face pickable by name; fuzz: 0 invalid solids. |
| **M2** | **The agent loop** | `edit`/`query`/`view` tools; standards library (holes, nut traps); pocket, rim, slot and vent built-ins; 2D sketch with constraint solver; port `bench-edits` and `bench-new`. | **K2:** fillets and chamfers with feasibility limits, corner spheres, shell and offset, draft. | 12 edit cases: median ≤ 15 s and ≤ 2 steps (old Sol: 15–61 s, 3–9 steps). Probe scripts: 0. **13 of 20 old designs** rebuild and match OpenCascade within 1e-4 volume. |
| **M3** | **Assemblies and checks** | Assemblies, mates and joints; interference, clearance, min-wall and printability checks; parameter-range sweeps; desktop shell (D2). | STL and 3MF export; exact planar sections; kernel performance work (parallel face-pair intersection, pattern instancing). | All `bench-new` designs that need only analytic geometry pass their checks; sweeping a design's ranges < 2 s. |
| **M4** | **Freeform** | Spline sketches, `sweep`, `loft`, `helix`, threads and gears in the language. | **K3:** NURBS, general surface intersection (marching with tangent cases), NURBS fillets, STEP import and healing. | **20 of 20 old designs** rebuild, including the horn trigger, gate latch, bottle threads and gear; vendor STEP files import as valid solids. |
| **M5+** | **Toward SolidWorks** | Drawings, sheet-metal language, configurations. | **K4:** variable-radius and setback blends, sheet metal, hidden-line removal; then simulation. | Feature parity checklist against SolidWorks Part and Assembly basics. |

**Critical path.** The kernel's booleans (K1) and fillets (K2) gate every geometry benchmark. The language track can run ahead of them because M0 validates it without an engine.

---

## 7. How we keep score

- **Benchmarks.** Port `scripts/bench-edits.mjs` (12 cases with geometric pass/fail checks) and `bench-new.mjs` (8 designs) to the new engine. Keep the old results as the baseline.
- **Metrics.** Record per turn: wall time, model time vs tool time, steps, output tokens, renders, queries, failed builds, and churn.
- **Corpus.** Translate all 22 saved designs into the language. They become few-shot examples, regression fixtures and the seed of a synthetic-data generator (the CAD-Recode path) if we fine-tune a small model later.

| Metric | Old (measured) | Target at M2 |
|---|---|---|
| Small edit, median | ~36 s Sol (15–61 s), 3–9 steps | ≤ 15 s, ≤ 2 steps |
| New design (enclosure) | 105–162 s, 8–14 steps | ≤ 60 s |
| Output tokens for enclosure code | ~4,300 (+ rewrites) | ~1,000 |
| Ad-hoc probe scripts per design | ~7 (163 / 22) | 0 |
| Commands ending in a crash | 14% | builds never crash; ≤ 3% of edits need a fix-up |
| Param edit → pixels | 0.23 s warm, seconds cold | < 50 ms |
| Kernel op failures in old designs | fillets ~1/4 of tracebacks | every failure located, with a feasible value; 0 invalid solids |
| Old designs that rebuild | n/a | 13/20 at M2, 20/20 at M4 |

---

## 8. Risks and open decisions

| | Risk / decision | Mitigation / recommendation |
|---|---|---|
| R1 | Models write an unfamiliar language worse than Python | M0 tests exactly this before kernel work. Familiar syntax (P11), formatter, reference in prompt, examples. Fine-tuning path later. |
| R2 | Built-ins don't cover a design, and the model is stuck | `component` for user-defined features. Sketch + extrude/revolve as the general fallback. Every miss in benchmarks becomes a built-in candidate. |
| R3 | **B-rep robustness:** booleans and fillets fail on coincident, tangent or tiny geometry, the way they did in OpenCascade and in other from-scratch kernels | Intent-carrying geometry removes most coincidence before it reaches the kernel (§5.2.3); tolerant-modelling design; the checker after every op; degenerate fuzzing; OpenCascade as oracle; failures are located diagnostics, never broken solids or silent mesh fallbacks. |
| R4 | **Kernel scope swallows the schedule.** Fornjot stopped short of real use; commercial kernels took decades | Analytic-first staging, measured by how many old designs each stage rebuilds (13/20 at K2). NURBS work starts only after K2 passes. The language track proceeds in parallel and doesn't wait on the kernel. |
| R5 | NURBS surface intersection (K3) is far harder than the analytic cases | Defer it until the analytic kernel is solid. Use subdivision plus marching with explicit tangent handling; Zoo replaced its first GPU brute-force intersector with a CPU one that combines several techniques. Budget K3 as its own project. |
| D1 | Kernel: real B-rep, from scratch | **Decided:** exact B-rep with analytic surfaces natively and NURBS later (§5.2). Meshes only for display and STL/3MF. |
| D5 | While K1/K2 are being built, run the agent loop on an interim OpenCascade backend behind the same kernel interface? | Recommend no: keep OpenCascade as an offline test oracle only. M0 measures the language without an engine, and an interim backend is integration work that gets thrown away. Revisit if K1 slips badly. |
| D2 | App shell: pure-Rust UI (egui/iced/slint) vs Tauri webview UI around a native wgpu surface (keeps the existing Svelte chat UI) | Start with a minimal egui dev viewer for M1. Decide the product shell at M3. |
| D3 | Language name and extension | `.weave` is a placeholder |
| D4 | Do sketches use explicit 2D constraints from day one, or coordinates-with-names first? | Recommend constraints only where relations matter (tangent, coincident, equal). AIDL's ablation suggests constraints are worth it. |

---

## Sources

External:
- [A Solver-Aided Hierarchical Language for LLM-Driven CAD Design (AIDL)](https://arxiv.org/abs/2502.09819v1), Jones et al., CGF 2025
- [CAD-bench: Functional failure modes in CAD-generating agents](https://cdn.jsdelivr.net/gh/CAD-bench/cad-bench@main/paper/main.pdf) · [ICML 2026](https://icml.cc/virtual/2026/77860)
- [Generating CAD Code with Vision-Language Models (CADCodeVerify)](https://arxiv.org/abs/2410.05340v1), ICLR 2025
- [CAD-Recode: Reverse Engineering CAD Code from Point Clouds](https://arxiv.org/abs/2412.14042v2), ICCV 2025
- [GeoGramBench: geometric program reasoning in LLMs](https://arxiv.org/html/2505.17653v2), ICLR 2026
- [CAD-GPT (spatial location/orientation failures)](https://arxiv.org/abs/2412.19663v1)
- [Text2CAD-Bench](https://arxiv.org/pdf/2605.18430) · [P3D-Bench](https://arxiv.org/html/2606.11152v2) · [Text-to-CadQuery](https://arxiv.org/html/2505.06507v1)
- [Aider: unified diffs make GPT-4 Turbo 3× less lazy](https://aider.chat/docs/unified-diffs.html) · [Aider edit-format benchmarks](https://aider.chat/docs/benchmarks.html) · [Diff-XYZ](https://arxiv.org/html/2510.12487v2)
- [Zoo Design Studio v1: a new stack for mechanical CAD](https://zoo.dev/blog/zoo-design-studio-v1) · [Zoo text-to-CAD](https://docs.zoo.dev/research/introducing-text-to-cad)
- Kernel design references:
  - [OpenCascade Boolean Operations specification (General Fuse, paves)](https://dev.opencascade.org/doc/overview/html/specification__boolean_operations.html)
  - [Jackson 1995, Boundary representation modelling with local tolerances (Parasolid)](https://ftp1.cs.wisc.edu/pub/users/prem/jackson-SM-95.pdf)
  - [Zoo CAD engine overview](https://zoo.dev/research/zoo-cad-engine-overview) · [Introducing KCL](https://zoo.dev/research/introducing-kcl)
  - [Onshape: robust/tracking queries and qCreatedBy (forum)](https://forum.onshape.com/discussion/28627/please-explain-externally-disambiguated-transient-robust-tracked-unstable-ids-etc)
  - [FreeCAD topological naming problem](https://wiki.freecad.org/Topological_naming_problem)
  - [Exact quadric intersection (Berberich, Hemmer et al.)](https://www.staff.uni-mainz.de/schoemer/publications/SoCG05.pdf)
  - [Watertight trimmed NURBS (Sederberg et al., SIGGRAPH 2008)](https://history.siggraph.org/?p=112884)
  - [STEP advanced B-rep module (ISO/TS 10303-1514)](https://steptools.com/stds/smrl/data/modules/advanced_boundary_representation/sys/4_info_reqs.htm)
- Other Rust and open kernels:
  - [truck (Rust, NURBS B-rep)](https://github.com/ricosjp/truck)
  - [brepkit (Rust, analytic + NURBS booleans, mesh fallback)](https://github.com/andymai/brepkit)
  - [Fornjot (Rust B-rep, archived 2026)](https://github.com/hannobraun/fornjot)
  - [SolveSpace known issues (NURBS boolean tolerance and tangent failures)](https://solvespace.readthedocs.io/en/latest/issues.html)
  - [Rhino setback fillet failures (forum)](https://discourse.mcneel.com/t/rhino-beta-feature-filletedge-and-blendedge-corners/213727?page=2)
