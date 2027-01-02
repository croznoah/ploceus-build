# New language features

What was added to the `.weave` language during the agent test runs, and why. Every example here builds.
What came with a round is marked with it. The materials, checks and drawings work (2026-12-24) is told in full in `CHECKS_LOG.md`.

Status: **done** = built, tried and working · **planned** = not written yet

## New words

| Feature | Example | Why it was needed | Status |
|---|---|---|---|
| Bought parts | `part wheel bought material rubber { … }`, with the product and its page if wanted: `part shock bought "Air shock, 190x45 mm" @"https://…" { … }`. Part of the design, but not made: drawn solid, weighed, on the list to buy by itself, a step in the assembly. `reference` is now only what is not part of the design (the table a clamp grips, the phone in its stand): a ghost, and none of those. W0555 says when a `reference` reads as part of the design; `hardware … as` takes `bought` parts only | Wheels and suspension were written as `reference`, so they were drawn as ghosts, missing from the list to buy and from the weight | done |
| Specs of a bought part | `part motor bought "Gearmotor, 37 mm" @"https://…" specs {voltage: 12 V, "stall torque": "1.2 N m"} { … }`, and on a `hardware` line. Shown with its link on the part's page and in the list to buy, and in the CSV; nothing is worked out from them. `specs` of a part that is not bought is E0108 | A one-off bought part had nowhere to say what decides which one to order | done |
| Ovals | `ellipse(30, 22)`, or `ellipse(30, 22, flat: 4)` with its lowest 4 mm cut level so it lies on the bed. Works in `loft`, `sweep` and on its own | Handles came out as faceted polygons (the garden trowel) | done |
| Repeating lines | `for i in 1..8 { part blade[i] { … } }`. Works round parts, features, joints, loads and checks. `blade[i]` becomes `blade1`, `blade2`…; `"{i}"` puts the number in text | Repeated parts and checks were written out by hand | done |
| A support that only pushes | `rests bracket.plate.side(-y)` | A bracket on a wall had to be glued to the wall or hang from its screws alone; both give the wrong strength | done |
| Part of a face | `fixed trowel.grip within x -90..-30`, `load 20 N on bar.side within x 110..120 toward -z`. Works with `fixed`, `rests`, `load` and `pressure`; several axes: `within x 0..40, z 10..20` | Only whole faces could be held or pushed on, so a hand's grip or a clamp could not be described | done |
| Parts that give way | `part tube reference soft { … }` | Rubber tubes, gaskets and spring arms were reported as collisions. How far they are pressed is now a note (N0593), not a warning | done |
| A line of one width | `stroke([0, 0], [0, 40], [30, 40], [30, 70], w: 6, r: 12, h: 10, round: true)`. The points are the middle of the line; `r:` rounds its bends, `round: true` its ends. Its end faces are `side(start)` and `side(end)` | An S-hook needed 12 corners worked out by hand, both sides of the band | done |
| `for` over a list | `for i, day in ["Mon", "Tue"] { part lid[i] { … cut text(day, …) … } }` round whole lines (i counts from 1), and `[for p in pts: {x: p[1], y: p[2]}]` inside a list | A pill box with seven lettered lids was generated with a Python script | done |
| Printing on a slanted face | `part frame print: tie.bottom { … }` turns that flat face onto the bed, in the checks and in the exported plate | Parts modelled leaning (a scissor jack's legs, a watering can's rose) were judged and exported leaning | done |
| Infill for one part (2026-12-30) | `part hook infill: 100 walls: 4 { … }`: this print alone, the rest as the `printer` block says. For its strength, weight and heat. A part that is not printed refuses it | A solid hook and a light cover in one design were both taken as sparse, or both as solid | done |
| Heat into part of a face (2026-12-30) | `heat 10 W on plate.top within x -5..5`, or held: `heat 60 degC on plate.top within x 0..20, y 0..10`. As `load` and `fixed` take it | A chip on a plate had to be drawn as a boss of its own, or its heat went into the whole face and the plate came out too cool | done |
| No table | `mounted on wall` (or `pole`, `ceiling`…) | A sensor on a pole got warnings that its cable runs into the table | done |
| An opening that suits a plug | `plug_room = cut fit(board.usb)` cuts the room that the plug of that `port` needs, exactly as `plugs_in` checks it | The size of the opening was worked out by hand from the port, often along the wrong axis | done |
| Stretched balls | `ellipsoid(80, 64, h: 56)` | A sea turtle's body was stacked from seven outlines, twice, because there was only `sphere` | done |
| Text that fits | `text("MARTA'S BAG", fit: 50)` is as large as goes in 50 mm; `text("MARTA\nBAG", size: 8)` is two lines. Text that runs off its face is now a warning (W0603) | Sizes were guessed and rendered again and again | done |
| Pushing a set distance | `load 1.25 mm on clip.lip toward +x` | A snap arm has to bend a known distance; the force was guessed. Now the build finds it | done |
| Strength without the details | `check safety_factor(cage, ignore: [heads, label]) >= 2` | Lettering and tiny rounds made the stress solver give up; 3 of 7 designers rebuilt a simplified copy by hand | done |
| Inch screw holes | `hole(1/4-20 clearance)`, `hole(8-32 tap)`, 4-40 to 1/2-13 | A camera screw's hole was refused, though the screw itself was in the catalogue | done |
| Functions of your own (round 6) | `let peg(d, h: 6) = cylinder(d: d, h: h)`, then `add peg(4) at …` or `peg(4, h: 9)`. Gives a shape, an outline, a number or a point; may use params and other functions | The same formula or shape was written out many times | done |
| Outlines with a name (round 6) | `let key = polygon(…)`, then `body = key(h: 5)`, and its pocket `cut key(grow: 0.3, depth: 5)` with the same gap all round | An outline and its pocket were drawn twice, the second one worked out by hand | done |
| Motion that stops and goes (round 6) | `wheel hinge +z at {x: 40, y: 0} follows crank steps [[0, 0], [135, 0], [225, 90], [360, 90]]`: where the wheel is at each angle of the crank | A Geneva drive could not be written; only a steady ratio could | done |
| One value or another (round 8) | `param depth = if lid > 3 then 12 else 8`, `if … then … else if … then … else …`. Works wherever a value goes; only the chosen one is worked out | Asked for in round 8. It had to be faked with `min` and `max` | done |
| How high a face lies (round 8) | `at {z: base.top.z + 4}`, also `.x` and `.y` on upright faces | Heights were added up by hand from the sizes below | done |
| Designs in several files, all the way (round 8) | Functions, lists and loop names reach the files that use them; loads and checks in the main file may name parts of an included one | Splitting a big design up broke its functions and left its strength unchecked | done |

