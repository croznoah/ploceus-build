---
name: panda-shapes
description: Every Panda shape (box, plate, rounded_box, cylinder, tube, slot, hole, pocket), its arguments, screw hole sizes, and the face names each shape gets. Load before using a shape you have not used yet or when a face name is rejected.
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
| `tube(od: , id: , h: )` or `tube(od: , wall: , h: )` | | `top`, `bottom`, round `outside` and `bore` |
| `slot(l, w, h)` | a stadium: length along x, width along y, round ends | `top`, `bottom`, `side(+y)`, `side(-y)`, round `end(+x)`, `end(-x)` |
| `hole(d: , depth: )` | for `cut`; or a screw size instead of `d` (below) | `opening`, `floor`, round `bore` |
| `pocket(inset: , depth: , r: )` | for `cut` only, on a face: the face's outline shrunk by `inset`, corners rounded by `r` | `opening`, `floor`, `side(±x)`, `side(±y)`, round `corner(..)` |

Accepted spellings: `dia`/`diameter` = `d`, `radius` = `r`, `height` = `h`, `thickness` = `t`, `width` = `w`, `length` = `l`, `outer` = `od`, `inner` = `id`.

When a shape is cut, its `top` is called `opening` and its `bottom` is called `floor`; its sides keep their names. When a feature has several copies, its face names cover all of them: `on posts.top` places something on every post.

## Height and depth

- `add` needs a height: the shape's `h`/`t`, or `up_to <face>`.
- `cut` needs a depth: `h:` (box, slot), `depth:` (hole, pocket, slot), or `through` / `through wall` on the feature line.

## Screw holes

Write the screw size and the fit instead of `d`: `hole(M3 clearance)`, `hole(M3 tap, depth: 6)`, `hole(M3 tap printed, depth: 6)` (tap hole opened 0.1 mm for 3D printing).

| size | M2 | M3 | M4 | M5 | M6 | M8 | M10 |
|---|---|---|---|---|---|---|---|
| clearance d | 2.4 | 3.4 | 4.5 | 5.5 | 6.6 | 9.0 | 11.0 |
| tap d | 1.6 | 2.5 | 3.3 | 4.2 | 5.0 | 6.8 | 8.5 |

A counterbore is two cuts: a wide shallow hole, then the screw hole on its floor.

```
cb   = cut hole(d: 6.5, depth: 3) on plate.top at holes
thru = cut hole(M3 clearance) on cb.floor through
```

## Modes

- First feature: no keyword; it makes the body.
- `add`: union with the body.
- `cut`: subtract from the body.
- `intersect`: keep only what is inside both the body and the shape.
