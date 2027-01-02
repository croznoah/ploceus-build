---
name: ploceus-params
description: Ploceus file structure - design line, param with ranges, let, units (lengths to stresses, temperatures, times), arithmetic, size() and corners(), check and require, materials and their properties, the printer, variants, loads and supports, and designs with several parts. Load when writing a new design file or adding parameters, checks, a printer, variants or loads.
---

# File structure

```
design name "one-line description"        // optional, first

param height = 18 in 10..40                // adjustable value; range is checked on every build
param width  = 60mm                        // a range is optional
param belt   = 9 mm in [9, 15]             // or the only values it may have (even steps: `in 2..6 step 2`)
param angle  = 30deg
let outer = size(width + 2*wall, 40)       // derived value; cannot be changed directly
let holes = corners(width - 8, 32)
let odd   = i % 2                          // remainder (inside a `for i in …`)
let peg(d, h: 6) = cylinder(d: d, h: h)    // a function of your own: `pin = add peg(4) at …`, `peg(4, h: 9)`

part box material PETG { ... features ... }
part lid material PETG { ... }

check single_solid(box, lid)               // each part is one piece
check fits_bed(box, lid, bed: size(220, 220, 250))
require wall >= 1.6                         // any comparison; fails the check if false
check volume(box.cavity) >= 30 ml           // measures, re-tested on every build
check min_wall(box) >= 1.6
for p in [box, lid] { check min_wall(p) >= 1.2 }   // the same check for several parts
check moves(hook, load: 2 kg at hook.tip) <= 1 mm   // stays on its pegboard with a bag on it
check lands(die, in: tray)                    // a dropped die reaches the tray
check mass(box) <= 80 g                       // solid, in its material
```

Measures for `check` lines (each prints its value, pass or fail):

- `volume(part)`: the solid's volume; `volume(part.feature)`: what that feature added or removed when it was made (the room a cavity gives for things put in it). It does not see later cuts: for how much liquid it holds, use `water_held(part)`. Units `mm3`, `cm3`, `ml`.
- `width(part)`, `depth(part)`, `height(part)`: its size along x, y, z. With `part.feature` these measure the feature’s world-aligned extent at its build step (clipped to stock, not a tilted slot’s local dimensions). A feature made several times is measured copy by copy and every copy must pass; the detail names the worst (`width(comb.slots) is 3 mm (smallest of 24 copies, [3]; …)`); `comb.slots[2]` measures one copy. `bottom(part)`, `top(part)`: the z of its lowest and highest point (`check bottom(body) >= 3`). `volume(part.feature)` counts all copies together. A measure refuses a named argument it does not take.
- These can be added, subtracted, scaled and compared with each other: `check top(lid) - top(box) <= 0.5`, `check height(a) + height(b) <= 120`, `check volume(tray) >= 2 * volume(cup)`, `check abs(top(l) - top(r)) <= 0.1`. So can `gap`, `clearance`, `min_wall` and `mass`; any other check is compared with a value on its own.
- `min_wall(part)`: the thinnest wall between opposite faces (up to 26 degrees from parallel), and what is left under the point of a pit. Thread ridges are left out, and so are spots under 0.5 mm² (engraving that faces a slot over a few tenths of its depth), so a small change can move the answer to another wall. Raised lettering and thin beads are measured too: hold the walls to the size they need and see to the letters' own stroke (`bold: true`), rather than lowering the limit for all of it.
- `gap(a, b)`: the closest distance between two parts (0 when they touch or overlap).
- `seated(lid, box)` (features too, `seated(lid.skirt, box.rim)`): for parts meant to touch, pass when they touch over some area and nowhere run into each other (into a `soft` part they may); the detail gives the touching area, or how far apart they are and which way to move. `clearance(lid, box)`: the play where they face each other but do not touch (a skirt in its opening, a pin in its bore), leaving out where they touch. A lid on its rim is `check seated(lid, box)` and `check clearance(lid, box) >= 0.2`, not `gap >= 0.2` (that is 0 when they touch).
- `tip_angle(part)`, `tip_angle(part, with: phone)` or `with: [a, b]`: how far it can be tilted before it falls over, standing as modelled on its lowest points, with what it holds (reference parts) counted in. Negative means it falls over by itself. `check tip_angle(stand, with: phone) >= 10 deg`. Bought feet under it (`part foot[i] bought`) are stood on without being named. The result also says what push, level at its top, starts to tip it. Model it in the pose it is used in, and give the held object its real size and place. Masses come from each part's material, a printed one's with the walls and infill it is printed with (the result says each); a part with none is taken as PLA, so a heavy held object counts too light. Screws, nuts and bearings on `hardware` lines count where they sit.
- `mass(part)`: the solid part's mass in its material (its own `material`, else the printer's, else PLA, said in the detail). `check mass(box) <= 80 g`.
- `water_held(part)` (`<= 1 ml` for what must run dry, `>= 100 ml` for what must hold): the water left standing on it after rinsing from above, as it sits on a flat counter, up to where each basin spills over, and where it pools. The part by itself: what stands in it takes no room, so under a mug on pads it is less. Water in a through-hole stays when the part sits flat on the counter (it has nowhere to go); it runs away only through a gap under the part (feet, a raised base, a channel out to the edge). `check water_held(soap_dish) <= 0.5 ml`.

