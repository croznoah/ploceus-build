# y13-dishwasher-wheel-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Wrong first design:** I guessed a grooved steel pin and built a whole clip around it. That was my call. The instructions say to derive sizes from "real-world dimensions of what it fits", but not what to do when the mating shape is unknown. They could say: "If how it attaches is unknown, ask, or show the options first."
- **Hot strength:** `heat_safety` was first skipped ("cap 30000"), then failed at 0.73. It treats a `fixed` bore as unable to grow, and it failed almost the same with 0.1 N. The fix, "hold it at one end and let the other slide (slotted screw holes)", doesn't suit a wheel. It should say: "nearly all of this stress comes from the held bore, not your load". I replaced the check with a cold margin and my own estimate.
- **Snap warning:** W0585 blamed the wheel ("too stiff to bend that far"), but the slotted stub is what bends. It should ask which part gives. I accepted the warning. With an 11.5 mm barb, W0577 ("locked together") appeared instead. I saw that and should have told the user.
- **Slits:** my list of angles never turned the copies, which was my mistake. W0515 caught it, but its fix talked about points on faces. It should suggest `repeat 6 around …`.
- **Misleading pass:** my first pull-off check gave 14.1 while `fixed` also held the inside of the fingers. A line saying "the held face includes the clip fingers" would have helped.

**2. Would a view or digest line have shown it?**
- The 0.1 N run exposed the heat problem. A line splitting stress into heat and load would do it directly.
- The render showed my test finger was cut wrongly.
- The `y=28` section misled me: the core's rim wasn't drawn as cut material where core and tread overlap. `probe` and a section of the core alone showed it was there.

**3. Other confusing things**
- The table lists TPU as usable to 60 °C, yet `keeps_shape` passed it at 70 °C, "10 °C below its heat-deflection temperature". The pass should mention the 60 °C limit.
- In one test, `flex_force` said 0.084 N while the loads block said 4.93 N for the same push.
- W0731 warned about slits in the bore, then vanished once I had six proper slits. I don't know why.
- I guessed how a polygon's x and y map under `along +x`, and got it wrong. I didn't look it up. The quick reference explains only `along -y`.

**4. What I couldn't write**
- A support that turns freely on a pin with play, for both strength and heat.
- "This reference part is the one that bends."
- One push spreading all the clip fingers outward. I tested a single finger in a separate file.
- From what I read, a `variant` changes only params, so I placed the two rollers side by side. I didn't check for another way to switch parts.

**5. The one change that would help most**
Add a bearing support, such as `turns_on wheel.bore`, that carries load but leaves the bore free to grow. `heat_safety` would then work for wheels, rollers and pulleys.
