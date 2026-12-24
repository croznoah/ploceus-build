# g08-ratchet

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what each message or doc should have said**
- **Nut warnings (W0685), the worst one.** The tool said the bolts "stop short of passing through their nuts". It appears to put the nut at the open mouth of its pocket, though its own note says the screw "pulls nut into seat". It also seems to ignore the washer under the head. I deepened both pockets, the warning stayed, and I accepted it on my own arithmetic. It should say: "nut assumed at s = a..b, washer not counted, bolt tip at s = c". The suggested fix, M8x55, would have hit the wall by my numbers: the tip would be 4 mm past the back face.
- **Bolt direction.** I cut the holes from the back, so the heads were drawn at the back. W0584 then said the nut pocket was "open toward the … screw's head". The real cause was that the head goes at the hole's start. The message should say that, and so should the hardware docs. I didn't see it in what I read.
- **Ratchet.** The assembly doc says "A ratchet has no line of its own: give the wheel its `range`". With a rigid pawl on its own hinge, that gave W0570 collisions. `follows … steps` with a repeated table worked, but I had to compute the lift curve in Python. The doc should show that pattern.
- **Point load on a tooth.** The winch check failed at 0.395 because of a point-load patch. The message explained this well and suggested a face, but its suggested line, `load tooth_load on winch.wheel.side(2) on winch toward +x`, has "on" twice.
- **My own mistakes.** The arm's corner radii didn't fit, and one load point was off the surface. Both errors were clear.

2. **What would have shown them**
- The x=0 section showed the bolt and nut positions, and the default views showed the backward heads.
- No view showed the washers, because unplaced ones aren't drawn. The digest did say "not placed".
- The zoomed, posed front view showed the pawl lifting clear. It also showed the spring drawn at free length, poking through the lever.

3. **Other confusing or missing things**
- The digest was very long with `--detail all`, and my output was cut off twice. A detail level with only checks and problems in full would help.
- FEA notes said "peak stress may still change" beside a plain "pass". How far to trust that pass is unclear.
- `hardware M8 hex nut` plus `nut:` on the bolt line listed the nut twice in the bill of materials, with no warning.
- `ploceus inspire ratchet pawl` returned phone stands, and `ploceus search ratchet` seemed to add nothing.
- The spring search found nothing for near sizes such as 0.8x7.1x14.5. It should offer the nearest ones.

4. **What I couldn't write, or found no way to write**
- A pawl that follows the wheel and can also be released by hand. I checked release in a separate scratch file, so **that check is not in the final design**.
- A check that the wheel is blocked in one direction.
- A bolt stack: head, washer, parts, nut.
- One load case for the whole assembly, with forces passed between parts. I worked out the tooth force and its reactions by hand, and the steel bolt's help isn't counted.

5. **The single most useful change:** a built-in ratchet joint, such as `pawl ratchet winch release [0, 9.5]`. It would work out the lift, prove that reverse is blocked, test the release and report the backlash. For designs in general, I'd put fixing the nut and washer stack in W0685 first.
