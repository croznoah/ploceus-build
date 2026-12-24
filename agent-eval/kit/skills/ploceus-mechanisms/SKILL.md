---
name: ploceus-mechanisms
description: Gears beyond the spur (helical, bevel, rack, worm, ring) and `check meshes`, springs (compression, torsion, flat), living hinges, flexures, print-in-place pins, nut traps and captive nuts (`hardware … nut:`), and lattice or gyroid cores. Load before using any of them.
---

# Mechanisms

Each of these is a shape like `box`: `add` or `cut` it, place it `on` a face or `at` a point. They work out their own sizes from the part's material and the `printer` block, and the build says what they came to in a note (`gears:`, `springs:`, `hinges:`, `flexures:`, `print in place:`, `infill:`). Give the printer's `clearance:` (gap between parts printed together, default 0.3 mm) in the printer block when yours differs.

## Gears

| shape | arguments |
|---|---|
| `gear(teeth: , module: , h: , helix: 20 deg)` | helical: `helix` is the tooth angle, + right hand, − left hand |
| `gear(…, chamfer: 0.4)` | a plain or helical gear with its bottom outline chamfered at 45 degrees for the first layer (meshing gears printed on the bed otherwise flare into each other, W0755); up to a third of the module |
| `bevel_gear(teeth: , module: , mate: , face: )` | `mate:` the other gear's teeth (90 deg shafts), or `cone:` its pitch cone angle; `shaft:` another shaft angle. Its origin is the middle of its large end and the teeth narrow along its z toward the apex, where both gears' axes meet: put each `rp / tan(cone)` back from there (the `gears:` note says how far). A hub goes behind the large end (`along` the other way), no wider than the teeth's root there, or it runs into the other gear |
| `rack(teeth: , module: , h: )` | pitch line along its x through the point it is placed at, teeth toward +y; `back:` the solid behind the roots |
| `worm(module: , d: , l: )` | a screw along its z; `starts:` 1 to 6, `left: true`. The wheel for it is a helical gear cut at the worm's lead angle (below) |
| `ring_gear(teeth: , module: , h: )` | internal teeth; `rim:` how thick the ring is outside its teeth's roots (default 2.5 modules); the digest gives the outside diameter |

All take `pressure:` (default 20 deg), and all but the worm take `backlash: 0.15`: the teeth made that much thinner at the pitch circle, the play printed teeth need (both gears' add up, so give it to one of a pair; without it the teeth touch and the motion check says so).

A gear that rides on a turning part and rolls round another (a planet on its carrier) is written with `gear` too: `planet hinge +z at {…} on carrier gear ring` (or `gear sun`: name the one that stands still, or the one that turns with the same input), then `sun hinge +z at {…} gear planet`. The ratio and any `spin` advice come from the teeth, as on fixed axes; the note gives the ratio to the carrier's turn. The gear off the carrier must sit on the carrier's own axis, and one input must move everything: with sun and carrier each turned by hand (a differential), let one follow the other. To write it yourself: with the ring still, `planet … on carrier follows carrier ratio -n_ring / n_planet` and `sun follows carrier ratio 1 + n_ring / n_sun`; round a still sun with no ring, `planet … follows carrier ratio n_sun / n_planet`. Every moving gear is checked against every other over the whole range.

A whole planetary drive (the sun is turned, the ring stands still in the housing, the carrier turns 1 + ring/sun times slower). It builds with no warnings; change the numbers, keep the joints:

```weave
param m = 1.5 in 1.2..2                 // module, the same for every gear
let sun_n = 15
let planet_n = 15
let ring_n = sun_n + 2 * planet_n       // so the teeth fit; (sun_n + ring_n) / 3 is whole, so 3 planets space evenly
let rc = m * (sun_n + planet_n) / 2     // from the middle to a planet's

part housing material PETG {
  floor = cylinder(d: 86, h: 3)
  teeth = add ring_gear(teeth: ring_n, module: m, h: 12, rim: 7) on floor.top
  post  = add cylinder(d: 8, h: 8) on floor.top
}
part sun material POM {
  g     = gear(teeth: sun_n, module: m, h: 10, chamfer: 0.4) at {x: 0, y: 0, z: 3.4}
  shaft = add hex(af: 10, h: 14) on g.top
  bore  = cut hole(d: 8.5, depth: 8) on g.bottom
}
for i in 1..3 {
  part planet[i] material PETG {
    g    = gear(teeth: planet_n, module: m, h: 10, backlash: 0.3, chamfer: 0.4) at {x: rc * cos(i * 120), y: rc * sin(i * 120), z: 3.4}
    bore = cut hole(d: 8.5) on g.top through
  }
}
part carrier material PETG flipped {
  disc = cylinder(d: 66, h: 4) at {x: 0, y: 0, z: 15.3}
  pins = add cylinder(d: 8, h: 11) on disc.bottom at circle(3, r: rc)
  bore = cut hole(d: 14) on disc.top through
}
assembly {
  sun     hinge +z at {x: 0, y: 0} continuous
  carrier hinge +z at {x: 0, y: 0} follows sun ratio sun_n / (sun_n + ring_n)
  for i in 1..3 {
    planet[i] hinge +z at {x: rc * cos(i * 120), y: rc * sin(i * 120)} on carrier gear housing
  }
}
check meshes(sun.g, planet[1].g)
check meshes(planet[1].g, housing.teeth)
```

It is checked over three turns of the sun; `range [0, 1440]` in place of `continuous` checks a whole turn of the carrier.

A worm and its wheel: the wheel takes the worm's lead angle as its helix, the same hand, and `module * cos(lead)` as its module (with the worm's own module it does not mesh).

