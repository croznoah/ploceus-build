# Panda Build: to do

Updated 2026-12-19. Done work is recorded in PLAN.md ("Progress") and agent-eval/FINDINGS.md.

## In progress

- [x] **General fillets** merged (uncommitted): any edge between any two faces, chamfers, size ranges `1..4`, mitres, fuzz test, docs
- [x] **Fillets, rounds 2–5** (merged): loft and sweep side edges where the lines between side faces lean (rect-to-circle and rect-to-rect loft outlines, swept handle roots); several general edges meeting at a corner on spline faces; the 0.02 mm sliver from a tapered fillet on a loft; clearer W0524 with a workaround that builds
- [x] **Speed pass** (merged): corpus 160 s → 75 s with identical digests, STEP and 3MF; part measures cached, face integrals memoised by content, booleans and mass on all cores
- [x] Speed round 2 merged (corpus 172 s → 122 s CPU, identical digests). Left: torus-section roots (~12%), triangulation incircle tests (~12%), mass integration (~10%), link-time optimisation untried

## Next

- [x] **Kernel and agent in the native app** (merged, uncommitted): kernel branch merged into the newer UI; Python sidecar on `claude-agent-sdk`; `panda mcp` (Rust, byte-identical to the old Python server, now used by the harness); streaming chat with tool items, stop and steer; Sonnet/Opus with effort, the rest "Coming soon"
- [x] App follow-ups: saved chats with session resume, steer (live-tested), local-time names, `ui/dist.sh` packaging, turn cost and model versions, grouped tool calls, tab title follows the `design` line
- [x] Live GUI test of stopping a turn: Esc never stopped (egui drops focus in the frame that sees Esc; now uses the frame before); stop button and Esc tested against a slow fake sidecar and a real Sonnet turn ($0.004, design untouched); the footer says "Stopped after 5s"
- [x] **Shells and offsets on curved freeform faces** (fitted offsets to 1e-6 mm, fold refusal names the spot)
- [x] **Shells that change shape**: thin ribs and pins come out solid, pockets merge, vanishing faces filled
- [x] Shell: chamfered cylinder rim with walls thicker than the chamfer (faces on one curved surface now merge)
- [ ] Shell left: thin fins between curved faces

## Features

- [x] Embossed and engraved text (`add text("…", size: 8, h: 0.6) on …`), thin-stroke warning W0600; not yet: wrapping round a cylinder
- [x] STEP import (`import("pi4.step")`), round trip over the corpus exact, OpenCascade files checked; not yet: offset surfaces, splines above degree 7, sphere faces over a pole
- [x] Verified standard parts library (merged): 28 parts (Pi 4B/5/Zero 2 W/Pico, UNO R3, Nano, NEMA 17, SG90, MG90S, 608, 18650, 40/30 mm fans, ISO screws and nuts), every size cited
- [ ] Parts library gaps: connector sizes the drawings omit (1 mm markers now), 28BYJ-48 (no maker drawing), board thicknesses (`pcb_t` required). Blocked on published drawings: no unverified sizes
- [x] Revolving a spline outline; smooth runs inside `polygon` (`spline([x, y], …)`)
- [x] Lofts between outlines that do not match side for side (star-shaped outlines; not yet: split spline outlines)
- [x] Draft on sharp straight-to-curved corners, spline outlines, and shapes placed `along`
- [x] Placing features on spheres and tori (`at {angle, lat}`, `{angle, tube}`)
- [x] Full rounds, false W0530 at varying-size box corners: fillet round 5 (merged)
- [x] Incremental rebuilds: parts whose text and everything above them are unchanged come from a cache (also the whole design when nothing changed); `panda mcp` now builds in its own process, so the agent's build-then-picture is one evaluation. Jar and lid through MCP: 4.0 s → 2.1 s first, 0.2 s unchanged, 1.6 s with the last part edited
- [x] Rebuild from the changed feature inside a part (the part as built after each line is kept; jar lid edited at its end: 1.6 s → 1.0 s)

## Large designs

