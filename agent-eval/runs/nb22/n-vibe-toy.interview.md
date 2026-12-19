# n-vibe-toy

## Problems

A reviewer found these problems:
- judge: Body ends are flat on the ground at z=0, level with the wheel bottoms, and the 0.5 mm play at the axles lets the body settle onto the floor, so the car slides instead of rolling and the wheels do no work; The designer's reason (a raised belly would print on air) is wrong: break-off tabs or printing the car on its side would let the body sit above the floor; Wheel rims are not rounded, so the claim

## Answer

1. **What I assumed**
   - **Body on the floor:** I took "everything on the bed, z = 0" to apply to the car's in-use pose as well as to how it prints. I never separated "how it prints" from "how it sits on a floor". I knew the `print:` option for printing on a side existed, but I never weighed it, or break-off tabs, against my belief that a raised body would print on air. That belief was a quick rationalisation, not something I checked. I also ignored that the 0.5 mm of play at each axle lets the body drop onto the floor.
   - **Rims not rounded:** My own list asked for soft edges. I filleted only the `car` part and didn't think about the wheels. I then wrote "outside edges are rounded" in my reply, which overclaimed.

2. **Did I see it?** Partly, and I explained it away.
   - **Body on the floor:** The front view showed the body's bottom flush with the wheel bottoms at z = 0. I took it as acceptable and wrote a comment excusing it.
   - **Rims not rounded:** The digest showed no fillet line for `wheels`. I didn't look for one.
   - **What would have made it visible:** A digest line such as "touches the ground at: body ends, wheels" would have. So would a plain `rolls` check, or a note that the `wheels` part has sharp outside edges.

3. **What misled me**
   - **Print rule:** The skill says "Model them as they print, every part on the bed (z = 0)". I applied that to the whole toy. The skill gives no wheel or rolling example, and nothing links `print:` to that case.
   - **Gap check:** `pass gap(car, wheels) >= 0.4` gave false comfort. It says nothing about whether the car rolls.
   - **Digest caveat:** The digest's "Not checked: … whether it does its job" is honest, but it is easy to skim past.
   - **Edge-rounding note:** The sharp-edge note covered `car` only, so the wheels' sharp rims raised nothing.

4. **Single most useful change:** Make the build report the resting pose and test rolling. For example: "rests on: car body (2 places), wheels, at z = 0", with a warning when something meant to roll isn't the only thing touching the ground. Add a worked print-in-place wheels example that prints on its side (`print: -y`) so the body sits clear of the floor.
