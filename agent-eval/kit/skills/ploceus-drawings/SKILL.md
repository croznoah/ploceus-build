---
name: ploceus-drawings
description: Tolerances, fits, datums and surface finish - how exact a part has to be made (`tolerance arm.bore H7`, `datum A arm.base.bottom`, `finish arm.base.top Ra 1.6`), which to pick for a bearing, a pin, a sealing face or a bolt pattern, and the drawing they go on (`ploceus drawing`). Load when a part goes to a machine shop, when something has to press in, slide or line up, or when the user asks for a drawing or tolerances.
---

# How exact a part has to be

The model gives a part's sizes. These lines say how far off them the finished part may be. They stand
at the top level, outside every `part { }`, and never change the shape: a hole to H7 is still modelled 22 mm.
They go on the drawing and into `stackup` checks. The app does not list them, so name the ones that matter in your reply.

```weave
design bearing_block "Bearing block"

part block material al6061 made: machined {
  base = box(80, 50, h: 12)
  boss = add cylinder(d: 40, h: 18) on base.top
  bore = cut hole(d: 22) on boss.top through
  holes = cut hole(d: 6.6) on base.top at [{x: -32, y: -17}, {x: 32, y: -17}, {x: -32, y: 17}, {x: 32, y: 17}] through
}

datum A block.base.bottom                                // the face it bolts down on: all is measured from it
datum B block.bore                                       // then from the bore's middle
datum C block.base.side(-y)                              // then this side, so it cannot turn

tolerance block.bore H7                                  // a bearing goes in
tolerance block.bore perpendicularity 0.02 to A          // and stands square to the bottom
tolerance block.holes position 0.2 to A, B, C            // the bolts line up with what it bolts to
tolerance block.boss.top parallelism 0.05 to A
tolerance height(block) 0.1                              // 30 plus or minus 0.1
finish block.bore Ra 0.8
tolerance block general medium                           // every size not named above
check makeable(block)
```

## When to write them

- **Only where it matters**: where something presses in, slides, seals, turns or has to line up. Each one costs
  money at the shop. Three or four on a part is usual; the general class covers the rest.
- The user asks for a drawing, or a part goes to a shop: a general class, and one line for each place
  that meets another part. The user did not ask and nothing meets anything: write none.
- A printed part: its printer holds about ±0.2 mm, so a fit like H7 is a warning (W0646). To make a printed hole
  fit a shaft use `cut hole(d: 8, fit: slide)`, which changes the size (`ploceus docs printing`).
- You pick the values, so say in your reply which you chose and why. The user may know better.

## Sizes

| Write | It means |
|---|---|
| `tolerance arm.bore H7` | an ISO 286 fit. Capital letter for a hole, small for a shaft or pin; the number is how fine (6 fine, 7 usual, 9 to 11 loose) |
| `tolerance arm.bore 0.05` | the diameter, 0.05 either way |
| `tolerance arm.holes limits [0, 0.2]` | from 0 under to 0.2 over: the least first |
| `tolerance width(arm) 0.1` | a part's whole `width`, `depth` or `height` |
| `tolerance distance(arm.base.bottom, arm.base.top) 0.05` | between two faces that look along one line |
| `tolerance arm general medium` | every size with no line: `fine`, `medium`, `coarse`, `very_coarse` (ISO 2768-1). Left out, a machined or sheet part's drawing says medium |

Which fit:

| Job | Hole | Shaft |
|---|---|---|
| Turns or slides freely | H8 | f7 |
| Slides by hand, no play to feel | H7 | g6 |
| Put together by hand, stays in line | H7 | h6 |
| Ball bearing, ring that turns with the shaft | H7 | k6 |
| Dowel pin, pressed in | H7 | p6 |

Tolerance both sides of a fit when you model both. A bought bearing or pin comes with its own.

## Datums: where it is measured from

