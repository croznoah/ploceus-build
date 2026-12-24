# Checks log

Every change made to the checks since the `checks-ui` branch, newest first. Each entry says what
changed, what it does to results, and where the code is. Add to the top when the checks change.

## Drawings a shop can work from without the 3D model

- **Every face is said.** Heights of steps, edges, pockets, slots, radii, chamfers, slopes, cones and balls now have their sizes and
  places. Before, a drawing had the overall sizes and the holes, and a step's height was missing.
- **In the notes:** teeth, module and pressure angle of gears, threads, knurls, lettering and its font, and holes at an angle.
  What is alike is one note: `18x Ø6 EQUALLY SPACED ALL ROUND X 50, Y 50, AT Z 14, 42 AND 70`.
- **More sheets where one is too busy.** A crowded view is drawn again, larger, on a sheet of its own. Lofts, sweeps and other curved shapes
  get tables of points along their outlines, or their width all along where they are round. The notes say how near these are (0.05 to 0.4 mm).
- **Held to it by a test:** each number of a design is changed a little, and the sheets have to change with the shape.
- Code: `cover.rs`, `sections.rs` and `layout.rs` in `crates/ploceus-drawing/src/`.

## Tolerances, and drawings laid out again

- **How exact a part has to be.** `datum A arm.base.bottom`, `tolerance arm.bore H7` (or `0.05`, `limits [0, 0.02]`, `position 0.1 to A, B`,
  a length, a general class) and `finish arm.base.top Ra 1.6`. A line that cannot be meant is an error with the line to write (E0646).
- **Too fine to make.** A tolerance or finish finer than milling, sheet, moulding or casting holds is told (W0773), and `check makeable`
  fails until it is loosened. On a printed part it is W0646.
- **`stackup`** takes these lines, then the part's general class, before its own guess for a length.
- **A cutter does reach the walls of a pocket.** Shallow square pockets in machined parts could be told "no straight cutter reaches" their
  walls (W0762), and fail `makeable`, though they are open at the top. The spots tested could sit exactly in a corner.
- **In the app** one too fine to make shows on How it's made, or Printability for a printed part. The rest are on the drawing.
- **Drawings** have the tolerance frames, datums and finish marks, and a new layout: the largest scale that fits, views spread over the
  sheet, long parts lying along it, each size once, notes in a column with lines that do not cross, no view that repeats another.
- Where the numbers are from: `docs/tolerance-sources.md`. Code: `crates/ploceus-eval/src/precision/`, `making/shape.rs`, and
  `exact.rs` and `layout.rs` in `crates/ploceus-drawing/src/`.

## Welds, shaking and quicker vibration

- **Welds.** `weld arm to base fillet 5 mm` or `weld a to b butt` joins two parts. The build finds the corner between them,
  and warns when a bead is too small, too large, or has no room (W0645); parts that do not weld say why (E0645). Welded
  parts are solved as one piece, and no longer count as loose.
- **`weld_safety(part)`** shares what goes through each joint along its beads and holds the throat against Eurocode 3 or 9.
  Aluminium is also checked beside the weld, where the heat leaves it soft. **`weld_fatigue(part, cycles: N)`** does the
  same for a load that comes and goes, in the bead and in the part beside it. The Welds page draws each bead in
  the colour of how much of its strength is used. Checked by hand formulas in `ploceus-sim/src/welds.rs`.
- **Shaking.** `shake_distance`, `shake_stress` and `shake_safety` say how far a part goes, and whether it lasts, when a motor
  shakes it (`at: 3000 rpm, by: 0.2 mm`) or on a ride (`by: truck`). The Vibration page plays the swing, colours the part by
  strength used, and draws movement by speed. How much a material swallows is assumed by its kind and said.
- **Vibration answers in time on rounded parts.** Rounds are meshed more coarsely and elements grow faster away from them:
  `natural_frequency` of a filleted bracket went from out of time to 1.8 s, within 1% of the fine answer.
  Several checks on one part share one solve. When time does run out, the slowest ways it rings that are already
  settled are the answer, and `resonance_gap` and the shaking checks refuse if they need faster ones. `resonance_gap` now looks
  at every way up to well past the speed asked about; it used to look at the slowest six.
- **What to use when it gets hot** no longer offers hardened tool steel in place of an aluminium bracket.
- **10 kN is shown as 10 kN.** Forces of 10,000 N and up, and speeds, accelerations and powers as large, were printed
  ten times too small in the build's summary. The checks themselves used the right numbers.
