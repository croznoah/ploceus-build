---
name: ploceus-shapes
description: Every Ploceus shape (box, plate, rounded_box, cylinder, cone, sphere, dome, gear, tube, slot, hole, pocket, text), its arguments, screw holes (clearance, tap, countersunk, counterbore), and the face names each shape gets. Load before using a shape you have not used yet or when a face name is rejected.
---

# Shapes

Arguments are positional in the order shown, or named. A `size(w, d)` or `size(w, d, h)` value can stand in for the first arguments: `rounded_box(outer, h: 18, r: 3)`.

| shape | arguments | faces it gets |
|---|---|---|
| `box(w, d, h)` | width along x, depth along y, height | `top`, `bottom`, `side(+x)`, `side(-x)`, `side(+y)`, `side(-y)` |
| `box(x: , y: , z: )` | its size along the world's x, y and z, however it is placed: on a side face, `along` a direction, or freely. It grows out of a face as usual. Easiest for anything lying down or sticking out sideways (`add box(x: 14, y: 12, z: 3) on body.side(-y)` is a flat tab) | as `box` |
| `rounded_box(w, d, h, r: )` | `r` rounds the four vertical edges; at most half the smaller side | box faces plus round `corner(+x+y)`, `corner(-x+y)`, `corner(-x-y)`, `corner(+x-y)` |
| `cylinder(d: , h: )` or `cylinder(r: , h: )` | `cylinder(6, 4)` means d 6, h 4 | `top`, `bottom`, round `side` |
| `cone(d1, d2, h)` | round, diameter `d1` at the face it is placed on and `d2` at the far end; `d2: 0` makes a pointed tip, with no `top` (`d1: 0` stands it on its point); for a cut, `d2: 0` is a pointed pit and `d1` must be above 0. For `cut`, `depth:` instead of `h` (a tapered hole); placed by `at` alone it stands on `d1` and reaches up, like every cutter | `top`, `bottom`, round `side` |
| `tube(od: , id: , h: )` or `tube(od: , wall: , h: )` (`d:` is `od:`) | | `top`, `bottom`, round `outside` and `bore` |
| `slot(l, w, h)` | a stadium: length along x, width along y, round ends | `top`, `bottom`, `side(+y)`, `side(-y)`, round `end(+x)`, `end(-x)` |
| `port(w, h, depth: 7)` | a socket a plug goes into from outside, cut into a bought or reference part (`usb = cut port(9, 3.2) on ph.bottom`): a rounded slot `w` along the face, `h` up it. Every build checks that a plug and its cable can reach it straight out of the face (W0545) | `floor`, `side` |
| `hole(d: , depth: )` | for `cut`; or a screw size instead of `d` (below). Heads: `csk: <d>` (90° countersink) or `cbore: <d>, cbore_depth: <depth>` | `opening`, `floor`, round `bore`; with a head also round `countersink`, or `seat` and round `counterbore` |
| `hole(d: , flat: , depth: )` | a D-shaped bore for a D-shaft: `flat` is the across-flat size from the datasheet, measured from the flat to the far side of the round (a 6 mm shaft with a 4.5 flat has its flat 1.5 mm from the centre). The flat is on the face's own +y side (seen from below, on a `.bottom`, that is the part's -y); the digest says which way it came out (`flat 1.5 from centre, toward -y`), `spin 180` turns it over | `bore`, `flat`, `floor`, `opening` |
| `hex(af: , h: )` or `hex(M3 nut)` | a hexagon `af` across its flats, flats facing ±y, corners at ±x (`spin 30` the other way about). A hexagonal hole through a wall prints best with a corner up. `hex(M3 nut)` is a nut trap for `cut`: the nut's across-flats plus 0.3 clearance, as deep as the nut plus 0.2 unless `depth:` is given (M2 to M10). Open the pocket away from the load (for a pulling bolt, the far face; for a pushing clamp/jack screw, the face toward the workpiece/pad — otherwise tightening pulls the nut out) | `top`, `bottom`, `side(+y)`, `side(-y)`, `side(i)` |
| `polygon([x, y], …, h: )`, `revolve(polygon(…))` | any outline, extruded or turned: see `ploceus-outlines` | `top`, `bottom`, `side(i)` per segment (a revolve's flat ends at the very top and bottom are also `top` and `bottom`) |
| `pocket(inset: , depth: , r: )` | for `cut` only, on a face: the face's outline shrunk by `inset` (round on a cylinder's top, corners `inset` in from a rounded_box's corners), corners rounded by at least `r`. Works on any flat face with straight sides, its corners sharp or rounded (box, plate, polygon: a hex top gets a hex pocket, an L an L), and on round faces (cylinder). On a face with other curved sides (a spline) it is the rectangle round them (W0523): cut an outline of your own. It goes straight down, so on a body whose sides lean in (a cone, a dome) it cuts through them (W0523): hollow those with `shell` | `opening`, `floor`, `side(±x)`, `side(±y)`, round `corner(..)` |
| `sphere(d: )` or `sphere(r: )` | a ball. A shallow round dish `w` wide and `t` deep in a face at height `z`: `cut sphere(d: (w*w/4 + t*t)/t) at {x: 0, y: 0, z: z - t + (w*w/4 + t*t)/t/2}`. Given a point (`at {x: 0, y: 0, z: 10}`, no `on`) its centre is there, as the first feature or later. As the first feature without a point it stands on z = 0 (or sits on the face it is put `on`); a later `add sphere(d: 10) on post.top` is centred on the face, half sunk into the post. `intersect sphere(d: 27) at {z: 10}` rounds a box's corners like a die | `side` |
| `ellipsoid(w, d, h: )` | a stretched ball, sizes end to end: `w` along the face, `d` up it, `h` out of it (`spin` turns it). Placed like a sphere | `side` |
| `dome(d: , h: )` | a round cap with base diameter `d` on the face, `h` high (default `d/2`: a half ball). `add` makes a domed top; `cut` makes a round dimple or socket `h` deep. `h` may be more than `d/2` for a ball socket | `side`, `bottom` |
| `snap_hook(w: , overlap: )` | a springy arm out of the face with a hook at its end, sized to bend `overlap` without cracking (`t:` 1.6, `l:` worked out, `lead:` 30, `release:` 90). Needs `toward` (the way the hook points, along the face). See Snap fits in ploceus-assembly | `front`, `back`, `catch` (holding face), `land`, `ramp`, `tip`, `side` |
| `text("PLOCEUS", size: , h: )` | lettering on a flat face: `add` embosses it `h` high, `cut` engraves it `depth:` deep (below) | `top` (`floor` when cut), `side`, `bottom` (`opening`) |
| `gear(teeth: , module: , h: )` | a spur gear with involute teeth: pitch diameter `module * teeth`, tip diameter `module * (teeth + 2)`, root `module * (teeth - 2.5)`; optional `pressure:` angle (default 20deg). Gears that mesh share a module and sit `module * (teeth1 + teeth2) / 2` apart. A tooth points along +x; if the teeth collide (warning W0520), turn either gear half a tooth with `spin 180 / teeth` (its own teeth), written after `at`: `pinion = gear(teeth: 12, module: 1.5, h: 6) at {x: 27, y: 0, z: 0} spin 180 / 12`. A clean build with gears apart by the formula means they mesh; the `checked:` note confirms the pair was tested for overlap. Helical (`helix:`), bevel, rack, worm and ring gears, and `check meshes`: ploceus-mechanisms | `top`, `bottom`, `tip`, `flank`, `root` |

When a shape is cut, its open end is called `opening` and its closed end `floor`, also where it is cut from below; its sides keep their names. `side(-z)` of a cut is the wall on its -z side: what stands in a bay cut from the front presses on `bay.side(-z)`. When a feature has several copies, its face names cover all of them: `on posts.top` places something on every post.

## Text

`label = add text("PLOCEUS", size: 8, h: 0.6) on lid.top` or `name = cut text("v2", size: 8, depth: 0.6) on base.bottom at {x: 0, y: -10}`. A value goes in braces: `text("{gap} mm", …)` with `param gap = 0.3` reads 0.3 mm. `size` is the height of the capitals, centred on the point it is placed at; `align: left` or `right` puts the start or end of the text there instead (default `center`). In a second colour (an inlay): the text is a part of its own, and its pocket is `seat = cut fit(digit, 0.15)` in the plate, 0.15 mm larger all round: `part digit material PLA color "#eeeeee" print: +y { t = text("{number}", size: 40, bold: true, h: 1.2) at {x: 0, y: -3.8, z: 30} along -y }` (`text` takes no `grow:`). Options: `bold: true`, `spacing: 0.3` (extra mm between letters), `font: "fonts/Mono.ttf"` (a TrueType file next to the design; Figtree is built in). Several lines: `text("MARTA\nBAG", size: 8)`, each 1.6 × `size` below the last. `fit: 50` instead of `size:` makes it as large as goes in 50 mm of width (with `size:` too: no larger than that). W0603 says when it runs off its face. The digest gives the way it reads ("reads toward +x, its top toward +y"). Placed by coordinates alone, `cut text(…, h: 2) at {x: 0, y: 0, z: 8}` reaches up from z 8 like any cut and reads from above. The letters read the right way round looking at the face, its x axis to the right (on a `bottom` or `side`, turn them with `spin 180` if they come out upside down). On a round or ball face it is wrapped round the face (see ploceus-sculpt); on a spline revolve's side it is rolled round the axis as on a cylinder, on other free-form faces (a loft's side) projected onto it, lengths kept out from its point; E0663 says when it is too big or deep for the face's bend there, with a size that fits. Keep strokes and gaps at 0.8 mm or more (W0600 says where they are thinner): about `size: 9` for capitals and digits (7 with `bold: true, spacing: 0.4`), 12 for lower case, engraved or embossed 0.4 to 1 mm.

