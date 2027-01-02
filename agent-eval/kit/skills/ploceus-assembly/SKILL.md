---
name: ploceus-assembly
description: Assemblies in Ploceus - parts that move (`motion { lid hinge -x at {y: 20, z: 33} range [0, 110] }`, drawers that slide), checked for collisions over their whole motion and drawn moved with `pose`; cavities shaped like another part (`cut fit(meter, 0.3)`); bought parts read from STEP files (`import("pi4.step")`); the steps to put it together (`assembly { make wheel { axle, gear } … }`) and glue (`glue badge to lid with superglue`); bought hardware (`hardware M3x12 countersunk x4 at lid.screws`) checked against the holes and the material; the bill of materials; mirrored copies of a feature (`mirror x`); snap fits (catches that click shut) and parts printed in place (a hinge or spinner that comes off the bed moving), with a worked print-in-place hinged box. Load for anything with hinges, lids, snaps, clips, drawers, sliders, rotating parts, print-in-place mechanisms, screws you buy, or a part that holds another.
---

# Assemblies

Every part is built where it sits in the assembly (parts share one coordinate system). A `motion` block says how parts move from there, and the build moves each one through its range and reports what it runs into.

```
motion {
  lid hinge -x at {y: 20, z: 33} range [0, 110]   "the lid opens backwards"
  drawer slide -y range [0, 120]
  dial hinge +z continuous                          // turns round and round (a knob, a wheel)
  arm hinge base.pin range [-30, 30]                // about the axis of a feature (a pin, a hole)
  cradle hinge +x at {x: 0, y: 0, z: 36} range [-45, 45] on yoke  // nested joint: moves in yoke's frame
  bolt slide [0, -0.2, 1] range [0, 30]             // tilted direction vector (normalized)
  fan with lid                                      // fixed to the lid: moves as the lid moves
}
```

- `hinge <axis>`: turns about the axis (+x, -y, z, a vector `[x, y, z]`, or a feature whose axis it uses) through the point `at {x, y, z}`. `range [from, to]` in degrees from where the part is built; `continuous` (or no range) turns round and round.
- Which way is positive: right-hand rule about the axis (thumb along it, fingers curl the positive way). A lid hinged along its back edge (back at +y) opens upward turning about **-x**. If the build reports the lid running into the box straight away, the axis points the other way.
- `slide <axis> range [from, to]`: moves along the axis (+x, `[x, y, z]`, or feature axis), in mm. Only a slide that a linkage, `gear`, `cam` or `follows` moves can leave the range out.
- `on <parent>`: mounts a joint on another moving joint (e.g. a tilt cradle `on yoke` for a pan-tilt gimbal). `--pose yoke=45,cradle=30` composes both transforms.
- `<part> with <other>`: fixed to `other` (screwed to it, sitting in it) and carried through its motion, so a lid lifts off with the fan screwed to it, and `pose` draws them moved together. They are checked as one piece against everything else. What is fixed to something that stands still (the base) gets no line at all.
- The digest says `motion: … moves freely, hits nothing`, or warns W0570 with the part it hits, from which angle or distance, and where. Fix by making room (clearance, a rounded or chamfered edge where it swings past, the hinge axis further out) or by limiting the range.
- A catch it passes near its closed position (a hook over a ridge) is a snap: the digest says `snaps past … passes through 0.6 mm of it`, and that much has to bend. For a joint, contact counts as a snap when it is free on both sides within 15 mm of travel from the modelled pose and at most 2 mm deep (otherwise it reports W0570 and says why). Size it as under Snap fits. A cover pushed on with no joint line is found the same way (at most 1 mm deep): `snaps: cover comes off case up past a catch about 0.4 mm deep`.
- A joint with a range (a folding crank, a lid) that hits nothing at an end swings or slides on past it: the digest says `nothing stops it at 0°`. Moving freely is then the problem, not a pass: give that end a face it comes to rest against, a detent bump it clicks over, or a snug pin, whichever holds it the way the part is used.
- The motion check turns one joint at a time, the others where they are drawn. Where parts have to move in an order (lift the top, swing the legs in, lower the top; pull a bolt, then open the door), draw it in use, give every joint its range and write the order: `check sequence("top=5", "leg1=90, leg2=90", "top=90")`. Each step moves the joints it names, together, from where the steps before left them; `min` and `max` are the ends of a range, and the part a `for` made is `leg1` or `leg[1]`. It says in which step what runs into what; when it passes, it stands in for the W0570 of the joints it takes through their whole range, so nothing needs an `accept`.
- To see it moved, build with `pose: "lid=90"` (several: `"lid=90,drawer=60"`).