- **How it's made** no longer lists what is fine.
- Where the rules are from: `docs/rule-sources.md`.

## Flat patterns, more materials and better numbers

- **Laid flat.** A bent part's How it's made page draws what it is cut from, with its folds. New
  checks `flat_length(part)` and `flat_width(part)` say whether it fits the sheet. Each bend's
  length comes from the material's K factor (`k_factor` of your own material replaces it).
- **DXF.** `ploceus build x.weave --dxf dir`, or Export in the app: one file for each part made of sheet, full
  size, with cuts and bend lines on layers of their own. `ploceus drawing` adds a sheet with a bend table.
- **19 more materials**: 3003 aluminium, O1, A2 and D2 tool steel, ductile iron, PVC, UHMW,
  polyurethane, natural rubber, polyethylene and XPS foam, maple, walnut, cherry, beech, Douglas fir,
  toughened glass, borosilicate glass and alumina.
- **Numbers seen only in search results were looked for at their source.** What changed answers most: cast
  A356 bears 55 MPa over and over, not 90. Grey iron 50, not 97. HIPS softens at 93 °C, not 84. Nitrile
  and EPDM rubber are used up to 115 and 121 °C. Rubber is held to 40 % for good, not 50. Acrylic,
  PC and glass epoxy have fatigue curves from tests, and ABS, HDPE and PP now creep by data sheets.
- What was not found is said in each material's `sources`: tool steel O1 and A2 take D2's strength
  across the bar, and moulded HDPE, PP and HIPS have no fatigue curve.
- Code: `crates/ploceus-eval/src/making/pattern.rs` (unfolding), `crates/ploceus-drawing/src/dxf.rs` and
  `flat.rs`, `crates/ploceus-sim/src/stock.rs`, `pattern` in `ui/src/simulation/panel.rs`.

## Materials, and how parts are made

- **One table of materials.** Strength, weight, heat, fatigue, creep, wear and expansion all read
  the same rows: 60 or so metals, plastics, woods, composites, rubbers, glass, porcelain and filaments. Each
  number has a source in `docs/material-sources.md`. Weight and strength no longer disagree about one.
- **A material is required.** A made part with none, its own or the printer's, is an error (E0622),
  and so is a name Ploceus does not know. Nothing counts as PLA any more, except a reference part
  that does not say what it is. A STEP file's parts get theirs where it is included:
  `include "arm.step" material al6061`, or `reference`. A plain `material.yield` in a check now means the
  one material all the parts are of; where they differ it is an error that says how to name one.
- **Suggested fixes** that turn a part (`part lid material PETG print: -y {`) keep its material.
- **Your own.** `material my_alloy from al6061 { yield: 310 MPa }`, and `part arm material my_alloy`.
- **Printed rules only for printed parts.** Layers, infill, supports, the bed and filament are left
  out for a part that is machined, bent, cut, moulded or cast. The same plastic moulded is as strong
  every way.
- **How it's made**, a new card: `makeable(part)` and `setups(part)`, and W0760 to W0772. Machining
  looks for sharp inside corners, faces no cutter reaches, deep pockets and holes, thin walls. Sheet
  looks at thickness, bend radius, short legs and holes by a bend. Moulding and casting look at
  draft, thick and thin walls and what is caught in the mould. With `made:` on the part they are
  warnings; without it, a note.
- **Fatigue** has curves for most metals, some plastics and wood. A load over what the part takes
  even once now says so, and each answer names where its curve is from.
- **Heat**: metals are judged by the temperature they are used up to, not a softening point. Up to
  100 °C over it is a warning, beyond that a fail. `material.softening` of a metal or wood reads as
  that temperature, so a design changed from plastic to metal keeps its checks.
- **Glass** left under a load is judged by how long: it does not sag, but bears 19 MPa for a minute
  and about 7 for ten years, as the glass design rules say. Its safety factor says that a few in a
  thousand break at less than half the mean. Glass and porcelain were read again from the makers'
  own sheets: glass is used up to 110 °C, not 300, and stoneware is gone for want of a source.