```weave
let m = 1.5
let worm_d = 16
let teeth = 36
let lead = atan(m / worm_d)                       // of a worm with 1 start; 2 starts: atan(2*m / worm_d)
let apart = worm_d/2 + m*teeth/2                  // between the two axes
part screw material steel {
  thread = worm(module: m, d: worm_d, l: 28) at {x: -14, y: -apart, z: 6} along +x
}
part wheel material POM {
  g = gear(teeth: teeth, module: m * cos(lead), h: 12, helix: lead, backlash: 0.2) spin 3.06
}
assembly {
  screw hinge +x at {x: 0, y: -apart, z: 6} continuous
  wheel gear screw
}
check meshes(screw.thread, wheel.g)               // gives the `spin` that puts a tooth into a space (above)
```

Write `check meshes(a.g, b.g)` for each pair that runs together: it checks module, pressure angle, hands, the centre distance (or apexes, or the worm's lead angle), that teeth go into spaces and still reach each other in the finished parts (a later `intersect` or cut can take them off), and reports the contact ratio and backlash. When it fails it says what to change, for example the `spin` that puts a tooth into a space.

## Springs

- `spring(d: , wire: , turns: , l: , travel: )`: a compression coil, `d` across the coil centres, flat pads at both ends. The note gives its rate (G d⁴ / 8 D³ n in the part's material), travel to solid and the safe travel; `travel:` warns (W0680) when it is more, with a spring that takes it. Coils closer than the printer's clearance are refused (E0686).
- `torsion_spring(d: , wire: , turns: , leg: , angle: )`: a coil with straight legs; rate per degree and the safe wind.
- `flat_spring(l: , w: , t: , h: , legs: , travel: )`: a zig-zag strip `l` long and `w` across, pulled end to end along x.

## Hinges, flexures, pins

- `cut living_hinge(w: , fold: 180) on plate.top`: a groove across the plate that leaves a thin strip. The strip is two layers (or `t:`), its length across the fold comes from how far the material stretches over and over (`l:` to set it; too short is refused with one that works). It is thin on purpose, so the thin-wall check leaves it alone. It warns when it bends across the layers (W0681) or does not last `cycles:` (W0682). It goes on the broad face of a thin plate with plate left on both sides of the groove; when the strip is longer than the plate allows it is refused with the size needed (E0687).
- `add flexure(w: , travel: , bends: +x)`: a blade out of the face that bends toward `bends`; `guided: true` for a parallel guide. Thickness and length from the printer and the material; the note gives stiffness and force.
- `add pin_joint(d: , l: )` on one part and `cut pin_joint(d: , l: )` on the part that turns on it, at the same place: a pin with a 45 degree head through a bore with the printer's clearance all round. `l` is the turning part's thickness at the pin. Print the pair together, standing on the bed side by side; the build says whether the gaps print open (W0683).

## Nut traps and captive nuts

- `cut nut_trap(M3, side_load: +x, roof: 1.6) on b.top`: a hex pocket under `roof` of material, with a slot out to the edge toward `side_load` to slide the nut in. Without `roof` it is a pocket open on the face. A roof so deep the pocket reaches the far face is refused with one that fits (E0691); traps whose slots run through each other warn (W0686): load each from its nearer side.
- `hardware M3x16 socket x4 at lid.screws nut: base.traps`: screws into captive nuts. Each screw needs a trap on its axis; the build says where the nut sits and warns (W0685) when the screw is too short to pass through it (with the length that does), when the trap is for another size, or (W0584) when the pocket opens toward the head. The nuts go in the bill of materials. A loose nut on the bolt's end is `nut: lock` (see Hardware in ploceus-assembly).

## Cores

`cut gyroid(cell: 10, wall: 1, skin: 2)` or `cut lattice(cell: 8, strut: 1.2, skin: 2)` with no `on`: the inside of the part deeper than `skin` becomes the pattern. The modelled part stays solid (views and checks see the outside); the note gives the printed volume and weight, and exported meshes (`--3mf`, `--stl`) carry the core.