## Height and depth

- `add` needs a height: the shape's `h`/`t`, or `up_to <face>`.
- A well that is easy to scoop things out of: `well = cut rounded_box(70, 80, depth: 26, r: 12) on body.top`, then `fillet well.floor.edges 11` (a little under its `r`). A whole round floor, from rim to rim: the section run across, `scoop = cut polygon([-40, 26], [40, 26], bowl: spline([30, 6], [0, 0], [-30, 6]), h: 70) at {x: -35, y: 0, z: 4} along +x`, its ends rounded with `fillet edges(scoop.side(bowl), [scoop.floor, scoop.opening]) 8`.
- `cut` needs a depth: `h:` (box, slot), `depth:` (hole, pocket, slot), or `through` / `through wall` on the feature line.

## Screw holes

Write the screw size and the fit instead of `d`: `hole(M3 clearance)`, `hole(M3 tap, depth: 6)`, `hole(M3 tap printed, depth: 6)` (tap hole opened 0.1 mm for 3D printing), `hole(M3 countersunk)` (flat-head screws, 90°), `hole(M3 counterbore)` (socket-head screws). A fine thread by its pitch, `hole(M12x1.5 tap)`. Inch screws: `hole(1/4-20 clearance)`, `hole(8-32 tap)`, from 4-40 to 1/2-13. Wood and chipboard screws by their size in mm: `hole(4x20 wood screw)` (through what it holds, 0.5 mm of play), `hole(4x20 wood screw countersunk)` (its head sunk below the face), `hole(4x20 wood screw pilot, depth: 15)` (in the wood it bites into); buy it with `hardware 4x20 wood screw x2 at bracket.screws`.

