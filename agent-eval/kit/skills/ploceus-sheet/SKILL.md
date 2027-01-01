---
name: ploceus-sheet
description: Parts made from flat sheet in Ploceus - folded metal trays, boxes, lids and brackets (`folded_tray`, `stroke` bends), laser-cut and router-cut panels (`routed_box` with dogbone corners, slots and tabs), hole patterns (`hexgrid`), bend and hole limits, flat patterns and DXF. Load for sheet metal, a folded enclosure, plywood or acrylic parts, or anything `made: sheet` or `made: cut`.
---

# Folded metal

`made: sheet`: one thickness everywhere, bends made on a press brake. Model the finished, folded part;
the build lays it flat itself (`note[N0760]` gives the flat size, `--dxf dir` writes the pattern with its bend lines).

- **A tray, box or lid**: `folded_tray(w, d, h:, t: 1.5, r: 1.5, gap: 0.2)`. Outside sizes, open at the top, `t` the
  sheet, `r` the inside of the bends, at least (W0766): stainless and copper 0.5 `t`, dx51d 1 `t`, S235 and al5052 1.5 `t`, S355 1.7 `t`, al6061-T6 2.5 `t`, al6082-T6 3.5 `t`. Its corners are open by `gap`.
  Faces: the floor is `body.bottom` (outside) and `body.top` (inside); the walls are `body.front` (-y), `body.back`,
  `body.left` (-x), `body.right`, with `.side(+y)` for the face of one that looks that way.
  A lid is the same shape turned over: `at {…} along -z`. That turns it about x, so its walls change places: `body.front` is then
  the one at +y, and left and right stay. Holes in a wall: name the face, `on body.front.side(+y)`; `on body.front` alone is all five faces of it.
- **A bracket or channel**: `stroke([x, y], …, w: t, r: r + t/2, h: width)`, the middle line of the sheet, `r:` to the middle
  of the bend. L: three points. U: four. Z: four. Its faces: `side(k)` is the right-hand side of leg k walking from the first
  point, `side(end)` the last end, then the left-hand sides back again (see ploceus-outlines).
- A part bent up on some sides only: a `box` for the flat, then one `add stroke` for each bent side.

Limits the build checks (W0767 and its neighbours):
- A bent-up leg is at least about 4 `t` long, measured outside. A hole this close to a bend counts as a short leg too.
- A hole's edge stays `2.5 t` from the start of a bend; a hole is at least `t` across.
- Tapped holes need metal: a thread in sheet under 2 mm holds little. Use a rivet nut, a clinch nut or a flange with a nut.
- Rivets are chosen by the thickness they hold: `hardware 3x6 blind rivet x4 at pan.hinge_h` says what it goes through and what its length takes (W0588 names the right one). Heads are twice the shank across: keep them apart.

```weave
design enclosure "Folded steel box, its lid screwed on from the sides"
param t = 1.5 mm
let w = 200
let d = 140
let h = 60
let play = 0.3                                     // a side, between box and lid
let screw_z = h - 12

part box material dx51d made: sheet {
  body  = folded_tray(w, d, h: h, t: t)
  feet  = cut hole(M4 clearance) on body.bottom at corners(w - 50, d - 50) through 3
  cable = cut hole(d: 12.5) on body.back.side(+y) at {x: 60, z: 25} through 5
  vents = cut slot(20, 3) on body.left.side(-x) at [for i in 0..4: {y: -30 + i*15, z: 28}] spin 90 through 5
  taps_l = cut hole(M3 tap) on body.left.side(-x) at {y: 0, z: screw_z} through 5
  taps_r = cut hole(M3 tap) on body.right.side(+x) at {y: 0, z: screw_z} through 5
}
part lid material dx51d made: sheet {              // its walls outside the box's, its bend clear of their tops
  body  = folded_tray(w + 2*(t + play), d + 2*(t + play), h: 25, t: t) at {x: 0, y: 0, z: h + 1.5 + t} along -z
  screws_l = cut hole(M3 clearance) on body.left.side(-x) at {y: 0, z: screw_z} through 5
  screws_r = cut hole(M3 clearance) on body.right.side(+x) at {y: 0, z: screw_z} through 5
}
check makeable(box, lid)
check clearance(lid, box) >= 0.2
```

A box with a lid that lies flush: give the box a flange, a `stroke` with one more point (`[…, [x, h], [x - 12, h]]`), and lay a flat plate on it.

To look at the flat pattern with its bends lettered: `ploceus drawing design.weave pan.svg --part pan --png`, then view `pan-flat.png`.

# Cut from flat sheet

`made: cut`: laser, water, router or saw, straight through. A flat `box`, `polygon` or `rounded_box` as thick as the sheet, holes `through`. In wood, screw holes, countersinks and holes drilled into an end are fine too. A part with pockets or grooves (router to a depth) is `made: machined`, which gives no flat DXF. An edge routed round or bevelled after cutting out stays `made: cut`: W0768 lists it as a second step, for your reply to name.