- `moves(part)`, `moves(part, load: 2 kg at part.tip)`: let go where it is modelled, with the other parts held fixed, how far it moves (mm, the most any point of it goes) before something holds it. For anything hung, pinned or resting on another part: a hook on a pegboard, a shelf on pins, a bracket on pegs, a lid on a box. The detail says what holds it and where, or how it comes loose ("it turns 76 deg about `board.panel` near (…) and falls clear of everything"). `check moves(hook, load: 2 kg at hook.tip) <= 1 mm`.
  - `load:` a force (`20 N`) or the weight of a mass (`2 kg`, `500 g`), straight down unless `toward: +y`; `at` where it acts: a point `{x, y, z}` or a feature of the part (`hook.tip`: its middle). No load: its own weight only.
  - `against: [board, pins]`: only these are held fixed (default: every other part). `friction: 0.5` (default 0.3, about PLA on PLA; `0` for none).
- `looks("…")`: a look the design must have, in words ("a cat's face from the front: round head, pointed ears, whiskers"). Nothing measures it: every render prints it above the views to judge the picture against. Until you add `seen: "front: …; side: …"`, what the views really show in plain shapes, it is a warning (W0553). `ploceus build design.weave --detail N0112` gives the outline from the front, right and top as numbers.
- `visible(phone.body.side(-y))` or `visible(phone.screen)`: the percent of those faces seen straight on, nothing of another part in front (a screen, a label, a button, a light); says what covers the rest. `check visible(phone.body.side(-y)) >= 90`; with no number, more than half of it must be seen.
- `plugs_in(phone.usb)`: a plug and its cable can reach that `port` (a socket cut with `port(w, h)`): about 3 mm of room round it and 30 mm straight out of its face (the plug and the first bend of its cable; `port(9, 3.2, plug: 40)` for a longer one), the table included, clear of every made part, its own included. Fails with what is in the way and how far out; a `bought` or `reference` part in front of it may be the plug itself, so that is only said. Every build then follows the cable from the plug's end out of the design (W0554 when it cannot get out, or only through a closed tunnel a plug cannot pass).
- `installs_over(cap, cables)`: the part goes on over something already in place, taken as running on past its ends (a cable with a plug at each end, a fixed rod or pipe), so not threaded over an end: only a straight move square to it, through an opening at least as wide. Says which way the opening faces, or how much too narrow it is (a clip that must flex). `opening: +z` asks for that side (a rod lifted out upward); `along: z` when what is in place is not plainly long and thin.
- `lands(part, in: tray)` (or `on:`): let go where it is modelled, does it come to rest on that part (or `tower.tray`, a feature)? Pass or fail, with where it stopped and what it touched on the way: "`die` stops on `tower.baffle2` … and never reaches `tray`". For paths of falling things: a die through a dice tower, a coin into a bank, a pill down a chute. Model the falling thing as a `reference` part at its real size where it is dropped in, and its target. Takes `against:` and `friction:` too: with two dice in one tower, give each `against: [tower, tray]` so the other does not get in its way.

  Both follow the part slowly, step by step: no speed, no bounce, no tumbling. It slides wherever friction cannot hold it, tips over edges and falls, and stops where it is held (a die stops on any flat stretch, so slope the path all the way to where it should end up; a die turning over a baffle's tip needs a gap wider than its diagonal, 1.4 times its size). Not modelled: strength and bending (parts are rigid), springs and snap fits, glue (screws are modelled: a screw through a part's hole into another part, or from another part into its tapped hole, holds it as a pin with a head; the detail names them), and the friction of a jammed fit beyond the simple friction cone. Model parts touching or apart, not overlapping: an overlap of more than 0.15 mm is reported instead of a value.

  Every build also does this by itself, with what is modelled:
  - A `bought` or `reference` part touching nothing, with something under it (a die in the top of a tower, a coin over a slot, a phone above its slot), is dropped. A `drops:` note says where it comes to rest and what it touched on the way. If it was let go inside a made part (walls all round it) and stops still inside it, walls rising past it, that is warning W0540: the die never comes out.
  - To have it *placed* where it comes to rest, write `dropped` on it: `part phone reference dropped { … }`, modelled close to where and how it will rest, touching nothing, after the parts it lands on: the drop only settles it, so start it in the pose it should end in. The build lets it fall and moves it there (a `dropped:` note says how far it fell and turned and what it rests on), and every check after it (`tip_angle(stand, with: phone)`, overlaps, gaps) sees it at rest. Read the note: it names what it rests on and how low its lowest point went; check that against where you meant it to go. Use it instead of working out a leaning phone's exact position by hand.
  - A made part held up by another part (a hook on a board, a shelf on pins, a caddy straddling a rim, a knob on a shaft) is let go with the `bought` and `reference` parts resting on it as loads, their weight from their volume and material (solid PLA if they name none, so a box standing for headphones weighs as much as solid plastic: give it `material` or a size close to the real weight). Its part line says what it `stays on` (when that is one of these, or it carries one), or W0541 says it comes loose and how. Parts joined by screws (a screw hole whose screw bites into the other part, or into nothing modelled: a wall) and parts in an `assembly` joint are left where they are.

