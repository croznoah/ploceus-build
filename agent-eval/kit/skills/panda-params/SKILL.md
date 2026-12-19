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
check moves(hook, load: 2 kg at hook.tip) <= 1 mm   // stays on its pegboard with a bag on it
check lands(die, in: tray)                    // a dropped die reaches the tray
```

Measures for `check` lines (each prints its value, pass or fail):

- `volume(part)`: the solid's volume; `volume(part.feature)`: what that feature added or removed when it was made (the room a cavity gives for things put in it). It does not see later cuts: for how much liquid it holds, use `water_held(part)`. Units `mm3`, `cm3`, `ml`.
- `width(part)`, `depth(part)`, `height(part)`: its size along x, y, z. With `part.feature` these measure the feature’s world-aligned extent at its build step (the whole pattern for repeated cuts, clipped to stock, not a tilted slot’s local dimensions). `bottom(part)`, `top(part)`: the z of its lowest and highest point (`check bottom(body) >= 3`).
- `min_wall(part)`: the thinnest wall between opposite faces (thread ridges are left out).
- `gap(a, b)`: the closest distance between two parts (0 when they touch or overlap).
- `tip_angle(part)`, `tip_angle(part, with: phone)` or `with: [a, b]`: how far it can be tilted before it falls over, standing as modelled on its lowest points, with what it holds (reference parts) counted in. Negative means it falls over by itself. `check tip_angle(stand, with: phone) >= 10 deg`. Model it in the pose it is used in, and give the held object its real size and place. Masses come from each part's material; a part with none is taken as PLA, so a heavy held object counts too light.
- `water_held(part)`: the water left standing on it after rinsing from above, as it sits on a flat counter, and where it pools. Water in a through-hole stays when the part sits flat on the counter (it has nowhere to go); it runs away only through a gap under the part (feet, a raised base, a channel out to the edge). `check water_held(soap_dish) <= 0.5 ml`.

- `moves(part)`, `moves(part, load: 2 kg at part.tip)`: let go where it is modelled, with the other parts held fixed, how far it moves (mm, the most any point of it goes) before something holds it. For anything hung, pinned or resting on another part: a hook on a pegboard, a shelf on pins, a bracket on pegs, a lid on a box. The detail says what holds it and where, or how it comes loose ("it turns 76 deg about `board.panel` near (…) and falls clear of everything"). `check moves(hook, load: 2 kg at hook.tip) <= 1 mm`.
  - `load:` a force (`20 N`) or the weight of a mass (`2 kg`, `500 g`), straight down unless `toward: +y`; `at` where it acts: a point `{x, y, z}` or a feature of the part (`hook.tip`: its middle). No load: its own weight only.
  - `against: [board, pins]`: only these are held fixed (default: every other part). `friction: 0.5` (default 0.3, about PLA on PLA; `0` for none).
- `looks("…")`: a look the design must have, in words ("a cat's face from the front: round head, pointed ears, whiskers"). Nothing measures it: every render prints it above the views to judge the picture against. Until you add `seen: "front: …; side: …"`, what the views really show in plain shapes, it is a warning (W0553).
- `visible(phone.body.side(-y))` or `visible(phone.screen)`: the percent of those faces seen straight on, nothing of another part in front (a screen, a label, a button, a light); says what covers the rest. `check visible(phone.body.side(-y)) >= 90`.
- `plugs_in(phone.usb)`: a plug and its cable can reach that `port` (a socket cut with `port(w, h)`): about 3 mm of room round it and 30 mm straight out of its face (the plug and the first bend of its cable; `port(9, 3.2, plug: 40)` for a longer one), the table included, clear of every made part. Fails with what is in the way and how far out. Every build then follows the cable from the plug's end out of the design (W0554 when it cannot get out, or only through a closed tunnel a plug cannot pass).
- `lands(part, in: tray)` (or `on:`): let go where it is modelled, does it come to rest on that part (or `tower.tray`, a feature)? Pass or fail, with where it stopped and what it touched on the way: "`die` stops on `tower.baffle2` … and never reaches `tray`". For paths of falling things: a die through a dice tower, a coin into a bank, a pill down a chute. Model the falling thing as a `reference` part at its real size where it is dropped in, and its target. Takes `against:` and `friction:` too: with two dice in one tower, give each `against: [tower, tray]` so the other does not get in its way.

  Both follow the part slowly, step by step: no speed, no bounce, no tumbling. It slides wherever friction cannot hold it, tips over edges and falls, and stops where it is held (a die stops on any flat stretch, so slope the path all the way to where it should end up; a die turning over a baffle's tip needs a gap wider than its diagonal, 1.4 times its size). Not modelled: strength and bending (parts are rigid), springs and snap fits, screws and glue (a screwed part counts as loose: name what holds it with `against:` or check the screws another way), and the friction of a jammed fit beyond the simple friction cone. Model parts touching or apart, not overlapping: an overlap of more than 0.15 mm is reported instead of a value.

  Every build also does this by itself, with what is modelled:
  - A `reference` part touching nothing, with something under it (a die in the top of a tower, a coin over a slot, a phone above its slot), is dropped. A `drops:` note says where it comes to rest and what it touched on the way. If it was let go inside a made part (walls all round it) and stops still inside it, walls rising past it, that is warning W0540: the die never comes out.
  - To have it *placed* where it comes to rest, write `dropped` on it: `part phone reference dropped { … }`, modelled close to where and how it will rest, touching nothing, after the parts it lands on: the drop only settles it, so start it in the pose it should end in. The build lets it fall and moves it there (a `dropped:` note says how far it fell and turned and what it rests on), and every check after it (`tip_angle(stand, with: phone)`, overlaps, gaps) sees it at rest. Read the note: it names what it rests on and how low its lowest point went; check that against where you meant it to go. Use it instead of working out a leaning phone's exact position by hand.
  - A made part held up by another part (a hook on a board, a shelf on pins, a caddy straddling a rim, a knob on a shaft) is let go with the `reference` parts resting on it as loads, their weight from their volume and material (solid PLA if they name none, so a box standing for headphones weighs as much as solid plastic: give it `material` or a size close to the real weight). Its part line says what it `stays on` (when that is a reference part, or it carries one), or W0541 says it comes loose and how. Parts joined by screws (a screw hole whose screw bites into the other part, or into nothing modelled: a wall) and parts in an `assembly` joint are left where they are.

Turn every measurable item of your requirements list into one of these, so an edit that breaks one shows as a FAIL line.

Write items in this order: `design`, `param`, `let`, `part`, then `check`/`require`. `//` starts a comment.

## Values

- Numbers: `40`, `2.5`, `-3`. A bare number is millimetres for a length and degrees for an angle. Units: `mm cm m inch deg rad`; loads `N`, or `kg` and `g` for the weight of a mass.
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