- **Creep** leaves metals alone at room temperature, but for zinc, which does creep.
- Code: `crates/ploceus-sim/src/material.rs` and `stock.rs` (the table), `crates/ploceus-eval/src/`
  `material.rs` (`demand` is the error), `matprops.rs`, `making/`, and in the app `specs` in
  `ui/src/model_view/menu.rs` (Material and Made on a part's page) and `making` in `ui/src/simulation/panel.rs` and `answers.rs`.

## Merged into `master`

- The new studies use the project's own maths functions, as every other check does, so they answer
  the same on every computer.
- One setting, `walls`, now says how wide an element may be in a thin wall. `master` and Flexing
  each had their own.
- Studies get `master`'s fixes to the mesh: small slivers are tidied, and a mesh that misses more
  than a tenth of the part is made again. Parts together judges the stress beside a clamp as
  Strength now does.
- Code: `faceted` and `given` in `crates/ploceus-eval/src/sim/fea.rs`, `result_of` in
  `crates/ploceus-sim/src/fea.rs`.

## When a check runs out of time

- The page is one line and one button, **Solve it again**. The repeated message, the check's row,
  Build details, Ask agent and Export are gone from it.
- Opening the page of a study that ran out tries it once more by itself.
- **Solve it again** did nothing before, on the Strength page too: the app skipped a rebuild of the
  same text, and the engine remembered the build with the unanswered check. Both now solve again.
- Code: `late` in `ui/src/simulation/panel.rs`, `build_again` in `ui/src/real.rs`,
  `put_model` in `crates/ploceus-eval/src/cache.rs`, `again` in `crates/ploceus-eval/src/kept.rs`.

## Less text, and the chat chip removed

- The pages of Checks show cards, short tags and one-line rows where they had paragraphs. Gone are
  the line that explained each page and the notes under each list. The agent can explain those.
  Hover the headline for what a page is for.
- An opened check shows its line in the design and, when it fails, the fix. The build's full
  answer shows when you hover it.
- Warnings and build details are one short card each, with the whole message on hover.
- **Assumptions** list what is counted and what is not as tags. **Simulation details** show the 3D
  peak beside the stress the safety factor uses.
- The bending controls under the colours are always open. The button that hid them is gone.
- The chip with the design's name on the chat box, its menu, and the label it put over sent
  messages are gone. Questions asked from Checks name the load and the place in their own words.
- Code: `ui/src/simulation/panel.rs` (`cards`, `tags`, `brief`), `strength.rs`, `viewport.rs`,
  `ui/src/chat.rs`, `ui/src/chat/strength.rs`.

## Six new studies

Each has checks for the design, its own page with colours, and a file of solver tests. A page is
listed when the design has what it needs, and works without a check in the design.

- **Vibration**: `natural_frequency(part)`, `resonance_gap(part, at: 3000 rpm)`. The speeds a part
  rings at, up to six, each played on the model. A load given in g or kg rides on it and slows it.
- **Heat stress**: `heat_stress`, `heat_deflection`, `heat_safety`. A held part grows as it warms,
  presses on what holds it, and gets softer and weaker. It takes the temperatures from the heat in
  the design, or one temperature with `at: 60 degC`.
- **Parts together**: `assembly_stress`, `assembly_safety`, `joint_gap`. Parts press on each other,
  slide with friction and come apart. Screws are found and tightened; `glued:` glues parts.
- **Flexing**: `flex`, `flex_strain`, `flex_force`. Follows a part that bends a long way, step by
  step. TPU and other soft materials are solved as rubber.
- **Material to spare**: `spare_material(part, safety: 2, bend: 1 mm)`. What carries next to nothing
  under all of a part's load cases, and round holes to take it out. The holes are cut on a copy and
  solved again before they are offered. **Cut these holes** writes them in the design.
  Holes keep 2.4 mm from every side of the part, steps included, and are no deeper than six times
  their width.
- **Heat over time**: `heating_time`, `cooling_time`, and `temperature(part, after: 5 min)`. On the
  Heat page, switch between Settled, Warming up and Cooling down, then play or drag through it. It is
  solved on the same grid as the settled heat, so both end at the same temperatures.

What they leave out:

- Vibration takes damping as 2% of critical. Printed PLA was measured at up to about 1.6%
  (<https://pmc.ncbi.nlm.nih.gov/articles/PMC9147211>).
- Flexing keeps the material's stiffness as when straight, so past the stretch it takes once, how
  far it bends is only a guide; the page marks that in red. A part does not touch itself or others.
- Screws are taken as snug for plastic unless the check gives `tight:`. Threads are not modelled.
- A study has a set time to finish in, so on a busy computer one can run out (see above).
- Spare material suggests round holes only. **What is left** is a guide to a shape, not a part to
  print.

Also changed:

- W0740 and N0641 say that a part held only through other parts can be checked with
  `assembly_safety`.
- While the app is open, a rebuild that does not change what a study depends on does not solve it again.
- Not built, as asked: warping while printing.
- Code: `crates/ploceus-sim/src/` (`modal.rs`, `assembly.rs`, `nonlinear.rs`, `lighten.rs`,
  `thermal.rs`, `softening.rs`); `crates/ploceus-eval/src/studies.rs` and `physics/studies.rs`;
  `ui/src/simulation/study.rs`.

## Heat and fatigue in colour

- **Heat** colours every part in the solve by temperature, with a scale in °C, a callout on the
  hottest place, a list of the hottest place of each part, and a reading under the pointer.
- When the hottest place is shut inside a case, the case turns see-through in the colour of its
  own mean temperature. Picking the case in the list shows its colours in full.
- **Fatigue** colours the loaded part by how much of its fatigue limit each place uses. 100% lasts
  exactly as many loads as the check asks for; more than that breaks sooner. It counts the weaker
  bond between layers and loads that reverse.
- The fatigue check leaves out sharp inside edges and the colours show them, so the page says so
  when the two differ.
- Size, stability, water, fit and motion keep no colours: each answers with one number, not one
  for every spot.
- Heat uses the temperatures the build already worked out. Fatigue uses the same 3D solve as the
  Strength page, so each load case is solved once.
- Code: `ui/src/simulation/field.rs`, `viewport.rs`, `panel.rs`, `answers.rs`;
  `Model::heat` in `crates/ploceus-eval/src/physics/heat.rs`; `endurance` and `holds` in
  `crates/ploceus-eval/src/sim/fea.rs`.

## Walls and infill in the simulations

- Before this, strength took every printed part as solid plastic. Infill and walls only changed
  the printed weight and the filament.
- Now `printer { infill: 15, walls: 2 }` counts in:
  - strength, deflection, buckling, fatigue, creep and pressure (3D solves and formulas alike);
  - weight, wherever a simulation uses it: gravity loads, tipping, drops, settling, moving parts;
  - heat flow through printed parts.
- **Solid is the default.** A design that gives no infill is taken as 100%, and its checks say so.
  The printed weight assumed 15% before; it is 100% now too, so the two agree. A design with no
  `infill` therefore shows a higher printed weight than it used to.
- Wall thickness comes from the nozzle: walls × 1.125 × nozzle at the sides (0.9 mm for two walls
  and a 0.4 mm nozzle), and four layers at the top and bottom.
- Metal parts, reference parts and parts with a gyroid or lattice core are solid as before. The
  core is still left out of the strength, and the check says so.
- `check mass()` is still the part as modelled. `check printed_mass()` is as printed.
- Saved 3D solves from before this change are no longer shown as this design's result. They can
  still be opened from the list of runs.
- Speed, on the wall hook with four load cases: 491 ms before, 437 ms after when solid (load cases
  on one part now share a stress system), 576 ms with 15% infill. The other examples timed take the
  same time as before.
- Results for solid parts are the same as before.
- Not modelled: the infill itself being crushed or buckling, and thin skin dented between its
  lines. The pattern is taken as gyroid, as the printer block has no setting for it. Moving parts
  spread their printed weight evenly.
- Infill stiffness follows Bean, Lopez-Anido and Vel (2022),
  <https://www.mdpi.com/2076-3417/12/4/2180>.
- Code: `crates/ploceus-sim/src/infill.rs` (the model), `fea.rs`, `buckling.rs`, `thermal.rs`;
  `crates/ploceus-eval/src/sim/`, `physics/`, `printing/`, `material.rs`.

## Wording

- The Strength page's **Assumptions** say what is inside the part: solid, or its walls, top and
  bottom layers and infill in mm and percent. They warn when solid is only assumed.
- The Printer page says that infill and walls count in strength, weight and heat.
- The agent's instructions (`agent-eval/kit/`) and the language help say the same.

## New Checks pages

- **Checks** is a card over the model: a list of questions (strength, printability, fatigue, fit,
  size, heat, stability, water, motion), what needs attention first, each with a page of its own.
- **Strength** shows one load case at a time: safety factor and displacement against their limits,
  the most stressed places by name, and the load, what holds it and the material, edited in place.
- The model view has the load, supports and picked place marked over the colours, a scale that
  switches between stress and displacement, and controls that play the bending.
- After a build, the chat shows a card of the load cases. Each opens in Checks, and a failed one
  offers what to ask next.
- The engine also gives a part's stiffness and what is inside it as numbers, for these pages.
- Code: `ui/src/simulation.rs`, `ui/src/simulation/`, `ui/src/chat/strength.rs`.
