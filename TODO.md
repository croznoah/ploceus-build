# Panda Build: to do

Updated 2026-12-18. Done work is recorded in PLAN.md ("Progress") and agent-eval/FINDINGS.md.

## In progress

- [x] **General fillets** merged (uncommitted): any edge between any two faces, chamfers, size ranges `1..4`, mitres, fuzz test, docs
- [ ] **Fillets, round 2** (subagent): loft and sweep side edges where the lines between side faces lean (rect-to-circle and rect-to-rect loft outlines, swept handle roots); several general edges meeting at a corner on spline faces; the 0.02 mm sliver from a tapered fillet on a loft; clearer W0524 with a workaround that builds
- [ ] **Speed pass** (subagent, running): modelled threads, the 2–4 s designs, profiling the corpus
- [ ] **Commit** the build checks (W0530–W0532, measures for `check` lines, mesh-based overlap and locked checks)

## Next

- [ ] **Wire the kernel and agent into the native app** (`ui/`)
  - [ ] Merge the kernel-in-the-app branch (`worktree-agent-a7549cd124e742719`, 140a0ff: real .panda files, live rebuild, face picking, measure), resolving conflicts in favour of the newer UI commits
  - [ ] Agent link: decide between a Python sidecar using the official `claude-agent-sdk` (recommended) and Rust speaking the `claude` streaming-JSON protocol directly
  - [ ] `panda mcp`: the Panda tools (build with views, render, probe) as one Rust tool server, shared by the app and the test harness
  - [ ] Sign in with the user's Claude login
  - [ ] Chat: stream replies, tool calls and builds into the thread; follow-ups, steering and stop
  - [ ] Model picker: real Claude models (Sonnet, Opus) with effort; Auto, GPT, Gemini and Mistral shown as "coming soon"
- [ ] **Shells and offsets on curved freeform faces** (sweep, loft, spline): agents still have to hollow lofts by hand
- [ ] **Shells that change shape**: a ledge thinner than the wall (a boss on a base) fails today

## Features

- [ ] Embossed and engraved text, using the TrueType reader we already have
- [ ] STEP import, for reference parts (boards, motors) from real models
- [ ] A verified library of standard parts: Pi boards, common motors, screws and nuts (never sizes from memory)
- [ ] Revolving a spline outline
- [ ] Lofts between outlines that do not match side for side
- [ ] Draft on sharp straight-to-curved corners, spline outlines, and shapes placed `along`
- [ ] Placing features on spheres and tori
- [ ] Full rounds
- [ ] Incremental rebuilds: re-run only from the changed feature (big multi-part designs)

## Robustness

- [ ] The 3 known failures in the general boolean fuzz (cases 1074 and 1416, chain 99: tangent stacks)
- [ ] A fresh fuzz round once fillets land
- [ ] Loft whose cap just reaches the edge of the face below ("cannot intersect")

## Agent

- [ ] Checks for load and flow: tip-over (centre of mass against the footprint), thin arms under load, trays that cannot drain (the only failures left on the held-out set)
- [ ] Full re-run of the held-out and large multi-part sets on Sonnet and Opus, to catch regressions from this round
- [ ] Agent tests for the general fillets once merged

## Later

- [ ] Simulation
