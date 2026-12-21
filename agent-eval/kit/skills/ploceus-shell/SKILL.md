---
name: ploceus-shell
description: Hollowing a part in Ploceus with `shell` - walls of even thickness that follow every outside face (rounded corners, fillets, chamfers, domes, cylinders, loft and sweep sides), open faces, closed hollows, and the faces a shell makes. Load before making an enclosure, case, cup, cover or any thin-walled part.
---

# Shell: hollow a part

```
body  = rounded_box(80, 60, h: 35, r: 6)
round = fillet body.bottom.edges 3
walls = shell body.top 2             // open at the top, walls 2 thick everywhere
posts = add cylinder(d: 6, h: 5) on walls.floor at corners(62, 42)
```

`name = shell <open faces> <thickness>` removes the open faces and leaves walls `thickness` thick behind every other face, following its shape: a rounded corner of radius 6 becomes an inside corner of radius 4 (one of radius 2 or less, with 2 mm walls, a sharp inside corner), a fillet stays a fillet, a dome a thinner dome, a cylinder a tube with a floor.

- Several open faces: `shell body.top, body.side(+x) 2` (open top and one end; `[a, b]` also works). A funnel or pipe: `shell spout.bottom, cone.top 1.5`. A revolved part's flat ends are `body.top` and `body.bottom`.
- No open face, a sealed hollow inside: `void = shell 1.2` (a float, a hollow ball).
- Walls of their own: `walls = shell body.top 2 with body.bottom: 5` (a heavy floor, the rest 2); several, `with body.side(+x): 4, body.side(-x): 1`. Where walls of different thickness meet, their inside faces meet where they cross. A face opened by the shell has no wall to give (E0550). Faces that run on smoothly into each other (a rounded corner into the sides) take one thickness: give it to the whole run (E0550 lists the faces).
- A wall that changes across the part: `walls = shell body.top 2..4 along z` (2 at the lowest z, 4 at the highest, varying smoothly across every face: flat faces and round faces whose axis runs along the law). No `with` then.
- Walls as thick as the part are refused (E0546) naming the two faces they meet between (or the round face, by its diameter), also where they would fill the whole part; its fix line is a thickness that was built: use it.
- Shell the main outside shape first (with its roundings, domes and chamfers), then add the details: inside posts and bosses on the shell's faces (`walls.floor`, `walls.ceiling`), small outside details such as grip ribs on the outside faces, and openings cut `through wall`. Parts thinner than twice the wall (ribs, fins, pins, the web between two pockets) come out solid, and two pockets with such a web between them hollow as one.
- Holes cut before the shell get a tube of wall round them (as in any CAD tool). Usually cut them after the shell instead.
- A pocket (`cut pocket(inset: 2, depth: 16) on body.top`) is simpler for a plain box with straight walls and a flat floor; use `shell` when the outside is rounded, filleted, chamfered or curved and the walls must follow it.

## Faces the shell makes

The inside faces belong to the shell feature and take the names of the outside faces they follow, with `bottom` as `floor` and `top` as `ceiling`:

| outside face | inside face |
|---|---|
| `body.bottom` | `walls.floor` |
| `body.top` (closed shells) | `walls.ceiling` |
| `body.side(+x)` | `walls.side(+x)` |
| `body.corner(+x+y)` | `walls.corner(+x+y)` |
| `round.face` (a fillet) | `walls.face` |

`walls.floor` is where posts go; `walls.edges(along: z)` are the inside vertical corners; `walls.floor.edges` the inside edges round the floor (fillet them after the inside corners are round, or they meet at sharp corners).

## Limits

- Upright rounded corners (rounded_box `r`, fillets of `edges(along: z)`) may be as small as you like: inside they become sharp corners. Other roundings that are not bigger than the walls (a small fillet round the bottom edge, a small ball or dome) give E0520 ("the inside would need a sharp corner"): make them bigger than the wall, or the wall thinner.
- The walls must be thinner than half the narrowest part of the main body (thinner pieces come out solid, above), and on curved loft and sweep sides thinner than the tightest curve.
