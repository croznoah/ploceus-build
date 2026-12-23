# m6-orrery

## Problems

A reviewer found these problems:
- judge: The bevel gear on earth_wheel has no teeth: the `trim` intersect cone cuts it from z 17-19.53 down to a smooth 0.25 mm disc (z 17-17.25, d 43.1), and probes at r 20 mm, z 17.5-18.6 are empty; The knob's bevel pinion turns 0.24 mm above that smooth disc and engages nothing, so turning the knob does not move the Earth, Moon or Venus; the core request fails; The designer's claim that 14:42 bevel gear

## Answer

**1. The missing bevel teeth**

The mistake was mine: I added the `trim` and told you the drive worked without checking that the teeth were still there. Several results also said it was fine:
- **`check meshes`** passed with "apexes meet, shaft angle 90 deg, ratio 42:14". It seems to judge the gear as declared, not the solid left after later features. It should fail with something like "`trim` removed the teeth of `earth_wheel.bevel`; no tooth contact".
- **The motion notes** said "`earth_wheel` meshes with it at 0.333 times its motion" and "moves freely, hits nothing". The first comes from the `gear` line, and the second is also true of gears that never touch. They should say "ratio assumed from tooth counts; teeth never come within X mm".
- **W0598** was the nearest warning: "`earth_wheel` has a sliver after `trim`… (and 83 more like it)". It should have said how much of the bevel was lost. I followed its advice to nudge the size, and the warning went away.
- **The `intersect` result** surprised me. I meant a 45° cone, 43.1 mm wide at the bottom and widening upward, which should have kept teeth at r 20 mm. I don't know if I misused it or the kernel got it wrong, so that needs checking.

**2. What would have shown it**

- The x=0 section already did: nothing stood above the disc beside the pinion. I took that for a gap between teeth. My last front zoom also showed a smooth rim.
- A close-up of `earth_wheel` alone, or a probe at r 20 mm, would have settled it. I did neither.
- The volume change on the `trim` line in the full digest should have shown it too. I had filtered the output and didn't read that line.

**3. What else was confusing**

- Heavy motion checks ended in a bare "Killed", with no hint of which pair was slow. I wrongly blamed memory and the gear ratio first.
- Making the knob the driver, with its pinion `with` it, was far slower than the reverse. I found nothing in the docs I read about that.
- "`earth_wheel` does not move, so `layshaft` has nothing to follow" was misleading: it did move, through a `with` line.
- W0755's suggested 0.4 chamfer on `venus_arm` was then refused as too big.

**4. What I couldn't do**

- Give the bevel wheel a solid, printable backing. The gear has no option for one, which is why I tried trimming.
- Use a `with` part as the parent for `on` or `gear`.
- Get a strength result for the Earth arm: the analysis ran out of its 2-second budget.

**5. The one change that would help most**

Make `check meshes` and the `mechanism:` note test the finished solids. They should turn the driver slightly, confirm that tooth faces meet, and fail if they don't.