- What the design meets but is not made: `part mug reference { … }`. Its words go together: `reference soft` for what gives (a cardboard core, a hose, foam: parts pressed into it are not in its way), `reference fixed` for what something outside the model holds (a wall, a pole, a machine's hub), so that it is not said to fall. `soft` goes on a made or `bought` part too (a TPU gasket).

A hinge needs real hinge geometry too: the joint line only says how it moves, it does not make the parts hold together. And the parts must go together: a pin fused to one part inside a closed bore of the other cannot be assembled, and the build warns (W0577, parts locked together). A pin printed as its own part and pushed in from the end works. This builds clean and opens to 110°:

```
param w = 80
param d = 60
param h = 30
let ay = d/2 + 7          // hinge axis: 7 mm behind the back wall
let az = h + 1.5          // level with the middle of the lid
part box material PETG {
  body = box(w, d, h)
  hollow = shell body.top 2
  knuckles = add cylinder(d: 7, h: 12) at [{x: -w/2 + 4, y: ay, z: az}, {x: w/2 - 16, y: ay, z: az}] along +x
  arms = add box(12, 7, h: 2) at [{x: -w/2 + 10, y: d/2 + 3.5, z: h - 2}, {x: w/2 - 10, y: d/2 + 3.5, z: h - 2}]
  bore = cut hole(d: 3.4, depth: w) at {x: -w/2, y: ay, z: az} along +x
}
part lid material PETG {
  plate = box(w, d, h: 3) on box.body.top
  knuckle = add cylinder(d: 7, h: 40) at {x: -20, y: ay, z: az} along +x
  arm = add box(40, 7.5, h: 3) at {x: 0, y: d/2 + 3.25, z: h}
  bore = cut hole(d: 3.4, depth: w) at {x: -w/2, y: ay, z: az} along +x
}
part pin material steel {
  body = cylinder(d: 3, h: w - 8) at {x: -w/2 + 4, y: ay, z: az} along +x
}
motion {
  lid hinge -x at {y: ay, z: az} range [0, 110]
}
```

Things that make it work: the hinge axis sits 7 mm behind the back wall (knuckles clear of it, not 0.5 mm short) and level with the middle of the lid; the box's arms stay below the lid (anything beside the lid's back edge gets hit as it opens); the lid's knuckle sits between the box's two with 4 mm gaps; the bores are 0.4 mm over the pin. Lid and box may touch where it closes: they are printed apart.

A bought hinge that turns is two parts from the catalogue: `std.hinge_pin_leaf("50x50")` (the leaf with the pin) and `std.hinge_leaf("50x50")` of the same size. Each lies on its own board with its +z away from the wood and goes out along its +x from the pin, which stands `pin_d / 2 + thick` off the boards, over the point the leaf is placed at: place both at the same line, and turn the joint about the pin. (`std.hinge(…)` is the whole hinge open flat, for one that does not move in the model.) This builds clean:

```weave
param l = 400         // along the hinges
param t = 15

let r = 5             // the pin stands this far off the boards: pin_d / 2 + thick of a 50x50 hinge
part shelf material "Birch plywood" made: cut { board = box(200, l, h: t) at {x: -100.5, y: 0, z: 0} }
part flap material "Birch plywood" made: cut { board = box(200, l, h: t) at {x: 100.5, y: 0, z: 0} }

// Each leaf lies on its own board, both over the same line: the pin's.
for i, s in [-1, 1] {
  part pin_leaf[i] bought { h = std.hinge_pin_leaf("50x50") on shelf.board.bottom at {x: 0, y: s * l/3} spin 180 }
  part turning_leaf[i] bought { h = std.hinge_leaf("50x50") on flap.board.bottom at {x: 0, y: s * l/3} }
  hardware 5x12 wood screw x4 at pin_leaf[i].h.holes, turning_leaf[i].h.holes
}
motion {
  flap hinge pin_leaf[1].h.pin range [0, 90]
  for i in 1..2 { turning_leaf[i] with flap }
}
fixed shelf.board.side(-x)     // screwed to the wall
```

What turns and slides (a gate latch, a bolt lifted out of its notch and drawn back) is two joints one on the other: the slide on a small part of its own (a collar, a sleeve), the bolt hinged on that: `collar slide +x range [0, 40]`, `bolt hinge +x at {…} on collar range [0, 90]`. Each joint alone meets the notch, so say how it is worked: `check sequence("bolt=max", "collar=max")`.

# Placing parts by how they meet

Write each part where it sits. Only where that is hard to work out (a bought part from a STEP file, a part on a slanted face) let the build move it there, with lines in the `motion` block: `pcb on box.posts.top` rests it on those faces, `align pcb.mount to box.pilots` puts its holes on their axes. The digest's `mate:` note says where it went and what it is still free to do.

# Joints that drive others

Write one joint for each thing a hand or a motor moves, and say what turns what from there. Everything downstream moves with it, through any number of gears, belts, cams and linkages; the motion check, `pose` and the app's Motion tab all move the whole train from that one input.