| What a part is made of, and how (materials) | `part arm material al6061 made: machined { … }`, `grain: x` for wood, `include "arm.step" material al6061` | Weight, strength and heat need to know it, and `made:` checks that a shop can make it | done |
| Groups of parts (2027-01-01) | `group drivetrain "Drive train" { axle, group gears { mid_gear, axle_gear } }`: one row of the parts menu, which opens their own page and shows them alone; one inside another is a row of that page. `peg` there is every `peg[i]`, and a group's name puts that one inside. `include "leg.weave" as left` is a group `left` by itself, with the file's own inside it. Changes nothing about the parts; a name that is no part, or a part in two groups, is a warning (W0690), and the parts in none are a note (N0690). Imports write one for each assembly of the CAD file, and those inside it where it has more than eight parts | A design of 40 or 200 parts was one long list; then a group of 54 was | done |
| The steps to put it together (2027-01-01) | `assembly { body; make wings "Wings" { slide, wing_front, wing_back }; wings "Until the slide drops over the rod."; check "Turn the crank." }`: a line is a step, `make` is built by itself first and then used like a part, text in quotes is for what the shapes do not show, `check` is to try. Screws, nuts and glue go in by themselves. Each step is tried against the real shapes: W0692 says what is in the way and an order that works, W0691 a name that is wrong, N0691 what is left out, or asks for the block when the order worked out without one leaves parts hanging | The order worked out from the shapes put loose parts in the air, where a person builds the wings on the table first | done |
| What glue it is (2027-01-01) | `glue horn to body with superglue`, `with "Titebond III" @"https://…" 15 MPa`: on the list to buy, and in the step where the two meet, with how long to hold it and where it dries; the strength may be left out | Glue was only a strength for the simulation: nothing said what to buy or when it goes on | done |
| A material of your own (materials) | `material my_alloy from al6061 { yield: 310 MPa }` | Only the built-in table could be named | done |
| Files from other CAD programs (import) | `import("arm.igs")`, also BREP, FCStd, STL, OBJ, 3MF, PLY and AMF, `scale: 25.4` where the file does not say its unit, and `import("plate.dxf", h: 3)` for an outline. A solid that cannot be read is left out and said (W0615), not the whole file refused; `ploceus import a.step b.stl -o folder` makes a design of them | People come from other programs with whatever those export | done |
| A face by its number (import) | `fixed arm.body.face(7)`, `load 20 N on arm.body.face(7) toward -z`: the number that messages and `ploceus import` give | An imported hole has no name and faces no way, so nothing could be held or loaded there | done |
| Welds (materials) | `weld arm to base fillet 5 mm`, `weld a to b butt checked`, `check weld_safety(arm) >= 1.5` | Welded parts could only be glued together in a check | done |
| Shaking welded parts (before round 9) | `weld rib to base fillet 5 mm` then `check shake_safety(rib, by: truck) >= 2`, with only `base` held | "Nothing holds `rib`": a weld did not count | done |
| Glue (checks that count what is stated) | `glue shelf to wall 15 MPa` | Glue was an option repeated on every check (`glued: true`), and its strength was never judged: a joint pulled eight times over what glue takes passed | done |
| Gear teeth (the same) | `check gear_safety(pinion.g, torque: 0.5 N*m, cycles: 1000000) >= 1.5` | No check judged a gear's teeth, and none said so | done |
| How exact a part has to be (materials) | `datum A arm.base.bottom`, `tolerance arm.bore H7`, `tolerance arm.holes position 0.2 to A`, `finish arm.base.top Ra 1.6` | A shop could not be told | done |
| A range of speeds (materials) | `check shake_distance(arm, at: 2000 rpm..4000 rpm, by: 0.2 mm) <= 0.5 mm` | Shaking could not be checked | done |
| A box folded from sheet (rounds 9 to 11) | `folded_tray(300, 200, h: 45, t: 1.5, r: 1.5)`: outside sizes, its walls `body.front`, `body.back`, `body.left`, `body.right`. A lid is the same with `along -z` | Trays and enclosures took a page of sums: two crossed channels, their corners cut back by hand | done |
| An opening a router can cut (rounds 9 to 11) | `cut routed_box(80, 18, h: 20, bit: 6)`: a small round relief in each corner, so a square tab goes in | The place of each relief was worked out by hand | done |
| Honeycomb of points (rounds 9 to 11) | `cut hex(af: 12, h: 4) at hexgrid(14, d: 70, along: y)`, or `w:` and `h:` for a rectangle | Rows and offsets were written as two loops | done |
| How high a weight stands (rounds 9 to 11) | `load 1.2 kg on arm.top height 35 mm` | A motor or pump was taken as lying flat on its bracket, which then seemed to shake at twice its real speed | done |
| Leaving some out of a list or a loop (round 12) | `[for i in 0..8 if i != 4: {x: i * 10}]`, `for i in 1..12 if i % 3 != 0 { … }` | Tick marks without the numbered ones, or holes without the middle one, were written out by hand | done |
| Sums in a looped text (round 12) | `for i in 1..5: n[i] = cut text("{i * 5}", …)` | A rain gauge's scale needed a list of its numbers beside the loop | done |
| A count from a param (round 12) | `hardware M3x12 socket x{n} at lid.screws`, `x{2 * n}` | Counts had to be plain numbers, so a design whose number of magnets or bolts can be changed got its shopping list wrong | done |
| A pattern at a height (round 12) | `at circle(6, d: 40, z: 12)`, also `row`, `grid`, `corners`, `hexgrid` | Points in the air had to be worked out with `cos` and `sin` | done |
| A loop with two counters (round 13) | `for i in 1..3, j in 1..4: key[i][j] = cut …` makes `key1_1` to `key3_4`; also three, and with `if` | Fields of parts or named holes took a loop inside a loop | done |
| One load on several faces (round 13) | `load 80 N on tray.pad_l.top, tray.pad_r.top` | A weight on two pads was split by hand into two loads | done |
| Named sides in the lines for a shop (round 13) | `datum A arm.base.side(toe)`, also in `tolerance` and `finish` | Only sides called by their direction worked there | done |
| Outlines of your own with a height (round 13) | `let wing(s) = polygon(…)`, then `add wing(20, h: 3)` | `h:` was refused, so the height had to be one of the function's own values | done |
| Turning an included file over (round 12) | `include "grip.weave" as low at {z: -50} along -z` | The lower of two equal grips could not be placed upside down | done |
| Drawings in inches (round 14) | `drawing inch` under the `design` line: sheets, flat pattern and DXF in inches, mass in pounds, roughness in µin | A US shop's bracket was asked for with inch drawings; they only came in mm | done |
| US units (round 14) | `3/8 inch`, `load 20 lbf on arm.tip toward -z`, `3 lb`, `4 oz`, `2 ft`, `300 psi`, `36 ksi`, `180 degF` | Pounds had to be turned into newtons by hand | done |
| Nut and washers on a bolt (round 14) | `hardware M8x50 hex bolt x1 at fork.hole nut: lock washer: both`. Also `plain`, `thin`, `flange`, `wing`, `cap`; `washer: nut`, `head` or `[large, nut]` | Three designs bolted right through; the nut was not drawn, bought or checked, and the bolt "bit into nothing". Now the length and the room for the nut are checked | done |
| O-rings that follow their groove (round 14) | `hardware 68x3 o ring x1 at body.groove`, for a groove of any outline, round a shaft or in a bore. Says how far it is pressed, stretched and how full the groove is; W0594 when it does not seal, with the size that does | A sealed case's ring was drawn round, sticking out through the walls of its rounded groove, with no warning | done |
| Set screws where they press (round 14) | `hardware M5x10 set screw x1 at hub.tap` goes in until its tip meets the shaft; `depth: 3` puts it 3 mm below the face | It always sat level with the face, so its length and thread went unchecked | done |
| What is between two parts (before round 15) | `contact paste between chip, sink` (`pad`, `glue`, `dry`), or a data sheet's `contact 0.3 K/W between relay, sink` | Paste drawn as a part 0.1 mm thick was left out of the heat solve, and there was no line for a joint | done |
| Finish of a material (before round 15) | `material black from al6061 { finish: anodised }` (painted, blackened, polished, …), or `emissivity: 0.85` | An anodised heatsink was worked out as bare metal, which runs hotter | done |
| Weight of a bought thing (before round 15) | `part tv reference weighs 9 kg {` | A TV's weight had to be faked with a solid block of another material | done |
| Several conditions (before round 15) | `if a > 2 and b < 3 or c == 1 then … else …`, and in `for … if …` | Two `if`s had to be put inside each other | done |
| A param with a list of values (round 15) | `param belt = 9 mm in [9, 15]`, also for words: `param screw_size = "M4" in ["M4", "M5"]` | A range lets through sizes nobody sells | done |
| Several parts in one `assembles` check (round 15) | `check assembles(knob, [base, keeper])` | A list of parts was refused | done |
| Whether a ratchet holds (before round 20) | `check one_way(pawl, ratchet)`, or `one_way(pawl, ratchet, free: -y)` for the way it should run free. Says how far the wheel slips back, how deep the teeth catch and whether the load pulls the pawl in, and writes the `follows … steps` line for the pawl | The one thing a ratchet is for could not be checked. It came up in six rounds (5, 7, 14, 17, 18, 19), each time with the pawl's lift worked out by hand. A check only: no new syntax | done |
| A bought thing that is drawn (after round 30) | `hardware "Air shock, 190x45 mm" x1 as [shock_body, shaft] @"https://…"`. `as` names the `reference` parts that are the thing, `@` the page it is from. It is listed once under what to buy, with its picture and link, in Assembly, the bill of materials and the CSV. The parts named together count as held together, and do not collide with each other when they move | A shock modelled from its data sheet was "not made here", in three pieces, and on no list of what to buy | done |

