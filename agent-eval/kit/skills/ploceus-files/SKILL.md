---
name: ploceus-files
description: Designs in several files - one file per part, an assembly file that brings them in with `include "parts/lid.weave"`, and shared sizes in a params file brought in with `use "params.weave"`. Load when working in a design that is already in several files (after `ploceus split`, or given to you that way), when one part file should be built several times with different sizes (two gears from one gear file), or when the user asks to split a design.
---

# Designs in several files

Write a design in one file. To split it, run `ploceus split design.weave`: it writes the layout below (each part in `parts/`, what two or more files read in `params.weave`, `design.weave` the assembly that includes them), builds the design before and after, and writes nothing if any part would change. Do not lay a design out over files by hand.

## When to split

Split when a file of its own does something for a part or an area:

- The user wants to change, print or share parts separately, or says so.
- The same part is built more than once in different sizes, or is wanted in another design too (one gear file, two gears).
- One area stands by itself: it has its own sizes and checks, meets the rest in a place or two, and is worked on for a while alone (a gearbox, a hinge, a motor mount). Its file builds without the rest, so each try is quicker.
- Edits keep hitting the wrong place, or you reread hundreds of lines to change one part.

Keep one file when:

- It only has many parts. Groups sort the parts list; files do not.
- The parts share most of their sizes, or are cut from each other's faces: nearly everything would move to `params.weave`, and every change would touch several files.
- The design is still taking shape. Split once its main sizes have settled.

If none of these clearly holds, leave it in one file, and do not ask the user about it.

## Working in the split files


A part file is a design of its own: `design` line, params, parts, checks. It builds alone. An assembly file `include`s part files: their parts are built and checked here, with the assembly's own `motion`, `assembly`, `hardware` and `check` lines across all of them.

```
pcb_enclosure/
  params.weave        // shared sizes: params and lets only
  parts/pcb.weave     // one part each
  parts/box.weave
  parts/lid.weave
  design.weave        // the assembly: the design's main file
```

The assembly is the file you were asked to work on (`design.weave`; `ploceus split` keeps its name). It is what gets built, opened and exported. A new part goes in a new file under `parts/`, included from `design.weave`.

```
// params.weave: only sizes that two or more files read
param wall  = 2.4 in 1.8..4
param fit   = 0.3 in 0.25..0.5 @fdm
let   box_h = 30
```

```
// parts/box.weave
design box "Enclosure base"
use "../params.weave"            // its params and lets, and its components
include "pcb.weave"              // the board it holds: box can name `pcb` and its faces

part box material PLA {
  body  = rounded_box(80, 76, h: box_h, r: 4)
  posts = add cylinder(d: 7, h: 5) on body.top at pcb.mount
  …
}
```

```
// parts/lid.weave
design lid "Enclosure lid"
use "../params.weave"
include "box.weave"              // the lid sits on the box: name its faces, never copy its sizes
param vent_w = 2 in 1.5..3       // the lid's own sizes stay here

part lid material PLA {
  plate = rounded_box(size(80, 76), h: 2, r: 4) on box.body.top
  vents = cut slot(30, vent_w) on plate.top at [{x: -10}, {x: 10}] through
}
```

```
// design.weave
design pcb_enclosure "70 x 50 mm circuit board enclosure"
use "params.weave"

include "parts/pcb.weave"
include "parts/box.weave"
include "parts/lid.weave"

motion { lid slide +z range [0, 40] "Lid removal" }
check gap(lid, pcb) >= 1                  // parts that run into each other are always warned about
```

## What goes where

- **`params.weave` holds only what two or more files share:** the board's size that the box and the lid both follow, the fit clearance, a shared component such as a standard plug. A part's own sizes (its rounding, vent pitch, tab size) are params in its own file. The assembly can still set them per include with `(name: value)`, and an edit to them rebuilds only that part.
- **Place parts by what they touch, not by numbers.** A part that sits on, in or round another part includes that part's file and goes on its faces: `plate = … on box.body.top`, `posts = … at pcb.mount`. In the assembly, put an include on another part's face: `include "parts/lid.weave" on box.body.top`. For one copy of a feature made several times, give its number: `include "parts/pen_cup.weave" on tray.sockets[2].floor` (copies count from 1, in the order written).
- **Never copy a number another file can tell you:** a socket's position, the board's height, the box's height. Name the face or feature instead, so that a change in one file carries through to the others.

## `include`

```
include "parts/gear.weave" (teeth: z_small) as pinion
include "parts/gear.weave" (teeth: z_large) as wheel at {x: centre} spin 180 / z_large
```

- The path is relative to the file the line is in.
- `(name: value, …)` sets the included file's params (and those of the files it `use`s). Values are worked out here, so they can use this file's params and lets. A name the file has no param for is an error (E0567); a value outside the param's range is E0401.
- `as name`: the part is called `name` here (a file with one part), or its parts are called `name_part` (a file with several). Without `as`, parts keep their names. Part names must be unique across all files (E0201 says which two files clash; add `as`).
- `at {x, y, z}`, `on face`, `spin deg`, `tilt deg toward +x` place the included parts as they place a feature; `along -z` turns them upside down (their +z then points down), `along +x` lays them on a side. Their joints, and files they include themselves, go with them. Without them the parts stand where their file puts them. Moving an include does not rebuild its parts.
- A part file can include the part it fits or stands on (`include "box.weave"` in the lid file, then `on box.cavity`, `fit(box, 0.3)`, `skip: box.bosses`). Built alone, the lid file builds the box too; inside the assembly, the box is built once (the same file included twice with the same `as` is one copy).
- Include such a part bare (no values, no `at`/`on`): a bare include means "that part as the design has it", so the lid follows whatever values the assembly gives the box. An include with values or a placement after another line built that copy differently is E0565: give values on the assembly's line, before the line of the file that includes it bare.
- Parts a `for` makes in the included file keep their numbers here: `peg[2]`.
- Checks in a part file run for each copy that is included (`single_solid(gear)` becomes `single_solid(pinion)` and `single_solid(wheel)`).

## `use`

`use "params.weave"` brings in another file's params, lets, functions (`let peg(d) = …`) and components (not its parts). A `for` can count over its lists and numbers. Every file that needs the shared sizes uses the same params file, so the assembly and the part files agree. A name defined both here and in the used file is E0201: change it in the used file, or set it per include with `(name: value)`.

## Building and checking

- `ploceus build design.weave` builds everything; `ploceus build parts/lid.weave` builds the lid with what it includes. `ploceus check`, `render`, `drawing` and `mcp` work the same on either. STEP and 3MF exports have every part.
- The digest tags each included part with its file: `part lid (from parts/lid.weave)`.
- A problem in a part file is shown at its own file and line, with the `include` line that brought it in: `--> parts/box.weave:9:16` then `= included at design.weave:9`.
- Only what changed is built again: editing `parts/lid.weave` rebuilds the lid (and the assembly's checks), not the box. Editing a value in `params.weave` rebuilds only the parts that read it.

## When to split

- The same part several times with different sizes: one part file, several `include … (…) as …` lines.
- Keep the assembly short: includes, `motion`, `assembly`, `hardware`, and the checks across parts. Checks of one part go in its own file.
- `load`, `loadcase`, `fixed`, `rests`, `heat`, `ambient`, `fan`, `printer`, `accept` and `variant` lines go in the assembly (`design.weave`): in an included file they count only when that file is built alone. Checks that read them can stand in either.