- [x] **Parts in their own files, placed by an assembly file** (merged): `include "parts/gear.panda" (teeth: 24) as pinion at {x: 30}`, `use` brings params and lets; each part file builds alone; errors at their own file and line; an edit to one file rebuilds only its parts; STEP/3MF/MCP/app work on either file; panda-files skill. Agent batch fi2: split an enclosure, edit gears across files, a 4-module desk system in files all handled
- [x] A `through` cut that goes through separate pieces of material says so in the digest (an agent's `through` hole cut both walls unnoticed)
- [x] Shared params keyed by value: an edit to `params.panda` rebuilds only the parts that read the changed value
- [x] panda-files skill: what goes where (shared sizes only in params.panda; place by faces, not copied numbers)
- [x] One copy of a repeated feature: `tray.sockets[2].floor`, `at posts[3]`, `fillet posts[1].top.edges`; also as an include's placement
- [x] Rewrite examples/pcb_enclosure (single file and split) in the current language: 0 errors, 0 warnings, both forms
- [ ] Captive nuts, from the pcb_enclosure rewrite: (done: W0582 counts a steel nut's thread; W0577 also tries each part's own axes) W0577 only tries straight-line removal (a nut slid in sideways then dropped reads as locked); `hardware … nut:` and `nut_trap(side_load:, roof:)` unbuilt; the "driver blocked" note fires on holes no screw is driven from
- [ ] Mating parts in an assembly (`pcb on box.posts.top align pcb.mount to box.pilots`): today a part is placed by hand at the right height
- [ ] `row(...)` centred only; offsets from a face (`from: posts.top + 3.5`)
- [x] `through wall` stops at the wall when part of the cut runs along the floor (it cut the whole box length before)
- [x] W0517: a blind cut that breaks into a boss, post or rib added on its own
- [x] W0518: material added across an opening cut earlier (a tab over a cable hole, feet under drain slots)
- [x] Fillet round 5 merged: no false W0530 at varying-size mitres; full rounds (`fillet rib.top full`); varying sizes refused at corners that turn back (was a hang); square loft ends round in mitres; spline meshes held to tolerance
- [ ] One `along` law across several features (round 5 task 4, not attempted)
- [x] Boolean robustness round merged: tangent stacks, mesh cusps, spindle tori, lofts leaning over the face below, faces on one curved surface merged (0 fuzz failures at 3000 in the old suites)
- [ ] Loft fuzz case 422 (plane cutting a ruled loft along its seam needs an exact line) and loft g393 (marched curve end 3e-5 mm off)
- [x] Motion round 2 merged: every build lets reference parts drop and loads held parts (W0540 never comes out, W0541 comes loose); W0516 barely joined features

## Robustness

- [x] The known failures in the general boolean fuzz (tangent stacks): robustness round, merged
- [x] A fresh fuzz round once fillets land (blends 513 built, 0 failed)
- [x] Loft whose cap just reaches the edge of the face below ("cannot intersect")

## Agent

- [ ] New cases (tasks_new.json: simple, complex, vague, edits) in small batches, tracing failures to root causes
  - Done from nb8–nb15: `snap_hook`; catch depth across the push; snaps over long travel; `print: -y` sides for print in place; `bottom()`/`top()`; wheels note; `with` (carried parts); `dropped` (placed where it rests); new/gone problems marked per build in `panda mcp`; tilt on coordinate-placed cuts; `fan.body.holes`
  - [ ] Grommet-style design judgment (a cap that must go on over cables): not a language problem, watch for a pattern
  - nb1 (1/4): free `cut loft(…) at {z: 4}` went down while every other free cut goes up (fixed); W0529 screw holes leaving through a sloped face (fan duct); W0519 an opening that comes out flat against another part (a pot's drain on its saucer); W0518 no longer fires on a sliver over the edge of a wide mouth (an ear on a planter's rim pushed the agent to shrink the ears); system prompt: looks are requirements, +z is up as used
  - nb2 (7/7, the three nb1 failures included). nb3 (7/8): the lamp had no cord way or socket seat (prompt: locate parts that sit on others, give powered things a cord path); a sphere's feature extent left out its bulge (fixed: curved faces count in feature extents); a sphere given a point was centred there only after the first feature (now always); the gaps note hid a bulb 25 mm inside its shade (nested parts now reported at any distance); W0526 fired on a clip's slot for a vent slat (skipped when a reference part fills the gap)
  - Rebuild cache: a part placed on another part's face in the same file came back stale after a shared value changed (found by the new pcb_enclosure; parts now keyed on the parts they read)
- [x] 108 small holes around a tube: 12.8 s → 4.7 s CPU (edges outside both faces' boxes skipped)
- [ ] Pointed cone tips (`cone(d1: 12, d2: 0, h: 15)`): the revolve refuses a slanted line that reaches the axis; needed for ears, spikes, drill points
- [ ] Shell of a loft plus a spigot fails ("offset of edge could not be fitted"): agent fell back to subtracting an inner loft by hand

- [x] Tip-over and standing water: `tip_angle`, `water_held`, digest facts and a stability note
- [x] Pull-out under load and paths for falling objects: `moves(part, load: 2 kg at part.tip)` and `lands(die, in: tray)` (merged); quasi-static rigid motion with friction
- [x] The build runs them itself (agents never wrote them in mo1/mo2): floating reference parts dropped, held parts carrying what rests on them, warnings when something comes loose or stops short; features joined only along an edge (merged)
- [ ] Full re-run of the held-out and large multi-part sets on Sonnet and Opus, to catch regressions from this round
- [x] Agent tests for the general fillets: fl4 3/3 (the dish passes with `1..4 along x`)

## From the language audits (probe 2, Fable 5.2, Astra 6.3)

Done: failed checks in the headline and exit code; `panda check` says it runs no checks; partial builds refuse to export (`--allow-partial`) and renders say PARTIAL MODEL; `single_solid` with a sealed hollow; indented-line, `torus`/`rotate`/`extrude`/`union` errors; W0550 depth with `through`; W0551 `facing()` matching several faces; capacity documented as `water_held`; stale "mirror not built" line in system_cli.md.

- [ ] Features on freeform faces: `on body.side(2)` of a spline revolve (E0516), and `add sphere` on a spline body. Eyes and handles on organic bodies need it.
- [ ] `fillet outside` is slow (51 s, 62 s) and all-or-nothing: round what it can, skip thread faces, keep to a time budget.
- [ ] Fillet and shell fix lines that fit the design (it suggested a rounded rectangle on cylinders); best, a repair that was tried and builds.
- [ ] `top`/`bottom` follow the way a feature grows, not the world (cost the probe three mistakes). At least say which way the face points in every error about it.
- [ ] Snap fits: give the hook's arm, catch and holding-face coordinates in the digest; `check latched(...)`; say why a contact counts as a collision (W0570) rather than a snap.
- [ ] Polygon faces by index shift when points are inserted: named points or segments.
- [ ] Arbitrary directions: `along` takes only ±x/y/z; radial copies (`at circle`) all face one way.
- [ ] A heavy-solid warning (an 800 g solid head was visible only in the bill of materials).
- [ ] `gap()` for parts meant to touch (a lid resting on a rim fails `gap >= 0.2`): a `seated`/`clearance(featureA, featureB)` measure.
- [ ] `check moves` treats a screwed part as loose while the automatic check treats it as held; "`screw` with `desk` on it falls over".
- [ ] A made part floating above what it should stand on gets no warning (W0548 covers reference parts only).
- [ ] Rendering for looks (Astra): soft light, ground shadow, filament colours, so vibe designs can be judged.

## Agent cases: left open (nb15–nb27)

- [ ] Cat phone stand still fails on looks: the agent describes a plain block in `seen:` and calls it a cat. Organic tools first (features on freeform faces, above), then retest. No reviewer model (user's call).
- [ ] An agent can still skip `looks(...)` on a vibe request (nb25); a prompt line has not been enough.
- [ ] W0549 and the requirement-comment keyword match are a heuristic. Replace them if ports get a better signal (a held device's own sockets).
- [ ] Cable route (W0554): a rigid plug turning a corner is not modelled, only the passage's cross-section.

## Later

- [ ] Simulation
