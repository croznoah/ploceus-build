---
name: panda-shapes
description: Every Panda shape (box, plate, rounded_box, cylinder, cone, sphere, dome, gear, tube, slot, hole, pocket), its arguments, screw holes (clearance, tap, countersunk, counterbore), and the face names each shape gets. Load before using a shape you have not used yet or when a face name is rejected.
---

# Shapes

Arguments are positional in the order shown, or named. A `size(w, d)` or `size(w, d, h)` value can stand in for the first arguments: `rounded_box(outer, h: 18, r: 3)`.

| shape | arguments | faces it gets |
|---|---|---|
| `box(w, d, h)` (also `block`) | width along x, depth along y, height | `top`, `bottom`, `side(+x)`, `side(-x)`, `side(+y)`, `side(-y)` |
| `plate(w, d, t: )` | `t` is the thickness, always named | same as box |
| `rounded_box(w, d, h, r: )` | `r` rounds the four vertical edges; at most half the smaller side | box faces plus round `corner(+x+y)`, `corner(-x+y)`, `corner(-x-y)`, `corner(+x-y)` |
| `rounded_plate(w, d, t: , r: )` | | as rounded_box |
| `cylinder(d: , h: )` or `cylinder(r: , h: )` | `cylinder(6, 4)` means d 6, h 4 | `top`, `bottom`, round `side` |
| `cone(d1, d2, h)` | round, diameter `d1` at the face it is placed on and `d2` at the far end; both above 0 (no pointed tip yet). For `cut`, `depth:` instead of `h` (a tapered hole) | `top`, `bottom`, round `side` |
| `tube(od: , id: , h: )` or `tube(od: , wall: , h: )` | | `top`, `bottom`, round `outside` and `bore` |
| `slot(l, w, h)` | a stadium: length along x, width along y, round ends | `top`, `bottom`, `side(+y)`, `side(-y)`, round `end(+x)`, `end(-x)` |
| `hole(d: , depth: )` | for `cut`; or a screw size instead of `d` (below). Heads: `csk: <d>` (90° countersink) or `cbore: <d>, cbore_depth: <depth>` | `opening`, `floor`, round `bore`; with a head also round `countersink`, or `seat` and round `counterbore` |
| `hole(d: , flat: , depth: )` | a D-shaped bore for a D-shaft: `flat` is the across-flat size from the datasheet, measured from the flat to the far side of the round (a 6 mm shaft with a 4.5 flat has its flat 1.5 mm from the centre). The flat is on the face's +y side; turn it with `spin`, and read the digest's `[x, y, z]` to see where it went | `bore`, `flat`, `floor`, `opening` |
| `hex(af: , h: )` or `hex(M3 nut)` | a hexagon `af` across its flats, flats facing ±y (turn with `spin 30`). `hex(M3 nut)` is a nut trap for `cut`: the nut's across-flats plus 0.3 clearance, as deep as the nut plus 0.2 unless `depth:` is given (M2 to M10) | `top`, `bottom`, `side(+y)`, `side(-y)`, `side(i)` |
| `polygon([x, y], …, h: )`, `revolve(polygon(…))` | any outline, extruded or turned: see `panda-outlines` | `top`, `bottom`, `side(i)` per segment (a revolve's flat ends at the very top and bottom are also `top` and `bottom`) |
| `pocket(inset: , depth: , r: )` | for `cut` only, on a face: the face's outline shrunk by `inset` (round on a cylinder's top, corners `inset` in from a rounded_box's corners), corners rounded by at least `r`. Works on any flat face with straight sides (box, plate, polygon: a hex top gets a hex pocket, an L an L) and on round and rounded faces (cylinder, rounded_box). It goes straight down, so on a body whose sides lean in (a cone, a dome) it cuts through them (W0523): hollow those with `shell` | `opening`, `floor`, `side(±x)`, `side(±y)`, round `corner(..)` |
| `sphere(d: )` or `sphere(r: )` | a ball. As the first feature it stands on z = 0; elsewhere its centre is at the spot it is placed at, so `add sphere(d: 10) on post.top` is half sunk into the post, and `at {x: 0, y: 0, z: 10}` (no `on`) puts the centre there. `intersect sphere(d: 27) at {z: 10}` rounds a box's corners like a die | `side` |
| `dome(d: , h: )` | a round cap with base diameter `d` on the face, `h` high (default `d/2`: a half ball). `add` makes a domed top; `cut` makes a round dimple or socket `h` deep. `h` may be more than `d/2` for a ball socket | `side`, `bottom` |
| `gear(teeth: , module: , h: )` | a spur gear with involute teeth: pitch diameter `module * teeth`, tip diameter `module * (teeth + 2)`, root `module * (teeth - 2.5)`; optional `pressure:` angle (default 20deg). Gears that mesh share a module and sit `module * (teeth1 + teeth2) / 2` apart. A tooth points along +x; if the teeth collide (warning W0520), turn either gear half a tooth with `spin 180 / teeth` (its own teeth), written after `at`: `pinion = gear(teeth: 12, module: 1.5, h: 6) at {x: 27, y: 0, z: 0} spin 180 / 12`. A clean build with gears apart by the formula means they mesh; the `checked:` note confirms the pair was tested for overlap | `top`, `bottom`, `tip`, `flank`, `root` |

Accepted spellings: `dia`/`diameter` = `d`, `radius` = `r`, `height` = `h`, `thickness` = `t`, `width` = `w`, `length` = `l`, `outer` = `od`, `inner` = `id`.

When a shape is cut, its `top` is called `opening` and its `bottom` is called `floor`; its sides keep their names. When a feature has several copies, its face names cover all of them: `on posts.top` places something on every post.

## Height and depth

- `add` needs a height: the shape's `h`/`t`, or `up_to <face>`.
- `cut` needs a depth: `h:` (box, slot), `depth:` (hole, pocket, slot), or `through` / `through wall` on the feature line.

## Screw holes

Write the screw size and the fit instead of `d`: `hole(M3 clearance)`, `hole(M3 tap, depth: 6)`, `hole(M3 tap printed, depth: 6)` (tap hole opened 0.1 mm for 3D printing), `hole(M3 countersunk)` (flat-head screws, 90°), `hole(M3 counterbore)` (socket-head screws).

| size | M2 | M2.5 | M3 | M4 | M5 | M6 | M8 | M10 |
|---|---|---|---|---|---|---|---|---|
| clearance d | 2.4 | 2.9 | 3.4 | 4.5 | 5.5 | 6.6 | 9.0 | 11.0 |
| tap d | 1.6 | 2.05 | 2.5 | 3.3 | 4.2 | 5.0 | 6.8 | 8.5 |
| countersink d | 4.4 | 5.5 | 6.3 | 9.4 | 10.4 | 12.6 | 17.3 | 20.0 |
| counterbore d x depth | 4.4x2.2 | 5.5x2.8 | 6.5x3.3 | 8x4.4 | 9.5x5.4 | 11x6.4 | 14x8.6 | 17.5x10.7 |

Own sizes: `hole(d: 3.4, csk: 7)` or `hole(d: 3.4, cbore: 6, cbore_depth: 3)`. A countersink or counterbore is cut on the face the hole is placed on.

## Modes

- First feature: no keyword; it makes the body.
- `add`: union with the body.
- `cut`: subtract from the body.
- `intersect`: keep only what is inside both the body and the shape.