- **Router** (plywood, MDF, thick plastic): a round bit leaves a round inside corner, so a square tab does not go into a
  plain slot. `cut routed_box(w, d, h:, bit: 6)` is the opening with a small round relief in each corner (dogbones), placed as a `box` is.
  A notch from an edge: the same shape with its middle on the edge, twice as long as the notch is deep.
- **Laser** (acrylic, plywood to about 6 mm, thin steel): corners come out sharp; `cut box` is right. Draw every part at its finished size: the DXF is that size, and the shop offsets for the beam (0.1 to 0.2 mm wide). Cut without an offset, each joint is looser by the width of the beam. Say in your reply which it is drawn for.
- Slot width = the other sheet's real thickness + 0.2 for a router, + 0.1 for a laser (plywood sold as 18 mm is often 17.5: make it a `param`).
- Boards that cross (dividers, a wine rack, an egg-crate base) take a slot each, half their height: the ones from the top, the others from below, a little deeper than half so that the edges end level:
  `slots = cut box(sheet + 0.2, sheet + 2, h: h/2 + 1.25) at [for x in xs: {x: x, y: ys[j], z: -1}]` in the one, and at `z: h/2 - 0.25` in the other with the first two sizes the other way round. `seated` and `clearance(a, b) >= 0.05` check the joint. Boards that stay together are glued (`glue a to b 5 MPa`, a line at the top level) or screwed; a slot holds nothing down.
- Wood is strong along its grain only; plywood along its two directions, weak through its thickness and a quarter as stiff pulled slantwise between them. A part is taken as cut with most of its straight edges along those directions.
- Many holes: `at grid(…)`, or a honeycomb: `hexgrid(pitch, d: 80)` (points within a circle) or `hexgrid(pitch, w: 100, h: 60)`,
  one in the middle, `along: y` to turn it, `centre: {x: …, y: …}` to move it. Leave the hole's own size off: `hexgrid(14, d: 80 - 12)`.
  With hexagonal holes, `hex(af: 12)` on `hexgrid(14, …, along: y)` gives even 2 mm bars.

```weave
design shelf "Plywood shelf on two sides, tabs through slots"
param sheet = 18 mm                                // measure yours
let fit = 0.2
let bit = 6
let w = 600                                        // over the sides
let tab = 80

for i, s in [-1, 1] {
  part side[i] material plywood made: cut {
    body  = box(sheet, 250, h: 300) at {x: s*(w/2 - sheet/2), y: 0, z: 0}
    mouth = cut routed_box(tab + fit, sheet + fit, h: sheet + 2, bit: bit) on body.side(-x) at {y: 0, z: 200}
  }
}
part shelf material plywood made: cut {
  body = box(w - 2*sheet, 250, h: sheet) at {x: 0, y: 0, z: 200 - sheet/2}
  tabs = add box(w, tab, h: sheet) at {x: 0, y: 0, z: 200 - sheet/2}
}
fixed side1.body.bottom, side2.body.bottom
load 15 kg on shelf.body.top
check assembly_safety(shelf) >= 2
check makeable(side1, side2, shelf)
```

# Boards screwed together

Each board a part, `grain:` along its length; a clearance hole with a countersink through the one, and a line for the screw, `4x40` its diameter and length. The build says how deep it goes into the wood behind (4 times its diameter or more), and `assembly_safety` judges it by its thread and its head (`pullout` and `strip_torque` do not take wood screws). Two rows that cross in one board pass each other: the cleat's screws and the shelf's sit at different places along it.

```weave
design shelf "Shelf board on two cleats, screwed to the uprights"
let t = 18
for i, s in [-1, 1] {
  part upright[i] material pine made: cut grain: z {
    body = box(t, 200, h: 400) at {x: s*300, y: 0, z: 0}
  }
  part cleat[i] material pine made: cut grain: y {
    body = box(t, 180, h: 40) at {x: s*(300 - t), y: 0, z: 200}
    holes = cut hole(d: 4.5, csk: 9) on body.side(if s < 0 then +x else -x) at [{y: -60, z: 220}, {y: 60, z: 220}] through
  }
  hardware 4x35 wood screw x2 at cleat[i].holes "cleat to upright"
}
part board material pine made: cut grain: x {
  body = box(600 - t, 200, h: t) at {x: 0, y: 0, z: 240}
  holes = cut hole(d: 4.5, csk: 9) on body.top at [for x in [-282, 282], y in [-30, 30]: {x: x, y: y}] through
}
hardware 4x40 wood screw x4 at board.holes "board to cleats"
fixed upright[1].body.bottom, upright[2].body.bottom
load 15 kg on board.body.top
check assembly_safety(board) >= 2
```