Turn every measurable item of your requirements list into one of these, so an edit that breaks one shows as a FAIL line (a simulated one when `ploceus test` runs it).

Write items in this order: `design`, `printer`, `param`, `let`, `part`, then loads, `variant`, `check`/`require`. `//` starts a comment.

## Values

- Numbers: `40`, `2.5`, `-3`. A bare number takes the unit the digest prints for what it is compared with or added to: mm for a length, degrees for an angle, g, °C, MPa, N, N·mm, W. Units: lengths `mm cm m inch ft` (`3/8 inch` is a fraction of an inch), angles `deg rad`, `mm2 cm2 mm3 cm3 ml`, mass `g kg lb oz`, force `N kN lbf`, stress `Pa kPa MPa GPa psi ksi`, time `s min h day year`, temperature `degC degF` (a difference: `K`), power `W kW`, energy `J`, angular speed `rpm`. Join units with `*` and `/`, no spaces: `N*mm`, `N*m` (torque), `g/cm3`, `m/s`, `m/s2`, `N/mm` (stiffness). A sum or a plain param takes a unit behind a bracket: `(h + 4) mm`, `(load_kg) kg`. Products and quotients carry their units (`20 N / 4 mm2` is 5 MPa) and mixing kinds is an error; a mass beside a force is its weight (`2 kg > 19 N`). `60 degC - 20 degC` is `40 K`; a limit less a margin is `80 degC - drop * 1 K`; a temperature is not multiplied (scale `t - 20 degC`, a difference, instead).
- Materials as values: `material(PETG).yield`, `box.material.softening`, or plain `material` (the printer's): `density`, `E`, `yield`, `poisson`, `softening` (heat-deflection temperature), `glass_transition`, `expansion`, `conductivity`, `specific_heat`. Typical datasheet values, along the layers. `check material.softening - 10 K >= 60 degC`.
- Arithmetic: `+ - * /` and parentheses, e.g. `board_l + 2*wall + 6`.
- Functions: `min(a, b)`, `max(a, b)`, `abs(x)`, `round(x)`, `round_down(x)`, `round_up(x)` (to a whole number; `floor` and `ceil` are the last two; to a tenth: `round(x * 10) / 10`), `sqrt(x)`, `pow(x, 3)`, `sin(x)`, `cos(x)`, `tan(x)`, `asin(x)`, `acos(x)`, `atan(x)`, `atan2(y, x)`, `pi`.
- One value or another: `param depth = if lid > 3 then 12 else 8`, anywhere a value goes (`if a > b then x else if … then … else y`); only the one taken is worked out. Several at once: `if a > b and b > 2 or c == 1` (`and` before `or`; brackets work), in a `for … if …` too.
- How high a face lies: `body.top.z` (`.x`, `.y` on faces across those axes; a level face only), as in `at {z: base.top.z + 4}`.
- Points from a formula: `[for i in 0..8: [i * 5, 3 * sin(i * 45)]]` is a list with one item for each whole number, **both ends included** (here 9 points). Two at once, for a field of points: `[for i in 0..2, j in 0..3: {x: i * 20, y: j * 15}]`. It works wherever a list does, and mixes with written items: `polygon([[0, 0], for i in 0..8: [i * 5, 10 + sin(i * 45)], [40, 0]], h: 4)`, `at [for i in 0..5: {x: i * 8, y: i * i}]`. For a closed outline round a circle stop one short: `spline([for i in 0..23: [20 * cos(i * 15), 20 * sin(i * 15)]], h: 5)`. The ends can be params (`0..n`). To go backwards, subtract: `for i in 0..n: [n - i, 0]`. To leave some out: `[for i in 0..8 if i != 4: {x: i * 10}]`. Use this instead of working coordinates out elsewhere and pasting them, so the params still change the shape.
- **The same lines for each number**: `for i in 1..8 { … }` round whole lines writes them once per number (both ends included; a single line can follow a colon: `for i in 1..3: rib[i] = add …`), at the top level, inside a part and inside `assembly`. A name with the number in brackets is one name for each: `part blade[i] material PETG { … }` makes `blade1` to `blade8`, and `blade[3]` names one of them anywhere. `for i in 1..8 if i % 3 != 0 {` leaves some out. How many may be worked out: `let n = floor((length - 10) / 8)`, then `for i in 1..n {`. Two counters at once: `for i in 1..3, j in 1..4: key[i][j] = cut …` makes `key1_1` to `key3_4`. A name cannot hold a number below 0: count from 0 and subtract in the sums. In quotes, `"{i}"` is the number and `"{i * 5}"` a sum:

```
for i in 1..3 {
  part roller[i] material PETG {
    body = cylinder(d: 16, h: 10) at {x: 25 * cos(i * 120), y: 25 * sin(i * 120), z: 5}
    mark = cut text("{i}", size: 9, depth: 0.6) on body.top
  }
}
assembly {
  for i in 1..3 { roller[i] hinge +z at {x: 25 * cos(i * 120), y: 25 * sin(i * 120), z: 5} continuous }
}
for i in 1..3 { check gap(roller[i], base) >= 0.5 }
```
- Over a list instead of a range: `for p in pts: [p[1], p[2] + 3]` inside a list, and round whole lines `for w in [4, 8] { … }`. Two names give the number too, from 1: `for i, day in ["Mon", "Tue"] { part lid[i] { body = box(20, 20, 3) at {x: i * 22}; name = cut text(day, size: 6, depth: 0.6) on body.top } }`. A `let` written as a list works by its name (`for i, day in days {`).
- One item of a list: `cols[2]`, `cols[2][1]`, counted from 1.
- `size(w, d)` / `size(w, d, h)`: a size; `outer.x` reads one value back.
- `corners(w, d)`: 4 points at the corners of a w x d rectangle centred on a face.
- `hexgrid(pitch, d: 80)`: a honeycomb of points within a circle, one in the middle (`w:`, `h:` for a rectangle; `along: y` turns it, `centre: {…}` moves it).
- `row(n, pitch)`: n points in a line along the face's x, centred; `row(n, pitch, along: z)` runs that way (part directions) on any face. `grid(nx, ny, px, py)`: an nx x ny grid, centred (`py` defaults to `px`).
- Points: `{x: 10, y: -5}`; lists of points: `[{x: -12}, {x: 12}]`.
- Features: `body.top` (a face), `posts` (its copies' positions), `win.corners(inset: 1)`, `boss.center`.

## Printer

`printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG }`, once per design (constants only). Walls under two nozzle lines warn (W0530), lettering thinner than that (W0600) or under one layer (W0602) warns, a made part larger than the bed warns (W0620, as it lies when printed, `print: -y` included), `fits_bed(part)` uses its bed, and parts with no `material` are made of its material. Without it the digest's `printer:` note says what was assumed (0.4 mm, 0.2 mm, 220 x 220 x 250 mm, PLA). `infill: 15, walls: 2` say what is inside a part, for its strength, its weight in every simulation (`check printed_mass(box) <= 20 g`) and how heat crosses it. Without them it counts as 15% filled inside 2 walls, as slicers print: give a part that carries load the infill it needs (`infill: 100` for solid), and tell the user to print it so. One part otherwise than the rest says it on its own line: `part hook infill: 100 walls: 4 { … }` (plain numbers). Where a check says it gives way "in its infill", more infill or walls help most. `filament: 1.75 mm` is for the length it takes (the `material:` note).

How each part prints is a `print:` note: the side on the bed (as modelled, `part box print: -y {`, or `part frame print: tie.bottom {` for a flat face at any slant, `flipped` for upside down, or `print: auto` to have it picked for least support and a load path along the layers), and the faces that need support, bridges and islands there. With a `printer` block, or `print:` on the part, those are warnings (W0750–W0754) whose fix turns the part or reshapes the face; `check printable(box)` makes it a check. Fits: `cut hole(d: 8, fit: slide)` (press, snug, slide, loose) is cut larger for the nozzle, the way the hole lies as printed and the material's shrink; `clearance(slide)` is the gap a side for parts that slide together. Exports (`--3mf`, `--stl`) are in print pose, laid out on the bed. `ploceus docs printing` lists it all.

## Variants

`variant small { width: 40, wall: 1.6 }`: the design with those params changed (values may use the design's: `width: width * 2`). Every build builds and checks each variant with the design, and `ploceus test` solves its simulated checks too: one that fails fails the command. The digest's `variants` block gives each one's sizes, its failed checks and the problems the design itself does not have. A name that is not a param, or a value outside its range, is an error on the variant's line.

## Loads, supports and strength checks

```
fixed bracket.screws                         // held: screwed, glued or clamped there (several: a, b)
rests bracket.plate.side(+y)                 // lies against a wall or table, which only pushes back
load 1.25 mm on clip.lip toward +x             // pushed that far (a snap arm, a clip opened): `ploceus test` finds the force, `flex_force(clip)` says it
load 30 N on bar.body.side(+z) toward -z within x 80..100   // only that stretch of the faces (also after `fixed`, `rests`, `pressure`; `within x 0..40, z 10..20`); a face is held over all of it, so say `within` where only part of it is glued or clamped
load 20 N at hook.tip toward -z              // a force at a point or a face's middle; one place a line. It always has a unit and says which way it pushes
load 5 N at {x: 9, y: 0, z: 4} on pinion toward -x   // at a point of one part, where others are near it (a gear's tooth)
load 2 kg on shelf.top                       // a weight, spread over the face, down (a param or a sum too: `load (soil_kg * 1 kg) on …`)
load 1.2 kg on shelf.top height 35 mm        // the same with its middle 35 mm above the face (matters when it shakes or leans)
load 60 N on wheel.tyre.side toward +y       // a round side is one face: say which way it pushes
load 800 N on lug.bore toward +x             // a pin or bolt in a hole: it presses on the half it is pushed against, the build sees to that
load 80 N on tray.pad_l.top, tray.pad_r.top toward -z  // one load shared by several faces of one part, by their size
pressure 0.2 MPa on tank.cavity.walls        // pushes into the faces
torque 2 N*m on shaft.end around +z          // always its axis; counterclockwise as seen from where it points
gravity                                      // the made parts' own weight (`gravity toward -y`)
loadcase lean { load 150 N on bracket.arm.side(+z) toward -z }
load 5 N at clip.tip toward -z cycles: 10000 for: 1 year   // comes and goes; stays on (fatigue, creep)
```

Faces are named as anywhere else (`part.feature.face`; `part.feature` is all its faces); a point `{x, y, z}` is put on the nearest part's surface. `fixed` and `gravity` lines outside a `loadcase` hold in every case; other lines outside one make the case `main`, and a check with no `case:` answers for the worst of all cases; a case that loads the part and holds nothing leaves it without an answer. The digest's `loads` block lists each case with each load's point or face area, its direction and what the loads add up to.

Every build estimates them: a `structural:` note per loaded, held part and case gives deflection, peak stress and safety factor by a hand formula (a beam, plate or pressure vessel found from the shape; what `ploceus test` solved once a check asked), its assumptions and the print orientation it read; a `stress concentration:` note or W0644 names a sharp inside corner where the section steps and the fillet that brings it down. Strength depends on how it is printed: `part hook material PETG print: -z { … }` says which side is down (default: as modelled, -z; `print: auto` picks one), and pulling across the layers is weaker. Its walls and infill carry the load (see `printer` above); more walls help more than more infill. Gyroid or lattice cores are not in the numbers, so leave margin.

```
check deflection(bracket, at: bracket.lip.top) <= 1 mm
check stress(bracket) <= bracket.material.yield / 2
check safety_factor(bracket, case: lean) >= 2      // one case; otherwise the worst
check buckling(post) >= 3
check fatigue(clip, cycles: 10000) >= 1             // or `cycles:` on the load line
check creep(shelf, for: 1 year) <= 2 mm             // or `for:` on the load line; `temp: 40 degC`
check snap_strain(lid.clip) <= 0.02                 // a snap_hook as it passes its catch; take the limit from what the line says its material takes over and over (printed PLA lying 0.012, standing up 0.0045); one that cracks the first time fails at any limit
check hinge_strain(box.hinge, angle: 180 deg) <= 0.05   // each web a groove leaves, and all else that crosses the fold: cut the groove right across; grooves close together share the angle, slits right through a plate are not judged; `cycles: 1000`: it fails if it does not last
check pullout(lid.screws) >= 200 N                  // the hardware line's screws or inserts: their thread, the screw itself, the post round it
check strip_torque(lid.screws) >= 0.5 N*m
check bearing(strap.holes, load: 300 N, toward: +x) >= 2
check assembly_safety(arm) >= 2                     // with the parts it is screwed to or lies on
check spare_material(bracket) <= 0.3                // what carries nothing, and holes that take it away
```

Shaking by a motor, a fan or a ride (`natural_frequency`, `resonance_gap`, `shake_safety`), strength when hot (`heat_safety`) and arms or TPU that bend far (`flex_force`, `flex_strain`) are in `ploceus-sims`.

`ploceus build` solves none of these: each is `wait` until `ploceus test design.weave` runs it (all that have no answer yet, or only those named: `ploceus test design.weave safety_factor`, `… arm`). An answer is kept until a part, load or support it is about changes; then the check is `wait` again. So work on one check at a time, and run `ploceus test design.weave` once with nothing named before you say it is done. Each is solved finer and finer until its answer no longer moves, for as long as that takes. `not proven` is not a pass, and its line says why. Either the limit is kept by less than the answer may be off by (give it more room), or the check leaves out something the design states, and it names the one to add: `cycles:` of 1000 or more wants `fatigue` (at a weld `weld_fatigue`), `for:` on a plastic `creep`, a `heat` line `heat_safety`, a weld `weld_safety`, glue `assembly_safety`, a limit from `.yield` in a warm room `safety_factor`. `est.` (airflow, air_rise, fatigue, weld_fatigue, creep, wear, survives_drop) is an estimate: it can fail, never pass. Small details too fine to solve (lettering, tiny rounds, screw holes, each under 2% of the part) are left out by the build itself, which says so. To choose them yourself: `check safety_factor(cage, ignore: [heads, label]) >= 2` solves the part as if those lines were not written (also `deflection`, `stress`, `buckling`, `creep`, `fatigue`, `flex_`; not heat or weld checks). Safe to leave out: rounds and bevels that are for looks or for the hand and carry nothing (a plate's outer edge, a hook's tip). Not the round at the root of what is loaded: the part breaks there, and the peak without it is not its own. No simplified copy of the part is needed. Buckling is part of every strength answer: `safety_factor` and `assembly_safety` are never more than how many times the load buckles the part, or the parts together (a pressed rod, a blade bent on edge that tips sideways, a thin wall), and `deflection`, `stress`, `fatigue` and `creep` grow as the load nears that. The answer says so (`it buckles at 0.4 times these loads`): then make it thicker across its thinnest way, shorter, or brace it sideways; stronger material does not help. A part held only by `rests` stands, its feet free to slide apart as it bends: it is solved as long as the loads press it down inside its feet, and the build says when they tip it over. When no solve answers, the check is skipped and says what hand formulas give ("at most 40"): that is not proof, so make the shape easier to mesh (fewer tiny faces, no slivers where shapes nearly line up) or say in your reply that it is not proven. A `rests` wall is as stiff as 10 mm of the part's own material. A wall bracket is held by its screws and `rests` on the wall: `fixed` on its whole back would let the wall pull, which no wall does. A failed check carries a fix line.

A mechanism's housing is loaded by what its parts push on it: the stop takes the hand's force, the pivot the hand's force and the stop's together (a lever pressed down with 30 N, 60 mm in front of its pivot, its tail held down by a stop 20 mm behind the pivot: the tail pushes the stop up with 30·60/20 = 90 N, and the pivot takes 30 + 90 = 120 N down).

`fixed` on a pin's hole also stops the part turning on that pin. For a lever or a link, fix the pivot's hole and load every other hole and pad with what is pushed or pulled there, so that it balances about the pivot (500 N on a pedal 180 mm out, its rod 40 mm out: the rod pulls 500·180/40 = 2250 N); held at the pivot alone it is solved as an arm clamped there.

```
fixed body.mount                                      // its screws
rests body.back.side(+y)                              // the wall behind
loadcase pressed { load 90 N on body.stop.bottom toward +z
                   load 120 N on body.pivot.side toward -z }
check safety_factor(body, case: pressed) >= 2
```

## Parameters

- `param name = value in lo..hi`: the build fails if the value is outside the range, which is in the value's unit (`param tilt = 80 deg in 60..90`). Mark a value a user is expected to set with `@user` after it.
- A `let` written in a part belongs to that part, and one in a `for` round parts to that pass (`for i in 1..3 { let w = [46, 22, 36][i] … }`): two parts, or two loops, can each have their own `a`. One written at the top level counts everywhere. Lists count from 1.
- A function saves writing the same shape or formula again: `let name(a, b: 5) = …` with a shape, an outline, a number or a point; `b: 5` is what `b` is when left out. One that gives an outline takes its height where it is used: `let wing(s) = polygon([0, 0], [s, 0], [0, s])`, then `add wing(20, h: 3)`. It may use params and other functions, and counts in the file it is written in. In its text `"{a}"` is the value given.
- An outline with a name is given its height where it is used: `let key = polygon(…)`, then `body = key(h: 5)` in one part and `nest = cut key(grow: 0.3, depth: 5) on lid.top` in the other: `grow:` moves every side out (minus: in), so the pocket has the same gap all round.
- Give every dimension a user might ask to change its own `param`, and derive the rest from it with `let`, so one edit updates everything.
- Names are lower_snake_case. A feature cannot have the name of a param, nor a param or `let` a word of the language (`slot`, `hole`, `row`, `size`: write `slot_l`).

## Parts

Each `part` is a separate solid, built on its own. Features refer only to faces of their own part, but all parts share one coordinate system, so put each where it is when the object is assembled: give the part's first feature a position with `at {x, y, z}`. Compute positions from the same params and `let`s, so they follow when sizes change.

```
param height = 30
part box material PETG {
  body  = rounded_box(60, 40, h: height, r: 3)
  walls = shell body.top 2
}
part lid material PETG {
  plate = rounded_box(60, 40, h: 2, r: 3) at {x: 0, y: 0, z: height}     // sits on the box
  lip   = add rounded_box(60 - 4.4, 40 - 4.4, h: 3, r: 1) on plate.bottom // drops into the opening, 0.2 mm clearance
}
part wheel material POM {
  body = gear(teeth: 24, module: 1.5, h: 6) at {x: 0, y: 60}
}
part pinion material POM {
  body = gear(teeth: 12, module: 1.5, h: 6) at {x: 1.5 * (12 + 24) / 2, y: 60} spin 180 / 12  // centre distance from the wheel, turned half a tooth so teeth meet gaps
}
```

### Parts you do not make: `bought` and `reference`

Is it still there when the finished thing is picked up and carried away?

| | `bought`: yes | `reference`: no |
|---|---|---|
| What | wheels, axles, shocks, springs, motors, bearings, batteries, the board inside its case | the table a clamp grips, the wall a hook hangs on, the pipe a clip goes round, the phone in its stand |
| Drawn | solid, in its own colours | a gray see-through ghost |
| Bought, weighed, a step in the assembly | yes | never |
| Made (`--stl`, printing checks) | no | no |

```
part motor bought "Gearmotor, 37 mm" @"https://example.com/motor" specs {voltage: 12 V} material steel { … }   // name, page and specs: what to order
part table reference fixed { … }        // `fixed` here is for motion: for strength write `fixed table.top.bottom`
```

A wheel or a suspension that is not in the catalogue is still `bought`, never `reference`. W0555 says when a `reference` reads as part of the design. Both are checked for collisions. Draw what is bought so that it is recognized (`ploceus-parts` has a wheel). Model a part at its real size, where it sits in the assembly, with what your design must fit around: mounting holes, connectors, buttons. Make a connector as long as the plug or cable that goes into it, so it reaches through the wall and an opening that is missing or misplaced shows up as a collision.

```
let floor = 2
let standoff = 5
part pi bought {
  pcb   = box(85, 56, h: 1.6) at {x: 0, y: 0, z: floor + standoff}
  holes = cut hole(d: 2.7) on pcb.top at {x: -42.5 + 3.5, y: -24.5}, {x: -42.5 + 61.5, y: -24.5}, {x: -42.5 + 3.5, y: 24.5}, {x: -42.5 + 61.5, y: 24.5} through
}
part case material PETG {
  body  = rounded_box(93, 64, h: 30, r: 3)
  cav   = cut pocket(inset: 2, depth: 28, r: 1) on body.top
  posts = add cylinder(d: 6, h: standoff) on cav.floor at pi.holes    // points from another part
}
```

`ploceus build` warns (W0520) when two parts fill the same space, with where and how much. `ploceus render` draws the parts assembled, each in its own colour; cut them open with `--section` to check how they meet. Hinges and slides between parts, screws and a bill of materials are in `ploceus-assembly`.

`material` sets the mass, the strength and the heat the checks use: `PLA`, `PETG`, `ABS`, `aluminium`, … A part without one is taken as the printer's material. A torque works in FEA on a round face or flat end; the digest says when one was left out.