## Shorter or more natural ways to write things

| Feature | Example | Before | Status |
|---|---|---|---|
| Points straight into `revolve` | `revolve([0, 0], [10, 0], [10, 20])` | needed `revolve(polygon(…))` | done |
| `for` among an outline's points | `polygon([0, 0], for i in 1..3: [i * 10, 5 * i], [0, 15], h: 2)` | the points had to be in one bracketed list | done |
| One item of a list | `cols[2][1]` (counts from 1) | not possible | done |
| Hole by diameter alone | `cut hole(6) on plate.top through` | needed `hole(d: 6)` | done |
| Upright slot | `slot(4.5, 11)` is 11 tall | a slot had to be wider than tall | done |
| Points round a chosen middle | `corners(30, 30, center: {x: 5, y: 0})`, also for `row` and `grid` | only round the middle of the face | done |
| Opening without its depth | `cut box(x: 12, z: 8) on wall.side(+y) through` | needed all three sizes | done |
| Several edges in one line | `fillet floor.top.edges, posts.top.edges 0.5`, also `chamfer` | one line each | done |
| Heat from a param | `heat pw W in board` | only a plain number | done |
| Which way a row runs | `row(2, 28, along: z)` | on a side face you had to know the face's own directions | done |
| A named value inside a part | `part a { let wall = 3 … }` belongs to that part alone; in a `for` round lines, to that pass | `let` only at the top level; then (round 3) in a part, but counting for the whole design, so two parts could not each have an `a` | done |
| Upside down | `part lid flipped { … }` | only `print: flipped` | done |
| Two loops in one list | `[for i in 0..2, j in 0..3: {x: i * 20, y: j * 15}]` | one `for` inside the other | done |
| A pose as values | `pose: {lid: 60}`, `pose: {lid: max}` | only in quotes: `pose: "lid=60"` | done |
| `let` in any order | a value may be used above the line that sets it | E0206, unknown name | done |
| A list of outlines | `loft([a, b, c], h: 40)` | only `loft(a, b, c, h: 40)` | done |
| Remainder | `let odd = i % 2` | not possible; every other item was picked with a list | done |
| A face by where it looks | `box.side(+z)` is its top, `side(-y)` the flat face looking that way, on any shape | E0304 when the shape calls that face something else | done |
| Points as plain numbers | `at [[10, 5], [-20, 8]]`: x and y on a top, x and z on a front, y and z on a side | E0517, only `{x: 10, y: 5}` was taken | done |
| `ignore` by plain name | `ignore: [taps]` | needed `ignore: body.taps` | done |
| `on` a part that stands still | `link2 hinge … on link1` where `link1` has no joint: it turns on the frame there | an error that asked to delete the words | done |
| Rounded corner by name (round 5) | `polygon([0, 0, r: 3], [30, 0], …)`, also `[0, 0] r 3` | only `[0, 0, 3]`; three of fourteen designers wrote it with `r:` and got a wrong fix | done |
| Numbers without the nought (round 5) | `.15` | only `0.15` | done |
| `ceil` and `floor` (round 5) | `ceil(7 / 2)` | only `round_up`, `round_down` | done |
| One-line loop (round 5) | `for i in 1..3: rib[i] = add box(…) at …` | needed `{ … }` | done |
| Slanted load (round 5) | `load 10 N on arm.tip toward [0, 1, -1]` | only `+x` … `-z` or `{x:, y:, z:}` | done |
| Powers (round 8) | `pow(x, 3)`; writing `x^3` or `a > b ? c : d` now says how to write it | `x * x * x` | done |
| One of several faces (round 8) | `on board.facing(+x)[2]`, `holes.bore[2]` | `facing` with two answers put a copy on each; the second could not be picked | done |
| `along` in a load (round 8) | `load 5 N on arm.tip along -z` | only `toward`; for a torque only `around` | done |
| Tube by `d` (round 8) | `tube(d: 20, wall: 2, h: 10)` | only `od:` | done |
| `length`, `height`, `width` in catalogue parts (round 8) | `std.v_slot("2020", length: 100)` | only `l`, `h`, `w` | done |
| `ignore` a looped feature (round 5) | `ignore: [bump]` leaves out `bump[1]`, `bump[2]`, … | each copy by its number | done |
| Values in text (round 6) | `text("{gap} mm", …)`, `text("{n * 2}", …)` | only the number of a `for` | done |
| Several features in `edges` (round 6) | `chamfer edges(plate.top, hole, slot) 0.5` | needed a list, `[hole, slot]`; without it the error said nothing useful | done |
| Copies turned about a point (round 6) | `repeat 6 around {x: 40, y: 0}` | only about 0, 0, 0 or a round face, so a part standing elsewhere had its copies scattered | done |
| An outline from a function, called with its height (round 7) | `let web(g) = polygon(…)`, then `web(2)(h: 4)` | "only named functions can be called" | done |
| One wall of a component (rounds 9 to 11) | `tray.back.side(+y)` | only all the faces of that line together | done |
| One of a looped part, for a picture (rounds 9 to 11) | `ploceus render … --part 'side[1]'` | only `side1` | done |
| A part's own name inside it (round 7) | `add … on base.plate.top` inside `part base` | an error; only `plate.top` | done |
| `height` on a force (round 16) | `load 20 N on post.top height 60 mm toward +x` | It was for weights only, so a push on something that stands off the part had to be worked out as a torque by hand (rounds 15 and 16) | done |
| `ignore:` on more checks (round 16) | `check flex_strain(clip, ignore: [groove]) <= 0.02` | Only `safety_factor` and its kin could leave out details too fine to solve; now the bending, ringing, shaking and joint checks can too | done |
| `tilt` of 0 or less (round 16) | `tilt lean toward +x` with `param lean = 0 in -20..20` | A lean that can be none, or the other way, was an error | done |
| A count worked out from the sizes (round 18) | `let n = floor((length - 10) / 8)`, then `for i in 1..n {` | Only a number written out worked; so the number of ribs could not follow the length | done |
| Your own function in a text (round 18) | `cut text("{force(60)} N", …)` | "unknown function"; it had to be a `let` first | done |
| Sums of measures in a check (round 20) | `check top(lid) - top(box) <= 0.5`, `check height(a) + height(b) <= 120`, `check volume(tray) >= 2 * volume(cup)` | Only one measure could be asked for at a time; the line was skipped, not refused. Works with `top`, `bottom`, `width`, `depth`, `height`, `gap`, `clearance`, `min_wall`, `volume` and `mass` | done |
| The same `let` name in two loops (round 20) | `for i in 1..3 { let n = … }` twice, each with its own `n` | "`n` is defined twice", though each belongs to its own loop | done |
| Moving parts in an order (round 21) | `check sequence("top=5", "leg1=90, leg2=90", "top=90")`: each step moves the joints it names, together, from where the steps before left them. Says in which step what runs into what. When it passes, the collision warnings of the joints it takes through their whole range are gone | The motion check turns one joint while the others stay where they are drawn, so a table that is lifted, has its legs swung in and is lowered always "collided". It was accepted by hand beside up to ten posed gap checks. Asked for in rounds 15, 20 and 21 | done |
| A unit after a bracket, anywhere (round 22) | `box(60, 40, h: (n * 2) mm)`, `fillet (leg) mm`, `check mass(a) <= (n * 100) g`, `<= (80 - drop) degC` | A unit had to stand right behind a number, so a param had to be written `x * 1 mm`, which does not work for a temperature. Worked on load lines since round 18. Asked for by four of 14 agents | done |
| A bought hinge that turns (round 22) | `std.hinge_pin_leaf("50x50")` and `std.hinge_leaf("50x50")`: the two leaves as two catalogue parts, each on its own board; the joint turns about the drawn pin | The catalogue's hinge is one piece, open flat, so every folding design drew its leaves by hand. Asked for in rounds 19 to 22. Two catalogue entries, no new syntax | done |
| Params in two more places (round 26) | `tolerance width(gauge) tol` with `param tol = 0.02`; `for i, d in [d_open, 20]: label[i] = cut text("{d}", …)` | Only a written number was taken in the first, and the text said `d` was unknown in the second | done |
| A weight that is worked out (round 27) | `part pack reference weighs (cells * 45) g { … }`, `weighs m`, `weighs m * 2` | `weighs` took a written number only, so the weight of a pack of cells was worked out by hand and did not follow the param. Asked for since round 22 | done |
| A fine thread as one word (round 28) | `thread(M20x1.5, l: 20)`, `cut thread(M20x1.5, depth: 12)` | It had to be `thread(d: 20, pitch: 1.5)`; `M20x1.5` is how it is written on a drawing | done |
| Two mirrors in a row (round 28) | `mirror x mirror y`, the same as `mirror [x, y]`: four of them | The second took the place of the first without a word, so two of four were missing | done |
| Joints on one line of a `for` (round 28) | `for i in 1..2 { arm[i] slide +z range [0, 5]; lid[i] slide +z range [0, 10] }` | The copies ran into each other: "`arm2` is not a clause". Three of 14 agents lost a build to it | done |
| A tapped hole with a fine thread (round 30) | `cut hole(M12x1.5 tap)` | Only the usual pitch of each size: a hole for a cable gland or a push-in fitting had to be given as a diameter, and the hardware line then called it wrong | done |
| A worked-out `ratio` (round 30) | `follows knob ratio tan(15 deg)`, or a `let` | Only a written number | done |
| `if` in the number of a looped name (round 29) | `weld side[i] to side[if i == 1 then 2 else 1]` | "unknown name `side`", though `side[3 - i]` worked | done |
| A hardware line's note before its nut (round 30) | `hardware M4x16 socket x1 at a.h "lid" nut: hex` is read as with the note last | An error with a wrong fix | done |

