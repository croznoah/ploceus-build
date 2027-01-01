---
name: ploceus-sculpt
description: Shaping a whole part and decorating curved faces in Ploceus - `bend`, `twist`, `bulge` and `pinch` a part as it is (a strap curled up at one end, a twisted vase, a waisted handle); lettering and outlines wrapped round a cylinder, cone or ball (a name round a mug, a badge on a dome); textures over a whole face in one line (`knurl`, `dimples`, `bumps`). Load for text or a logo on a round face, a surface texture, or a finished part that must curl or twist as a whole. Not for organic forms (handles, animals, bottles): those are `loft`, `sweep` and `ellipsoid`, in ploceus-freeform.
---

# Bend, twist, bulge, pinch

These change the whole part as built so far, so they are their own line with no `add`/`cut` and no `on`. Features written after them are placed on the changed part; features before are carried along (their faces keep their names).

```
part strap material PETG {
  body  = box(80, 20, h: 4)
  holes = cut hole(d: 5) on body.top at {x: -25}, {x: -10} through
  curl  = bend(90 deg, toward: +z, r: 6, at: 10)
}
```

- `bend(angle, toward:, r:, at:, along:)`: curls the part toward `toward` round an inside radius `r` (default: the part's thickness). It bends along `along` (default: the part's longest side), starting `at` that coordinate (default: so the bend is centred). The part's middle layer keeps its length.
- `twist(angle, along:, from:, to:)`: turns the part about its middle line along `along` (default: its longest side), evenly from `from` to `to` (default: end to end). Past `to` the part is turned through the whole angle.
- `bulge(amount, along:, from:, to:)` / `pinch(amount, …)`: the sides move out (or in) by `amount` at most, half way between `from` and `to`, fading smoothly to nothing at both. Only the outermost points move by all of it: what is nearer the middle line moves less in proportion, so a hollow part's walls get thinner in a pinch and thicker in a bulge. A pinch that would squeeze the part to nothing is refused, and the fix says how much is possible.

The digest says how exact the result is: `all 16 faces exact` (a bent flat is an exact cylinder) or `18 faces exact, 8 fitted within 2e-7 mm`.

```
part vase material PLA {
  body  = polygon([-20, -20], [20, -20], [20, 20], [-20, 20], r: 6, h: 100)
  turn  = twist(90 deg, along: +z)
  belly = bulge(6, along: +z, from: 10, to: 90)
}
```

A part that is hollow already twists walls and all. A lobed vase: two radii in turn give the lobes, `r:` softens them, the same outline a wall smaller is the inside, and the twist comes last:

```
param tall = 150 in 120..180
param turn = 100 in 40..140           // degrees
param wall = 2.4 in 2..3
let at_r(d, i, g) = d/2*(if i % 2 == 0 then 1 else 0.75) - g
let star(d, g: 0) = polygon([for i in 0..9: [at_r(d, i, g)*cos(36*i), at_r(d, i, g)*sin(36*i)]], r: d*0.1)
let inner = 1.25*wall                 // along the radius, so the slanting flanks keep the wall

part vase material PLA {
  body   = loft(star(52), star(66), star(30), star(40), at: [0, 0.3*tall, 0.8*tall, tall])
  hollow = cut loft(star(52, g: inner), star(66, g: inner), star(30, g: inner), star(40, g: inner), at: [0, 0.3*tall, 0.8*tall, tall]) at {x: 0, y: 0, z: 0}
  floor  = add loft(star(52, g: inner/2), star(54, g: inner/2), h: 5) at {x: 0, y: 0, z: 0}
  spiral = twist(turn, along: +z)
}
check min_wall(vase) >= 1.6
```

# Animals, figures and grips

Build them from `ellipsoid(w, d, h:)` and `sphere(d:)`, join one, round the join, then add the next; cut the flat foot last. A turtle's body and head:

```text
part tortoise material PLA print: -z {
  shell = ellipsoid(80, 64, h: 56) at {x: 0, y: 0, z: 0}
  head  = add ellipsoid(26, 20, h: 24) at {x: 44, y: 0, z: 6}
  neck  = fillet edges(shell, head) 4
  legs  = add ellipsoid(24, 18, h: 22) at corners(56, 46)
  foot  = cut box(200, 200, h: 60) at {x: 0, y: 0, z: -63}
}
```

Let each piece go well into the body (a third of its size), clear of the next one. If a fillet is refused, move that piece 2 or 3 mm along the body, or leave that join sharp. A smooth outline that is not round is a `loft` of `ellipse(…)`s instead (ploceus-freeform).

# Text and outlines on a curved face

Text placed on a round face (`on mug.side`, a cone, a ball) is wrapped onto it: each letter keeps its size along the face, and cut text's floors follow the face at the same depth everywhere (a cylinder `depth` smaller). A flat outline (`box`, `slot`, `polygon`, `spline` outlines) wraps the same way when you write `wrap` after it; without `wrap` it is placed straight, as before. Copies of a wrapped cut that make one running line (a wavy rim: one wave, `repeat 6 around z`) meet end to end when the outline is exactly one wave wide (`pi*d/6`) and leaves at the height and in the direction it came in (start and end halfway up a slope, not at a crest); its rim is then rounded with `fillet edges(edge, [body, bore]) 1`.

```
part mug material PLA {
  body = cylinder(d: 80, h: 95)
  inside = cut cylinder(d: 72, depth: 90) on body.top
  name = cut text("PLOCEUS", size: 12, depth: 0.8) on body.side at {angle: 0, z: 50}
}
check volume(mug.inside) >= 350 ml
```

```
part dome material PLA {
  body  = sphere(d: 50)
  badge = add rect(16, 10, h: 1) on body.side wrap
}
```

A shape longer than the way round the face would lap over itself, and is refused, as is a depth past the face's centre of curvature.

# Textures

One line covers a whole face with copies, and builds them as one tool (one boolean, however many copies), so a few hundred dimples are quick.

- `cut knurl(pitch:, depth:, angle:)`: V grooves `pitch` apart. On a flat face, a 30 degree diamond by default (`angle: 0` for straight grooves). On a cylinder or cone, straight grooves down its length by default, all the way round or over the part of the way round the face goes (a D-shaped shaft, half a cylinder); `angle: 30 deg` gives a diamond of helical grooves both ways (the digest says the angle it settled on, and on a cone how pitch and angle run end to end).
- `cut dimples(d:, depth:, pitch:)`: round hollows `d` across, in staggered rows `pitch` apart (default 1.5 d), on flat faces, cylinders and cones (whole or part of the way round), and balls.
- `add bumps(d:, h:, pitch:)`: round bumps, placed the same way.

Copies go only where all of one fits on the face, clear of its edges, holes and other features. Knurl grooves run out over the face's rim and across holes, and stop short of anything standing on the face (a boss, a wall, a flange); the digest says how many groove ends stopped. A texture shallower than two layers, or with ridges or gaps narrower than the nozzle draws, is warned about.

```
part knob material PLA {
  body = cylinder(d: 30, h: 15)
  grip = cut knurl(pitch: 2, depth: 0.5) on body.side
  dots = cut dimples(d: 3, depth: 0.6) on body.top
}
```
