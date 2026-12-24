---
name: ploceus-components
description: Components in Ploceus - your own reusable shapes with parameters (`component standoff(h, d: 7) { … }`, then `add standoff(h: 8) on floor at holes`), part families, and component libraries brought in with `use "lib.weave"`. Load when a group of features repeats, appears in several parts, or a design grows past a few parts.
---

# Components

A component is a small part with parameters, used like a shape. Write it once and use it as often as needed.

```
component standoff(h, d: 7) {             // h must be given; d defaults to 7
  body = cylinder(d: d, h: h)
  bore = cut hole(M3 tap, depth: h - 1) on body.top
}

part box material PETG {
  body  = box(80, 60, h: 30)
  cav   = cut pocket(inset: 2, depth: 28) on body.top
  posts = add standoff(h: 6) on cav.floor at corners(60, 40)    // four of them
  big   = add standoff(12, d: 10) on body.side(-x) at {z: 15}  // values in order, or by name
}

part board reference {                                           // what the posts hold
  pcb   = box(70, 50, h: 1.6) at {x: 0, y: 0, z: 8}
  holes = cut hole(d: 3.2) on pcb.top at corners(60, 40) through
}
```

Inside the braces are ordinary feature lines. The component is built in its own space: z = 0 is the face it will stand on, and +z points out of that face. Draw it standing up from z = 0, centred on x = 0, y = 0 where it should sit on its point.

- `add comp(…) on face at points`: stands on the face, one copy per point, like any shape.
- `cut comp(…) on face at …`: sunk into the face; the component's +z goes into the part. Draw the material to remove as if it stood on the face (a vent grille: `slots = box(30, 3, h: 2) at [{y: -4}, {y: 0}, {y: 4}]`).
- First line of a part: `part spacer material PETG { body = standoff(h: 25) }` makes a part from it. A family of sizes is one part per size, each with its own line.

Edit the component once to change every use.

## Faces of a component

- The faces of its first feature keep their names: `posts.top`, `posts.side`.
- A gear that is its first line is the part's gear: with `g = wheel(…)` in both parts, `b gear a` and `check meshes(a.g, b.g)` work as with a gear written there. A gear on a later line is not known to them.
- Faces of its other features are reached through them: `posts.bore` is every face of its `bore`, and `posts.bore.floor` or `tray.back.side(+y)` is one of them.

```
pins = cut hole(d: 1.5, depth: 2) on posts.bore.floor
lip  = chamfer posts.top.edges 0.5
```

A component's parameters work only inside it. Values it needs from the design are passed in as arguments: `add clip(w: wall) …`.

## Big designs: several files

```
use "lib/hardware.weave"     // its components can now be used here
```

- `use` brings in the `component` blocks of another file, and its params and lets (not its parts). The path is relative to this file. Library components should still get their sizes as arguments.
- Put the parts the user keeps reusing in a library (standoffs, clips, hinge knuckles, feet, mounting bosses), and the design-specific parts in the design file.
- If a library component fails, the error is shown at the `use` line, with the line number in the library. Build the library file on its own to see it in full.
- A component library: once a group of features appears in more than one part, or in more than one design.
- Parts in their own files: run `ploceus split design.weave` when the user wants them, or past about ten parts (load `ploceus-files`).
- One file per part, an assembly that includes them, shared sizes in a params file: load `ploceus-files`.