## Existing lines that now mean something else

Since the assembly steps (January 2027):

- **Joints and mates are in `motion { … }`.** `assembly { … }`, which held them, is the steps to put the thing together.

Since the accuracy work (December 2026):

- **`ploceus build` solves no simulation.** Such a check says `wait` until `ploceus test design.weave` runs it, all of them or only those named (`ploceus test design.weave safety_factor`).
- **No coarse answers.** Each is solved finer and finer until it stands still. Closer to its limit than it may be off, a check says `not proven`, which is no pass. `fine: true` on a check does nothing any more, and `--sim fine` and `ploceus bench` are gone.
- **Buckling is part of every strength answer.** `safety_factor` and `assembly_safety` are never more than how many times the load buckles the part, or the parts together; `deflection`, `stress`, `fatigue` and `creep` grow as a load nears that. A blade bent on edge that tipped over at an eighth of its load had passed with 6.9 to spare.
- **Round parts are round** in `buckling`, `natural_frequency`, `shake_safety`, `flex_…` and `assembly_…` too. They were solved as the flat facets of their mesh: a 4 mm rod was 15 % too soft. The stress on small round bars was up to 45 % too high in `stress` and `safety_factor`.
- **A load that cannot be put on the part** stops the check; it was left out with a note.
- **A force says which way it pushes, a torque about which axis** (`toward`, `around`), or it is an error (E0642) that offers the line to write. A force on a face was taken to push into it, and a torque to turn about its normal, whether that was meant or not. A weight (`load 2 kg on …`) still goes down by itself, and a pressure into its faces.
- **A load has a unit**: `load 5 N`, `load 5 kg`, `torque 2 N*m`, `pressure 0.2 MPa`, also after a param (`load push N on …`). A plain number was read as N, MPa or N·mm with a note, a tenfold mistake where kilograms or N·m were meant. Now it is an error (E0640) with the lines to choose from.
- **A fan is what a `fan` line says**, with the way it blows: `fan 40 mm on case.back toward -y`. A bought part with "fan" in its name over an opening was counted as one that blows in, and a fan without `toward` too. Now heat and air are `not proven` until the line is there. In a round hole `toward` was not even read: such a fan always blew in.
- **The worst case is of all cases.** Where another case loads the part and holds only others, a check without `case:` says so instead of leaving that case out.
- **`assembly_safety` fails** where any part that is pushed on comes loose, not only the one it is asked of.
- **What breaks is judged over a depth**, measured for each kind of material (printed plastics 8 to 9 mm into the part, moulded ones 2, wood 3, brittle ones 0.1 to 0.2), not by the highest stress at a point. Metals that give still go by the highest.
- **Fatigue of printed PLA and polycarbonate** goes by measured printed bars: about 6.7 and 3.6 MPa where 16.5 was allowed.

