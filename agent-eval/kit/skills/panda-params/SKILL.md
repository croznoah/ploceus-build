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
```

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

Each `part` is a separate solid, built on its own. Features refer only to faces of their own part. Parts are not positioned relative to each other yet (no assemblies), and each is built at the origin.

`material` is a label for now: `PLA`, `PETG`, `ABS`, `aluminium`, ...
