---
name: ploceus-parts
description: Standard reference parts in Ploceus, with sizes from their makers' drawings and from ISO standards - Raspberry Pi 4B, Pi 5, Zero 2 W, Pico, Arduino UNO R3 and Nano, a NEMA 17 stepper, SG90 and MG90S servos, a 608 bearing, an 18650 cell, 40 and 30 mm fans, M2-M5 socket head screws and hex nuts, and M3-M5 button head screws (`board = std.raspberry_pi_4b(pcb_t: 1.4)`). Load when a design holds, mounts or wraps one of these.
---

# Standard parts

A standard part is a whole `reference` part made by one line: `<name> = std.<part>(…)`. Its
holes and connectors are named features, used like your own (`at pi.holes`,
`on case.body.side(-y) at pi.usb_c`). Every size comes from the maker's drawing or the standard,
cited in the library's source next to the part.

```
part pi reference {
  board = std.raspberry_pi_4b(pcb_t: 1.4) at {x: 0, y: 0, z: 6}
}
```

- The line places the part like any first feature: `at` one point, `on` another part's face
  (`on plate.body.bottom`), `spin`, `tilt`. One part per line: for two boards write two parts.
- The line's name (`board` here) is the part's main body: `pi.board.top`, `pi.board.side(-y)`.
- You may add your own lines after it (`hat = add box(65, 56, h: 20) on board.top at …`).
- Write the part above the parts that use its features.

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
| `std.socket_head_screw(M3, l: 12)` | M2, M2.5, M3, M4, M5 | head on the point (+z), shank down (-z) `l` long; `socket`, `shank` |
| `std.button_head_screw(M4, l: 10)` | M3, M4, M5 | as above; `shank` |
| `std.hex_nut(M3)` | M2, M2.5, M3, M4, M5 | standing on the point, flats facing ±y; `bore` |

## Connectors, a small stepper, boards

Each stands on the board's top at the placed point, its mouth toward -y; sockets are `port`s, so `check plugs_in(…)` works on them. Sizes from the maker's drawing named in `std/connectors.weave`.

| part | size | features |
|---|---|---|
| `std.usb_c_receptacle()` | 8.94 x 7.35 x 3.31 (GCT USB4105) | `socket` 8.34 x 2.56, centre 1.73 up |
| `std.micro_usb_receptacle()` | 7.4 x 5.55 x 2.35 (GCT USB3076) | `socket` 6.9 x 1.85 |
| `std.barrel_jack()` | 9 x 14.4 x 11 (CUI PJ-102AH, 5.5 mm plug) | `socket` dia 6.5, centre 6.5 up |
| `std.jst_xh_header(n: 2)` | (2.5(n-1) + 4.9) x 5.75 x 7 | `pins` on 2.5 |

## Held devices

Your own device's sizes (measure it); the library adds its USB-C socket as a `port` (8.34 x 2.56, the middle of the bottom edge; `port_x:` moves it), so every build checks the plug and its cable. Upright: bottom edge on z = 0, width along x, screen facing -y.

| part | features |
|---|---|
| `std.phone(w: 75, h: 160, t: 9)` | `body`, `usb` |
| `std.tablet(w: 250, h: 175, t: 7)` | `body`, `usb` |
| `std.earbuds_case(w: 60, d: 25, h: 48)` | `body`, `usb` (underneath) |
| `std.jst_ph_header(n: 2)` | (2(n-1) + 3.9) x 4.5 x 6 | `pins` on 2 |
| `std.pin_header_254(n: 1)` | 2.54n x 2.54 x 2.54, posts 6 above (the Dupont jumper header) | `pins` 0.64 square on 2.54 |
| `std.stepper_28byj48()` | dia 28 x 19, mounting face at the point, body +z | `tabs`, `holes` (dia 4.2 on 35, along x), `shaft` (dia 5, 10 out along -z, 8 off centre toward +y), `cover` (wires, toward -y) |
| `std.pcb(w, d, t: 1.6)` | a bare FR-4 board; `t` one of 0.4, 0.6, 0.8, 1.0, 1.2, 1.6, 2.0 | `board` |

Screws and nuts are at their maximum sizes, to check that heads and nuts fit their pockets.

## Using a part's holes and connectors

```
part pi reference {
  board = std.raspberry_pi_4b(pcb_t: 1.4) at {x: 0, y: 0, z: 6}
}
part case {
  floor  = box(95, 70, h: 2)
  posts  = add cylinder(d: 5, h: 4) on floor.top at pi.holes          // under the board's holes, wherever they are
  wall   = add box(95, 2, h: 20) at {x: 0, y: -34, z: 0}
  usb_c  = cut box(10, 5) on wall.side(-y) at pi.usb_c through wall   // centred on the connector
}
```

`at pi.holes` is one point per hole; a connector is its centre, seen from the wall it comes out of. The build reports what touches the board and any overlap.

## Not in the library

28BYJ-48 steppers (no drawing from their maker), Noctua fans, button head screws below M3
(ISO 7380-1 starts at M3), and DIN 934 nut heights (ISO 4032's are used). Model these yourself from your part's datasheet.