Since round 27:

- **An outline swept along a `helix`** stays pointing away from the axis, as the guide always said. It rolled over as it climbed, so an auger's flight or a rib round a drum came out twisted. Round wire (springs) is as it was.
- **`keeps_shape` with heat in load cases** looks at each of them and answers for the hottest. It looked only at heat outside of any case, and passed.
- **The flat size of a sheet part that stands askew** is that of the smallest rectangle it is cut from. The same leg turned by 120 degrees was 123 × 81 mm where it is 134 × 20. A part with a `grain:` is left as it lies.
- **A drawn thread in its own tapped hole** no longer collides with it (W0520, W0570), also for threads of no standard size, and for a nut that slides while its screw turns.
- **A nut or a bolt's head** is sized up against the part it lies on also where the hole is much larger than the bolt: an M12 nut on a 14 mm hole was measured against the wrong part.
- **`cut hole(…) through`** that runs on into another wall of the same part and leaves an open notch there is a warning (W0537).
- **`body.side(+x)` where two faces look that way** names them with their numbers instead of saying that there is none.

Since round 25:

- **A force across a hole presses on the half it is pushed against**, as the bolt or pin in it does (`load 800 N on lug.bore toward +x`). It was spread all round the hole, which pulled on the far side too. The stress next to the hole read about half of the real one: 25 MPa where a pin gives 49.5. **Check older designs with a load in a bolt or pin hole again**: their safety there can be half of what it said.
- **`edges(lug, hoop.outside)`** takes only the edges where the two meet. Where the lug's end was level with the hoop's, it took the hoop's own rims too. A face named (`edges(lug.top, …)`) is still all of that face.
- **`check gap(can, front.upper)`** measures to `upper` alone, also where it shares a flat face with another feature. It could give the distance to the other one.
- **A strength check over several load cases** fails if any case fails, also when another case has no answer. It used to say nothing at all then.

Since the materials work:

- **Every made part needs a material**, its own or the printer's (`printer { material: PETG }`). Without one the build stops with E0622. Designs from rounds 1 to 8 that name none need that line.

Since round 18:

- **`let n = 2 * 3` as the count of a `for`** was read as 2, without a word: only the first number was looked at. It is 6 now. A design that counted this way gets the copies it asked for.

Since round 8:

- **Strength of bolted parts** was up to ten times too low where a bolt's head sits in a counterbore or countersink. The head was taken to press on the outer face. A shelf that read 0.4 now reads 5.3.
- **Snap arms and thin covers that bend far** get an answer in seconds. Most used to run out of time. When time does run out, the build gives an estimate and says how sure it is.
- **Simulation answers are kept** between builds. The same check on the same part comes back at once.
- **A load on the very face that is held** is a warning (W0647): it strains nothing.
- **A failed check of a plain value** (`check material(PETG).E >= 9 GPa`) says what the value is.

Since round 7:

- **A vent counts at its narrowest place.** With a baffle or a wall close behind it, it used to count at full size, so a case could pass `air_rise` or `temperature` though it runs too hot. **Check older designs with baffled vents again.**
- **A latch near the end of a hinge's travel is seen.** The motion check now looks as closely at both ends of the range as at the modelled position.
- **`check cycle(…)`** no longer reports collisions that are not there on some lofted parts.
- **`reference fixed`** is not let go in the drop check (a pole, a wall).
- **Bridges** are measured the shortest way across, as a slicer lays them.
- **A nut in a pocket you placed yourself** lies against the pocket's closed end. False "screw too short" warnings are gone.

Since round 6:

- **`at` written twice on one line** is an error. The last one used to win without a word. The same goes for `on`, `spin` and `tilt`.
- **Strength checks of thin-walled parts answer.** Funnels, feeders and strainers used to run out of time.