```
motion {
  pinion hinge +z at {x: 0, y: 0, z: 0} continuous             // turns round and round: a wheel, a shaft, a crank
  wheel gear pinion            // axis and ratio from the gears' teeth (-20/40); warns if the centres or phase are off
  hand  gear wheel.small       // a compound gear: which of its gears (left out: the pair that meshes)
  bar   gear pinion            // a `rack`: slides along its teeth, pi * module * teeth mm a turn
  table gear screw             // worm and wheel, bevel pair, pinion in a `ring_gear`: the same line
  big belt drive               // pulleys: ratio of their radii, same way round
  lifter cam shaft             // slides away from the shaft, lifted by the cam's outline (a roller: `roller 6`)
  tray slide +x range [0, 60] follows knob ratio 0.5           // anything else: 0.5 mm a degree of the knob; may be worked out
  nut screw +z at {x: 0, y: 0, z: 0} lead 1.5 range [0, 720]   // turns and advances 1.5 mm a turn (or the thread's pitch)
  arm ball at {x: 0, y: 0, z: 20} range [0, 40]                // tilts up to 40 degrees every way
}
```

- `continuous` (hinges only) has no stops; a hinge with no `range`, or `range [0, 360]`, is the same. The app gives it a play button and a speed. Give a `range` to what stops, and more than a turn to what turns a few times (`range [0, 1080]`). The motion check looks at up to three turns of what is `continuous`: behind a 36:1 worm that is 30° of the table, and the `motion:` note says so, with the `range` that checks the table's whole turn. Build once with that range, then put `continuous` back.
- A driven part can have stops of its own: `bar gear pinion range [-10, 40]`. They limit what drives it: a `continuous` pinion then only goes as far as the rack does, and a written range that asks for more is W0721 with the range that fits.
- Do not give each part of a train its own hinge and range: a second free joint is a second thing to move by hand, and nothing keeps the two in step. A driven part's line may still say its axis: `wheel hinge +z at {x: 30} gear pinion`.
- A part fixed to a turning one (a wheel on its axle, a crank on a gear) is `with` it, also through another: `crank with shaft`, `knob with crank`. Name whichever part has the teeth, `on` or `gear`: with `wheel with shaft`, `pinion gear wheel` follows the shaft.
- A wheel, spool adapter or pulley that runs on a rod: `motion { wheel hinge +x at {x: 0, y: 0, z: 0} continuous }`, a bore 0.2 to 0.4 mm wider than the rod, and something that keeps it from sliding along (a shoulder, a clip, a collar): say so if the user has to add it. For its strength `fixed wheel.bore` stands in for the rod (it holds the bore a little stiffer than a rod with play does).
- A `bought` motor (`std.…`) stands still, its own shaft included: hinge the part on that shaft `continuous` about the shaft's axis. The shaft inside its bore is not reported as a collision.
- What stops and goes (a Geneva wheel, an indexing table) follows in steps: `wheel hinge +z at {x: c, y: 0} follows crank steps [[0, 0], [135, 0], [225, 90], [360, 90]]`: pairs of the crank's angle (rising, within 0..360) and where the wheel is then (degrees; mm for a slide), straight in between; it stays put before the first pair and after the last, and the next turn goes on from there. The build turns both and says where they run into each other. Where a pin moves the wheel in a slot the motion is not straight: give a pair every 5° from the geometry. For a Geneva of n slots, centres c apart, pin circle r = c * sin(180 / n), the pin at the far side (-r, 0) as built and a slot at 180 / n to either side of the line of centres (4 slots: 45°): `let at_pin(a) = -180 / n - atan2(r * sin(a), c - r * cos(a))`, then `steps [for k in -9..9: [180 + 5 * k, at_pin(5 * k)]]` (4 slots: the pin is in from 135° to 225°).
- A ratchet: write a hinge for the wheel and one for the pawl, then `check one_way(pawl, wheel)` (Ratchets, in ploceus-mechanisms). It says which way the wheel is held, and writes the `follows wheel steps […]` that lifts the pawl over each tooth, so the motion check turns both.

