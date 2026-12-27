---
name: ploceus-parts
description: The catalogue of bought parts in Ploceus, 7,000 sizes from their makers' sheets - screws, nuts, inserts, pins, bearings, magnets, seals, rails, lead screws, pulleys, couplings, profiles, hinges, springs, tubes, motors, servos, fans, batteries, switches, displays, sensors, connectors, boards (Raspberry Pi, Arduino, ESP32), phones (`ploceus hardware 608 bearing`, `cut hole(608 bearing)`, `board = std.raspberry_pi_4b(pcb_t: 1.4)`). Load when a design holds, mounts, wraps or needs room for anything bought, or to add a part of your own to the catalogue.
---

# Bought parts

A standard part is a whole `bought` part made by one line: `<name> = std.<part>(…)` (a phone the
design holds is a `reference`). Its
holes and connectors are named features, used like your own (`at pi.holes`,
`on case.body.side(-y) at pi.usb_c`). Every size comes from the maker's drawing or the standard,
cited in the library's source next to the part.

```
part pi bought {
  board = std.raspberry_pi_4b(pcb_t: 1.4) at {x: 0, y: 0, z: 6}
}
```

- The line places the part like any first feature: `at` one point, `on` another part's face
  (`on plate.body.bottom`), `spin`, `tilt`. One part per line: for two boards write two parts.
- The line's name (`board` here) is the part's main body: `pi.board.top`, `pi.board.side(-y)`.
- You may add your own lines after it (`hat = add box(65, 56, h: 20) on board.top at …`).
- Write the part above the parts that use its features.

## The catalogue

Over 300 kinds of bought part in 7,000 sizes, each with its source: screws, nuts, washers, inserts, pins, clips, standoffs, rivets; bearings, bushings, seals, magnets, feet; rails, lead screws, belts, pulleys, couplings, castors; profiles, brackets, hinges, latches, slides, handles, knobs, springs, tubes; motors, servos, fans, pumps, solenoids; batteries and holders, switches, buttons, encoders, LEDs, displays, boards, sensors, connectors, speakers, power supplies. Look a part up; do not write its sizes from memory:

```bash
ploceus hardware                 # what there is, by group
ploceus hardware rail block      # search
ploceus hardware 608 bearing     # one: sizes, source, its hole, how to write it
```

The same words work everywhere:

```
part plate material al6061 {
  body = box(120, 80, h: 12)
  seat = cut hole(608 bearing) on body.top at {x: -30, y: 0}      // the size, depth and fit it needs
  mag  = cut hole(6x3 magnet) on body.top at {x: 0, y: 20}
  trap = cut hex(M5 nut) on body.top at {x: 30, y: 0}
  inlet = cut cutout(IEC inlet) on body.top at {x: 30, y: -25} through   // the panel opening it needs
}
part motor bought { m = std.stepper_motor("ST4118L1804") at {x: 0, y: 0, z: 36} }
hardware 608 bearing x1 at plate.seat                              // to buy, and checked against its hole
hardware 6x3 magnet x1 at plate.mag
hardware M5 nut x1 at plate.trap
```

`std.<entry>("size", setting: …)` is the part itself, for a `bought` part; `ploceus hardware <words>` prints the call. Its features are the entry's own (`ploceus hardware --weave <words>` shows it alone). Parts are at their sheet's nominal or largest size, without threads. W0588 and W0589 are a hole that is wrong for its part, W0587 words the catalogue does not have: quote a thing of your own (`hardware "felt pad" x4`).

## Boards

A board lies flat, its underside at the placed point's height, centred there. x is its long
side; the drawing's bottom edge (where it measures the connectors from) is -y.

| part | settings | features |
|---|---|---|
| `std.raspberry_pi_4b(pcb_t)` | `pcb_t` board thickness, required | `holes` (4, dia 2.7, 58 x 49), `gpio`, `usb_c`, `hdmi` (2), `audio`, `ethernet`, `usb_a` (2) |
| `std.raspberry_pi_5(pcb_t)` | `pcb_t` required | `holes` (4, dia 2.7, 58 x 49), `gpio`, `usb_c`, `hdmi` (2), `ethernet`, `usb_a` (2) |
| `std.raspberry_pi_zero_2_w(pcb_t)` | `pcb_t` required | `holes` (4, 58 x 23), `gpio`, `hdmi`, `usb`, `power` |
| `std.raspberry_pi_pico()` | | `holes` (4, dia 2.1, 11.4 x 47), `usb`. Long side along y, USB at +y |
| `std.arduino_uno_r3(pcb_t)` | `pcb_t` required | `holes` (4, dia 3.2) |
| `std.arduino_nano()` | | `holes` (4, dia 1.8, 40.64 x 15.24) |