Since round 5:

- **A cut on a slanted face** is where the same `add` would be. On some slants it used to come out mirrored.
- **`cut revolve(…, angle:)`** turns the way the docs say, the same way as `add`.
- **Pictures show the hardware.** Screws, nuts and bearings from `hardware … at …` lines are drawn in steel where they sit, and dark where a section cuts them. `--no-hardware` leaves them out.
- **`deflection(part, at: point)`** with a point outside the part gives no answer. It used to give the largest movement anywhere, and could pass.
- **More strength checks answer.** Parts with many rounds running into each other used to run out of time; a hook that took up to 88 s, or gave up, now takes 8 to 19 s.
- **A load without a unit** is still read as newtons, but the build now says so.
- **A second load line indented deeper** is a line of its own.

Since round 4 (these can change how a design you already have is built):

- **A turned or tilted outline laid `along` a direction** is the plain one, turned. With `spin` or `tilt`, a `cut` used to come out mirrored against the same `add`, so a slot could miss its tab.
- **An outline `along -z`** is read as seen from above. It used to be mirrored left to right.
- **`accept W0570 bolt "clicks over the ridges"`** covers what the reason names. If the bolt also runs into something else, the build asks about that (W0593). It used to hide every collision of the bolt.
- **`load … on shelf.top`** where the shelf's top is flush with the plate it stands on loads the shelf's stretch only. It used to be an error, as the two tops are one face.
- **Strength checks leave tiny details out by themselves** (lettering, tiny rounds and screw holes, each under 2% of the part) when those are too fine to solve, and say which. They used to give up.

Before that:

- **A hole on several posts:** `posts = add cylinder(…) at pts`, then `cut hole(…) on posts.top at pts` now puts one hole in each post. It used to put the whole pattern on every post.
- **`side(-y)` on any outline:** picks the side that faces that way, even where the outline's sides are numbered or named.