`datum A arm.base.bottom` names a flat face (also a side the outline names, `arm.base.side(toe)`), or a hole or pin (its middle line). Letters are capitals, each used
once, on the face the part really sits on or is held by. A line's datums come in order: `to A, B, C` rests it on A first,
then against B, then C. They may be written below the lines that name them.

## Shape and place

The number is the width of the band it all has to lie in, not plus or minus.

| Write | Use it for | Datum |
|---|---|---|
| `flatness 0.05` | a face that seals or bolts down | none |
| `straightness`, `roundness`, `cylindricity 0.01` | a bearing seat, a seal's shaft | none |
| `perpendicularity 0.02 to A` | a bore square to its mounting face | needed |
| `parallelism 0.05 to A` | a top that has to be level with the bottom | needed |
| `angularity 0.1 to A` | a sloped face | needed |
| `position 0.2 to A, B, C` | bolt holes, a dowel hole | needed |
| `coaxiality 0.02 to A` | two seats on one shaft; A is a round thing | needed |
| `runout 0.05 to A`, `total_runout` | anything that spins: a pulley, a gear seat | needed |
| `profile 0.2 to A` | a curved face | may be left out |

`position` for bolt holes: what is left is the hole less the bolt, 0.6 for an M6 bolt in a 6.6 mm hole. With such holes
in both parts each may have all of it (0.6 or less); where one part is tapped the two share it (0.3 each).

## Surface finish

`finish arm.base.top Ra 1.6` in micrometres, lower is smoother: 3.2 as it comes off a mill, 1.6 smooth, 0.8 for a bearing
or a sliding seal, 0.4 the finest a cutter leaves. `finish arm Ra 3.2` is every face with no line of its own.

## A turned part

```weave
part shaft material c45 made: machined {
  seat_a = cylinder(d: 15, h: 14)
  body = add cylinder(d: 22, h: 40) on seat_a.top
  seat_b = add cylinder(d: 15, h: 16) on body.top
}
datum A shaft.seat_a
tolerance shaft.seat_a k6
tolerance shaft.seat_b k6
tolerance shaft.seat_b coaxiality 0.02 to A
tolerance shaft.body.side runout 0.05 to A
tolerance distance(shaft.body.bottom, shaft.body.top) 0.05
finish shaft.seat_a.side Ra 0.8
tolerance shaft general fine
```

## What comes back

- **E0646**: the line cannot be read or cannot be meant: a small letter on a hole, a datum that is not there, `parallelism` on a face
  that stands square to its datum. The fix is the line to write.
- **W0773**: finer than the way it is made holds (a mill about grade 6 and 0.01 mm of shape, sheet ±0.13, a mould ±0.08 and up). Loosen it.
  Keep it, with `accept`, only if the user wants it ground or reamed after, and say it will cost more. `check makeable` fails until then.
- **W0646**: the same, for a printed part.
- `check stackup(a, b)` takes these lines in place of its own guess for each length they name.

# The drawing

`ploceus drawing x.weave out.svg --png` writes the sheets for each part (`--part arm` for one, `--sheet A3` for room), and one
of the flat pattern for a bent part. They are all a shop needs, without the 3D model: every step, edge, hole, radius, chamfer and
slope has its size and place, and gears, threads, knurls and lettering are in the notes. A part too busy for one sheet goes on to
`-2`, `-3`: a view on its own, larger, or for lofts, sweeps and other curved shapes tables of points along outlines (within the
distance the notes say). Send them all. Fewer odd sizes and plain shapes in place of curved ones make a drawing a shop can work from. It lays itself out: front, top and right views at the largest scale that fits,
long parts lying along the sheet, each size given once, holes counted and called out, then these lines where they belong.
There is nothing to place. Look at the PNG before you hand it over.
A line `drawing inch` in the design (under the `design` line) gives the sheets, the flat pattern and its DXF in inches, the mass in
pounds and roughness in µin; the design itself may still mix units (`3/8 inch`, `6 mm`, `load 20 lbf …`). What has no room or shows in no view is in the notes, in words.