The makers do not publish these boards' thickness (except the Pico and Nano): measure yours and
pass `pcb_t`. Where a drawing gives a connector's position but not its size, the connector is a
1 mm marker at the documented centre (Pi 4: all connectors except `gpio`, with the drawing's
heights; Pi 5: widths, and the heights of `gpio`, `ethernet`, `usb_a`; Zero 2 W: all connectors
and the hole size). Use a marker for where an opening goes (`at pi.usb_c` centres it), and
make the opening the size of your connector. Holes on a board are exact.

## Other parts

| part | frame | features |
|---|---|---|
| `std.nema17(length: 48.5)` | flange face at the placed point, body behind it (+z), shaft out the front (-z) | `holes` (4 x M3 4.5 deep, on 31 x 31), `pilot` (dia 22 x 2), `shaft` (dia 5, 24 from the flange). `on plate.body.bottom` hangs it under a plate, shaft up through it. Pass your motor's `length` |
| `std.sg90()` | base on the point, output up, length along x | `ears` (the 32.3 mounting-ear span, from 17 to 27 up), `output` (27 to 30.3 up). Ear holes and the shaft position are not published: envelopes only |
| `std.mg90s()` | as the SG90 | `ears`, `output`, envelopes as for the SG90 |
| `std.bearing_608()` | axis z | 8 x 22 x 7 |
| `std.cell_18650()` | axis z | dia 18.6 x 65.2 (maximum) |
| `std.fan_40x10()` | airflow z | `holes` (4, dia 4.3, on 32) |
| `std.fan_30x10()` | airflow z | `holes` (4, dia 3, on 24) |

## Connectors, a small stepper, boards

Each stands on the board's top at the placed point, its mouth toward -y; sockets are `port`s, so `check plugs_in(…)` works on them. Sizes from the maker's drawing named in `std/connectors.weave`.

| part | size | features |
|---|---|---|
| `std.usb_c_receptacle()` | 8.94 x 7.35 x 3.31 (GCT USB4105) | `socket` 8.34 x 2.56, centre 1.73 up |
| `std.micro_usb_receptacle()` | 7.4 x 5.55 x 2.35 (GCT USB3076) | `socket` 6.9 x 1.85 |
| `std.barrel_jack()` | 9 x 14.4 x 11 (CUI PJ-102AH, 5.5 mm plug) | `socket` dia 6.5, centre 6.5 up |
| `std.jst_xh_header(n: 2)` | (2.5(n-1) + 4.9) x 5.75 x 7 | `pins` on 2.5 |
| `std.jst_ph_header(n: 2)` | (2(n-1) + 3.9) x 4.5 x 6 | `pins` on 2 |
| `std.pin_header_254(n: 1)` | 2.54n x 2.54 x 2.54, posts 6 above (the Dupont jumper header) | `pins` 0.64 square on 2.54 |
| `std.stepper_28byj48()` | dia 28 x 19, mounting face at the point, body +z | `tabs`, `holes` (dia 4.2 on 35, along x), `shaft` (dia 5, 10 out along -z, 8 off centre toward +y), `cover` (wires, toward -y) |
| `std.pcb(w, d, t: 1.6)` | a bare FR-4 board; `t` one of 0.4, 0.6, 0.8, 1.0, 1.2, 1.6, 2.0 | |

## Held devices

Your own device's sizes (measure it); the library adds its USB-C socket as a `port` (8.34 x 2.56, the middle of the bottom edge; `port_x:` moves it), so every build checks the plug and its cable. Upright: bottom edge on z = 0, width along x, screen facing -y.

| part | features |
|---|---|
| `std.phone(w: 75, h: 160, t: 9)` | `usb` |
| `std.tablet(w: 250, h: 175, t: 7)` | `usb` |
| `std.earbuds_case(w: 60, d: 25, h: 48)` | `usb` (underneath) |


## Using a part's holes and connectors

```
part pi bought {
  board = std.raspberry_pi_4b(pcb_t: 1.4) at {x: 0, y: 0, z: 6}
}
part case material PETG {
  floor  = box(95, 70, h: 2)
  posts  = add cylinder(d: 5, h: 4) on floor.top at pi.holes          // under the board's holes, wherever they are
  wall   = add box(95, 2, h: 20) at {x: 0, y: -34, z: 0}
  usb_c  = cut box(10, 5) on wall.side(-y) at pi.usb_c through wall   // centred on the connector
}
```