The digest's `mechanism:` note says what each driven part does over the driver's range (`wheel` ranges -45° to 0°, the cam's lift and where), and W0710 says when a gear pair or cam is set up wrong, with the fix (`spin 4.5` to put teeth between teeth, where the axis goes).

# Linkages (closed loops)

A part joined to two others gets a second line: it closes the loop. Write each pin where it is as built.

```
motion {
  motor   hinge +z at {x: -24} continuous
  crank   hinge +z at {x: 0, y: 0} gear motor         // turned by the motor: this drives the loop
  coupler hinge +z at {x: 0, y: 15} on crank
  rocker  hinge +z at {x: 40, y: 0}
  coupler hinge +z at {x: 40, y: 35} on rocker        // second line: pinned to the rocker too
  wiper   gear rocker                                 // and the rocker can drive on
}
```

What drives a loop: the part of it that something outside turns (`gear`, `belt`, `cam`, `follows`), else its `continuous` line, else the line with a `range`. Give the other parts of the loop no range unless they have real stops, slides too: the `mechanism:` note says how far each one goes. A part that should move with the loop but reads `0 to 0` there is not tied into it: pin it to the part that carries it instead of giving it `follows`.

- A pin in a slot (a scotch yoke, a leg on a guide) is a small part of its own: `roller hinge +y at {…} on crank` and `roller slide +x on yoke range [-12, 12]`. A slider-crank closes on a slide: `slider slide +y range [-20, 20]` and `rod hinge +z at {…} on slider`. `on` a part that stands still (or no `on`) pins it to the frame.
- Measure it moved: `check top(deck, pose: "motor=90") >= 70` (top, bottom, width, depth, height, gap, clearance; one joint sets the rest, `min`/`max` are its range ends; `gap` also takes two faces, `gap(a.jaw.side(+x), b.jaw.side(-x), pose: "screw=max")`). Check both ends of the travel this way: the default pictures show only the built pose; `--pose motor=90` on render and probe moves the whole train too.
- The `mechanism: closed loop …` note gives every joint's range from where it is built, dead points, a four-bar's Grashof type and the worst transmission angle; W0711 a driver that locks (with the range it reaches, or the crank length that turns fully), W0720 parts that hit each other over the cycle, W0721 a joint driven past its written range, W0722 a loop that cannot be put together or flops.
- `check cycle(crank)` and `check drive_torque(crank, case: …)` drive the whole loop. `check wear(crank, cycles: 100000, case: …) <= 0.2 mm` gives how deep each pin wears over that many cycles (joint forces over the cycle, the material's wear rate: nylon wears about ten times less than PLA) and where parts rub without a joint.

# The steps to put it together

The user builds the thing from the app's Build page, a step at a time. Without an `assembly` block the order is worked out from the shapes, which is enough for a few parts that stack or screw on. Write the block where a person would do it another way: something is built on the table and goes in as one piece, parts hang loose until a later step holds them, or a step needs words. N0691 asks for one when the worked-out order leaves parts hanging.

```
assembly {
  base
  board, spacer                                // a line (or `;`) is a step: what goes in during it, in this order
  make left_wheel "Wheel" { axle, gear, wheel }   // built on the table first
  make lid_unit "Lid" {
    lid
    fan "Logo side out."
  }
  left_wheel                                   // then used like a part
  lid_unit "Feed the fan's wire through first."
  check "Spin the wheel: it turns freely."     // to try, once the step above it is done
}
glue badge to lid with superglue               // outside the block
```

- The first line, in the block and in each `make`, is what the rest is built on. A `make` is written anywhere before the line that uses it, and is used once.
- `make` what is easier to join on the table than in place, what would hang loose until later, or what is hard to reach once it is in. Not what goes straight on. Two that are exactly alike (`make left_wheel`, `make right_wheel` of the same parts) are shown once, to build twice: give them the same title.
- Name every made or bought `part` once, as the design has it (`peg[1]`; `peg` is all of them). Leave out the screws, nuts and inserts of `hardware` lines, and glue: they go in by themselves, in the step where all they hold is there.
- Say nothing of how a part moves in: that is worked out. Text is for what the shapes do not show (which way round, what to feed through), one sentence, for the whole step. Most steps need none.
- `check "…"` only where something can be tried that would be hard to put right later: a gear train before its cover goes on.
- Read them back once, as the user will: `detail: [steps]` of the `build` tool, `ploceus build … --detail steps`. Take out text that only repeats what the step says by itself.
- W0692 says which step cannot be done, what is in the way, and an order that works. Reorder, or `make` the parts that only go in together.

Glue: `glue a to b with superglue`, only where nothing else holds the part (no screw, snap, press fit or captured shape). It goes on the shopping list and into the right step, with how long to hold it. Known: superglue, epoxy, quick epoxy, wood glue, contact cement, hot glue, plastic cement, construction adhesive, silicone, thermal adhesive, thermal tape, double-sided tape. Another product is in quotes, with its page if you have it: `with "Titebond III" @"https://…"`. A strength, for `assembly_safety`, comes last: `with epoxy 15 MPa`. Thermal paste is `contact paste between chip, sink` (ploceus-sims), and goes into the steps the same way.

# Whether it goes together

- `check assembles(pcb, box)`: a way to get `pcb` into place past `box` (or past every other part, `assembles(lid)`), of up to four moves: slides, drops and turns, checked against the parts' real shapes. It says the way in (`in from +z (22.6 mm along -z)`), or what stops it straight out each way. `budget: 5 s` searches longer. A reference that goes on past the model (a cable bundle, a pipe, a rail) is `part cables reference endless: y`, so the way in cannot slide off its end.
- `check assembly_order()`: the order parts and screws go in, from the largest part (or `first: base`), with a screwdriver's straight way in to every screw when it goes in. Parts that only go in together (a shaft with its gears between two walls, a knob screwed on from inside the lid) are found by themselves and told as one step: ``2. `shaft` with `gear_a`, `gear_b` on it, as one piece: in from +z; put together before that: (…)``. A lid on snap hooks goes on by bending them, and the step says which. When nothing fits it says what holds what; "not finished" means it ran out of time, not that they do not go together (`budget: 20 s` looks longer).
- `check stackup(pcb, lid) >= 1.5`: the gap from `pcb` to `lid` through the parts that rest on each other between them, less every length's tolerance (the printer's and the material's shrink; bought parts ±0.1): worst case. `stackup_rss(…)` is the statistical (RSS) gap. Name the chain if it is not found: `stackup(pcb, box, lid)`; `tolerance: 0.15` sets each length's base tolerance.

# Snap fits

A snap catch is a springy arm with a hook on its end that rides over a ridge or into a window and springs back. Make the arm and hook with `snap_hook`: it gets the parts that do not show in a render right (the lead-in ramp, the holding face, an arm long enough to bend that far without cracking).

- `snap_hook(w: 8, overlap: 0.8)`: an arm `w` wide out of the face it is placed on, with a hook at its far end reaching `overlap` past the arm's front. Options: `t:` arm thickness (1.6), `l:` free length from the face to the hook (worked out from `t` and `overlap` so the bend stays within what a printed part takes over and over; a shorter one is refused), `lead:` the ramp's angle to the arm (30; 45 is stiffer), `release:` the holding face's angle to the arm. 90 holds until the hook itself is pushed back, which needs a way to reach it: a slot a fingertip fits (15 mm wide or more) or a tool. To come off by hand without tools, use `release: 45` to `60`: pulling bends the arms. That holds only a few newtons (the `snap hooks:` note's pull-off force), too little for weight hanging off a wall: the build lets a hung part go with its `load` lines and says whether its hooks hold it (W0541).
- Place it `on` a face, and say which way the hook points with `toward` (along that face): `add snap_hook(w: 8, overlap: 0.8) on plate.bottom at {x: 0, y: 12.7} toward +y`. A matching hook on the other side: add `mirror y`.
- The digest line says what it made: `snap_hook w8 arm 1.6x10 overlap 0.8 (1.9% strain), reaches 11.79 out`. The catch it grips is yours: a window through the wall where the hook's holding face lands (`l` from the face), or the underside of a ledge.
- Every build gives a `snap hooks:` note per hook: where its root and holding face are (per copy), which way it bends, its strain at the root against what its material takes once and over and over, and the force to push it on and pull it off. An arm standing up from a part printed flat runs across the layers, which take far less (PLA under 1%): W0586 warns when it would crack going on; lengthen it (`l:`), use PETG, or print the part so the arm lies along the layers (`print: -y`).
- `check latched(lid.hooks, box)` passes when each copy's holding face has `box` right behind it (within 1 mm toward the root, over most of its catch): the catch is engaged, not in the air or sunk into the wall. One copy: `latched(plate.hooks[2], bin)`; each copy on one of several parts: `latched(plate.hooks, [bin_a, bin_b])`.
- Overlap 0.5 to 1 mm, counted from where the arm stands: clearance between the arm and the wall it rides over takes away from it. The arm needs room behind it to bend that far (nothing within `overlap` of its back). `at` is the middle of the arm's front, the side its hook is on: the arm's thickness goes back from there, so on a narrow foot put `at` near the foot's front edge.
- The build reports the snap: `snaps: lid comes off box up past a catch 0.5 mm deep` (or, for a joint, `snaps past … passes through 0.66 mm of it`). That depth is what actually bends: if it is much less than you meant, the clearance ate it. For a catch you shaped yourself (a ring clipping round an axle, a skirt over a ridge), the line also estimates the bend: `cover is 1.8 mm thick there and runs 4 mm along the push before it joins thicker material: ... strains it about 5%`. Printed PLA takes 1.2% each time and PETG 2%, across the layers under half of that; past about 8% the build warns (W0585). Strain goes with thickness over length squared: thin the part that bends, lengthen it, or slot it so a tongue flexes alone.
- A bead that runs all the way round (a lid pushed over a rim) has no arm to bend: the whole ring stretches, by the catch depth over the ring's radius (0.6 mm on a 36 mm radius is 1.7%). That suits TPU; in PLA or PETG break the bead into 3 to 6 short bumps or slot the skirt between them. No check gives the push-on force of a whole ring: say in the reply that it is an estimate.

A lid that snaps onto a box and pulls off by hand (builds clean; the build reports `snaps: lid comes off box up past a catch 0.5 mm deep`):

```
param w = 40
param d = 30
param h = 20
param wall = 2
param c = 0.3     // clearance between the arm and the wall
let hook = snap_hook(w: 8, overlap: 0.8, l: 14, release: 50)   // 50 degrees: pulling the lid bends the arms; 14 long: the arm runs across the layers

part box material PETG {
  body   = box(w, d, h)
  cavity = cut pocket(inset: wall, depth: h - wall) on body.top
  window = cut box(9, wall + 2, h: 3) at {x: 0, y: d / 2 - wall / 2, z: h - 16} mirror y   // up past the sloped holding face
}

part lid material PETG {
  plate = box(w, d, h: 2) at {x: 0, y: 0, z: h}
  hooks = add hook on plate.bottom at {x: 0, y: d / 2 - wall - c} toward +y mirror y
  lip   = add box(12, 3, h: 2) at {x: 0, y: d / 2 + 1.5, z: h} mirror y   // to pull on
}

check volume(box.cavity) >= 15 ml
check latched(lid.hooks, box)
```

The hook's holding face is `l` (14 here) below the lid, so the window runs from below the hook up past its holding face (a sloped one reaches overlap / tan(release) above `l`: 0.67 mm here). Its 50-degree holding face lets a firm pull on the lips bend the arms back and lift the lid off; with `release: 90` it would only open by pushing each hook in through its window, and a 9 x 2 mm window is too small for a finger. Drawn by hand instead (a ridge on a cover's skirt), the same rules hold: a 30 to 45 degree slope where they meet on closing, a square or sloped holding face, and a free length L ≥ √(75·t·y) for thickness t bending y.

