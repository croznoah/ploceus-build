---
name: panda-assembly
description: Assemblies in Panda - parts that move (`assembly { lid hinge -x at {y: 20, z: 33} range [0, 110] }`, drawers that slide), checked for collisions over their whole motion and drawn moved with `pose`; cavities shaped like another part (`cut fit(phone, 0.3)`); bought hardware (`hardware M3x12 countersunk x4 at lid.screws`) checked against the holes and the material; the bill of materials; and mirrored copies of a feature (`mirror x`). Load for anything with hinges, lids, drawers, sliders, rotating parts, screws you buy, or a part that holds another.
---

# Assemblies

Every part is built where it sits in the assembly (parts share one coordinate system). An `assembly` block says how parts move from there, and the build moves each one through its range and reports what it runs into.

```
assembly {
  lid hinge -x at {y: 20, z: 33} range [0, 110]   "the lid opens backwards"
  drawer slide -y range [0, 120]
  dial hinge +z                                     // turns all the way round
  arm hinge base.pin range [-30, 30]                // about the axis of a feature (a pin, a hole)
}
```

- `hinge <axis>`: turns about the axis (+x, -y, z, or a feature whose axis it uses) through the point `at {x, y, z}`. `range [from, to]` in degrees from where the part is built; with no range, a full turn.
- Which way is positive: right-hand rule about the axis (thumb along it, fingers curl the positive way). A lid hinged along its back edge (back at +y) opens upward turning about **-x**. If the build reports the lid running into the box straight away, the axis points the other way.
- `slide <axis> range [from, to]`: moves along the axis, in mm.
- The digest says `motion: … moves freely, hits nothing`, or warns W0570 with the part it hits, from which angle or distance, and where. Fix by making room (clearance, a rounded or chamfered edge where it swings past, the hinge axis further out) or by limiting the range.
- To see it moved, build with `pose: "lid=90"` (several: `"lid=90,drawer=60"`).

A hinge needs real hinge geometry too: the joint line only says how it moves, it does not make the parts hold together. And the parts must go together: a pin fused to one part inside a closed bore of the other cannot be assembled, and the build warns (W0577, parts locked together). A pin printed as its own part and pushed in from the end works. This builds clean and opens to 110°:

```
param w = 80
param d = 60
param h = 30
let ay = d/2 + 7          // hinge axis: 7 mm behind the back wall
let az = h + 1.5          // level with the middle of the lid
part box {
  body = box(w, d, h)
  hollow = shell body.top 2
  knuckles = add cylinder(d: 7, h: 12) at [{x: -w/2 + 4, y: ay, z: az}, {x: w/2 - 16, y: ay, z: az}] along +x
  arms = add box(12, 7, h: 2) at [{x: -w/2 + 10, y: d/2 + 3.5, z: h - 2}, {x: w/2 - 10, y: d/2 + 3.5, z: h - 2}]
  bore = cut hole(d: 3.4, depth: w) at {x: -w/2, y: ay, z: az} along +x
}
part lid {
  plate = box(w, d, h: 3) on box.body.top
  knuckle = add cylinder(d: 7, h: 40) at {x: -20, y: ay, z: az} along +x
  arm = add box(40, 7.5, h: 3) at {x: 0, y: d/2 + 3.25, z: h}
  bore = cut hole(d: 3.4, depth: w) at {x: -w/2, y: ay, z: az} along +x
}
part pin {
  body = cylinder(d: 3, h: w - 8) at {x: -w/2 + 4, y: ay, z: az} along +x
}
assembly {
  lid hinge -x at {y: ay, z: az} range [0, 110]
}
```

Things that make it work: the hinge axis sits 7 mm behind the back wall (knuckles clear of it, not 0.5 mm short) and level with the middle of the lid; the box's arms stay below the lid (anything beside the lid's back edge gets hit as it opens); the lid's knuckle sits between the box's two with 4 mm gaps; the bores are 0.4 mm over the pin. Lid and box may touch where it closes: they are printed apart.

# A cavity shaped like another part

```
part phone reference {
  body = rounded_box(75, 9, h: 150, r: 4) at {x: 0, y: 0, z: 10}
}
part holder {
  base = box(90, 30, h: 40)
  slot = cut fit(phone, 0.4)      // the phone, 0.4 mm bigger all round, where it is
}
```

`fit(part, clearance)` is the other part grown by the clearance (default 0.3 mm), cut where that part is: no `on` or `at`. The part to fit must be written above. Its faces are named `slot.<face of the other part>`. To leave the cavity open (a phone slot open at the top), make sure the part sticks out of the holder there, or cut the opening with a separate feature.

# Hardware and the bill of materials

```
hardware M3x12 countersunk x4 at lid.screws "into the posts"
hardware M3 heat-set insert x4 at box.inserts
```

Words first (size `M3x12` = M3, 12 mm long; then the kind), then the count `x4`, then `at part.feature` (the holes it goes in), then an optional note. The build checks:
- the count against the places of that feature (W0580);
- for screws: the length from under the head (a countersunk screw's length counts from the face) against the material along the path: too long for a blind hole (W0581), too little thread in the part it holds (W0582: want about twice the diameter in plastic).

The digest ends with `bill of materials: make … ; buy … ; not made here (reference) …`.

# Mirrored copies

`mirror x` adds the mirror image of a feature across the plane through the middle of the part's first shape, square to x (`mirror y`, `mirror z`, or `mirror [x, y]` for four copies). It is a true mirror: an asymmetric shape comes out mirrored, not just moved. A flat face also works as the plane: `mirror plate.side(+x)`.

```
rib = add polygon([[0, 0], [30, 0], [0, 20]], h: 3) on base.top at {x: 20, y: 10} mirror x
```

Copies made with `at` and a point set (`at row(4, 20)`, `at grid(3, 2, 20, 15)`, `at circle(6, d: 40)`, `at corners(50, 30)`, `at around(8)` on a round face) are the way to repeat a feature; there is no separate `repeat`.