`at pi.holes` is one point per hole; a connector is its centre, seen from the wall it comes out of. The build reports what touches the board and any overlap.

## Bought parts the catalogue does not have

Model it as a `bought` part: its product name, its page, its specs, and a shape that is recognized as that product. It is what the user orders and sees, so a disc is not a wheel:

```
param d = 80 @"https://example.com/wheel" "Wheel diameter"
param w = 24 @"https://example.com/wheel" "Wheel width"
part tire bought "Rubber wheel, 80 mm" @"https://example.com/wheel" specs {"load rating": 40 kg, hardness: "60 Shore A"} material rubber color "#222222" {
  ring    = tube(d: d, id: 0.68*d, h: w) at {x: 0, y: w/2, z: d/2} along -y
  tread   = cut tube(d: d + 2, id: d - 4, h: 2) at {x: 0, y: 1, z: d/2} along -y
  edges   = fillet ring.edges 2
}
part hub bought "Rubber wheel, 80 mm" material abs color "#c8ccd2" {      // the same product, in its other colour
  disc    = cylinder(d: 0.68*d, h: w - 4) at {x: 0, y: w/2 - 2, z: d/2} along -y
  dish    = cut tube(d: 0.6*d, id: 0.28*d, h: 6) on disc.top
  windows = cut hole(d: 0.13*d) on disc.top at circle(5, d: 0.44*d) through
  bore    = cut hole(d: 8) on disc.top through
}
```

- Two `bought` parts that touch and carry one name are one thing to buy; its page and specs go on either.
- The page (`@"https://…"`) is one you opened or were given, never one from memory: without it leave `@` out, and say in your reply that the part still needs one.
- `specs {name: value, "longer name": value}`: a number and its unit as they are, anything else in quotes (`supply: "12 to 24 V"`, `travel: "{travel} mm"`). What decides whether it is the right one to order (voltage, current, torque, load, travel, thread, hardness), from its page, not guessed, and not the sizes already drawn. Nothing is worked out from them: its weight is `weighs 300 g`, a load is a `load` line. They go on a `hardware` line too: `hardware "Gas spring, 300 N" x2 specs {force: 300 N} @"https://…"`.
- Enough shape is a handful of features: the outline, the parts that look different, the rounded edges, the holes and shafts it is mounted by. No lettering, no threads.

Every `bought` part is on the list to buy by itself, with its picture, link and specs; copies that are alike are one line with their count. Without a name the part's own name is used (`wheel`). Which parts are `bought` and which `reference` is in `ploceus-params`.

One thing that is drawn as several parts, because its pieces move or are of different materials, is listed once:

```
part mount material al6061 made: machined {
  base = box(60, 40, h: 10)
}
part shock_body bought material al6061 { body = cylinder(d: 40, h: 90) on mount.base.top }
part shaft bought material steel { rod = cylinder(d: 10, h: 100) at {z: 60} }
assembly { shaft slide +z range [0, 20] }
hardware "Air shock, 190x45 mm" x1 as [shock_body, shaft] @"https://example.com/shock"
```

`as` takes one `bought` part or several; they count as held together, and how they run inside each other is not checked. The count is how many to buy (`x4 as tyre` with one of them drawn). `at mount.holes` can be on the line too. The phone or bike the design is for is not bought for it: that is a `reference`.

A thing that comes in several sizes, or whose hole you want by name, goes in the design as a `catalog`: a component with a table of sizes. Copy the numbers from its datasheet and name the sheet; write `none` for one it does not give.

```
catalog knob "Volume knob" @"https://example.com/knob.pdf" {
  kind:  knob
  words: ["volume knob"]
  hole:  shank + 0.2          // what `cut hole(…)` cuts for it
  depth: 5
  sizes: [d, shank]
  "small": [12, 6]
  "large": [20, 8]
  cap  = cylinder(d: d, h: 8)
  post = add cylinder(d: shank, h: 5) on cap.bottom
}
part panel material al6061 {
  body = box(60, 40, h: 8)
  seat = cut hole(large volume knob) on body.top
}
part k bought { cap = knob(large) at {x: 0, y: 0, z: 8} }
hardware large volume knob x1 at panel.seat
```
