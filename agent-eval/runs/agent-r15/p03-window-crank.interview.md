# p03-window-crank

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the tools should have said**
- **Grub hole stopped short of the shaft.** I wrote `cut hole(M4 clearance) on hub.side … through wall`. It ended at the nut slot, with no warning. The digest gave only "1x M4x10 cup point set screw at `crank.grub`". It should say: "the hole ends at `nut_slot`; the screw cannot reach `shaft`". The assembly doc says a set screw is driven "until its tip presses on what lies on its axis", but it was drawn 1 mm short even after the fix.
- **Nut in a side slot.** `nut: crank.nut_slot` was accepted silently, but the M4 nut never reached the parts list. As its own hardware line, it was drawn at the bottom of the hub, with W0584 "does not look like a hex nut trap". The suggested `cut hex(M4 nut) on <face>` doesn't suit a slot entered edge-on.
- **Units.** `param throw = 60` made `turn_torque / throw` a torque. E0640 said "got a torque or energy", but not "`throw` has no unit; write `60 mm`". A check also passed with "2.322 mm^-3" compared to a plain 2; that should be an error.
- **Offset push.** The quick reference shows `height 35 mm` without saying it is only for weights. I had to work out a separate torque by hand.
- **Socket faces.** I guessed `socket.walls`, since the docs use `tank.cavity.walls`. E0641 listed the right names, which helped.

**2. What would have shown them**
- The `--section y=0` render showed the short hole at once; the four standard views did not.
- The `bill of materials` line showed the missing M4 nut, but only by its absence.
- The `loads` block showed "0 loads".

**3. Other confusing points**
- `safety_factor` reported 16.1, then 10.5, with the socket walls held rigid. The real limit, shaft corners crushing the socket, came only from my hand formula (about 2.3). The note says "held faces fully fixed", but not that this hides crushing there.
- E0515 said `tip.bottom` "is inside the part", though it was an outside face.
- W0544 asked for finger room around a roof shaft and a captive nut.
- The lock-nut pocket was listed only as "M5 nut".

**4. What I couldn't write, or didn't find**
- A torque passed from a square shaft to its socket by contact, with clearance.
- A sideways force at a point off the part.
- A strength-at-50 °C value to use in my own check. The hot margins I gave you were worked out by hand from figures in the `heat_safety` output, so no check in the file guards them.

**5. The most useful single change**

Add a shaft-drive check, such as `check drive_torque_safety(crank.socket, shaft, torque: 5 N*m, temp: 50 degC) >= 2`. It should cover corner crushing, clearance and heat. Until then, `safety_factor` should warn when a held face is a socket around another part.
