# m3-rack-door

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**
- **`PI`:** I guessed the name, and one bad line gave 18 errors. The fix said "define it first with `param PI = …`", without a value or whether a built-in exists. Follow-on errors suggested wrong swaps, such as "did you mean `x0` (tried: it builds)". It should report the root error once and hide the rest.
- **End stops:** N0300 said "nothing stops it at 0° or 266.02°", yet the door hits the frame just past both. It should say "`door` meets `frame` at both ends, which stops `pinion`". My guess is that it misses contact through a driven part, or contact that starts at exactly zero gap.
- **Contact angles:** overrunning by 2 mm put the open contact at 266.36°, but overrunning by 1 mm put it at 270.11°. It should refine the angle or print its step size.
- **Strength:** the check said "nothing loads `pinion` in case stop", while the loads list showed 1 N·m on `pinion.shaft`. It should say torque isn't supported there, if that is the reason. It also suggested `fine: true`, which then failed on mesh size.
- **Lettering:** mine came out upside down, then mirrored. I didn't find a rule for free-placed text direction, though I only searched the docs with grep.

**2. What would have shown it**
- The front view showed the lettering, and the y section showed the gear overlap. W0710 was excellent: it gave the exact `spin -4.44`.
- No view showed that the stops work. I had to build a copy with a longer range.
- The last line said "9 checks pass" while the pinion check was skipped. It should count skips.

**3. Other confusion**
- W0600 offered `bold: true` for thin strokes. I used it with a larger size and got a warning about narrow gaps instead.
- `torque` is in `ploceus docs sims`, but my instructions listed only "syntax|std|assembly|checks|cli".
- The screw note said "34.051 mm below the hole's face", which made no sense for that knob.
- Builds repeat long notes, and some output was truncated.

**4. What I couldn't do**
- Declare an end stop and check it.
- Have the pinion phase itself to the rack. I wrote a formula by hand.
- Get a tooth strength check from the solver. I used a hand formula, so the pinion never had a full stress analysis.

**5. Best single change**
Add `check stops(pinion)`, which drives the whole train past both ends and names the parts that meet and the angle. N0300 should use the same result.
