# Agent-testing findings

Problems found while preparing and running the agent tests, and what was done about each.

## Before the first model run (found while verifying the skills)

| # | area | finding | status |
|---|---|---|---|
| 1 | parser | `at {x: -12}, {x: 12}` (comma list without brackets) is rejected. Recovery then desyncs and reports false errors on later, correct lines (`through` / `tip` "does not start an item"). Cascading false errors are the worst case for an agent. | fixed: comma lists after `at` are legal; recovery skips brackets opened on the broken line and treats a mid-line `}` as a stray, with a specific "`}` has no matching `{`" error; tests added |
| 2 | kernel | Names of faces merged by a union (`leg.side(+y)` flush with `base.side(+y)`) were dropped by the next boolean, so placing on them gave a false E0515. | fixed: `FaceData.merged` carried through `split_face`; test `merged_face_names_survive_later_booleans` |
| 3 | diagnostics | E0515 on an added feature's `bottom` (the face it stands on) says "a later feature removed it". It should say the face is inside the part and point to `.top`. | fixed, test added |
| 4 | digest | `side(+y)` is printed as `side(y)`: the `+` is lost when rendering expressions. | fixed, test added |
| 5 | kernel | Two cylinders crossing at right angles (cross-drilled holes) give E0520. This is common in real parts and needs the quartic intersection (planned for the NURBS stage). | open, kernel roadmap; its message is fixed (see 9) |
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
