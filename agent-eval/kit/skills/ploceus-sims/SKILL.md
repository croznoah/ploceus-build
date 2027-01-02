---
name: ploceus-sims
description: Heat, fans and vents (`heat 2 W in board`, `ambient 35 degC`, `fan 40 mm on case.back toward -y`, `check temperature(board)`, `check air_rise(case)`), water and drains, thermal fits, tipping, sliding and drop checks, driving a mechanism (`cycle`, `drive_torque`, `wear`), shaking at a motor's speed, strength when hot, snap arms and TPU that bend far, parts screwed or glued together, and where material can go; with a complete case for a powered board and fan. Load before designing a case for electronics or anything hot, wet, driven, shaken, bent far or screwed together.
---

# What the build can simulate

(The same text as `ploceus docs sims`. Strength is in `ploceus-params`, under Loads.)

```text
SIMULATION: heat, air, water, expansion, shaking, bending, parts together, motion

These run after the build, from the loads, heat and air in the design's own file
(in several files: the one with the `include` lines). Every answer
says which tier gave it (closed form, reduced model, voxel solve, rigid-body run), what it
assumed and what it skipped. Reduced models give hints on every build; runs with momentum happen only for the
checks that ask for them.

Heat (top level, or inside a `loadcase name { ... }`):
  ambient car                 environment preset (room, sunny_window, outdoor_sun, car,
                              car_dashboard, printer_enclosure, heated_bed, heated_bed_abs,
                              hot_drink, dishwasher, boiling_water, engine_bay)
  ambient 35 degC             or a temperature
  heat 2 W in board           a part that makes heat (all through it)
  heat 0.5 W on board.top     on faces; `at {x, y, z}` for a spot
  heat 60 degC on cup.base    a face held at a temperature (a hot drink, a heated bed)
  heat 9 W on plate.top within x -5..5, y 0..12   on that stretch of the faces alone (also with degC)
                              (a line outside any loadcase counts in all of them: what runs in one
                              case only goes inside it)
  fan 40 mm on case.back toward -y   a fan over a vent, and the way it blows
  contact paste between chip, sink   what is between two parts that touch: paste, pad, glue or dry
                              (dry without a line); from a data sheet, `contact 0.3 K/W between relay, sink`
  Only a `fan` line makes a fan: with a part that looks like one over a vent and no line, heat and
  air are not proven. Without a fan the air is still: it rises
  past warm faces, and heat leaves by it and by glow. Bare metal glows little; a finish sheds more: a line of
  its own at the top level, `material black from al6061 { finish: anodised }` (painted, blackened, polished …,
  or `emissivity: 0.85`), then `part sink material black {`.
  A board with no material counts as bare board (0.3 W/m/K); one with copper planes spreads heat far
  better: give it `material copper_board from g10 { conductivity: 10 W/m/K }`.

  check temperature(board) <= 70 degC          hottest point of a part (with >=: its coldest)
  check keeps_shape(case, in: car)             softening limit (glass transition / heat
                                               deflection) against the environment plus the
                                               part's own heat; `load: none|light|heavy|8 MPa`,
                                               `margin: 10 K`
  check air_rise(case) <= 15 K                 air inside an enclosure over ambient
  check airflow(case) >= 2 m3/h                air through its vents (found as holes through
                                               the enclosure walls)
  check airflow(case, cfd: true) >= 2 m3/h     adds a coarse flow field inside (on request,
                                               about a second): flow per opening against the
                                               network, and where the air is dead
  Vents are holes up to 16 mm across (a 48 mm round hole or 44 mm slot in a flat wall when
  the heat is otherwise in no enclosure: "uncovered opening"; one opening alone, or all
  at one height, moves next to no air: the walls carry the heat). Bays joined by a hole in an inner wall, or a channel, are
  solved together, an air node each; the digest gives what each inner opening carries.

Warming up and cooling down (the same heat lines, followed over time from the room's temperature):
  check temperature(board, after: 10 min) <= 60 degC   its hottest point by then
  check heating_time(board, to: 60 degC) >= 10 min     until it is that hot (never: passes)
  check cooling_time(board, to: 40 degC) <= 30 min     until all of it is that cool, heat off, fans on

Heat and strength (parts are fitted at 23 degC, grow as they warm and lose stiffness and strength
by their heat-deflection temperatures; held faces do not grow):
  check heat_safety(mount) >= 2                what it still takes where it is warm over the stress
                                               there, under its loads, warmed by the heat lines
  check heat_stress(mount, at: 60 degC) <= 10 MPa      all of it at one temperature instead
  check heat_deflection(mount) <= 0.5 mm

Shaking (needs `fixed`; a weight `load 300 g on arm.top` rides along and slows it, more so when it
stands off the face: `load 1.2 kg on arm.top height 35 mm`, its middle 35 mm above):
  check natural_frequency(arm) >= 80 Hz        the slowest way it rings
                                               (what is screwed, glued, welded or hinged to it weighs on
                                               it by itself; a bought part wants `weighs 340 g`)
  check resonance_gap(arm, at: 3000 rpm) >= 0.2    nearest way it rings is 20% off a motor's or
                                               fan's speed (or `at: 50 Hz`)
  check shake_safety(arm, at: 3000 rpm, by: 0.2 mm) >= 2    what it takes, once and over and over,
                                               when what holds it moves 0.2 mm each way (or
                                               `by: 2 gee`; without `by`, its own loads push and pull)
  check shake_safety(arm, by: truck) >= 2      a rough ride, all speeds at once: `truck`,
                                               `air_ride`, `launch`
  check shake_distance(arm, at: 2000 rpm..4000 rpm, by: 0.2 mm) <= 0.5 mm    how far it goes each way,
                                               against what holds it
  check shake_stress(arm, at: 3000 rpm, by: 0.2 mm) <= 10 MPa
  One speed is tried 10% either side. `along: +x` is the way it shakes (else the worst of x, y, z),
  `lasts: 10 h` how long (else ten million times; a ride, 1 h), `damping: 0.03` what the part
  swallows (else 1% metal, 2% plastic, 5% rubber, said as assumed).

Bending far, and rubber (snap arms, clips, TPU; the shape is followed as it turns, a soft material
as rubber, so nothing is straight-line):
  load 1.5 mm on clip.nose.top toward +x       pushes a face that far (instead of a force)
  check flex_force(clip) <= 15 N               what that takes
  check flex_strain(clip) <= 0.02              how much the material is stretched (0.02 = 2%)
  check flex(bumper) <= 5 mm                   how far it goes under its loads; gives way = fails
  A clip of two jaws, drawn as printed, so into what it grips: hold one jaw, push the other by all
  of the overlap (its back held and one jaw pushed half of it asks about three times the force):
    fixed clip.jaw_a.side(tip)
    load 1 mm on clip.jaw_b.side(tip) toward +y
    accept W0520 shelf "springs open"

Parts together (every part it touches or is screwed to, solved at once: faces press, slip with
friction and come apart; screws through one part into another are found and tightened):
  check assembly_safety(arm) >= 2              only one of them needs `fixed`
  check assembly_stress(base) <= 20 MPa
  A load on a part that only lies on, is screwed or welded to `arm` reaches `arm` too. A check of `arm`
  alone (`safety_factor`, `stress`, `shake_safety`, …) does not see that and says so: ask this instead.
  One held only by its screws, weld or glue is not answered there either: add no `fixed` to it, ask this.
  How far a held `arm` bends by what lies on it: put that load on `arm` itself in a `loadcase` of its own,
  `deflection(arm, case: …)`.
  A press fit holds nothing here: give the pin a shoulder, or a `glue` line with its grip.
  Where a pin lies in a hole of metal, the skin under it may give a little: there what pulls counts, and
  the pressure over 2.5 (EN 1993-1-8). Snug or loose, what is beside the hole counts in full.
  The same under a screw's head or nut, with the pressure over 1.1 (VDI 2230); a thread's own teeth are
  judged by what pulls them out.
  check joint_gap(lid, box) <= 0.1 mm          how far the joint opens under the loads
  Glue is a line of the design, with its strength off the data sheet: `glue lid to box 15 MPa`
  (its lap shear strength: epoxy on metal 10 to 20, wood glue 5 to 10). `assembly_safety` judges it,
  and without a strength does not pass. The edges of a joint carry the most: past about 25 mm along
  the pull more glue hardly helps, a wider joint does. Peeling, ageing and how thick it lies are not in it.
  Glue between two parts that are welded as well counts for nothing.
  `tight: 300 N` is each screw's tension: say it, as whether a joint holds hangs on it (else a
  careful guess for its size and material, said on the check's line). It needs screws that hold:
  a bolt right through wants its nut on its line (`nut: lock`). Each screw (class 8.8, or what its
  line says: `hardware M4x20 brass socket`, `A2-70`, `12.9`) and the
  thread it is in must hold too, or both checks fail: also for a plate the screw only goes through, and
  across a gap between what it holds (put a spacer there, as a part). Tightening does not help once the
  plates are pulled apart: the screw then takes all of the pull. A load on a part nothing holds is
  not answered. A `bought` or `reference` part counts once it has a `material`, `fixed` or a load; leave these
  out and it is not solved. (`fixed` on its own line, `part table reference fixed {`, is for motion:
  strength wants a line `fixed table.top.bottom`.)

A detail too fine to solve (a groove, a row of teeth): `check flex_strain(clip, ignore: [groove])`
leaves it out. So do all the checks above but the heat ones.

Welds (one line for each pair that is welded; the build finds the corner between them):
  weld arm to base fillet 5 mm                 a bead all round, its leg 5 mm (about as thick as the
                                               thinner part); `on arm.rib.side(+y)`: that side only
  weld a to b butt                             right through, end to end; `butt checked`: looked
                                               through by X-ray or ultrasound (in steel it takes
                                               twice as much, over and over)
  check weld_safety(arm) >= 1.5                its worst weld by Eurocode 3 or 9 (their 1.25 is in
                                               it), and aluminium's soft metal beside it
  check weld_fatigue(arm, cycles: 1000000) >= 1    the load comes and goes that often
  Both parts of a material that welds: S235, S355, 1018, 1045, 4140, galvanised; stainless 304, 316,
  430; aluminium 6061, 6082, 6063, 5052, 3003. A fillet wants a leg
  of at least 3 mm (5 above 6 mm thick, 6 above 13) or the thinner part's thickness, at most 1.2 times that, and runs of
  30 mm and twice its throat or more, or all round. It holds only along its bead; between beads the parts just press on
  each other (a solid block about as high as its beads are apart stays one piece). So weld a rib on both sides and each
  foot by itself, put stiffeners behind what pulls across a flange or the side of a box, and use `butt` for a tube on one
  as wide. A long weld holds a load by what is near it. A corner another part fills, or nobody gets to, is not counted
  (W0645). `butt` is for plates end to end or one that stands on the other, not for one lying flat. Ringing and shaking
  go by the beads too.

Material to spare:
  check spare_material(bracket) <= 0.3         the share that carries next to nothing under all its
                                               load cases, for `safety: 2` and bending at most
                                               twice as far or 1/500 of its length (`bend: 2`:
                                               strictly twice). Says which round holes take
                                               some of it away as lines to paste at the end of the
                                               part, after building it with them and solving it
                                               again. `along: +y` is the way the holes go,
                                               `hole: 8 mm` the smallest worth cutting.
These take `case: name` too, and are run by `ploceus test`, for the checks that ask. An answer is
kept: with the same shape, loads and material it is there at once. One solid part takes seconds, a hollow
print or a detailed part up to minutes, parts together (screws, glue, welds, contact) minutes to half an
hour: run those in the background, one check at a time.
A thin lattice, a hollow figure or soft rubber pressed far may have no answer: put the question to a
plain stand-in part (same walls and lengths, no patterns), or go by the first, straight-line figure.

Water:
  check drain_time(tray) <= 30 s               every basin empties through its drains
                                               (never if one has none)
  check water_left(tray) <= 1 ml               what stays after draining (tension, sills)
  The digest names each basin by its nearest face, where it spills and how it drains.

Expansion:
  check thermal_fit(axle, wheel, -20 degC..60 degC)
      round fits found from the geometry: binds, works loose, a press fit lets go or splits
      its hub; a bar between two walls has the room it is drawn with; parts that only touch
      are checked as a span fixed at both ends, with the play of their screw holes (not
      proven where nothing tells it).

Standing and falling:
  check stays_upright(lamp, push: 5 N)         `toward: +x`, `at: lamp.shade.top` or `at: 90 mm`, `with: [shade]`,
                                               `dynamic: true` forces the run with momentum
  check stays_put(dish, slope: 10 deg)         slides, tips or rolls away on a tilted surface
  check survives_drop(case, from: 1 m)         on its weakest corner, with what is inside
                                               it: what the material within 10 mm takes
  check tip_angle(stand, pose: "arm=90") >= 15 deg     posed by the joints
  check tip_angle(stand, case: phone) >= 10 deg        with a load case's forces
  check water_held(dish, pose: "tray=20") <= 1 ml

Mechanisms (from the `assembly` joints):
  check top(lift.deck, pose: "arm=max") >= 70  measured posed (also bottom, width, depth, height,
                                               gap, clearance): one joint of a closed loop sets
                                               the rest; `min` / `max` are its range's ends
  check cycle(crank)                           drive one joint through its range: the others'
                                               ranges, dead points, collisions, rubbing
                                               (joints nothing couples are held where built)
  check drive_torque(crank, case: lift) <= 200 N*mm    input effort for a load case + weight, with
                                               dry pins, slides, threads, gears and worms rubbing
                                               (a ball bearing on its `hardware` line hardly does).
                                               A slide pushed off its middle rubs far more: guide
                                               it over a long way. Gears and belts push on their
                                               pins too (a belt as with 1.5 times what it pulls).
                                               Weight is toward -z, or as a `gravity` line or
                                               `gravity: -y` here says. No `case:`: the loads
                                               outside any `loadcase`
  check gear_safety(pinion.g, torque: 0.5 N*m, cycles: 1000000) >= 1.5    the foot of a gear's
                                               tooth, as wide as it is on the finished part and its
                                               partner reaches, over the rim left under it; no
                                               other strength check judges teeth
  check holds_at(lid, 60, friction: 30 N*mm)   `spring: 2 N*mm/deg`, `rest: 0`; loads and gravity
                                               as for `drive_torque`
  check sequence("top=5", "leg1=90, leg2=90", "top=90")   folding or unlocking, step by step: each
                                               step moves the joints it names from where they are,
                                               and every pair of parts is looked at on the way
  check one_way(pawl, ratchet)                 a ratchet: which way the wheel runs free, how far
                                               it slips back, whether the load pulls the pawl in
                                               (`free: -y` asks for that way, right hand)
  check drive_time(lid, motor: 0.2 N*m, speed: 30 rpm) <= 2 s
  check wear(crank, cycles: 100000, case: work) <= 0.2 mm   how deep each pin wears
                                               (no `case:`: the worst of them; joint forces over the cycle, Archard with the
                                               material's wear rate; nylon wears ~10x less
                                               than PLA); also where parts rub without a joint
  Linkages: a part's second joint line closes a loop (`coupler hinge +z at {…} on rocker`);
  these checks drive the whole loop.

Every build also notes:
  balance:  mass, centre of mass, inertia and gravity torque of each part on a hinge
            (unbalance for parts that spin all the way round)
  W0670     a heavy part that is mostly solid core: hollow it with `void = shell 3`, or say
            the weight is wanted with `check mass(part) >= ...`

Sizing by simulation (`ploceus optimize`, `ploceus sweep`; `--minimize mass` for prints only):
  ploceus optimize design.weave --vary arm_t,arm_w --minimize volume --require checks
  ploceus optimize design.weave --vary arm_t --minimize volume --require "deflection(hook) <= 1 mm" --require "safety_factor(hook) >= 2"
            samples are screened on the reduced models, the lightest confirmed with the full
            tiered rule (FEA near a limit, cached); it bisects towards the lighter failing
            neighbour, and prints the values to set and each constraint
            ACTIVE (stops it getting lighter) or slack, with its value and tier. A part no
            reduced model fits is left `open` by the screen and confirmed by FEA (about 2 s a
            sample; `--time 90s` stops it there); `unanswered lighter` and `mesh-sensitive` lines say where
            the simulation, not the design, stopped it.
            Not with flex_, shaking, vibration, heat stress, weld or assembly checks: change those by hand.
  ploceus sweep design.weave --param arm_t=3:6:1 --require "safety_factor(hook) >= 2"
            each size with that check solved there; without --require nothing is solved, and every
            check of the shape says what it measures
  ploceus test design.weave --time 10m
            stops there with the answers it has. The solve it stops in is lost and begins again
            next time, so give a slow one its time (a call may take an hour) instead of trying twice
```

- A bought metal thing (a heatsink, an aluminium plate) is its own part with its metal: `part sink bought material aluminium { … }`. A bought part with no material conducts like a circuit board, so a heatsink drawn as part of the board does nothing.
- An air gap between two parts counts at its true width, however thin: 0.2 mm of air under a chip holds back as much heat as 1.5 mm of plastic. Close it, or say what fills it with a `contact` line.
- Parts that face each other across air also glow at each other (a hot barrel and the sheet round it), which the build counts: a shield between them is a part like any other, bare metal takes and gives little.
- Give the heat where it is made (`heat 2.5 W on board.chip.top`), not to the whole board, when a chip runs hot.

# A case for a powered board, with a fan

Builds with no warnings and every check passing. Copy what fits: the board and its plugs as bought parts, `port` in each socket so `plugs_in` tests a real plug, one `let` of points for the board's holes used by the posts, the pilot holes and the board, posts in the corners for the lid's screws clear of the board, openings cut `at` the sockets, vents where the fan's air leaves.

```weave
design fan_case "case for an 85 x 56 mm board with a 40 mm fan in the lid"

param wall = 2.4 in 2..4
param side = 11 in 10..16      // board end to wall: room for the lid's screw posts
param lift = 6 in 5..10        // under the board
let bl = 85
let bw = 56
let iy = bw + 1                // the plugs' faces stand almost at the -y wall
let ih = 36
let top = wall + ih            // where the lid sits
let pts = corners(58, 49, center: {x: -10})   // the board's holes
let ends = corners(bl + 2*side - 10, iy - 10)   // lid screws

printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(220, 220, 250), material: PETG }

material copper_board from g10 { conductivity: 10 W/m/K }   // copper planes spread the heat

part board bought material copper_board {
  pcb  = box(bl, bw, h: 1.6) at {x: 0, y: 0, z: wall + lift}
  chip = add box(15, 15, h: 2.4) on pcb.top at {x: -5, y: 5}
  usb  = add box(x: 9, y: 7.4, z: 3.2) on pcb.top at {x: -31, y: -bw/2 + 3.7}
  hdmi = add box(x: 15, y: 11, z: 6) on pcb.top at {x: 0, y: -bw/2 + 5.5}
  mount = cut hole(d: 2.7) on pcb.top at pts through
  usb_in  = cut port(9, 3.2) on usb.side(-y)
  hdmi_in = cut port(15, 6) on hdmi.side(-y)
}
part sink bought material aluminium {      // a metal: heat spreads through it
  base = box(26, 26, h: 10) at {x: -5, y: 5, z: wall + lift + 1.6 + 2.4}
  fins = cut box(2.5, 28, h: 8) at row(5, 5) + {x: -5, y: 5, z: wall + lift + 1.6 + 2.4 + 2}
}
part fan bought {
  frame = box(40, 40, h: 10) at {x: 0, y: 0, z: top - 10}
  bore  = cut cylinder(d: 37, h: 12) at {x: 0, y: 0, z: top - 11}
  holes = cut hole(d: 3.4) on frame.top at corners(32, 32) through
}
part case {
  body  = rounded_box(bl + 2*side + 2*wall, iy + 2*wall, h: top, r: 4)
  room  = cut pocket(inset: wall, depth: ih, r: 2) on body.top
  posts = add cylinder(d: 6, h: lift) on room.floor at pts
  pilot = cut hole(M2.5 tap, depth: lift + 0.6) on posts.top at pts
  boss  = add cylinder(d: 9, h: ih) on room.floor at ends
  taps  = cut hole(M3 tap, depth: 14) on boss.top at ends
  usb_w  = cut rounded_box(12, 7, depth: wall + 1, r: 3) on body.side(-y) at board.usb_in
  hdmi_w = cut rounded_box(18, 10, depth: wall + 1, r: 4.5) on body.side(-y) at board.hdmi_in
  vents = cut slot(2.4, 16) on body.side(+y) at row(9, 7) through wall     // where the fan's air leaves
  foot  = chamfer body.bottom.edges 0.4
}
part lid print: flipped {
  plate = rounded_box(bl + 2*side + 2*wall, iy + 2*wall, h: 3, r: 4) at {x: 0, y: 0, z: top}
  inlet = cut tube(od: 36, id: 30, h: 3) on plate.top at {x: 0, y: 0} through
  ring  = cut tube(od: 26, id: 16, h: 3) on plate.top at {x: 0, y: 0} through
  spokes = add box(38, 3, h: 3) at {x: 0, y: 0, z: top}
  across = add box(3, 38, h: 3) at {x: 0, y: 0, z: top}
  fan_s = cut hole(M3 clearance) on plate.top at corners(32, 32) through
  lid_s = cut hole(M3 clearance) on plate.top at ends through
  soft  = chamfer plate.top.edges 0.8
}
hardware M2.5x8 pan x4 at board.mount "board"
hardware M3x12 pan x4 at lid.lid_s "lid"
hardware M3x16 pan x4 at lid.fan_s "fan"
hardware M3 nut x4 "behind the fan"

heat 1.5 W on board.chip.top
contact paste between board, sink
fan 40 mm on case.body.top toward -z
ambient 30 degC
check temperature(board) <= 80 degC
check keeps_shape(case)
check plugs_in(board.usb_in)
check plugs_in(board.hdmi_in)
check gap(fan, sink) >= 3
check assembly_order()
check min_wall(case) >= 1.6
check single_solid(lid)
```
