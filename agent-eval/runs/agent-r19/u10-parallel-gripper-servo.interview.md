# u10-parallel-gripper-servo

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Assembly order.** `assembly_order()` said "`horn` finds no way out past the rest" for seven parts. The cause was my horn bore, drawn at exactly the spline's 4.8 mm. Only a separate `assembles(horn, servo)` named it: "stops … by `servo.spline`". The order check should name the blocking pair and say "same diameter, zero clearance".
- **Pinion strength.** The first skip told me to write `fine: true`. I did, and it then said FEA "would need about 195,253 tetrahedra". It should have said so the first time and offered a tooth formula. I used Lewis by hand, with the form factor from memory.
- **`print:` per copy.** `print: (if s > 0 then -y else +y)` gave "expected a side". The message doesn't say that expressions aren't allowed there, or suggest `print: auto`. Auto then laid the two identical jaws on different sides.
- **Rack one-liner.** "`a` is not a clause" came from my indenting a joint line. It should say "this line continues the one above; unindent it".
- **W0731** treated the pinion's clearance opening as a bearing hole because it lies on the hinge axis. I accepted it with a reason.
- **W0521** suggested "a post or boss" for a screw into an extrusion slot. It should say "model the T-nut".

2. **What would have shown them**
- The horn: only the pair check. The renders I looked at didn't show it.
- The T-nut gap: the N0200 digest line did show it ("then a 6.1 mm gap").
- The jaws' print sides: the N0604 lines did.
- One I found by working out coordinates: the neck slots left only 0.4 mm of over-travel past closed. N0300 said "runs on 2 to 8° until `carriage1` meets `tray`"; millimetres of jaw travel would have been clearer.

3. **Confusing or missing**
- `ploceus hardware 2020` offers only a V-slot, and the hammer nut listed for slot 6 is 11.5 mm wide against that profile's 11 mm channel. Nothing says which nut fits.
- The SG90 entry admits "no ear thickness, hole places or shaft place", so I used typical values from memory. There is no servo horn in the catalogue.
- Searching "hammer nut slot 6" found nothing, though `M4-slot6-N hammer nut` exists.
- The motion check doesn't say whether it includes screw heads. The assembly doc says a `gap` or motion check doesn't see bolt nuts and washers; I took that to cover heads.
- `drive_torque` gives the input effort for a load. I found nothing for the reverse, grip force from motor torque with friction, so mine is a hand formula in `let` lines.

4. **What I couldn't do**
- Ask for grip force from servo torque through the rack, with sliding friction.
- Declare one part used twice, turned 180°, with one print side.
- Show a held workpiece at one pose in the main design. I used a scratch file, where the block gave an overlap warning (W0520) in the closed built pose.

5. **Single best change:** a check such as `output_force(pad, torque: 176 N*mm at pinion, friction: 0.2)`. Grip force was half of the request, and it is the number that rests most on my own formula.