# Printed in place

Parts printed together already assembled (a spinner's ring round its hub, a lid on a hinge whose pin prints inside its knuckles) come off the bed moving, if every layer has something under it that it may stick to only where it should:
- Each part prints on the bed (z = 0) or carried by the other through faces sloped 45 degrees or more. Model them where they are used when that prints. When it does not (a body carried clear of the ground by its wheels has nothing under it on the bed), keep the pose of use and print it on a side (`print:`, below); do not lower the body to the bed, it then rests on the ground beside the wheels. Something that closes (a lid) is the exception: model it open, lying on the bed beside the box, with the joint's range running to closed.
- Gaps between the parts at least 0.3 mm everywhere (0.4 is safer). A small round pin in its bore (up to about 6 mm radius) bridges; a flat face over a thin gap fuses.
- A captured ring (a spinner, a bearing): both start on the bed; hold the ring on with a V-shaped ridge round the hub and a matching V-groove in the ring's bore (45-degree faces), not with flat flanges above and below it.
- Printed on another side: when it works better on its side or upside down, keep it modelled the way it is used and say which side lies on the bed on every part printed together: `part body material PLA print: -y {` (`print: flipped` is upside down, its top on the bed). The checks turn the parts that way first.
- The build checks it: `print in place: … print together, already assembled: they are 0.4 mm apart at the closest…` when it works, W0577 with what fuses or prints on air when it does not. A chain gets one such line for all its links. Such parts export together: the 3MF puts them on one plate as they stand to each other, and each STL says which it prints with.
- Each joint is swept on its own, the others where they are modelled. What meets only with all of them at their ends (a snake curled up) is said in a note, `several joints at their ends at once` (N0313).

A chain, or a tail that wiggles: a knob with a ridge half way up in a socket the same shape 0.4 mm larger. The ridge keeps the links from lifting apart, and its slopes are steeper than 45 degrees, so nothing needs support. The tail of an animal is this with other outlines; keep the knob, the socket, the mouth and the round front.

```
design chain "Print-in-place chain: four flat links that swing side to side"
param n   = 4
param w   = 16     // width of a link, and its height
param gap = 0.4    // between the printed-together links
let pitch = 22
let r  = 6         // the knob, at its ridge
let s  = r - 1.5   // above and below the ridge: 1.5 out over 3 up, steeper than 45 degrees
let h  = 10

for i in 1..n {
  let cx = pitch * i   // the joint at its rear
  part link[i] material PLA {
    body = box(pitch - w/2 - gap, w, h: h) at {x: cx - pitch/2 + w/4 + gap/2, y: 0}
    rear = add cylinder(d: w, h: h) at {x: cx, y: 0}
    neck = add box(w/2 + 2, 3, h: h) at {x: cx - pitch + w/4 + 1, y: 0}
    knob = add revolve([0, 0], [s, 0], [s, h/2 - 3], [r, h/2], [s, h/2 + 3], [s, h], [0, h]) at {x: cx - pitch, y: 0}
    // The socket is the next link's knob with the gap round it, open to the rear for its neck.
    socket = cut revolve([0, 0], [s + gap, 0], [s + gap, h/2 - 3], [r + gap, h/2], [s + gap, h/2 + 3], [s + gap, h], [0, h]) at {x: cx, y: 0}
    mouth  = cut polygon([0, 0], [w, -w * tan(42)], [w, w * tan(42)], h: h) at {x: cx, y: 0}
  }
}
motion {
  for i in 2..n { link[i] hinge +z at {x: pitch * (i - 1), y: 0} on link[i - 1] range [-20, 20] }
}
```

A box and lid on a print-in-place hinge, printed open (builds clean; the lid turns 180 degrees onto the box). The axis sits at half the height of box plus lid, so turning half a circle lays the lid from the bed onto the box's rim; the knuckles alternate box, lid, box, lid, box, 0.4 mm apart, and the box's pin runs through the lid's knuckles:

```
param w  = 40    // width along the hinge
param d  = 30    // depth front to back
param h  = 20    // box height
param t  = 6     // lid depth
param c  = 0.4   // clearance between the printed-together parts
let az  = (h + t) / 2     // hinge axis height: half a turn lays the lid from the bed onto the rim
let ay  = 4.5             // hinge axis behind the box's back (y = 0)
let kr  = 4               // knuckle radius, clear of the box's back
let seg = w / 5           // five knuckles: box, lid, box, lid, box

part box material PLA {
  body    = box(w, d, h) at {x: 0, y: -d / 2, z: 0}
  cavity  = cut pocket(inset: 2, depth: h - 2) on body.top
  webs    = add box(seg - c, ay, h: az + kr) at [{x: -2 * seg, y: ay / 2, z: 0}, {x: 0, y: ay / 2, z: 0}, {x: 2 * seg, y: ay / 2, z: 0}]
  knuckle = add cylinder(d: 2 * kr, h: seg - c) at [{x: -2.5 * seg + c / 2, y: ay, z: az}, {x: -0.5 * seg + c / 2, y: ay, z: az}, {x: 1.5 * seg + c / 2, y: ay, z: az}] along +x
  pin     = add cylinder(d: 3, h: w - c) at {x: -w / 2 + c / 2, y: ay, z: az} along +x
}

part lid material PLA {
  tray    = box(w, d, h: t) at {x: 0, y: 2 * ay + d / 2, z: 0}
  hollow  = cut pocket(inset: 2, depth: t - 2) on tray.top
  leaves  = add box(seg - c, ay, h: az) at [{x: -seg, y: 1.5 * ay, z: 0}, {x: seg, y: 1.5 * ay, z: 0}]
  knuckle = add cylinder(d: 2 * kr, h: seg - c) at [{x: -1.5 * seg + c / 2, y: ay, z: az}, {x: 0.5 * seg + c / 2, y: ay, z: az}] along +x
  bore    = cut cylinder(d: 3 + 2 * c, h: w) at {x: -w / 2, y: ay, z: az} along +x
}

motion {
  lid hinge +x at {y: ay, z: az} range [0, 180]  "closes over the box"
}

check gap(box, lid) >= c
check volume(box.cavity) >= 15 ml
```

Each box knuckle is held by a web from the bed to its top (no thin slot between it and the box's back) and each lid knuckle by a leaf; the lid lies open at y = 2·ay and beyond, so its leaves (between the axis and the lid) end up behind the box when closed. Several lids in a row (a pill box): the same per compartment, each lid its own part with its own joint line.

# A cavity shaped like another part

```
part meter reference {
  body = rounded_box(75, 30, h: 150, r: 4) at {x: 0, y: 0, z: 10}
}
part holder material PETG {
  base = box(90, 50, h: 40)
  slot = cut fit(meter, 0.4)      // the meter, 0.4 mm bigger all round, where it is
}
```

`fit(part, clearance)` is the other part grown by the clearance (default 0.3 mm), cut where that part is: no `on` or `at`. For a socket, `plug_room = cut fit(board.usb)` cuts the room the plug of that `port` needs (what `plugs_in` checks: 3.3 mm all round, 30 mm straight out). The part to fit must be written above. Its faces are named `slot.<face of the other part>`. To leave the cavity open (a meter slot open at the top), make sure the part sticks out of the holder there, or cut the opening with a separate feature.

# A bought part from a STEP file

```
part board bought {
  body = import("pi4.step")                     // the maker's model, next to the design
}
part case material PETG {
  base = box(95, 66, 3) at {x: 42.5, y: 28, z: -3}
  gap = cut fit(board, 0.5)
}
```

`import("file.step")` reads the solids of a STEP file (AP203, AP214, AP242; millimetres, inches or metres; also IGES, BREP, FCStd, STL, 3MF, OBJ, DXF: `ploceus-import`) where the file puts them; `at`, `spin` and `on` move it like any shape. Pick its faces by where they look: `body.facing(+z)`, `body.facing(-x)`; `body.facing(+z)[2]` is the second of several, in the order the build lists them; a hole or any other face by its number, `body.face(7)`. Use it for bought parts (fits, overlaps, gaps), or `cut` it to make room. Files from SolidWorks, Fusion 360, Onshape and FreeCAD read as they are, assemblies placed and colours kept. When the reader had to mend the file (gaps joined, faces turned over, seams added to round faces written without one, splines above degree 7 refitted, a dome split into pieces, a surface model read as a solid, open surfaces left out) the digest says what and by how much (W0614); check the part measures right. A file Ploceus cannot read is refused with the entity it does not know (E0611), a file of open surfaces with E0612, and one whose edges miss their corners by more than about 0.02 mm (0.06 mm on long edges) with E0613: export it again as a solid, or model the part's outline with boxes.

An assembly (a file of several solids) comes in as parts, one for each solid, with `include`:

```
include "gripper.step" as grip material al6061 at {z: 40}       // grip_base, grip_jaw_1, grip_jaw_2, …
motion {
  grip_jaw_1 slide +x at {x: 0, y: 0, z: 52} range [0, 12]
}
```

Each part has the name and colour the file gives it (copies numbered `_1`, `_2`), where the file puts it, and the material written here (or write `bought` for a thing you do not make); the build's digest lists them. They are parts like any other: joints move them, other parts sit on them and are checked against them. How they fit each other is taken from the file (N0309): exact-size bolts in holes are not reported as locked. To change one, write it as a part of its own instead: `part jaw material PETG { body = import("gripper.step", solid: 2) … }`, its number from the digest (`solid 2 of 7`), then `cut`, `add` and the rest. A plain `import("gripper.step")` of such a file is all of it as one shape, for a bought thing that only takes up room; its solids touch, so expect E0598 where they run into each other.

# Welded parts

`weld arm to base fillet 5 mm` or `weld a to b butt` joins two parts that touch, each a `part` of its own in a metal that welds. They then stay together, and `check weld_safety(arm) >= 1.5` and `weld_fatigue(arm, cycles: 1000000) >= 1` judge the weld (see ploceus-sims).

# Hardware and the bill of materials

```
hardware M3x12 countersunk x4 at lid.screws "into the posts"
hardware M3 heat-set insert x4 at box.inserts
hardware M4x25 socket x1 at arm.pivot nut: arm.trap
hardware M8x50 hex bolt x1 at fork.hole nut: lock washer: both
hardware 68x3 o ring x1 at body.groove
hardware M5x10 set screw x2 at hub.taps
hardware 608 bearing x2 at arm.seats
hardware "felt pad" x4
```

Words first (size `M3x12` = M3, 12 mm long; then the kind), then the count `x4` (`x{n}`, `x{2 * n}` from params), then `at part.feature` (the holes it goes in), then an optional note. The build checks:
- the count against the places of that feature (W0580);
- for screws: the head goes where the hole starts (the face it is `on`, or its `at` point) and the screw points the way the hole runs; the length from under the head (a countersunk screw's length counts from the face) against the material along the path: too long for a blind hole (W0581), too little thread in the part it holds (W0582: want about twice the diameter in plastic, once in metal);
- threaded inserts (`M3 heat-set insert`, `M3x5.7 insert`): screws of that size on their axis count as threaded into them; W0584 when the holes do not line up;
- a bolt into a nut trap (`nut: arm.trap`, or a hex pocket found on its axis): whether it reaches through the nut (W0685, with the length that does); a bolt that ends inside the parts it passes with nothing to bite into (W0730);
- a bolt right through, with a nut on its end: `nut: lock` (or `plain`, `thin`, `flange`, `wing`, `cap`), and `washer: both` (under the head and the nut), `washer: nut` or `washer: head` (`washer: [large, nut]` for wide ones). `at` names the hole under the head only; the build finds the far side of all the bolt passes through, draws the nut and washers there, puts them on the list, and warns when the bolt is too short (W0685, with the length that does) or the nut has no room or no flat to pull against (W0584). They are drawn and bought, not parts: a `gap` or motion check does not see them, so leave them room;
- an O-ring in a groove, of any outline in a flat face (`cut` the outer outline, `add` the island back inside it), or round a shaft or a bore: how far what closes the groove presses it, how far it is stretched and how full the groove is, with a warning (W0594) and the size or depth that seals. Start with a groove 0.75 of the cord deep and 1.4 cords wide, corners of 3 cords or more on the inside, and a ring 1 to 3 % shorter than the groove's inner wall;
- a set screw in its tapped hole (`hole(M5 tap)`): screwed in until its tip presses on what lies on its axis, or as far below the face as `depth: 3` says, with how much thread holds it;
- a bearing, magnet, insert, pin or other part of the catalogue: its hole's size (W0588, and for a rivet the thickness it holds) and depth (W0589). `cut hole(608 bearing)` cuts the right one;
- words the catalogue does not have (W0587). `ploceus hardware <words>` searches its 7,000 sizes; a thing of your own goes in quotes;
- a cut that breaks into the wall of a hole a bolt, screw or hinge goes through (W0731).

The digest ends with `bill of materials: make … ; buy … ; not part of it: …`; every `bought` part is on it by itself, a `reference` never. `ploceus build design.weave --bom parts.csv` writes it as a table.

# Mirrored copies

`mirror x` adds the mirror image of a feature across the plane through the middle of the part's first shape, square to x (`mirror y`, `mirror z`, or `mirror [x, y]` for four copies). It is a true mirror: an asymmetric shape comes out mirrored, not just moved. A flat face also works as the plane: `mirror plate.side(+x)`.

```
rib = add polygon([[0, 0], [30, 0], [0, 20]], h: 3) on base.top at {x: 20, y: 10} mirror x
```

Copies made with `at` and a point set (`at row(4, 20)`, `at grid(3, 2, 20, 15)`, `at circle(6, d: 40)`, `at corners(50, 30)`, `at around(8)` on a round face) are the way to repeat a feature (a free shape turned about an axis: `repeat 6 around z`). Whole parts, joints or lines with a different size or text each time: `for i in 1..8 { … }` (see `ploceus-params`, Values).
