---
name: panda-params
description: Panda file structure - design line, param with ranges, let, units, arithmetic, size() and corners(), check and require, materials, and designs with several parts. Load when writing a new design file or adding parameters and checks.
---

# File structure

```
design name "one-line description"        // optional, first

param height = 18 in 10..40                // adjustable value; range is checked on every build
param width  = 60mm                        // a range is optional
param angle  = 30deg
let outer = size(width + 2*wall, 40)       // derived value; cannot be changed directly
let holes = corners(width - 8, 32)

part box material PETG { ... features ... }
part lid { ... }

check single_solid(box, lid)               // each part is one piece
check fits_bed(box, lid, bed: size(220, 220, 250))
require wall >= 1.6                         // any comparison; fails the check if false
check volume(box.cavity) >= 30 ml           // measures, re-tested on every build
check min_wall(box) >= 1.6
```

Measures for `check` lines (each prints its value, pass or fail):

- `volume(part)`: the solid's volume; `volume(part.feature)`: what that feature added or removed (a cut cavity's volume is what the cup holds). Units `mm3`, `cm3`, `ml`.
- `width(part)`, `depth(part)`, `height(part)`: its size along x, y, z.
- `min_wall(part)`: the thinnest wall between opposite faces (thread ridges are left out).
- `gap(a, b)`: the closest distance between two parts (0 when they touch or overlap).

Turn every measurable item of your requirements list into one of these, so an edit that breaks one shows as a FAIL line.

Write items in this order: `design`, `param`, `let`, `part`, then `check`/`require`. `//` starts a comment.

## Values

- Numbers: `40`, `2.5`, `-3`. A bare number is millimetres for a length and degrees for an angle. Units: `mm cm m inch deg rad`.
- Arithmetic: `+ - * /` and parentheses, e.g. `board_l + 2*wall + 6`.
- Functions: `min(a, b)`, `max(a, b)`, `abs(x)`, `sqrt(x)`, `sin(x)`, `cos(x)`, `tan(x)`, `pi`.
- `size(w, d)` / `size(w, d, h)`: a size; `outer.x` reads one value back.
- `corners(w, d)`: 4 points at the corners of a w x d rectangle centred on a face.
- `row(n, pitch)`: n points in a line along the face's x, centred. `grid(nx, ny, px, py)`: an nx x ny grid, centred (`py` defaults to `px`).
- Points: `{x: 10, y: -5}`; lists of points: `[{x: -12}, {x: 12}]`.
- Features: `body.top` (a face), `posts` (its copies' positions), `win.corners(inset: 1)`, `boss.center`.

## Parameters

- `param name = value in lo..hi`: the build fails if the value is outside the range. Mark a value a user is expected to set with `@user` after it.
- Give every dimension a user might ask to change its own `param`, and derive the rest from it with `let`, so one edit updates everything.
- Names are lower_snake_case. A feature cannot have the same name as a param.

## Parts

Each `part` is a separate solid, built on its own. Features refer only to faces of their own part, but all parts share one coordinate system, so put each where it is when the object is assembled: give the part's first feature a position with `at {x, y, z}`. Compute positions from the same params and `let`s, so they follow when sizes change.

```
param height = 30
part box {
  body  = rounded_box(60, 40, h: height, r: 3)
  walls = shell body.top 2
}
part lid {
  plate = rounded_box(60, 40, h: 2, r: 3) at {x: 0, y: 0, z: height}     // sits on the box
  lip   = add rounded_box(60 - 4.4, 40 - 4.4, h: 3, r: 1) on plate.bottom // drops into the opening, 0.2 mm clearance
}
part wheel {
  body = gear(teeth: 24, module: 1.5, h: 6) at {x: 0, y: 60}
}
part pinion {
  body = gear(teeth: 12, module: 1.5, h: 6) at {x: 1.5 * (12 + 24) / 2, y: 60} spin 180 / 12  // centre distance from the wheel, turned half a tooth so teeth meet gaps
}
```

### Reference parts: the things your design holds

`part board reference { … }` models a bought object (a circuit board, a phone, an SD card, a battery, a shaft) at its real size, where it sits in the assembly. It is drawn in renders as a gray see-through ghost and checked for collisions, but it is not one of the parts you make (`--stl` skips it). Give it what your design must fit around: mounting holes, connectors, buttons. Make a connector as long as the plug or cable that goes into it, so it reaches through the wall and an opening that is missing or misplaced shows up as a collision.

```
let floor = 2
let standoff = 5
part pi reference {
  pcb   = plate(85, 56, t: 1.6) at {x: 0, y: 0, z: floor + standoff}
  holes = cut hole(d: 2.7) on pcb.top at {x: -42.5 + 3.5, y: -24.5}, {x: -42.5 + 61.5, y: -24.5}, {x: -42.5 + 3.5, y: 24.5}, {x: -42.5 + 61.5, y: 24.5} through
}
part case {
  body  = rounded_box(93, 64, h: 30, r: 3)
  cav   = cut pocket(inset: 2, depth: 28, r: 1) on body.top
  posts = add cylinder(d: 6, h: standoff) on cav.floor at pi.holes    // points from another part
}
```

`panda build` warns (W0520) when two parts fill the same space, with where and how much. `panda render` draws the parts assembled, each in its own colour; cut them open with `--section` to check how they meet. Hinges and slides between parts, screws and a bill of materials are in `panda-assembly`.

`material` is a label for now: `PLA`, `PETG`, `ABS`, `aluminium`, ...