- **`range [0, 90 deg]` means 90 degrees.** It was read as 1.57 degrees, without a warning, whenever an end had `deg` or was worked out from an angle. `range [0, 90]` was always right.
- **`stroke(…, round: true)`** puts half a disc round each end point, so the shape reaches half its width past it. The ends used to stop at the points; three designers got arms that were too short.
- **`rests` alone holds a part** (a stool on its feet) as long as the loads press it down inside its feet; the build says when they tip it over.
- **A cam fixed to a shaft** (`lifter with shaft`, `duck slide +z cam lifter`) pushes with its own outline. The shaft's was used, so the duck barely moved.
- **On a slanted face,** a coordinate left out of `at` follows the slope.
- **Fillets where balls meet:** 46 of 60 random joins build now, 9 before.
- **Twisting loads count in the detailed stress solve** (rounds 9 to 11). They were left out with a note, so a shaft twisted at its end looked stronger and stiffer than it is.
- **Wood across its grain:** the quick plate answer took a board as equally strong both ways (15 times safe where it is 3); it now goes to the detailed solve.
- **A root beside a slit** is judged there: its strain read 0.9 % where it is 6 %, because the search left out too much round a sharp edge.
- **Heat in still air** between close fins, and across parts that only touch, is no longer too good.
- **A hole that breaks out along its side** is a warning (W0537).
- **Small shoulders print:** a ledge or slope up to four lines wide (1.6 mm with a 0.4 mm nozzle), and slopes up to 50°, no longer count as needing support.
- **Longer bridges are fine:** a flat ceiling may span 20 mm in PLA and 15 mm in PETG (was 15 and 10) before it is flagged; every USB opening was.
- **Rough strength estimates never pass a check.** When the stress solver cannot answer, `safety_factor` says "at most N, not proven".
- **`along x`, `hinge x`, `around z` in a loop** whose name is `x`, `y` or `z` stay directions (round 12).
- **A file placed with `include … at …` takes its joints along,** and the files it includes itself (round 12). Hinges written with `at {…}` stayed where the file had them.
- **`ratio lead / 360`** needs no brackets (round 12).
- **`tolerance` on a bore that a set screw or a slit breaks into** (round 12); it was "not round".
- **`tilt` without `on`** keeps a plate as thick as written (round 13). It was made a little longer, to reach the face it stands on, also where there was none.
- **A set screw or threaded rod** may be longer than its hole is deep: it is drawn standing out, and the build says by how much (round 13).
- **A sweep along one straight line** has flat faces like a box (round 13), so tubes made that way can be welded.
- **Two loads that cancel out** (W0648) and **a bend past what the material takes** (W0649) are warnings (round 13). The checks passed without a word.
- **Welded frames of up to 32 parts** get a strength answer (round 13); it was 12, and frames of thin tube ran out of time.
- **Strength results name the place:** "where `post.side(-x)` meets `body.top`", not only its coordinates (round 13).
- **A screw drawn in its own tapped hole** is no longer a collision, only one in the wrong thread is (round 14).
- **A clamp's own thread counts** (round 14): a screw through one jaw into the tapped other jaw of the same part "held nothing".
- **Buckling judges every case that presses** (round 14) and gives the worst; a strut that is only pulled gets "at least" at once. It said "not loaded in compression" for a strut that was.
- **"Locked together" is said once for all copies**, is no longer printing advice for machined parts, and is no longer said of a close-fitting rod with a slot in it (round 14).
- **A flat foot stays the foot** when the curved toes beside it dip a hair lower (round 14); it said "0 mm² on the bed".
- **`heat 110 degC on bed.plate.bottom` always holds that face hot** (round 19). A thin plate could fall between the cells of the solve and heat nothing, and every temperature check passed. Temperatures near such a plate may read higher than before.
- **`made: cut` boards and wood drawn at a slant** are as stiff as drawn level (round 19): the plies and the grain follow the board. They read weaker before.
- **`check assembly_order()` lets a lid go on past its `snap_hook`s** (round 19) and names them; it said the lid could not be put on.
- **Rivets on a `hardware` line** are held against the thickness they go through (round 19), and drawn set.
- **`load 20 N on part.hole` or on a whole rib** has to say `toward` which way (round 20). The walls cancel, and the push went whichever way was left over: a rail was pushed sideways where down was meant.
- **Wood screws on a `hardware` line hold** (round 20): boards screwed together no longer "come loose", the joined strength check judges each screw by its thread and head in that wood, and one too short, too long or crossing another is a warning.
- **An argument a check does not have** is an error (round 20): `makeable(a, foo: 3)` passed as if it were not there.
- **A part that a part it drives carries** (a lever on the carriage it moves) rides along (round 20); it was said to run into the whole carriage.
- **A screw turning in its own tapped hole** is no collision, still or in motion (round 20).
- **A cut that parts a part in two** is a warning (W0511, round 20).
- **The parts list** counts catalogue parts that are drawn but on no `hardware` line (round 20).
- **`grain: x` on a part cut from plywood** no longer stands its plies on edge (round 21): an axis along the sheet is read as the way the face grain runs, and the sheet lies by its shape. Such boards read up to six times stronger than before.
- **A closed or barely vented box is warmed by its walls' loss** (round 21): `temperature` in it took the room's air for the box's own and read too cold (66 °C for 87 °C).
- **`print: auto` never lays a part on a side that touches the bed nowhere** (round 21).
- **Units after a bracket on a load line** may be compound (round 21): `torque (t * 2) N*mm on …`, as `load (f) N` was.
- **`heat 0 W`** is a source switched off, and `ambient room` is your own `param room` if there is one (round 21).
- **`safety_factor` and its like use the detailed solve whenever one ran** for the same part and load (round 22). A stand passed at 7.8 by hand formulas while the solve run for its bending said 1.69.
- **`assembly_safety` gives no answer** when `tight:` finds no screw to pull on, or when the load is on a part that nothing holds (round 22). It passed. A part that comes off no longer leaves the others half solved.
- **Round parts in chamfered or loose bores** no longer press where they only come near (round 22): `assembly_safety` of such joints may read higher, or put the peak elsewhere.
- **A bolt right through two parts with no nut** is a warning (W0730, round 22); it was a note. `nut: lock` on its line puts the nut there.
- **`check assembly_order()`** says "not finished" when it ran out of time, where it failed the design (round 22), and it uses all of its time.
- **Renaming with `ploceus edit`** follows names into the calls and the lines of your own functions (round 22): with `let sq(v) = v * v`, renaming `a` turned `sq(a + 1)` into the new name alone.
- **`min` and `max` in a `sequence`** work for any range, `leg[1]` may be written for `leg1`, and the parts that meet in later steps are told too (round 22).
- **`check temperature(part) >= …`** goes by the coldest point of the part (round 24); it went by the hottest, as `<=` still does.
- **Heat through thin sheet** is followed (rounds 23 and 24): sheet thinner than the grid's cells was as good as not there. Temperatures of sheet-metal boxes may move by several degrees.
- **`load 1 mm on` faces that can move apart** pushes each of them all the way (round 23): `flex_force` of two or more fingers was far too low.
- **`assembly_safety` counts screws in plain holes** (round 24): `hole(d: 9)` with `hardware M8x20 … at part.holes`, as it did for `hole(M8)`. It gives no figure when what holds a part has no `material`, and names it.
- **W0570 also for what swings below z = 0** (round 24) when the design stands there. `mounted on wall`, or a modelled desk below it, turns that off.
- **Values in a pose**: `pose: "arm={a}"`, also negative, and `-far / 2` (round 23).
- **`let f(u) = if … then … else …`** may be used inside a longer sum (round 23): what followed the call went to its `else`.
- **`check assembly_order()`** may take off the largest part before the rest (round 23), unless you name the part to start from.
- **`.floor` of a cut** is always its closed end (round 30). In a pocket cut from below it was the open one.
- **`side(-z)` of a cut** is the wall on its -z side (round 30), as `side(-y)` already was: the floor of a bay cut from the front. A load on it pressed upward, out of the shelf's underside.
- **`check makeable(part)`** fails for a sheet part with no flat pattern (round 30); it passed, with the reason in a note.
- **A face level with a neighbour's** (31 December 2026): the two are one face in the finished part, and `on`, `fixed`, `heat … on`, `weld … on` and `deflection(at:)` used to take all of it, or guess. A name now takes what that feature was made with: `fixed p.feet[1].bottom` is one foot, also where a rail joins them. Name both for both. Round and slanted ones too. The build's list of loads says what is level with it and left out. Where the part was bent after, E0641 asks for `within`. The same inside a component, however often it is used and whichever way it is turned: `fixed p.arm.bottom` is the bottom of its first line, `p.arm.rib.bottom` that of its `rib`, `p.arm[2].rib.bottom` that of the second copy's.
- **`weld … fillet`** (31 December 2026) holds two parts along its beads only; it held them all over where they touch, and a cover welded round its rim passed with twelve times the load it takes. No bead is counted where another part fills the corner or where nobody gets to it, and the same corner welded by two lines counts once: W0645, or E0645 where nothing is left of the second.
- **`natural_frequency` and `shake_…`** of welded parts (31 December 2026) go by the beads as well: a cover welded round its rim read 23.8 kHz for about 2.5. A `fixed` on the face where a part is welded on (as one writes to check that part by itself) gives way to the weld there, and the answer says so; it could not be worked out before.
- **`deflection(p, at: p.wings.top)`** of several copies is that of the one that goes farthest; it was read in the middle between them.
- **`pullout` and `bearing` in a hollow print** (31 December 2026) count its walls, skins and infill; they took the plastic round a hole for solid.
- **A size no catalogue has** in `hardware M6x7.92 insert` gives the insert that length for `pullout`; it was taken for twice the thread's size.
- **W0582 in metal** (round 30): a screw with less thread than half its diameter in a tapped metal part is warned of; nothing was said.
- **A check of a part that did not build whole**, or whose loads could not all be read, is skipped and says so (round 30); it could pass on what there was.
- **`pocket(inset:)` follows a face whose corners are rounded** (easy rounds, December 2026): a hexagon with `r:` got the rectangle round it, and walls thinner than the inset. A hole in the face is no longer taken for its outline. Where a face's sides are curves a pocket does not follow, W0523 says so.
- **`cut text(…, h:) at {x, y, z}` with no face** reads the right way round and starts at its point: it came out mirrored, half a millimetre low.
- **`hole(4x20 wood screw)`**, `… countersunk`, `… pilot`: holes for the wood screws of the catalogue. `4 mm wood screw` is read too.
- **`for i, x in xs { … }` goes through a list made with a `for`** (`let xs = [for k in 1..5: (k - 3) * 16]`, also with `if`, several at once, or items beside it): it was a syntax error far from its cause. W0557 says that `check gap(a, b) >= 0` cannot fail.
| `grow:` on spline sides; several made in a loop taken in one list (rounds 41 to 44) | `cut pot(grow: -wall, h: 20)` where `pot` has `spline(…)` sides: the wall is the same all round to 0.001 mm; `check tip_angle(base, with: [for i in 1..n: card[i]])` | The commonest hollow shape was refused, and the ways round it cost several builds; `card[i]` with a counted number was "unknown" | done |
| Outline points two or more a pass; `grow:` past the inner rounds | `polygon(for k in 0..4: [[40*sin(72*k), 40*cos(72*k), r: 2], [20*sin(72*k + 36), 20*cos(72*k + 36), r: 3]])` takes both points of each pass (so does `stroke`), and `star(grow: 6.6, h: 5)` ends an inner round that is used up as a sharp corner, as a true offset does. A twist or a bend of 0 leaves the part as it is, so a param may run down to it. `edges(well.opening, well)` is the well's rim. `tip_angle(stand, with: bit)` takes every `bit[i]` | A star cutter and a twisted cup each lost builds to these | done |
| Which of two sides that look the same way | `load … on hook.band.side(+z)` where two sides of the outline look up is E0641 and names each with its height; a `within` that picks one is fine. It took both before, without a word (6 of 103 earlier designs held or loaded more than they meant). W0642: a `rests` face with nothing at it, the loads going away from it, and a `reference` part against another face | Hooks held by the wrong side | done |
- **A `param` or `let` named like a shape or helper** (`let plate = 6`, `param size = 40`, `let hole = 5`; easy rounds, December 2026): refused as "a built-in name", though the language only uses these words with brackets behind. An outline kept under such a name is what the word then calls: `let plate = polygon(…)`, `base = plate(h: 5)`.
- **A param or `let` with its unit behind it** where a value goes in brackets (`twist(turn deg, along: +z)`, `box(20, w cm, h: 60)`; easy rounds, December 2026) is `(turn) deg`: it was read as two words of a name.
- **`grid(4, 3, pitch: 16)`**: one step for both ways, as `row` has it (easy rounds, December 2026).
- **A part may start with a loop** (`for i in 1..4 { leg[i] = add … }`; easy rounds, December 2026): its first pass makes the body the others are added to.
- **`top(tray.pocket.floor)`**: `top`, `bottom`, `width`, `depth` and `height` of one face, as it is on the finished part (easy rounds, December 2026).
- **`part cell[cols*(r - 1) + c]`**: the number in a name made in a `for` may use params and `let`s that are plain numbers (easy rounds, December 2026); it took literal numbers only. One not known before the build is told as that (E0303), once.
- **`arc([x, y], r:, from:, to:)` in an outline**: a stretch of a circle by its centre and angles, one exact round face; asked for in most rounds, where it was worked out by hand each time (easy rounds, December 2026).
- **`param n = 3 in 2..5 step 1`**: a range with steps, read as the list of those values (easy rounds, December 2026).
- **`for j, p in x[3] { … }`**: a `for` round lines goes through a list that is an item of another one (easy rounds, December 2026).
- **`.floor` of a cut `loft` or `sweep`**: the end that lies in the part, beside `bottom` or `top`; the other is its `opening` (easy rounds, December 2026).
- **`side(seat)` with a point and a param of that name**: the point is meant (easy rounds, December 2026).
- **`round(x)`**: the nearest whole number, beside `floor` and `ceil` (easy rounds, December 2026).
- **`for i, x in [5, 9], j, s in [-1, 1] { … }`**: loops over lists with their numbers may follow one another (easy rounds, December 2026); only `, j in …` was seen as a second one.
- **A side keeps its number and name where it has another**: the flat end of a revolve is `top` and `side(lip)`; a hexagon's `side(+y)` is also `side(2)` (easy rounds, December 2026).
- **`print: -y` on a line of its own inside a part** (also `infill:`, `walls:`, `made:`, `grain:`, `color:`, `material:`; easy rounds, December 2026): the same as before its `{`.
- **`repeat 6 around body`**: the axis all of a feature's round faces share, also as `around body.side` where they have other names (easy rounds, December 2026).
- **`.bore` of a cylinder cut out, `.side` of a hole**: the one round wall, by either name (easy rounds, December 2026).
- **`gap(a, b) >= 0`** fails where the two overlap; it used to pass there (easy rounds, December 2026).
- **A named run or arc in an outline** (`hump: spline(…)`, `side(hump)`), and **a number out of a list item in a `for`** (`for i, w in rows, k in 1..6 if k <= w[2]`, `for k in 1..w[2]`) (easy rounds, December 2026).
- **How often lines are repeated, worked out with `PI`, `sqrt`, `pow` and the angle functions** (`let rows = floor(h / (2*PI*r/n * cos(30)))`, `for i in 1..rows {`): as everywhere else, degrees (easy rounds, December 2026).
- **An `intersect` shape's `.top` and `.bottom`**, facing out of the part, as an added shape's do; they were `.opening` and `.floor`, facing in (easy rounds, December 2026).
- **A spline in an outline may repeat the point it starts from or ends at** (as an arc may), and **`[a.top, b.top].edges`**: the edges of each (easy rounds, December 2026).
- **`print: bottom`, `print: top`**: as modelled, and upside down (easy rounds, December 2026).
- **`revolve(circle(d: 10) at [30, 0])`**: a ring or a bent bar, any outline moved out from the axis (easy rounds, December 2026).
- **`stroke(…, round: end)`**, and `round: start`: one end rounded, for an arm that starts in a plate (easy rounds, December 2026).
- **An `arc(…)` among the points of a `stroke`** (easy rounds, December 2026): `stroke([16, -22], bore: arc([0, 0], r: 12.8, from: -40, to: 220), [-16, -22], w: 2.6, h: 20, round: true)` is a clip of one width, where it took two arcs and two legs, joined by angles worked out by hand. `round(bore)` is the arc's hollow side.
- **`cut pot(grow: -wall, depth: 10) on body.top`**, where `body = pot(…)`: with no `at` it lines up with the outline it came from, also where that is lopsided (easy rounds, December 2026).

## Planned

| Gap | Idea |
|---|---|
| Threads for jars and bottles | A jar profile, tapered ends and a fit in one line |
| Snap-in clips for a round bar | A check for the force to push it in and pull it out. Asked for in rounds 5, 6 and 7 |
| A tilted working frame | Build several features as if a slanted face were flat |
| A pin or feature as a stop | A joint that says which moulded pin stops it |
| Friction | Whether a clamp, wedge or strap slips under its load |
| Parts by option | A variant that leaves a part out or puts another in |
| Strength of perforated plates | An answer, if a rough one, for a deck with many holes |
| Does it float | A check for boats, soap dishes and bath toys |
| How many to print | A part printed several times, said once |
| Named resting positions | `position winter { … }`: parts taken out, turned and put back, each position checked like the first |
| Turned parts | `made: turned`, checked against what a lathe can cut |