| size | M2 | M2.5 | M3 | M4 | M5 | M6 | M8 | M10 |
|---|---|---|---|---|---|---|---|---|
| clearance d | 2.4 | 2.9 | 3.4 | 4.5 | 5.5 | 6.6 | 9.0 | 11.0 |
| tap d | 1.6 | 2.05 | 2.5 | 3.3 | 4.2 | 5.0 | 6.8 | 8.5 |
| countersink d | 4.4 | 5.5 | 6.3 | 9.4 | 10.4 | 12.6 | 17.3 | 20.0 |
| counterbore d x depth | 4.4x2.2 | 5.5x2.8 | 6.5x3.3 | 8x4.4 | 9.5x5.4 | 11x6.4 | 14x8.6 | 17.5x10.7 |

Own sizes: `hole(d: 3.4, csk: 7)` or `hole(d: 3.4, cbore: 6, cbore_depth: 3)`. A countersink or counterbore is cut on the face the hole is placed on. Cut by hand (a `cut cone` or a wider `cut cylinder` on the hole's axis) it seats the screw's head as well.

## Holes printed sideways

`hole(d: 5, print: teardrop)` gives the hole a 45-degree point on the side that is up as the part prints (`diamond`: a square on its corner), so its roof needs no support. The point reaches 0.71 x the diameter from the middle, not half: leave wall over that (a thin sleeve round it is cut open along its length). `print: auto` does that only where the hole lies within 45 degrees of level, and keeps upright holes round. Up is +z, or away from the part's `print:` side. The digest line says what each copy became. Plain holes only (E0650).

## Ribs, gussets and bosses

`rib()` fills the inside corner between two faces, the one it stands on first: `ribs = add rib() between base.top and wall.side(-y)`. Left out, its size is worked out from the corner and printed in its digest line; or give `size: 12` (or `[along the floor, up the wall]`) and `t: 3`. `n: 3` spreads several along the corner, or `at {x: -12}, {x: 12}` / `at row(…)` places them; `root: 1` rounds its foot. Faces: `slope`, its flat sides `side(±x)` (by the way they face). Between two walls facing each other (`between cavity.side(-x) and cavity.side(+x)`) a `web` (or `rib`) spans the gap instead, as tall as the walls share (`size:` its height). `boss(d: 8, h: 10, root: 1.5)` is a post rounded into the face it stands on. `root: auto` on a boss, rib or web picks the usual root (a quarter of a boss's diameter, at most a third of its height; a quarter of a rib's thickness; smaller where that does not fit, beside a wall) and the digest line says it; `draft auto` after a boss or straight-sided shape leans its sides the usual 1 degree; on a rib or web it leans its two flat sides, so it thins toward its tip (`t` is at the floor; the line gives both), easing off where the tip would end up thinner than the printer's minimum wall. A boss root as tall as the boss is warned (W0652).

## Modes

- First feature: no keyword; it makes the body.
- `add`: union with the body.
- `cut`: subtract from the body.
- `intersect`: keep only what is inside both the body and the shape. The faces it leaves are named as those of an added shape are (`top`, `bottom`, `side(…)`) and face out of the part.
